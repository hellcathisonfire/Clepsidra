//! The manager owns the torrent engine, the Torbox jobs and our persisted state.
//! The UI only talks to it: it reads `snapshot()` / `details()` and calls the
//! action methods, which return immediately and do their work on tokio.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use anyhow::{Context, anyhow, bail};
use bytes::Bytes;
use librqbit::{AddTorrent, TorrentStatsState};
use parking_lot::{Mutex, RwLock};

use crate::config::{Config, Paths, mbs_to_bps};
use crate::engine::{self, Engine, Listing, Source};
use crate::extract;
use crate::httpdl::{self, DlError, Limiter};
use crate::model::*;
use crate::i18n::{t, tf};
use crate::torbox::{self, Torbox};

const SPARK_LEN: usize = 22;
const HIST_LEN: usize = 300;

struct JobRt {
    ctl: httpdl::Control,
    limiter: Limiter,
    running: AtomicBool,
    /// Bytes of files already finished in this job.
    base_done: AtomicU64,
    /// Torbox-side progress (0..1), speed, eta
    tb: Mutex<(f64, u64, i64)>,
    extract: Arc<extract::Progress>,
    streams: AtomicU64,
}

impl JobRt {
    fn new(limit: Option<u64>) -> Self {
        Self {
            ctl: Default::default(),
            limiter: Limiter::new(limit),
            running: AtomicBool::new(false),
            base_done: AtomicU64::new(0),
            tb: Mutex::new((0.0, 0, 0)),
            extract: Default::default(),
            streams: AtomicU64::new(0),
        }
    }
    fn done(&self) -> u64 {
        self.base_done.load(Ordering::Relaxed) + self.ctl.done.load(Ordering::Relaxed)
    }
}

struct PreviewCtx {
    source: Source,
    preview: Preview,
    listing: Option<Listing>,
    trackers: Vec<String>,
}

#[derive(Default)]
struct History {
    items: HashMap<String, VecDeque<f32>>,
    up_items: HashMap<String, VecDeque<f32>>,
    down: VecDeque<f32>,
    up: VecDeque<f32>,
    job_bytes: HashMap<u64, (u64, Instant, u64)>,
}

fn push<T>(q: &mut VecDeque<T>, v: T, cap: usize) {
    if q.len() >= cap {
        q.pop_front();
    }
    q.push_back(v);
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Make a string safe to use as a Windows file or folder name.
pub fn sanitize_name(s: &str) -> String {
    let cleaned: String = s
        .chars()
        .map(|c| if matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') || c.is_control() { '_' } else { c })
        .collect();
    let t = cleaned.trim().trim_end_matches('.').trim().to_string();
    if t.is_empty() { "Untitled".into() } else { t }
}

/// Join a `/`-separated relative path, refusing anything that escapes `base`.
fn safe_join(base: &Path, rel: &str) -> anyhow::Result<PathBuf> {
    let mut p = base.to_path_buf();
    for part in rel.split(['/', '\\']) {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." || part.contains(':') {
            bail!("unsafe path in torrent: {rel}");
        }
        p.push(sanitize_name(part));
    }
    Ok(p)
}

pub struct Manager {
    pub rt: tokio::runtime::Handle,
    pub(crate) paths: Paths,
    cfg: RwLock<Config>,
    pub(crate) engine: Engine,
    pub(crate) torbox: RwLock<Option<Torbox>>,
    tb_status: RwLock<TorboxStatus>,
    state: Mutex<Persisted>,
    jobs_rt: Mutex<HashMap<u64, Arc<JobRt>>>,
    post: Mutex<HashMap<String, Arc<extract::Progress>>>,
    previews: Mutex<HashMap<u64, PreviewCtx>>,
    pub(crate) http: reqwest::Client,
    pub(crate) http_limit: Limiter,
    pub(crate) web: crate::afluente::WebState,
    pub nascente: crate::nascente::Nascente,
    pub(crate) inside: Mutex<crate::nascente::run::Inside>,
    hist: Mutex<History>,
    snapshot: RwLock<Arc<Snapshot>>,
    notify: OnceLock<Box<dyn Fn(UiEvent) + Send + Sync>>,
    next_token: AtomicU64,
    watch_seen: Mutex<HashSet<PathBuf>>,
}

impl Manager {
    pub async fn start(paths: Paths, cfg: Config) -> anyhow::Result<Arc<Self>> {
        let (down, up) = cfg.effective_limits();
        let engine = Engine::start(
            cfg.download_dir.clone(),
            paths.session_dir.clone(),
            cfg.listen_port,
            cfg.upnp,
            down,
            up,
        )
        .await;
        if let Some(e) = &engine.error {
            tracing::error!("torrent engine unavailable: {e}");
        }

        let state: Persisted = std::fs::read(&paths.state_file)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();

        let torbox = crate::secrets::load_torbox_key().and_then(|k| Torbox::new(k).ok());
        let http = reqwest::Client::builder()
            .user_agent(concat!("Clepsidra/", env!("CARGO_PKG_VERSION")))
            .connect_timeout(Duration::from_secs(15))
            .pool_max_idle_per_host(64)
            .build()?;

        let web = crate::afluente::WebState::load(paths.afluente_file.clone(), paths.tools_dir.clone());
        let nascente = crate::nascente::Nascente::load(paths.nascente_file.clone());
        let m = Arc::new(Self {
            web,
            nascente,
            inside: Mutex::new(Default::default()),
            rt: tokio::runtime::Handle::current(),
            tb_status: RwLock::new(TorboxStatus { configured: torbox.is_some(), ..Default::default() }),
            paths,
            cfg: RwLock::new(cfg),
            engine,
            torbox: RwLock::new(torbox),
            state: Mutex::new(state),
            jobs_rt: Mutex::new(HashMap::new()),
            post: Mutex::new(HashMap::new()),
            previews: Mutex::new(HashMap::new()),
            http,
            http_limit: Limiter::new(down),
            hist: Mutex::new(History::default()),
            snapshot: RwLock::new(Arc::new(Snapshot::default())),
            notify: OnceLock::new(),
            next_token: AtomicU64::new(1),
            watch_seen: Mutex::new(HashSet::new()),
        });
        Ok(m)
    }

    pub fn set_notifier(&self, f: impl Fn(UiEvent) + Send + Sync + 'static) {
        let _ = self.notify.set(Box::new(f));
    }

    pub fn emit_show(&self) {
        self.emit(UiEvent::ShowWindow);
    }

    pub(crate) fn emit(&self, e: UiEvent) {
        if let Some(f) = self.notify.get() {
            f(e);
        }
    }

    pub fn config(&self) -> Config {
        self.cfg.read().clone()
    }

    fn save_state(&self) {
        let bytes = serde_json::to_vec_pretty(&*self.state.lock());
        if let Ok(b) = bytes {
            let tmp = self.paths.state_file.with_extension("json.tmp");
            if std::fs::write(&tmp, b).is_ok() {
                let _ = std::fs::rename(tmp, &self.paths.state_file);
            }
        }
    }

    fn job_rt(&self, uid: u64) -> Arc<JobRt> {
        let limit = self.state.lock().jobs.iter().find(|j| j.uid == uid).and_then(|j| j.limit_down);
        self.jobs_rt.lock().entry(uid).or_insert_with(|| Arc::new(JobRt::new(limit))).clone()
    }

    fn with_job<R>(&self, uid: u64, f: impl FnOnce(&mut TorboxJob) -> R) -> Option<R> {
        let r = self.state.lock().jobs.iter_mut().find(|j| j.uid == uid).map(f);
        if r.is_some() {
            self.save_state();
        }
        r
    }

    fn job(&self, uid: u64) -> Option<TorboxJob> {
        self.state.lock().jobs.iter().find(|j| j.uid == uid).cloned()
    }

    // ------------------------------------------------------------ background

    pub fn spawn_background(self: &Arc<Self>) {
        if crate::demo::enabled() {
            self.seed_demo_web();
        }
        crate::afluente::bridge::spawn(self.clone());
        crate::afluente::clipboard::spawn(self.clone());
        self.spawn_wait_lists();
        self.refresh_tools(false);
        if let Some(e) = self.engine.error.as_ref().filter(|_| !crate::demo::enabled()) {
            self.emit(UiEvent::Notice(tf("Peer-to-peer couldn't start ({}). Torbox still works.", &[e])));
        }
        if crate::demo::enabled() && std::env::var("CLEPSIDRA_DEMO_QUIET").is_err() {
            let m = self.clone();
            self.rt.spawn(async move {
                tokio::time::sleep(Duration::from_secs(3)).await;
                m.emit(UiEvent::PromptReady {
                    uid: 0,
                    name: "Tears of Steel (2012) 4K".into(),
                    size: 6_893_000_000,
                    dest: r"D:\Media\Films".into(),
                    countdown: 10,
                });
            });
        }
        // Resume Torbox jobs that were in flight when the app closed.
        let uids: Vec<(u64, JobPhase)> = self.state.lock().jobs.iter().map(|j| (j.uid, j.phase)).collect();
        for (uid, phase) in uids {
            match phase {
                JobPhase::Submitting | JobPhase::Caching | JobPhase::Downloading | JobPhase::Extracting => {
                    self.spawn_job(uid)
                }
                JobPhase::Ready => {
                    // Finished while we were closed: ask now.
                    if let Some(j) = self.job(uid) {
                        self.prompt(&j);
                    }
                }
                _ => {}
            }
        }

        let m = self.clone();
        self.rt.spawn(async move {
            let mut i: u64 = 0;
            loop {
                m.tick();
                if i % 30 == 0 {
                    let m2 = m.clone();
                    tokio::spawn(async move { m2.refresh_torbox_status().await });
                }
                if i % 5 == 2 {
                    let m2 = m.clone();
                    tokio::spawn(async move { m2.scan_watch_folder().await });
                }
                i += 1;
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
        });
    }

    async fn refresh_torbox_status(&self) {
        let tb = self.torbox.read().clone();
        let st = match tb {
            None => TorboxStatus::default(),
            Some(tb) => match tb.list().await {
                Ok(list) => TorboxStatus {
                    configured: true,
                    connected: true,
                    active: list.iter().filter(|t| !t.is_ready() && !t.is_failed()).count(),
                    error: None,
                },
                Err(e) => TorboxStatus { configured: true, connected: false, active: 0, error: Some(format!("{e:#}")) },
            },
        };
        *self.tb_status.write() = st;
    }

    fn tick(self: &Arc<Self>) {
        let mut items = Vec::new();
        let mut total_down = 0u64;
        let mut total_up = 0u64;
        let cfg = self.cfg.read().clone();
        let mut to_post = Vec::new();
        let mut to_pause = Vec::new();

        // ---- peer-to-peer torrents
        for h in self.engine.handles() {
            let hash = h.info_hash().as_string();
            let stats = h.stats();
            let extra = {
                let mut st = self.state.lock();
                st.extras.entry(hash.clone()).or_insert_with(|| P2pExtra { added_at: now(), ..Default::default() }).clone()
            };
            let total = stats.total_bytes.max(1);
            let progress = (stats.progress_bytes as f64 / total as f64) as f32;
            let (down, up, seeds, peers, eta) = match &stats.live {
                Some(l) => (
                    (l.download_speed.mbps * 1_048_576.0) as u64,
                    (l.upload_speed.mbps * 1_048_576.0) as u64,
                    Some(l.snapshot.peer_stats.live_seeders),
                    Some(l.snapshot.peer_stats.live),
                    {
                        let bps = (l.download_speed.mbps * 1_048_576.0) as u64;
                        (bps > 0).then(|| stats.total_bytes.saturating_sub(stats.progress_bytes) / bps)
                    },
                ),
                None => (0, 0, None, None, None),
            };
            let post = self.post.lock().get(&hash).cloned();
            let (kind, status) = if let Some(p) = &post {
                let (d, t) = (p.done.load(Ordering::Relaxed), p.total.load(Ordering::Relaxed));
                (Kind::Extracting, if t > 0 { tf("Extracting · {} of {}", &[&d, &t]) } else { crate::i18n::t("Finishing up") })
            } else if let Some(err) = &stats.error {
                (Kind::Error, tf("Error · {}", &[err]))
            } else {
                match stats.state {
                    TorrentStatsState::Initializing { .. } => {
                        if h.with_metadata(|_| ()).is_err() {
                            (Kind::Downloading, t("Fetching metadata"))
                        } else {
                            (Kind::Downloading, t("Checking files"))
                        }
                    }
                    TorrentStatsState::Paused => {
                        if stats.finished {
                            (Kind::Done, t(if extra.ratio_stopped { "Completed · ratio reached" } else { "Completed" }))
                        } else {
                            (Kind::Paused, t("Paused"))
                        }
                    }
                    TorrentStatsState::Error => (Kind::Error, t("Error")),
                    TorrentStatsState::Live => {
                        if stats.finished {
                            (Kind::Seeding, t("Seeding"))
                        } else if peers == Some(0) {
                            (Kind::Downloading, t("Looking for peers"))
                        } else {
                            (Kind::Downloading, t("Downloading"))
                        }
                    }
                }
            };

            if stats.finished && !extra.post_done && post.is_none() && !matches!(stats.state, TorrentStatsState::Initializing { .. }) {
                to_post.push(hash.clone());
            }
            let ratio = if stats.total_bytes > 0 { Some(stats.uploaded_bytes as f64 / stats.total_bytes as f64) } else { None };
            if cfg.seed_ratio > 0.0
                && !extra.ignore_ratio
                && stats.finished
                && matches!(stats.state, TorrentStatsState::Live)
                && ratio.unwrap_or(0.0) >= cfg.seed_ratio
            {
                to_pause.push(hash.clone());
            }

            total_down += down;
            total_up += up;
            let key = format!("p:{hash}");
            let spark = {
                let mut hist = self.hist.lock();
                let q = hist.items.entry(key.clone()).or_default();
                push(q, down as f32, SPARK_LEN);
                let q2 = hist.up_items.entry(key.clone()).or_default();
                push(q2, up as f32, HIST_LEN);
                hist.items[&key].iter().copied().collect()
            };
            items.push(ItemView {
                key,
                name: h.name().unwrap_or_else(|| t("Fetching metadata…")),
                size: stats.total_bytes,
                progress,
                progress_label: None,
                kind,
                status,
                down,
                up,
                eta: if stats.finished { None } else { eta },
                seeds,
                peers,
                ratio,
                torbox: false,
                extract: extra.extract,
                save_dir: h.output_folder().to_string_lossy().into_owned(),
                spark,
                info_hash: hash,
                added_at: extra.added_at,
                downloaded: stats.progress_bytes,
                uploaded: stats.uploaded_bytes,
            });
        }

        // ---- Torbox jobs
        let jobs: Vec<TorboxJob> = self.state.lock().jobs.clone();
        for j in jobs {
            let rt = self.job_rt(j.uid);
            let done = if matches!(j.phase, JobPhase::Downloading) { rt.done() } else { j.done_bytes };
            let speed = {
                let mut hist = self.hist.lock();
                let entry = hist.job_bytes.entry(j.uid).or_insert((done, Instant::now(), 0));
                let dt = entry.1.elapsed().as_secs_f64();
                if dt >= 0.9 {
                    let s = if done >= entry.0 { ((done - entry.0) as f64 / dt) as u64 } else { 0 };
                    // light smoothing
                    let sm = if entry.2 == 0 { s } else { (entry.2 * 2 + s * 3) / 5 };
                    *entry = (done, Instant::now(), sm);
                }
                if matches!(j.phase, JobPhase::Downloading) { entry.2 } else { 0 }
            };
            let total = j.total_bytes.max(1);
            let (tbp, _tbs, tbeta) = *rt.tb.lock();
            let streams = rt.streams.load(Ordering::Relaxed);
            let (kind, status, progress, label, eta) = match j.phase {
                JobPhase::Submitting => (Kind::Waiting, t("Sending to Torbox"), 0.0, None, None),
                JobPhase::Caching => (
                    Kind::Waiting,
                    t("Waiting on Torbox · caching"),
                    tbp as f32,
                    Some(format!("TB {}%", (tbp * 100.0).round() as i64)),
                    (tbeta > 0).then_some(tbeta as u64),
                ),
                JobPhase::Ready => (Kind::Waiting, t("Ready on Torbox"), 1.0, Some("TB 100%".into()), None),
                JobPhase::Held => (Kind::Waiting, t("Ready on Torbox · held"), 1.0, Some("TB 100%".into()), None),
                JobPhase::Downloading => (
                    Kind::Downloading,
                    if streams > 1 { tf("Torbox · HTTP × {} streams", &[&streams]) } else { "Torbox · HTTP".into() },
                    (done as f64 / total as f64) as f32,
                    None,
                    (speed > 0).then(|| total.saturating_sub(done) / speed.max(1)),
                ),
                JobPhase::Paused => (Kind::Paused, t("Paused"), (j.done_bytes as f64 / total as f64) as f32, None, None),
                JobPhase::Extracting => {
                    let (d, t) = (rt.extract.done.load(Ordering::Relaxed), rt.extract.total.load(Ordering::Relaxed));
                    (Kind::Extracting, if t > 0 { tf("Extracting · {} of {}", &[&d, &t]) } else { crate::i18n::t("Extracting") }, 1.0, None, None)
                }
                JobPhase::Done => (Kind::Done, t("Completed"), 1.0, None, None),
                JobPhase::Failed => (
                    Kind::Error,
                    tf("Error · {}", &[&j.error.clone().unwrap_or_else(|| t("unknown"))]),
                    (j.done_bytes as f64 / total as f64) as f32,
                    None,
                    None,
                ),
            };
            total_down += speed;
            let key = format!("t:{}", j.uid);
            let spark = {
                let mut hist = self.hist.lock();
                let q = hist.items.entry(key.clone()).or_default();
                push(q, speed as f32, SPARK_LEN);
                q.iter().copied().collect()
            };
            items.push(ItemView {
                key,
                name: j.name.clone(),
                size: j.total_bytes,
                progress: progress.clamp(0.0, 1.0),
                progress_label: label,
                kind,
                status,
                down: speed,
                up: 0,
                eta,
                seeds: None,
                peers: None,
                ratio: None,
                torbox: true,
                extract: j.extract,
                save_dir: j.save_dir.to_string_lossy().into_owned(),
                spark,
                info_hash: j.info_hash.clone(),
                added_at: j.added_at,
                downloaded: done,
                uploaded: 0,
            });
        }

        {
            let (web, speed) = self.web_views();
            total_down += speed;
            items.extend(web);
        }

        if crate::demo::enabled() {
            let t = self.next_token.load(Ordering::Relaxed);
            self.next_token.fetch_add(1, Ordering::Relaxed);
            let demo = crate::demo::items(t);
            total_down += demo.iter().map(|i| i.down).sum::<u64>();
            total_up += demo.iter().map(|i| i.up).sum::<u64>();
            items.extend(demo);
        }
        items.sort_by(|a, b| b.added_at.cmp(&a.added_at).then(a.name.cmp(&b.name)));

        let (hist_down, hist_up) = {
            let mut hist = self.hist.lock();
            push(&mut hist.down, total_down as f32, HIST_LEN);
            push(&mut hist.up, total_up as f32, HIST_LEN);
            (hist.down.iter().copied().collect(), hist.up.iter().copied().collect())
        };

        let fmt_lim = |v: Option<u64>| v.map(|b| crate::fmt::speed(b)).unwrap_or_else(|| "∞".into());
        let (ld, lu) = cfg.effective_limits();
        let snap = Snapshot {
            items,
            down: total_down,
            up: total_up,
            dht_nodes: if crate::demo::enabled() { 812 } else { self.engine.dht_nodes() },
            port: if crate::demo::enabled() { Some(51413) } else { self.engine.port() },
            engine_error: if crate::demo::enabled() { None } else { self.engine.error.clone() },
            free_space: fs4::available_space(&cfg.download_dir).ok(),
            torbox: if crate::demo::enabled() {
                TorboxStatus { configured: true, connected: true, active: 3, error: None }
            } else {
                self.tb_status.read().clone()
            },
            hist_down,
            hist_up,
            alt: cfg.alt_enabled,
            limit_text: (fmt_lim(ld), fmt_lim(lu)),
        };
        *self.snapshot.write() = Arc::new(snap);

        for hash in to_post {
            let m = self.clone();
            self.rt.spawn(async move {
                if let Err(e) = m.post_process(&hash).await {
                    tracing::warn!("post-processing {hash} failed: {e:#}");
                    m.emit(UiEvent::Notice(tf("Could not finish {}: {}", &[&short(&hash), &format!("{e:#}")])));
                }
            });
        }
        for hash in to_pause {
            let m = self.clone();
            self.rt.spawn(async move {
                if let Some(h) = m.engine.by_hash(&hash) {
                    if m.engine.pause(&h).await.is_ok() {
                        if let Some(x) = m.state.lock().extras.get_mut(&hash) {
                            x.ratio_stopped = true;
                        }
                        m.save_state();
                    }
                }
            });
        }
    }

    /// Renames and extraction after a peer-to-peer torrent finishes.
    async fn post_process(self: &Arc<Self>, hash: &str) -> anyhow::Result<()> {
        let progress = Arc::new(extract::Progress::default());
        {
            let mut post = self.post.lock();
            if post.contains_key(hash) {
                return Ok(());
            }
            post.insert(hash.to_string(), progress.clone());
        }
        let res = self.post_process_inner(hash, progress).await;
        self.post.lock().remove(hash);
        if let Some(x) = self.state.lock().extras.get_mut(hash) {
            x.post_done = true;
            x.completed_at.get_or_insert(now());
        }
        self.save_state();
        res
    }

    async fn post_process_inner(&self, hash: &str, progress: Arc<extract::Progress>) -> anyhow::Result<()> {
        let h = self.engine.by_hash(hash).context("torrent is gone")?;
        let extra = self.state.lock().extras.get(hash).cloned().unwrap_or_default();
        if extra.renames.is_empty() && !extra.extract {
            return Ok(());
        }
        let out = h.output_folder().to_path_buf();
        let files: Vec<PathBuf> =
            h.with_metadata(|m| m.file_infos.iter().map(|f| f.relative_filename.clone()).collect())?;
        let only: Option<HashSet<usize>> = h.only_files().map(|v| v.into_iter().collect());

        // Files can't be renamed or deleted while they're open for seeding.
        if !extra.renames.is_empty() || (extra.extract && extra.delete_archive) {
            self.engine.pause(&h).await?;
            tokio::time::sleep(Duration::from_millis(500)).await;
        }

        let mut paths: Vec<PathBuf> = files
            .iter()
            .enumerate()
            .filter(|(i, _)| only.as_ref().is_none_or(|o| o.contains(i)))
            .map(|(_, f)| out.join(f))
            .collect();
        for (idx, new_rel) in &extra.renames {
            let Some(rel) = files.get(*idx) else { continue };
            let src = out.join(rel);
            let dst = safe_join(&out, new_rel)?;
            if src == dst || !src.exists() {
                continue;
            }
            if let Some(parent) = dst.parent() {
                tokio::fs::create_dir_all(parent).await?;
            }
            tokio::fs::rename(&src, &dst).await.with_context(|| format!("could not rename {}", src.display()))?;
            if let Some(p) = paths.iter_mut().find(|p| **p == src) {
                *p = dst;
            }
        }

        if extra.extract {
            let archives = extract::find_archives(&paths);
            if !archives.is_empty() {
                let del = extra.delete_archive;
                tokio::task::spawn_blocking(move || extract::extract_all(&archives, del, progress)).await??;
            }
        }
        Ok(())
    }

    async fn scan_watch_folder(self: &Arc<Self>) {
        let Some(dir) = self.cfg.read().watch_dir.clone() else { return };
        let Ok(mut rd) = tokio::fs::read_dir(&dir).await else { return };
        while let Ok(Some(e)) = rd.next_entry().await {
            let p = e.path();
            let is_torrent = p.extension().is_some_and(|x| x.eq_ignore_ascii_case("torrent"));
            if !is_torrent || !self.watch_seen.lock().insert(p.clone()) {
                continue;
            }
            let Ok(bytes) = tokio::fs::read(&p).await else { continue };
            let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            match self.auto_add(Source::File { name, bytes: bytes.into() }).await {
                Ok(()) => {
                    let mut done = p.as_os_str().to_owned();
                    done.push(".added");
                    let _ = tokio::fs::rename(&p, PathBuf::from(done)).await;
                }
                Err(e) => tracing::warn!("watch folder: could not add {}: {e:#}", p.display()),
            }
        }
    }

    /// Add without the dialog, using the defaults from Settings.
    async fn auto_add(self: &Arc<Self>, src: Source) -> anyhow::Result<()> {
        let listing = self.engine.list(&src).await?;
        let cfg = self.config();
        let token = self.next_token.fetch_add(1, Ordering::Relaxed);
        let files: Vec<AddFile> = listing
            .files
            .iter()
            .map(|f| AddFile { index: Some(f.index), path: f.path.clone(), size: f.size, wanted: true, rename: None })
            .collect();
        let use_torbox = cfg.torbox_default_yes && self.torbox.read().is_some();
        let req = AddRequest {
            token,
            name: listing.name.clone(),
            save_dir: cfg.download_dir.clone(),
            files,
            use_torbox,
            cleanup: cfg.torbox_cleanup,
            start_now: true,
            extract: false,
            delete_archive: false,
        };
        let preview = Preview {
            token,
            from_magnet: false,
            info_hash: Some(listing.info_hash.clone()),
            name: listing.name.clone(),
            files: vec![],
            has_metadata: true,
            resolving: false,
            meta_error: None,
            cache: CacheState::Unknown,
        };
        self.previews.lock().insert(token, PreviewCtx { source: src, preview, listing: Some(listing), trackers: vec![] });
        self.commit_add_inner(req).await
    }

    // ------------------------------------------------------------- snapshot

    pub fn snapshot(&self) -> Arc<Snapshot> {
        self.snapshot.read().clone()
    }

    pub fn details(&self, key: &str) -> Details {
        if key.starts_with("demo:") {
            return crate::demo::details(key, self.next_token.load(Ordering::Relaxed));
        }
        let mut d = Details { key: key.to_string(), ..Default::default() };
        let snap = self.snapshot();
        let Some(item) = snap.items.iter().find(|i| i.key == key) else { return d };
        {
            let hist = self.hist.lock();
            d.hist_down = hist.items.get(key).map(|q| q.iter().copied().collect()).unwrap_or_default();
            d.hist_up = hist.up_items.get(key).map(|q| q.iter().copied().collect()).unwrap_or_default();
        }
        use crate::fmt::{bytes as fb, date, speed};
        if let Some(uid) = key.strip_prefix("w:").and_then(|u| u.parse::<u64>().ok()) {
            self.web_details(uid, item, &mut d);
            return d;
        }
        if let Some(hash) = key.strip_prefix("p:") {
            let Some(h) = self.engine.by_hash(hash) else { return d };
            let stats = h.stats();
            let extra = self.state.lock().extras.get(hash).cloned().unwrap_or_default();
            d.limit_down = extra.limit_down;
            d.limit_up = extra.limit_up;
            d.can_edit_files = !stats.finished;
            let only: Option<HashSet<usize>> = h.only_files().map(|v| v.into_iter().collect());
            let (pieces, piece_len) = h
                .with_metadata(|m| (m.info.lengths().total_pieces(), m.info.lengths().default_piece_length()))
                .unwrap_or((0, 0));
            if let Ok(files) = h.with_metadata(|m| {
                m.file_infos
                    .iter()
                    .enumerate()
                    .map(|(i, f)| (i, f.relative_filename.to_string_lossy().replace('\\', "/"), f.len))
                    .collect::<Vec<_>>()
            }) {
                let total: u64 = files.iter().map(|f| f.2).sum::<u64>().max(1);
                for (i, path, len) in files {
                    let got = stats.file_progress.get(i).copied().unwrap_or(0);
                    let prog = if len > 0 { got as f32 / len as f32 } else { 1.0 };
                    let wanted = only.as_ref().is_none_or(|o| o.contains(&i));
                    d.segments.push((len as f32 / total as f32, if wanted { prog } else { -1.0 }));
                    d.files.push(FileView { index: i, path, size: len, progress: prog, wanted });
                }
            }
            if let Some(live) = h.live() {
                let snap = live.per_peer_stats_snapshot(serde_json::from_str("{\"state\":\"live\"}").unwrap_or_default());
                let mut peers: Vec<PeerView> = snap
                    .peers
                    .into_iter()
                    .map(|(addr, p)| PeerView {
                        addr,
                        client: p.client_name.unwrap_or_default(),
                        kind: p.conn_kind.map(|k| format!("{k:?}").to_uppercase()).unwrap_or_default(),
                        fetched: p.counters.fetched_bytes,
                        uploaded: p.counters.uploaded_bytes,
                    })
                    .collect();
                peers.sort_by(|a, b| b.fetched.cmp(&a.fetched));
                peers.truncate(200);
                d.peers = peers;
            }
            let mut tr: Vec<(String, String)> = vec![
                ("DHT".into(), tf("{} nodes", &[&self.engine.dht_nodes()])),
                (t("Peer exchange"), t("Enabled")),
            ];
            tr.extend(h.shared().trackers.iter().map(|u| (u.to_string(), t("Announcing"))));
            d.trackers = tr;
            let live_peers = stats.live.as_ref().map(|l| &l.snapshot.peer_stats);
            d.stats = vec![
                (t("Downloaded"), fb(stats.progress_bytes)),
                (t("Uploaded"), fb(stats.uploaded_bytes)),
                (t("Ratio"), item.ratio.map(|r| format!("{r:.2}")).unwrap_or_else(|| "—".into())),
                (t("Down speed"), speed(item.down)),
                (t("Up speed"), speed(item.up)),
                (
                    t("Connections"),
                    live_peers.map(|p| tf("{} live · {} queued", &[&p.live, &p.queued])).unwrap_or_else(|| "—".into()),
                ),
                (t("Seeds"), live_peers.map(|p| p.live_seeders.to_string()).unwrap_or_else(|| "—".into())),
                (t("Peers seen"), live_peers.map(|p| p.seen.to_string()).unwrap_or_else(|| "—".into())),
                (t("Total size"), fb(stats.total_bytes)),
                (t("Save path"), h.output_folder().display().to_string()),
                (t("Pieces"), if pieces > 0 { format!("{pieces} × {}", fb(piece_len as u64)) } else { "—".into() }),
                (t("Added"), date(extra.added_at)),
                (t("Info hash"), hash.to_string()),
                (t("Limit"), format!("↓ {} · ↑ {}", lim(extra.limit_down), lim(extra.limit_up))),
                (t("Source"), t("Peer-to-peer")),
            ];
        } else if let Some(uid) = key.strip_prefix("t:").and_then(|s| s.parse::<u64>().ok()) {
            let Some(j) = self.job(uid) else { return d };
            let rt = self.job_rt(uid);
            d.limit_down = j.limit_down;
            let (tbp, tbs, _) = *rt.tb.lock();
            d.segments = vec![(1.0, item.progress)];
            d.files = j
                .wanted
                .clone()
                .unwrap_or_default()
                .into_iter()
                .enumerate()
                .map(|(i, p)| FileView {
                    index: i,
                    progress: if j.finished_files.contains(&p) || j.phase == JobPhase::Done { 1.0 } else { 0.0 },
                    path: j.renames.get(&p).cloned().unwrap_or(p),
                    size: 0,
                    wanted: true,
                })
                .collect();
            d.trackers = vec![("Torbox".into(), j.torbox_id.map(|i| tf("torrent #{}", &[&i])).unwrap_or_else(|| "—".into()))];
            d.stats = vec![
                (t("Downloaded"), fb(item.downloaded)),
                (t("Total size"), fb(j.total_bytes)),
                (t("Down speed"), speed(item.down)),
                (t("Streams"), rt.streams.load(Ordering::Relaxed).to_string()),
                (t("Torbox progress"), format!("{:.0}%", tbp * 100.0)),
                (t("Torbox speed"), speed(tbs)),
                (t("Save path"), j.save_dir.display().to_string()),
                (t("Added"), date(j.added_at)),
                (t("Info hash"), j.info_hash.clone()),
                (t("Remove from Torbox"), t(if j.cleanup { "When finished" } else { "No" })),
                (t("Extract"), t(if j.extract { "Yes" } else { "No" })),
                (t("Limit"), format!("↓ {}", lim(j.limit_down))),
                (t("Source"), "Torbox".into()),
            ];
        }
        d
    }

    // ------------------------------------------------------------- add flow

    pub fn begin_add(self: &Arc<Self>, source: Source) -> u64 {
        let token = self.next_token.fetch_add(1, Ordering::Relaxed);
        let (hash, name, trackers, from_magnet) = match &source {
            Source::Magnet(m) => {
                let (h, n, t) = engine::magnet_hash(m).map(|(h, n, t)| (Some(h), n, t)).unwrap_or((None, None, vec![]));
                (h, n.unwrap_or_else(|| crate::i18n::t("Magnet link")), t, true)
            }
            Source::File { name, .. } => (None, name.trim_end_matches(".torrent").to_string(), vec![], false),
        };
        let has_key = self.torbox.read().is_some();
        let preview = Preview {
            token,
            from_magnet,
            info_hash: hash.clone(),
            name,
            files: vec![],
            has_metadata: false,
            resolving: true,
            meta_error: None,
            cache: if !has_key { CacheState::NoKey } else if hash.is_some() { CacheState::Checking } else { CacheState::Unknown },
        };
        self.previews.lock().insert(token, PreviewCtx { source: source.clone(), preview: preview.clone(), listing: None, trackers });
        self.emit(UiEvent::Preview(preview));

        if let Some(h) = hash.clone() {
            self.spawn_cache_check(token, h);
        }
        let m = self.clone();
        self.rt.spawn(async move {
            let timeout = if from_magnet { Duration::from_secs(120) } else { Duration::from_secs(20) };
            let res = tokio::time::timeout(timeout, m.engine.list(&source)).await;
            let mut need_cache_check = None;
            let update = {
                let mut previews = m.previews.lock();
                let Some(ctx) = previews.get_mut(&token) else { return };
                ctx.preview.resolving = false;
                match res {
                    Ok(Ok(listing)) => {
                        ctx.preview.has_metadata = true;
                        ctx.preview.name = listing.name.clone();
                        if ctx.preview.info_hash.is_none() {
                            ctx.preview.info_hash = Some(listing.info_hash.clone());
                            if ctx.preview.cache == CacheState::Unknown && has_key {
                                ctx.preview.cache = CacheState::Checking;
                                need_cache_check = Some(listing.info_hash.clone());
                            }
                        }
                        ctx.preview.files = listing
                            .files
                            .iter()
                            .map(|f| PreviewFile { index: Some(f.index), path: f.path.clone(), size: f.size })
                            .collect();
                        ctx.listing = Some(listing);
                    }
                    Ok(Err(e)) => ctx.preview.meta_error = Some(format!("{e:#}")),
                    Err(_) => {
                        ctx.preview.meta_error = Some(t("No peers answered with the file list yet."))
                    }
                }
                ctx.preview.clone()
            };
            m.emit(UiEvent::Preview(update));
            if let Some(h) = need_cache_check {
                m.spawn_cache_check(token, h);
            }
        });
        token
    }

    fn spawn_cache_check(self: &Arc<Self>, token: u64, hash: String) {
        let Some(tb) = self.torbox.read().clone() else { return };
        let m = self.clone();
        self.rt.spawn(async move {
            let res = tb.check_cached(&hash).await;
            let update = {
                let mut previews = m.previews.lock();
                let Some(ctx) = previews.get_mut(&token) else { return };
                match res {
                    Ok(Some(info)) => {
                        ctx.preview.cache = CacheState::Cached;
                        // Torbox already knows the files: show them while peers are still being asked.
                        if !ctx.preview.has_metadata && !info.files.is_empty() {
                            if !info.name.is_empty() {
                                ctx.preview.name = info.name.clone();
                            }
                            ctx.preview.files = info
                                .files
                                .iter()
                                .map(|f| PreviewFile { index: None, path: torbox::relative_to_root(&f.name), size: f.size })
                                .collect();
                        }
                    }
                    Ok(None) => ctx.preview.cache = CacheState::NotCached,
                    Err(e) => ctx.preview.cache = CacheState::Error(format!("{e:#}")),
                }
                ctx.preview.clone()
            };
            m.emit(UiEvent::Preview(update));
        });
    }

    pub fn cancel_add(&self, token: u64) {
        self.previews.lock().remove(&token);
    }

    pub fn commit_add(self: &Arc<Self>, req: AddRequest) {
        let m = self.clone();
        self.rt.spawn(async move {
            let name = req.name.clone();
            if let Err(e) = m.commit_add_inner(req).await {
                tracing::error!("add failed: {e:#}");
                m.emit(UiEvent::Notice(tf("Could not add {}: {}", &[&name, &format!("{e:#}")])));
            }
        });
    }

    async fn commit_add_inner(self: &Arc<Self>, req: AddRequest) -> anyhow::Result<()> {
        let ctx = self.previews.lock().remove(&req.token).context("this add dialog has expired")?;
        let name = sanitize_name(&req.name);
        let multi = ctx.listing.as_ref().map(|l| l.files.len() > 1).unwrap_or(req.files.len() > 1);
        let folder = if multi { req.save_dir.join(&name) } else { req.save_dir.clone() };
        let all_wanted = req.files.iter().all(|f| f.wanted);
        // `rename` is the new path relative to the torrent root.
        let new_rel = |f: &AddFile| -> Option<String> {
            let mut r = f
                .rename
                .clone()
                .filter(|r| !r.trim().is_empty())
                .map(|r| r.split('/').filter(|p| !p.is_empty()).map(sanitize_name).collect::<Vec<_>>().join("/"));
            // Single-file torrent: the name field renames the file itself.
            if !multi && r.is_none() {
                let orig = f.path.rsplit('/').next().unwrap_or(&f.path);
                if name != sanitize_name(orig) && !name.is_empty() {
                    r = Some(name.clone());
                }
            }
            r.filter(|r| *r != f.path)
        };

        if req.use_torbox {
            let tb = self.torbox.read().clone().context("add your Torbox API key in Settings first")?;
            let info_hash = ctx.preview.info_hash.clone().unwrap_or_default();
            let uid = {
                let mut st = self.state.lock();
                st.next_uid += 1;
                let uid = st.next_uid;
                let wanted = if all_wanted || req.files.is_empty() {
                    None
                } else {
                    Some(req.files.iter().filter(|f| f.wanted).map(|f| f.path.clone()).collect())
                };
                let renames = req.files.iter().filter_map(|f| new_rel(f).map(|n| (f.path.clone(), n))).collect();
                st.jobs.push(TorboxJob {
                    uid,
                    info_hash,
                    name: name.clone(),
                    save_dir: folder.clone(),
                    magnet: match &ctx.source {
                        Source::Magnet(m) => Some(m.clone()),
                        _ => None,
                    },
                    torbox_id: None,
                    wanted,
                    renames,
                    extract: req.extract,
                    delete_archive: req.delete_archive,
                    cleanup: req.cleanup,
                    auto_start: ctx.preview.cache == CacheState::Cached,
                    phase: JobPhase::Submitting,
                    added_at: now(),
                    total_bytes: req.files.iter().filter(|f| f.wanted).map(|f| f.size).sum(),
                    done_bytes: 0,
                    finished_files: vec![],
                    error: None,
                    limit_down: None,
                    completed_at: None,
                });
                uid
            };
            self.save_state();
            let created = match &ctx.source {
                Source::Magnet(m) => tb.create(torbox::Source::Magnet(m), Some(&name)).await,
                Source::File { name: fname, bytes } => {
                    tb.create(torbox::Source::File { name: fname, bytes: bytes.to_vec() }, Some(&name)).await
                }
            };
            match created {
                Ok(c) => {
                    self.with_job(uid, |j| {
                        j.torbox_id = c.torrent_id;
                        if let Some(h) = c.hash.filter(|h| !h.is_empty()) {
                            j.info_hash = h.to_ascii_lowercase();
                        }
                        j.phase = JobPhase::Caching;
                    });
                    self.spawn_job(uid);
                }
                Err(e) => {
                    self.with_job(uid, |j| {
                        j.phase = JobPhase::Failed;
                        j.error = Some(format!("{e:#}"));
                    });
                    return Err(e);
                }
            }
            return Ok(());
        }

        // ---- peer-to-peer
        let only_files = if all_wanted {
            None
        } else {
            Some(req.files.iter().filter(|f| f.wanted).filter_map(|f| f.index).collect::<Vec<_>>())
        };
        let renames: Vec<(usize, String)> =
            req.files.iter().filter_map(|f| Some((f.index?, new_rel(f)?))).collect();
        let lim = engine::limits(None, None);
        let h = match &ctx.listing {
            Some(l) => {
                self.engine
                    .add(
                        AddTorrent::from_bytes(l.torrent_bytes.clone()),
                        &folder,
                        only_files,
                        !req.start_now,
                        (!ctx.trackers.is_empty()).then(|| ctx.trackers.clone()),
                        (!l.seen_peers.is_empty()).then(|| l.seen_peers.clone()),
                        lim,
                    )
                    .await?
            }
            None => {
                let add = match &ctx.source {
                    Source::Magnet(m) => AddTorrent::from_url(m.clone()),
                    Source::File { bytes, .. } => AddTorrent::from_bytes(bytes.clone()),
                };
                self.engine.add(add, &folder, None, !req.start_now, None, None, lim).await?
            }
        };
        let hash = h.info_hash().as_string();
        self.state.lock().extras.insert(
            hash,
            P2pExtra {
                added_at: now(),
                extract: req.extract,
                delete_archive: req.delete_archive,
                renames,
                ..Default::default()
            },
        );
        self.save_state();
        Ok(())
    }

    // ---------------------------------------------------------- Torbox jobs

    fn prompt(&self, j: &TorboxJob) {
        let countdown = self.cfg.read().torbox_countdown_secs;
        self.emit(UiEvent::PromptReady {
            uid: j.uid,
            name: j.name.clone(),
            size: j.total_bytes,
            dest: j.save_dir.display().to_string(),
            countdown,
        });
    }

    fn spawn_job(self: &Arc<Self>, uid: u64) {
        let rt = self.job_rt(uid);
        if rt.running.swap(true, Ordering::SeqCst) {
            return;
        }
        rt.ctl.cancel.store(false, Ordering::SeqCst);
        let m = self.clone();
        self.rt.spawn(async move {
            m.run_job(uid, &rt).await;
            rt.running.store(false, Ordering::SeqCst);
        });
    }

    async fn run_job(self: &Arc<Self>, uid: u64, rt: &Arc<JobRt>) {
        loop {
            let Some(job) = self.job(uid) else { return };
            match job.phase {
                JobPhase::Submitting => {
                    // Interrupted before Torbox confirmed; resubmit if we can.
                    let Some(tb) = self.torbox.read().clone() else { return self.fail(uid, &t("Torbox key missing")) };
                    match &job.magnet {
                        Some(m) => match tb.create(torbox::Source::Magnet(m), Some(&job.name)).await {
                            Ok(c) => {
                                self.with_job(uid, |j| {
                                    j.torbox_id = c.torrent_id;
                                    j.phase = JobPhase::Caching;
                                });
                            }
                            Err(e) => return self.fail(uid, &format!("{e:#}")),
                        },
                        None => {
                            self.with_job(uid, |j| j.phase = JobPhase::Caching);
                        }
                    }
                }
                JobPhase::Caching => {
                    let Some(tb) = self.torbox.read().clone() else { return self.fail(uid, &crate::i18n::t("Torbox key missing")) };
                    let t = match job.torbox_id {
                        Some(id) => tb.torrent(id).await,
                        None => tb
                            .find_by_hash(&job.info_hash)
                            .await
                            .and_then(|o| o.ok_or_else(|| anyhow!("waiting for Torbox to list the torrent"))),
                    };
                    match t {
                        Ok(t) => {
                            *rt.tb.lock() = (t.progress, t.download_speed, t.eta_secs);
                            if job.torbox_id.is_none() {
                                self.with_job(uid, |j| j.torbox_id = Some(t.id));
                            }
                            if job.total_bytes == 0 && t.size > 0 {
                                self.with_job(uid, |j| j.total_bytes = t.size);
                            }
                            if t.is_ready() {
                                if job.auto_start {
                                    self.with_job(uid, |j| j.phase = JobPhase::Downloading);
                                    continue;
                                }
                                self.with_job(uid, |j| j.phase = JobPhase::Ready);
                                if let Some(j) = self.job(uid) {
                                    self.prompt(&j);
                                }
                                return;
                            }
                            if t.is_failed() {
                                return self.fail(uid, &tf("Torbox reports: {}", &[&t.state]));
                            }
                        }
                        Err(e) => tracing::debug!("job {uid}: {e:#}"),
                    }
                    tokio::time::sleep(Duration::from_secs(5)).await;
                }
                JobPhase::Downloading => match self.download_job(uid, rt).await {
                    Ok(()) => {
                        let extract = self.job(uid).is_some_and(|j| j.extract);
                        self.with_job(uid, |j| {
                            j.done_bytes = j.total_bytes;
                            j.phase = if extract { JobPhase::Extracting } else { JobPhase::Done };
                        });
                    }
                    Err(DlError::Cancelled) => {
                        let done = rt.done();
                        self.with_job(uid, |j| j.done_bytes = done);
                        return;
                    }
                    Err(e) => return self.fail(uid, &e.to_string()),
                },
                JobPhase::Extracting => {
                    let files = self.job_files_on_disk(&job);
                    let archives = extract::find_archives(&files);
                    let prog = rt.extract.clone();
                    let del = job.delete_archive;
                    let res = tokio::task::spawn_blocking(move || extract::extract_all(&archives, del, prog)).await;
                    match res {
                        Ok(Ok(())) => {
                            self.with_job(uid, |j| j.phase = JobPhase::Done);
                        }
                        Ok(Err(e)) => return self.fail(uid, &format!("extraction failed: {e:#}")),
                        Err(e) => return self.fail(uid, &format!("extraction failed: {e}")),
                    }
                }
                JobPhase::Done => {
                    self.with_job(uid, |j| {
                        j.completed_at.get_or_insert(now());
                    });
                    if job.cleanup {
                        let tb = self.torbox.read().clone();
                        if let (Some(tb), Some(id)) = (tb, job.torbox_id) {
                            if let Err(e) = tb.delete(id).await {
                                tracing::warn!("could not remove torrent {id} from Torbox: {e:#}");
                            }
                        }
                    }
                    return;
                }
                JobPhase::Ready | JobPhase::Held | JobPhase::Paused | JobPhase::Failed => return,
            }
        }
    }

    fn fail(&self, uid: u64, msg: &str) {
        self.with_job(uid, |j| {
            j.phase = JobPhase::Failed;
            j.error = Some(msg.to_string());
        });
    }

    fn job_files_on_disk(&self, job: &TorboxJob) -> Vec<PathBuf> {
        job.finished_files
            .iter()
            .filter_map(|rel| {
                let target = job.renames.get(rel).cloned().unwrap_or_else(|| rel.clone());
                safe_join(&job.save_dir, &target).ok()
            })
            .collect()
    }

    async fn download_job(self: &Arc<Self>, uid: u64, rt: &Arc<JobRt>) -> Result<(), DlError> {
        let job = self.job(uid).ok_or(DlError::Cancelled)?;
        let tb = self.torbox.read().clone().ok_or_else(|| anyhow!("Torbox key missing"))?;
        let id = job.torbox_id.ok_or_else(|| anyhow!("Torbox id missing"))?;
        let t = tb.torrent(id).await?;
        let streams = httpdl::sanity(self.cfg.read().torbox_streams).unwrap_or(16);
        rt.streams.store(streams as u64, Ordering::Relaxed);

        // Map the files the user picked to Torbox's file ids.
        let wanted: Option<HashSet<String>> = job.wanted.as_ref().map(|w| w.iter().cloned().collect());
        let wanted_names: Option<HashSet<String>> = job
            .wanted
            .as_ref()
            .map(|w| w.iter().map(|p| p.rsplit('/').next().unwrap_or(p).to_ascii_lowercase()).collect());
        let files: Vec<(torbox::TbFile, String)> = t
            .files
            .iter()
            .map(|f| (f.clone(), torbox::relative_to_root(&f.name)))
            .filter(|(f, rel)| match (&wanted, &wanted_names) {
                (None, _) => true,
                (Some(w), Some(names)) => {
                    w.contains(rel) || names.contains(&f.short_name.to_ascii_lowercase())
                }
                _ => true,
            })
            .collect();
        if files.is_empty() {
            return Err(DlError::Other(anyhow!("Torbox has none of the selected files")));
        }
        let total: u64 = files.iter().map(|(f, _)| f.size).sum();
        let finished: HashSet<String> = job.finished_files.iter().cloned().collect();
        let base: u64 = files.iter().filter(|(_, r)| finished.contains(r)).map(|(f, _)| f.size).sum();
        self.with_job(uid, |j| j.total_bytes = total);
        rt.base_done.store(base, Ordering::Relaxed);
        rt.ctl.done.store(0, Ordering::Relaxed);

        for (f, rel) in files {
            if finished.contains(&rel) {
                continue;
            }
            let target = job.renames.get(&rel).cloned().unwrap_or_else(|| rel.clone());
            let dest = safe_join(&job.save_dir, &target)?;
            let mut expired = 0;
            loop {
                let url = tb.download_link(t.id, f.id).await?;
                rt.ctl.done.store(0, Ordering::Relaxed);
                let res = httpdl::download(httpdl::Job {
                    client: &self.http,
                    url: &url,
                    dest: &dest,
                    streams,
                    ctl: &rt.ctl,
                    job_limit: &rt.limiter,
                    global_limit: &self.http_limit,
                })
                .await;
                match res {
                    Ok(()) => break,
                    Err(DlError::LinkExpired) if expired < 3 => {
                        expired += 1;
                        continue;
                    }
                    Err(e) => return Err(e),
                }
            }
            rt.base_done.fetch_add(f.size, Ordering::Relaxed);
            rt.ctl.done.store(0, Ordering::Relaxed);
            let done = rt.done();
            self.with_job(uid, |j| {
                j.finished_files.push(rel.clone());
                j.done_bytes = done;
            });
        }
        Ok(())
    }

    /// From the "ready" prompt: start now (or the countdown ran out).
    pub fn start_job(self: &Arc<Self>, uid: u64) {
        self.with_job(uid, |j| {
            if matches!(j.phase, JobPhase::Ready | JobPhase::Held | JobPhase::Paused | JobPhase::Failed) {
                j.phase = JobPhase::Downloading;
                j.error = None;
            }
        });
        self.spawn_job(uid);
    }

    /// From the "ready" prompt: later.
    pub fn hold_job(&self, uid: u64) {
        self.with_job(uid, |j| {
            if j.phase == JobPhase::Ready {
                j.phase = JobPhase::Held;
            }
        });
    }

    // -------------------------------------------------------------- actions

    pub fn pause(self: &Arc<Self>, key: &str) {
        if let Some(uid) = key.strip_prefix("w:").and_then(|u| u.parse().ok()) {
            self.web_pause(uid);
            return;
        }
        let m = self.clone();
        let key = key.to_string();
        self.rt.spawn(async move {
            if let Some(hash) = key.strip_prefix("p:") {
                if let Some(h) = m.engine.by_hash(hash) {
                    let _ = m.engine.pause(&h).await;
                }
            } else if let Some(uid) = parse_uid(&key) {
                let rt = m.job_rt(uid);
                m.with_job(uid, |j| {
                    if matches!(j.phase, JobPhase::Caching | JobPhase::Downloading | JobPhase::Submitting) {
                        j.phase = JobPhase::Paused;
                    }
                });
                rt.ctl.cancel.store(true, Ordering::SeqCst);
            }
        });
    }

    pub fn resume(self: &Arc<Self>, key: &str) {
        if let Some(uid) = key.strip_prefix("w:").and_then(|u| u.parse().ok()) {
            self.web_start(uid);
            return;
        }
        let m = self.clone();
        let key = key.to_string();
        self.rt.spawn(async move {
            if let Some(hash) = key.strip_prefix("p:") {
                if let Some(h) = m.engine.by_hash(hash) {
                    let finished = h.stats().finished;
                    if let Some(x) = m.state.lock().extras.get_mut(hash) {
                        x.ratio_stopped = false;
                        if finished {
                            x.ignore_ratio = true;
                        }
                    }
                    m.save_state();
                    let _ = m.engine.resume(&h).await;
                }
            } else if let Some(uid) = parse_uid(&key) {
                let Some(j) = m.job(uid) else { return };
                match j.phase {
                    JobPhase::Paused | JobPhase::Failed => {
                        // Back to the right step: still on Torbox, or ours to fetch.
                        let next = if j.torbox_id.is_none() && j.magnet.is_some() {
                            JobPhase::Submitting
                        } else if j.done_bytes > 0 || !j.finished_files.is_empty() {
                            JobPhase::Downloading
                        } else {
                            JobPhase::Caching
                        };
                        m.with_job(uid, |j| {
                            j.phase = next;
                            j.error = None;
                        });
                        // Make sure a previous runner has stopped.
                        let rt = m.job_rt(uid);
                        for _ in 0..50 {
                            if !rt.running.load(Ordering::SeqCst) {
                                break;
                            }
                            tokio::time::sleep(Duration::from_millis(100)).await;
                        }
                        m.spawn_job(uid);
                    }
                    JobPhase::Ready | JobPhase::Held => m.start_job(uid),
                    _ => {}
                }
            }
        });
    }

    pub fn remove(self: &Arc<Self>, key: &str, delete_files: bool) {
        if let Some(uid) = key.strip_prefix("w:").and_then(|u| u.parse().ok()) {
            if delete_files {
                if let Some(f) = self.web.item(uid).and_then(|i| i.file) {
                    let _ = std::fs::remove_file(f);
                }
            }
            self.web_remove(uid, delete_files);
            return;
        }
        let m = self.clone();
        let key = key.to_string();
        self.rt.spawn(async move {
            if let Some(hash) = key.strip_prefix("p:") {
                if let Some(h) = m.engine.by_hash(hash) {
                    if let Err(e) = m.engine.remove(&h, delete_files).await {
                        m.emit(UiEvent::Notice(tf("Could not remove: {}", &[&format!("{e:#}")])));
                    }
                }
                m.state.lock().extras.remove(hash);
                m.save_state();
            } else if let Some(uid) = parse_uid(&key) {
                let rt = m.job_rt(uid);
                rt.ctl.cancel.store(true, Ordering::SeqCst);
                let job = m.job(uid);
                m.state.lock().jobs.retain(|j| j.uid != uid);
                m.save_state();
                if let Some(j) = job {
                    // Wait for the runner to let go of the files.
                    for _ in 0..50 {
                        if !rt.running.load(Ordering::SeqCst) {
                            break;
                        }
                        tokio::time::sleep(Duration::from_millis(100)).await;
                    }
                    let tb = m.torbox.read().clone();
                    if let (Some(tb), Some(id)) = (tb, j.torbox_id) {
                        if j.phase != JobPhase::Done || j.cleanup {
                            let _ = tb.delete(id).await;
                        }
                    }
                    if delete_files {
                        let mut targets: Vec<PathBuf> = m.job_files_on_disk(&j);
                        if let Some(w) = &j.wanted {
                            for rel in w {
                                let t = j.renames.get(rel).cloned().unwrap_or_else(|| rel.clone());
                                if let Ok(p) = safe_join(&j.save_dir, &t) {
                                    httpdl::discard_partial(&p);
                                    targets.push(p);
                                }
                            }
                        }
                        for p in targets {
                            let _ = tokio::fs::remove_file(&p).await;
                        }
                        let _ = tokio::fs::remove_dir(&j.save_dir).await;
                    }
                }
                m.jobs_rt.lock().remove(&uid);
            }
        });
    }

    pub fn pause_all(self: &Arc<Self>) {
        for i in self.snapshot().items.iter() {
            if matches!(i.kind, Kind::Downloading | Kind::Seeding | Kind::Waiting) {
                self.pause(&i.key);
            }
        }
    }

    pub fn resume_all(self: &Arc<Self>) {
        for i in self.snapshot().items.iter() {
            if matches!(i.kind, Kind::Paused) {
                self.resume(&i.key);
            }
        }
    }

    pub fn save_dir_of(&self, key: &str) -> Option<PathBuf> {
        self.snapshot().items.iter().find(|i| i.key == key).map(|i| PathBuf::from(&i.save_dir))
    }

    pub fn set_wanted(self: &Arc<Self>, key: &str, index: usize, wanted: bool) {
        let Some(hash) = key.strip_prefix("p:").map(str::to_string) else { return };
        let m = self.clone();
        self.rt.spawn(async move {
            let Some(h) = m.engine.by_hash(&hash) else { return };
            let n = h.with_metadata(|md| md.file_infos.len()).unwrap_or(0);
            let mut set: HashSet<usize> = h.only_files().map(|v| v.into_iter().collect()).unwrap_or_else(|| (0..n).collect());
            if wanted {
                set.insert(index);
            } else {
                set.remove(&index);
            }
            if set.is_empty() {
                m.emit(UiEvent::Notice(t("At least one file has to stay selected.")));
                return;
            }
            if let Err(e) = m.engine.set_wanted(&h, &set).await {
                m.emit(UiEvent::Notice(tf("Could not change files: {}", &[&format!("{e:#}")])));
            }
        });
    }

    /// Per-item limits in MB/s (0 = unlimited).
    pub fn set_item_limit(self: &Arc<Self>, key: &str, down_mbs: f64, up_mbs: f64) {
        let (down, up) = (mbs_to_bps(down_mbs), mbs_to_bps(up_mbs));
        let m = self.clone();
        let key = key.to_string();
        self.rt.spawn(async move {
            if let Some(hash) = key.strip_prefix("p:") {
                let Some(h) = m.engine.by_hash(hash) else { return };
                match m.engine.readd_with_limits(&h, down, up).await {
                    Ok(_) => {
                        if let Some(x) = m.state.lock().extras.get_mut(hash) {
                            x.limit_down = down;
                            x.limit_up = up;
                        }
                        m.save_state();
                    }
                    Err(e) => m.emit(UiEvent::Notice(tf("Could not set the limit: {}", &[&format!("{e:#}")]))),
                }
            } else if let Some(uid) = parse_uid(&key) {
                m.job_rt(uid).limiter.set(down);
                m.with_job(uid, |j| j.limit_down = down);
            }
        });
    }

    // ------------------------------------------------------------- settings

    pub fn toggle_alt(&self) -> bool {
        let mut c = self.config();
        c.alt_enabled = !c.alt_enabled;
        let on = c.alt_enabled;
        self.apply_config(c);
        on
    }

    pub fn apply_config(&self, new: Config) {
        let (d, u) = new.effective_limits();
        self.engine.set_global_limits(d, u);
        self.http_limit.set(d);
        if let Err(e) = new.save(&self.paths.config_file) {
            tracing::error!("could not save settings: {e:#}");
        }
        crate::platform::apply_integration(&new);
        *self.cfg.write() = new;
    }

    pub fn torbox_key(&self) -> String {
        self.torbox.read().as_ref().map(|t| t.key().to_string()).unwrap_or_default()
    }

    /// Save the key and verify it. Returns a short status line for Settings.
    pub async fn set_torbox_key(self: &Arc<Self>, key: String) -> Result<String, String> {
        crate::secrets::store_torbox_key(&key).map_err(|e| tf("Could not save the key: {}", &[&format!("{e:#}")]))?;
        if key.trim().is_empty() {
            *self.torbox.write() = None;
            *self.tb_status.write() = TorboxStatus::default();
            return Ok(t("Torbox disconnected"));
        }
        let tb = Torbox::new(key.trim()).map_err(|e| e.to_string())?;
        let res = tb.account().await;
        *self.torbox.write() = Some(tb);
        self.refresh_torbox_status().await;
        match res {
            Ok(a) => Ok(if a.email.is_empty() { t("Connected") } else { tf("Connected as {}", &[&a.email]) }),
            Err(e) => Err(format!("{e:#}")),
        }
    }

    /// Handle a command-line argument (magnet link or .torrent path).
    pub fn handle_arg(self: &Arc<Self>, arg: &str) {
        let arg = arg.trim().trim_matches('"');
        if arg.starts_with("magnet:") {
            self.begin_add(Source::Magnet(arg.to_string()));
            self.emit(UiEvent::ShowWindow);
        } else if arg.to_ascii_lowercase().ends_with(".torrent") {
            match std::fs::read(arg) {
                Ok(bytes) => {
                    let name = Path::new(arg).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    self.begin_add(Source::File { name, bytes: Bytes::from(bytes) });
                    self.emit(UiEvent::ShowWindow);
                }
                Err(e) => self.emit(UiEvent::Notice(tf("Could not open {}: {}", &[&arg, &e]))),
            }
        } else if arg == "--show" || arg.is_empty() || arg.starts_with("clepsidra:") {
            self.emit(UiEvent::ShowWindow);
        }
    }

    pub async fn shutdown(&self) {
        for rt in self.jobs_rt.lock().values() {
            rt.ctl.cancel.store(true, Ordering::SeqCst);
        }
        // Record partial progress for running downloads.
        let progress: Vec<(u64, u64)> = self.jobs_rt.lock().iter().map(|(u, r)| (*u, r.done())).collect();
        {
            let mut st = self.state.lock();
            for (uid, done) in progress {
                if let Some(j) = st.jobs.iter_mut().find(|j| j.uid == uid && j.phase == JobPhase::Downloading) {
                    j.done_bytes = done;
                }
            }
        }
        self.save_state();
        tokio::time::sleep(Duration::from_millis(300)).await;
        self.engine.stop().await;
    }
}

fn parse_uid(key: &str) -> Option<u64> {
    key.strip_prefix("t:").and_then(|s| s.parse().ok())
}

fn short(hash: &str) -> &str {
    &hash[..hash.len().min(8)]
}

fn lim(v: Option<u64>) -> String {
    v.map(crate::fmt::speed).unwrap_or_else(|| "∞".into())
}

