//! Afluente: downloads that come from the browser and from copied links,
//! files over HTTP at full speed and video & audio through the media engine.

pub mod bridge;
pub mod classify;
pub mod clipboard;
pub mod extension;
pub mod media;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use crate::engine::Source;
use crate::httpdl::{self, Control, DlError, Limiter};
use crate::i18n::{t, tf};
use crate::manager::{Manager, sanitize_name};
use crate::model::{ItemView, Kind, Toast, ToastKind, UiEvent};
use classify::LinkKind;
use media::{MediaChoice, MediaInfo};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WebKind {
    File,
    Media,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WebPhase {
    /// Being looked at (media probe, file size).
    Checking,
    /// In Ready to start, waiting for the user.
    Ready,
    Downloading,
    Paused,
    Done,
    Failed,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum Origin {
    Clipboard,
    Browser(String),
    Pasted,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WebItem {
    pub uid: u64,
    pub kind: WebKind,
    pub url: String,
    pub name: String,
    pub site: String,
    pub origin: Origin,
    pub size: u64,
    pub done_bytes: u64,
    pub dir: PathBuf,
    pub phase: WebPhase,
    pub error: Option<String>,
    pub added_at: i64,
    pub completed_at: Option<i64>,
    pub media: Option<MediaInfo>,
    pub choice: Option<MediaChoice>,
    /// Final file on disk
    pub file: Option<PathBuf>,
    /// Was in Ready to start at some point (shown there until started).
    pub inbox: bool,
    #[serde(skip)]
    pub referrer: Option<String>,
    /// Kept in memory only: cookies are never written to disk.
    #[serde(skip)]
    pub cookies: Option<String>,
    #[serde(skip)]
    pub user_agent: Option<String>,
}

#[derive(Default)]
pub struct WebRt {
    pub ctl: Control,
    pub speed: AtomicU64,
    pub running: AtomicBool,
    last: Mutex<Option<(u64, Instant)>>,
}

#[derive(Serialize, Deserialize, Default)]
struct Stored {
    items: Vec<WebItem>,
    next_uid: u64,
}

pub struct WebState {
    file: PathBuf,
    pub items: Mutex<Vec<WebItem>>,
    rts: Mutex<HashMap<u64, Arc<WebRt>>>,
    next_uid: AtomicU64,
    next_toast: AtomicU64,
    pub tools: media::Tools,
    toasts: Mutex<HashMap<u64, (ToastKind, Option<u64>, String)>>,
    /// URLs the user handed back to the browser.
    pub given_back: Mutex<HashSet<String>>,
    pub browser_seen: Mutex<Option<(String, Instant)>>,
    /// Recent speed samples per web download (for the details graph).
    pub hist: Mutex<HashMap<u64, std::collections::VecDeque<f32>>>,
    pub pair_asked: Mutex<HashMap<String, Instant>>,
    pub ytdlp_version: Mutex<Option<String>>,
}

impl WebState {
    pub fn load(file: PathBuf, tools_dir: PathBuf) -> Self {
        let mut st: Stored = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        for it in st.items.iter_mut() {
            if matches!(it.phase, WebPhase::Downloading | WebPhase::Checking) {
                it.phase = if it.inbox && it.done_bytes == 0 { WebPhase::Ready } else { WebPhase::Paused };
            }
        }
        let next = st.items.iter().map(|i| i.uid).max().unwrap_or(0).max(st.next_uid) + 1;
        Self {
            file,
            items: Mutex::new(st.items),
            rts: Default::default(),
            next_uid: AtomicU64::new(next),
            next_toast: AtomicU64::new(1),
            tools: media::Tools { dir: tools_dir },
            toasts: Default::default(),
            given_back: Default::default(),
            browser_seen: Default::default(),
            hist: Default::default(),
            pair_asked: Default::default(),
            ytdlp_version: Default::default(),
        }
    }

    fn save(&self) {
        if crate::demo::enabled() {
            return;
        }
        let st = Stored { items: self.items.lock().clone(), next_uid: self.next_uid.load(Ordering::Relaxed) };
        if let Ok(b) = serde_json::to_vec_pretty(&st) {
            let tmp = self.file.with_extension("json.tmp");
            if std::fs::write(&tmp, b).is_ok() {
                let _ = std::fs::rename(tmp, &self.file);
            }
        }
    }

    fn rt(&self, uid: u64) -> Arc<WebRt> {
        self.rts.lock().entry(uid).or_default().clone()
    }

    pub fn item(&self, uid: u64) -> Option<WebItem> {
        self.items.lock().iter().find(|i| i.uid == uid).cloned()
    }

    fn with<R>(&self, uid: u64, f: impl FnOnce(&mut WebItem) -> R) -> Option<R> {
        let r = self.items.lock().iter_mut().find(|i| i.uid == uid).map(f);
        if r.is_some() {
            self.save();
        }
        r
    }

    pub fn browser_connected(&self) -> Option<String> {
        self.browser_seen.lock().as_ref().filter(|(_, at)| at.elapsed() < Duration::from_secs(90)).map(|(n, _)| n.clone())
    }
}

fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

fn short_url(u: &str) -> String {
    let s = u.trim_start_matches("https://").trim_start_matches("http://").trim_start_matches("www.");
    if s.chars().count() > 46 { s.chars().take(45).collect::<String>() + "…" } else { s.to_string() }
}

/// What the Ready to start list shows.
#[derive(Debug, Clone)]
pub struct InboxView {
    pub uid: u64,
    pub kind: WebKind,
    pub phase: WebPhase,
    pub title: String,
    pub site: String,
    pub from: String,
    pub size: Option<u64>,
    pub duration: Option<u64>,
    pub thumb: String,
    pub error: Option<String>,
    pub dir: String,
    pub media: Option<MediaInfo>,
    pub choice: Option<MediaChoice>,
    #[allow(dead_code)]
    pub url: String,
}

pub fn fmt_duration(s: u64) -> String {
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

fn ago(ts: i64) -> String {
    let d = (now() - ts).max(0);
    if d < 60 {
        t("just now")
    } else if d < 3600 {
        tf("{} min ago", &[&(d / 60)])
    } else if d < 86400 {
        tf("{} h ago", &[&(d / 3600)])
    } else {
        crate::fmt::date(ts)
    }
}

impl Manager {
    fn web(&self) -> &WebState {
        &self.web
    }

    pub fn default_choice(&self) -> MediaChoice {
        let c = self.config();
        MediaChoice {
            audio_only: false,
            max_height: c.media_max_height,
            container: c.media_container.clone(),
            audio_format: c.media_audio_format.clone(),
            subs: c.media_subs.clone(),
        }
    }

    fn toast(&self, kind: ToastKind, item: Option<u64>, url: &str, cap: String, title: String, body: String) -> u64 {
        let cfg = self.config();
        if kind == ToastKind::Failed && !cfg.notify_failed {
            return 0;
        }
        if matches!(kind, ToastKind::Video | ToastKind::File | ToastKind::Checking | ToastKind::Nothing) && !cfg.notify_found {
            return 0;
        }
        let id = self.web().next_toast.fetch_add(1, Ordering::Relaxed);
        self.web().toasts.lock().insert(id, (kind, item, url.to_string()));
        let (thumb, primary, secondary) = match kind {
            ToastKind::Video => (t("VIDEO"), t("Choose format"), Some(t("Undo"))),
            ToastKind::Audio => (t("AUDIO"), t("Choose format"), Some(t("Undo"))),
            ToastKind::File => (
                item.and_then(|u| self.web().item(u)).and_then(|i| classify::extension(&i.name)).map(|e| format!(".{}", e.to_uppercase())).unwrap_or_else(|| t("FILE")),
                t("Start now"),
                Some(t("Undo")),
            ),
            ToastKind::Browser => (
                item.and_then(|u| self.web().item(u)).and_then(|i| classify::extension(&i.name)).map(|e| format!(".{}", e.to_uppercase())).unwrap_or_else(|| t("FILE")),
                t("Show"),
                Some(t("Give back to the browser")),
            ),
            ToastKind::Torrent => (t("TORRENT"), t("OK"), None),
            ToastKind::Checking => ("···".into(), t("Cancel"), None),
            ToastKind::Failed => (t("FAILED"), t("Retry"), Some(t("Dismiss"))),
            ToastKind::Nothing => (t("NONE"), t("OK"), None),
            ToastKind::Done => (t("DONE"), t("Open folder"), Some(t("Dismiss"))),
            ToastKind::Pair => (t("BROWSER"), t("Allow"), Some(t("Don't allow"))),
        };
        self.emit(UiEvent::Toast(Toast { id, kind, item, cap, title, body, thumb, primary, secondary }));
        id
    }

    fn close_toast_for(&self, uid: u64, kind: ToastKind) {
        let ids: Vec<u64> = self.web().toasts.lock().iter().filter(|(_, (k, i, _))| *k == kind && *i == Some(uid)).map(|(id, _)| *id).collect();
        for id in ids {
            self.web().toasts.lock().remove(&id);
            self.emit(UiEvent::CloseToast(id));
        }
    }

    /// A toast button was pressed.
    pub fn toast_action(self: &Arc<Self>, id: u64, primary: bool) {
        let Some((kind, item, url)) = self.web().toasts.lock().remove(&id) else { return };
        match (kind, primary, item) {
            (ToastKind::Video | ToastKind::Audio, true, Some(uid)) => self.emit(UiEvent::ShowInbox(uid)),
            (ToastKind::Video | ToastKind::Audio | ToastKind::File, false, Some(uid)) => self.web_remove(uid, false),
            (ToastKind::File, true, Some(uid)) => self.web_start(uid),
            (ToastKind::Browser, true, _) => self.emit(UiEvent::ShowWindow),
            (ToastKind::Browser, false, Some(uid)) => {
                self.web_remove(uid, true);
                self.web().given_back.lock().insert(url.clone());
                let _ = open::that_detached(&url);
            }
            (ToastKind::Checking, true, Some(uid)) => self.web_remove(uid, false),
            (ToastKind::Pair, true, _) => {
                let mut c = self.config();
                if !c.bridge_clients.contains(&url) {
                    c.bridge_clients.push(url.clone());
                    self.apply_config(c);
                }
            }
            (ToastKind::Failed, true, Some(uid)) => self.web_retry(uid),
            (ToastKind::Done, true, Some(uid)) => {
                if let Some(i) = self.web().item(uid) {
                    match i.file {
                        Some(f) => crate::platform::reveal(&f),
                        None => {
                            let _ = open::that_detached(&i.dir);
                        }
                    }
                }
            }
            _ => {}
        }
    }

    pub fn dismiss_toast(&self, id: u64) {
        self.web().toasts.lock().remove(&id);
    }

    fn new_item(&self, kind: WebKind, url: &str, name: String, origin: Origin, dir: PathBuf, inbox: bool) -> u64 {
        let uid = self.web().next_uid.fetch_add(1, Ordering::Relaxed);
        let site = classify::host_of(url).unwrap_or_default();
        self.web().items.lock().push(WebItem {
            uid,
            kind,
            url: url.to_string(),
            name,
            site,
            origin,
            size: 0,
            done_bytes: 0,
            dir,
            phase: WebPhase::Checking,
            error: None,
            added_at: now(),
            completed_at: None,
            media: None,
            choice: if kind == WebKind::Media { Some(self.default_choice()) } else { None },
            file: None,
            inbox,
            referrer: None,
            cookies: None,
            user_agent: None,
        });
        self.web().save();
        uid
    }

    /// A link the user copied. Never starts anything.
    pub fn clipboard_link(self: &Arc<Self>, url: String) {
        if self.web().items.lock().iter().any(|i| i.url == url && matches!(i.phase, WebPhase::Ready | WebPhase::Checking)) {
            return;
        }
        match classify::classify(&url) {
            Some(LinkKind::Magnet) | Some(LinkKind::TorrentFile) => {
                // Opened straight in the add dialog; the user still confirms there.
                self.handle_link_torrent(url, None, None, t("Copied"));
            }
            Some(LinkKind::Media) => self.add_media(url, Origin::Clipboard),
            Some(LinkKind::File) => {
                self.add_file(url, Origin::Clipboard, None, None, None, None, false);
            }
            None => {}
        }
    }

    /// Typed or pasted into the app (Ctrl+V): same as copied, but also tries
    /// the media engine for unknown pages.
    pub fn paste_link(self: &Arc<Self>, url: String) {
        let url = url.trim().to_string();
        match classify::classify(&url) {
            Some(LinkKind::Magnet) => self.handle_arg(&url),
            Some(LinkKind::TorrentFile) => self.handle_link_torrent(url, None, None, t("Pasted")),
            Some(LinkKind::File) => {
                self.add_file(url, Origin::Pasted, None, None, None, None, false);
            }
            Some(LinkKind::Media) | None if url.starts_with("http") => self.add_media(url, Origin::Pasted),
            _ => self.emit(UiEvent::Notice(t("That isn't a link Clepsidra can download."))),
        }
    }

    pub fn handle_link_torrent(self: &Arc<Self>, url: String, cookies: Option<String>, referrer: Option<String>, from: String) {
        if url.starts_with("magnet:") {
            self.handle_arg(&url);
            return;
        }
        let m = self.clone();
        self.rt.spawn(async move {
            let mut req = m.http.get(&url);
            if let Some(c) = cookies {
                req = req.header(reqwest::header::COOKIE, c);
            }
            if let Some(r) = referrer {
                req = req.header(reqwest::header::REFERER, r);
            }
            let name = classify::file_name_from_url(&url).unwrap_or_else(|| "download.torrent".into());
            match req.send().await.and_then(|r| r.error_for_status()).map_err(|e| e.without_url()) {
                Ok(r) => match r.bytes().await {
                    Ok(b) if b.starts_with(b"d") => {
                        m.toast(ToastKind::Torrent, None, &url, tf("Torrent · {}", &[&from]), name.clone(), t("Opened straight in the add dialog, so you don't download the .torrent and open it again."));
                        m.emit(UiEvent::ShowWindow);
                        m.begin_add(Source::File { name, bytes: b });
                    }
                    _ => {
                        m.toast(ToastKind::Failed, None, &url, t("Couldn't open this torrent"), name, t("The link didn't return a .torrent file."));
                    }
                },
                Err(e) => {
                    m.toast(ToastKind::Failed, None, &url, t("Couldn't open this torrent"), name, format!("{e}"));
                }
            }
        });
    }

    pub fn add_media(self: &Arc<Self>, url: String, origin: Origin) {
        let dir = self.config().media_dir;
        let uid = self.new_item(WebKind::Media, &url, short_url(&url), origin, dir, true);
        let site = classify::host_of(&url).unwrap_or_default();
        let checking = self.toast(ToastKind::Checking, Some(uid), &url, t("Checking link…"), short_url(&url), t("Looking for a video or file. Usually takes a second."));
        let m = self.clone();
        self.rt.spawn(async move {
            let r = m.web().tools.probe(&m.http, &url).await;
            if checking != 0 {
                m.web().toasts.lock().remove(&checking);
                m.emit(UiEvent::CloseToast(checking));
            }
            if m.web().item(uid).is_none() {
                return; // cancelled meanwhile
            }
            match r {
                Ok(info) => {
                    let audio = info.heights.is_empty();
                    let best = info.heights.first().map(|h| h.0);
                    let body = {
                        let mut parts = Vec::new();
                        if let Some(d) = info.duration {
                            parts.push(fmt_duration(d));
                        }
                        if let Some(h) = best {
                            parts.push(tf("up to {}", &[&if h >= 2160 { "4K".to_string() } else { format!("{h}p") }]));
                        }
                        parts.push(t("waiting in Ready to start. Nothing downloads until you press Start."));
                        parts.join(" · ")
                    };
                    let title = info.title.clone();
                    let size = info.heights.iter().find(|h| h.0 <= m.config().media_max_height.max(1)).and_then(|h| h.1).or(info.audio_size).unwrap_or(0);
                    m.web().with(uid, |i| {
                        i.name = info.title.clone();
                        i.size = size;
                        if !info.site.is_empty() {
                            i.site = info.site.trim_start_matches("www.").to_string();
                        }
                        if audio {
                            if let Some(c) = i.choice.as_mut() {
                                c.audio_only = true;
                            }
                        }
                        i.media = Some(info);
                        i.phase = WebPhase::Ready;
                    });
                    let cap = if audio { tf("Audio found · {}", &[&site]) } else { tf("Video found · {}", &[&site]) };
                    m.toast(if audio { ToastKind::Audio } else { ToastKind::Video }, Some(uid), &url, cap, title, body);
                }
                Err(e) => {
                    let msg = format!("{e:#}");
                    if msg == t("No video or audio here.") {
                        m.web().items.lock().retain(|i| i.uid != uid);
                        m.web().save();
                        m.toast(ToastKind::Nothing, None, &url, t("Nothing to download here"), short_url(&url), t("This page has no video or file Clepsidra can get."));
                    } else {
                        m.web().with(uid, |i| {
                            i.phase = WebPhase::Failed;
                            i.error = Some(msg.clone());
                        });
                        m.toast(ToastKind::Failed, Some(uid), &url, tf("Couldn't read this link · {}", &[&site]), short_url(&url), tf("{} Kept in Ready to start in case you want to retry.", &[&msg]));
                    }
                }
            }
        });
    }

    /// A direct file link. `from_browser` starts right away unless the user
    /// asked browser downloads to wait.
    #[allow(clippy::too_many_arguments)]
    pub fn add_file(
        self: &Arc<Self>,
        url: String,
        origin: Origin,
        filename: Option<String>,
        size: Option<u64>,
        cookies: Option<String>,
        referrer: Option<String>,
        start: bool,
    ) -> u64 {
        let cfg = self.config();
        let name = filename
            .filter(|n| !n.is_empty())
            .map(|n| n.rsplit(['/', '\\']).next().unwrap_or(&n).to_string())
            .or_else(|| classify::file_name_from_url(&url))
            .unwrap_or_else(|| "download".into());
        let browser = matches!(origin, Origin::Browser(_));
        let uid = self.new_item(WebKind::File, &url, sanitize_name(&name), origin.clone(), cfg.download_dir.clone(), !start);
        self.web().with(uid, |i| {
            i.cookies = cookies;
            i.referrer = referrer;
            i.size = size.unwrap_or(0);
        });
        let m = self.clone();
        self.rt.spawn(async move {
            // Ask the server for the real name and size.
            if let Some(it) = m.web().item(uid) {
                if let Ok(c) = m.client_for(&it) {
                    if let Ok(r) = c.get(&it.url).header(reqwest::header::RANGE, "bytes=0-0").send().await {
                        let len = r
                            .headers()
                            .get(reqwest::header::CONTENT_RANGE)
                            .and_then(|v| v.to_str().ok())
                            .and_then(|s| s.rsplit('/').next())
                            .and_then(|s| s.parse::<u64>().ok())
                            .or_else(|| r.content_length().filter(|_| r.status() == reqwest::StatusCode::OK));
                        let cd = r
                            .headers()
                            .get(reqwest::header::CONTENT_DISPOSITION)
                            .and_then(|v| v.to_str().ok())
                            .and_then(disposition_name);
                        m.web().with(uid, |i| {
                            if let Some(l) = len {
                                i.size = l;
                            }
                            if let Some(n) = cd {
                                if i.name == "download" || !i.name.contains('.') {
                                    i.name = sanitize_name(&n);
                                }
                            }
                        });
                    }
                }
            }
            let Some(it) = m.web().item(uid) else { return };
            let size_txt = if it.size > 0 { crate::fmt::bytes(it.size) } else { t("Unknown size") };
            let streams = m.config().web_streams;
            if start {
                m.web().with(uid, |i| i.phase = WebPhase::Ready);
                if browser {
                    let b = match &it.origin {
                        Origin::Browser(b) => b.clone(),
                        _ => String::new(),
                    };
                    m.toast(ToastKind::Browser, Some(uid), &it.url, tf("Taken over from {}", &[&b]), it.name.clone(), tf("Downloading with {} connections instead of 1.", &[&streams]));
                }
                m.web_start(uid);
            } else {
                m.web().with(uid, |i| i.phase = WebPhase::Ready);
                m.toast(
                    ToastKind::File,
                    Some(uid),
                    &it.url,
                    tf("File link · {}", &[&it.site]),
                    it.name.clone(),
                    tf("{} · waiting in Ready to start · will use {} connections.", &[&size_txt, &streams]),
                );
            }
        });
        uid
    }

    fn client_for(&self, it: &WebItem) -> anyhow::Result<reqwest::Client> {
        use reqwest::header::{COOKIE, HeaderMap, HeaderValue, REFERER};
        let mut h = HeaderMap::new();
        if let Some(c) = &it.cookies {
            if let Ok(v) = HeaderValue::from_str(c) {
                h.insert(COOKIE, v);
            }
        }
        if let Some(r) = &it.referrer {
            if let Ok(v) = HeaderValue::from_str(r) {
                h.insert(REFERER, v);
            }
        }
        let ua = it.user_agent.clone().unwrap_or_else(|| {
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0 Safari/537.36".into()
        });
        Ok(reqwest::Client::builder()
            .user_agent(ua)
            .default_headers(h)
            .connect_timeout(Duration::from_secs(15))
            .pool_max_idle_per_host(64)
            .build()?)
    }

    pub fn web_set_choice(&self, uid: u64, f: impl FnOnce(&mut MediaChoice)) {
        self.web().with(uid, |i| {
            if let Some(c) = i.choice.as_mut() {
                f(c);
            }
            if let (Some(m), Some(c)) = (&i.media, &i.choice) {
                i.size = if c.audio_only {
                    m.audio_size.unwrap_or(0)
                } else {
                    m.heights.iter().find(|h| c.max_height == 0 || h.0 <= c.max_height).and_then(|h| h.1).unwrap_or(0)
                };
            }
        });
    }

    pub fn web_set_dir(&self, uid: u64, dir: PathBuf) {
        self.web().with(uid, |i| i.dir = dir);
    }

    pub fn web_start_all(self: &Arc<Self>) {
        let ids: Vec<u64> = self.web().items.lock().iter().filter(|i| i.phase == WebPhase::Ready).map(|i| i.uid).collect();
        for id in ids {
            self.web_start(id);
        }
    }

    pub fn web_clear_inbox(&self) {
        self.web().items.lock().retain(|i| !(i.inbox && matches!(i.phase, WebPhase::Ready | WebPhase::Failed | WebPhase::Checking)));
        self.web().save();
    }

    pub fn web_retry(self: &Arc<Self>, uid: u64) {
        let Some(it) = self.web().item(uid) else { return };
        if it.kind == WebKind::Media && it.media.is_none() {
            self.web().items.lock().retain(|i| i.uid != uid);
            self.add_media(it.url, it.origin);
        } else {
            self.web().with(uid, |i| {
                i.error = None;
                i.phase = WebPhase::Ready;
            });
            self.web_start(uid);
        }
    }

    pub fn web_start(self: &Arc<Self>, uid: u64) {
        let Some(it) = self.web().item(uid) else { return };
        if !matches!(it.phase, WebPhase::Ready | WebPhase::Paused | WebPhase::Failed) {
            return;
        }
        let rt = self.web().rt(uid);
        if rt.running.swap(true, Ordering::SeqCst) {
            return;
        }
        rt.ctl.cancel.store(false, Ordering::Relaxed);
        self.web().with(uid, |i| {
            i.phase = WebPhase::Downloading;
            i.inbox = false;
            i.error = None;
        });
        self.close_toast_for(uid, ToastKind::File);
        let m = self.clone();
        self.rt.spawn(async move {
            let r = m.run_web(uid, &rt).await;
            rt.running.store(false, Ordering::SeqCst);
            rt.speed.store(0, Ordering::Relaxed);
            let done = rt.ctl.done.load(Ordering::Relaxed);
            match r {
                Ok(file) => {
                    let it = m.web().with(uid, |i| {
                        i.phase = WebPhase::Done;
                        i.completed_at = Some(now());
                        i.done_bytes = i.size.max(done);
                        if i.size == 0 {
                            i.size = done;
                        }
                        i.file = Some(file.clone());
                        i.clone()
                    });
                    if let Some(it) = it {
                        m.close_toast_for(uid, ToastKind::Browser);
                        m.toast(ToastKind::Done, Some(uid), &it.url, t("Finished"), it.name.clone(), it.dir.to_string_lossy().into_owned());
                    }
                }
                Err(e) if rt.ctl.cancel.load(Ordering::Relaxed) => {
                    let _ = e;
                    m.web().with(uid, |i| {
                        if i.phase == WebPhase::Downloading {
                            i.phase = WebPhase::Paused;
                        }
                        i.done_bytes = done;
                    });
                }
                Err(e) => {
                    let msg = format!("{e:#}");
                    let it = m.web().with(uid, |i| {
                        i.phase = WebPhase::Failed;
                        i.error = Some(msg.clone());
                        i.done_bytes = done;
                        i.clone()
                    });
                    if let Some(it) = it {
                        m.close_toast_for(uid, ToastKind::Browser);
                        m.toast(ToastKind::Failed, Some(uid), &it.url, tf("Download failed · {}", &[&it.site]), it.name, msg);
                    }
                }
            }
        });
    }

    async fn run_web(self: &Arc<Self>, uid: u64, rt: &Arc<WebRt>) -> anyhow::Result<PathBuf> {
        let it = self.web().item(uid).ok_or_else(|| anyhow::anyhow!("gone"))?;
        let cfg = self.config();
        match it.kind {
            WebKind::File => {
                let client = self.client_for(&it)?;
                let dest = unique_path(&it.dir.join(&it.name), it.done_bytes > 0);
                let streams = httpdl::sanity(cfg.web_streams).unwrap_or(16);
                let lim = Limiter::new(None);
                let r = httpdl::download(httpdl::Job {
                    client: &client,
                    url: &it.url,
                    dest: &dest,
                    streams,
                    ctl: &rt.ctl,
                    job_limit: &lim,
                    global_limit: &self.http_limit,
                })
                .await;
                match r {
                    Ok(()) => Ok(dest),
                    Err(DlError::Cancelled) => anyhow::bail!("cancelled"),
                    Err(DlError::LinkExpired) => anyhow::bail!("{}", t("The link expired or needs you to be signed in. Copy it again from the browser.")),
                    Err(DlError::Other(e)) => Err(e),
                    Err(DlError::Slow) => anyhow::bail!("slow connection"),
                    
                }
            }
            WebKind::Media => {
                let choice = it.choice.clone().unwrap_or_else(|| self.default_choice());
                // The user's own cobalt server first, when set.
                if !cfg.cobalt_url.trim().is_empty() {
                    let key = crate::secrets::load_cobalt_key();
                    match media::cobalt(&self.http, &cfg.cobalt_url, key.as_deref(), &it.url, &choice).await {
                        Ok(link) => {
                            let name = sanitize_name(&link.filename.unwrap_or_else(|| format!("{}.{}", it.name, if choice.audio_only { &choice.audio_format } else { &choice.container })));
                            let dest = unique_path(&it.dir.join(&name), false);
                            let lim = Limiter::new(None);
                            let r = httpdl::download(httpdl::Job {
                                client: &self.http,
                                url: &link.url,
                                dest: &dest,
                                streams: 1,
                                ctl: &rt.ctl,
                                job_limit: &lim,
                                global_limit: &self.http_limit,
                            })
                            .await;
                            if r.is_ok() {
                                return Ok(dest);
                            }
                            tracing::warn!("cobalt download failed, using the built-in engine");
                        }
                        Err(e) => tracing::warn!("cobalt: {e:#}; using the built-in engine"),
                    }
                }
                let (ld, _) = cfg.effective_limits();
                self.web()
                    .tools
                    .download(&self.http, &it.url, &it.dir, &choice, &rt.ctl, &rt.speed, ld)
                    .await
            }
        }
    }

    pub fn web_pause(&self, uid: u64) {
        let rt = self.web().rt(uid);
        rt.ctl.cancel.store(true, Ordering::Relaxed);
        self.web().with(uid, |i| {
            if matches!(i.phase, WebPhase::Downloading) {
                i.phase = WebPhase::Paused;
            }
        });
    }

    pub fn web_remove(&self, uid: u64, delete_partial: bool) {
        let rt = self.web().rt(uid);
        rt.ctl.cancel.store(true, Ordering::Relaxed);
        let it = self.web().item(uid);
        self.web().items.lock().retain(|i| i.uid != uid);
        self.web().rts.lock().remove(&uid);
        self.web().save();
        if let Some(it) = it {
            if delete_partial && it.phase != WebPhase::Done && it.kind == WebKind::File {
                httpdl::discard_partial(&it.dir.join(&it.name));
            }
        }
        for k in [ToastKind::Video, ToastKind::Audio, ToastKind::File, ToastKind::Checking, ToastKind::Failed] {
            self.close_toast_for(uid, k);
        }
    }

    /// Rows for the transfers list (everything that left Ready to start).
    pub(crate) fn web_views(&self) -> (Vec<ItemView>, u64) {
        let items = self.web().items.lock().clone();
        let mut out = Vec::new();
        let mut total = 0;
        for it in items.iter().filter(|i| !i.inbox) {
            let rt = self.web().rt(it.uid);
            let running = it.phase == WebPhase::Downloading;
            let done = if running { rt.ctl.done.load(Ordering::Relaxed) } else { it.done_bytes };
            let size = if running { rt.ctl.total.load(Ordering::Relaxed).max(it.size) } else { it.size };
            let speed = if it.kind == WebKind::Media && running {
                rt.speed.load(Ordering::Relaxed)
            } else if running {
                let mut last = rt.last.lock();
                let s = match *last {
                    Some((b, at)) if at.elapsed().as_secs_f64() > 0.2 => ((done.saturating_sub(b)) as f64 / at.elapsed().as_secs_f64()) as u64,
                    _ => rt.speed.load(Ordering::Relaxed),
                };
                *last = Some((done, Instant::now()));
                let prev = rt.speed.load(Ordering::Relaxed);
                let sm = if prev == 0 { s } else { (prev * 2 + s * 3) / 5 };
                rt.speed.store(sm, Ordering::Relaxed);
                sm
            } else {
                0
            };
            total += speed;
            {
                let mut h = self.web().hist.lock();
                let q = h.entry(it.uid).or_default();
                if q.len() >= 300 {
                    q.pop_front();
                }
                q.push_back(speed as f32);
            }
            let progress = if size > 0 { (done as f64 / size as f64) as f32 } else { 0.0 };
            let via = match (&it.kind, &it.origin) {
                (WebKind::Media, _) => t("Video & audio"),
                (_, Origin::Browser(b)) => tf("From {}", &[b]),
                _ => t("Web"),
            };
            let (kind, status) = match it.phase {
                WebPhase::Downloading if it.kind == WebKind::Media && size > 0 && done >= size => (Kind::Extracting, t("Merging video and audio")),
                WebPhase::Downloading => (Kind::Downloading, if it.kind == WebKind::File { tf("{} · HTTP × {}", &[&via, &self.config().web_streams]) } else { via.clone() }),
                WebPhase::Paused => (Kind::Paused, t("Paused")),
                WebPhase::Done => (Kind::Done, t("Completed")),
                WebPhase::Failed => (Kind::Error, tf("Error · {}", &[&it.error.clone().unwrap_or_default()])),
                WebPhase::Ready | WebPhase::Checking => (Kind::Waiting, t("Ready to start")),
            };
            out.push(ItemView {
                key: format!("w:{}", it.uid),
                name: it.name.clone(),
                size,
                progress: if it.phase == WebPhase::Done { 1.0 } else { progress.clamp(0.0, 1.0) },
                progress_label: None,
                kind,
                status,
                down: speed,
                up: 0,
                eta: (speed > 0 && size > done).then(|| (size - done) / speed),
                seeds: None,
                peers: None,
                ratio: None,
                torbox: false,
                extract: false,
                save_dir: it.dir.to_string_lossy().into_owned(),
                spark: vec![],
                info_hash: match (&it.kind, &it.origin) {
                    (WebKind::Media, _) => "web:media".into(),
                    (_, Origin::Browser(_)) => "web:browser".into(),
                    _ => "web:file".into(),
                },
                added_at: it.added_at,
                downloaded: done,
                uploaded: 0,
            });
        }
        (out, total)
    }

    pub fn inbox(&self) -> Vec<InboxView> {
        let items = self.web().items.lock().clone();
        items
            .into_iter()
            .filter(|i| i.inbox)
            .rev()
            .map(|i| {
                let from = match &i.origin {
                    Origin::Clipboard => tf("copied {}", &[&ago(i.added_at)]),
                    Origin::Browser(b) => tf("from {} · {}", &[b, &ago(i.added_at)]),
                    Origin::Pasted => tf("pasted {}", &[&ago(i.added_at)]),
                };
                let thumb = match i.kind {
                    _ if i.phase == WebPhase::Failed => t("FAILED"),
                    WebKind::Media if i.choice.as_ref().is_some_and(|c| c.audio_only) => t("AUDIO"),
                    WebKind::Media => t("VIDEO"),
                    WebKind::File => classify::extension(&i.name).map(|e| format!(".{}", e.to_uppercase())).unwrap_or_else(|| t("FILE")),
                };
                InboxView {
                    uid: i.uid,
                    kind: i.kind,
                    phase: i.phase,
                    title: i.name.clone(),
                    site: i.site.clone(),
                    from,
                    size: (i.size > 0).then_some(i.size),
                    duration: i.media.as_ref().and_then(|m| m.duration),
                    thumb,
                    error: i.error.clone(),
                    dir: i.dir.to_string_lossy().into_owned(),
                    media: i.media.clone(),
                    choice: i.choice.clone(),
                    url: i.url.clone(),
                }
            })
            .collect()
    }

    /// Recently taken over from the browser (for the extension popup and the list).
    pub fn browser_recent(&self) -> Vec<(u64, String, String, f32, u64)> {
        let items = self.web().items.lock().clone();
        items
            .iter()
            .rev()
            .filter(|i| matches!(i.origin, Origin::Browser(_)) && !i.inbox)
            .take(5)
            .map(|i| {
                let rt = self.web().rt(i.uid);
                let running = i.phase == WebPhase::Downloading;
                let done = if running { rt.ctl.done.load(Ordering::Relaxed) } else { i.done_bytes };
                let size = if running { rt.ctl.total.load(Ordering::Relaxed).max(i.size) } else { i.size };
                let from = match &i.origin {
                    Origin::Browser(b) => b.clone(),
                    _ => String::new(),
                };
                let p = if i.phase == WebPhase::Done { 1.0 } else if size > 0 { done as f32 / size as f32 } else { 0.0 };
                (i.uid, i.name.clone(), format!("{} · {}", i.site, from), p, if running { rt.speed.load(Ordering::Relaxed) } else { 0 })
            })
            .collect()
    }

    /// The details panel for a web download.
    pub(crate) fn web_details(&self, uid: u64, view: &ItemView, d: &mut crate::model::Details) {
        use crate::fmt::{bytes as fb, date, speed};
        let Some(it) = self.web().item(uid) else { return };
        let streams = if it.kind == WebKind::File { self.config().web_streams.to_string() } else { "—".into() };
        let origin = match &it.origin {
            Origin::Browser(b) => tf("Browser · {}", &[b]),
            Origin::Clipboard => t("Copied link"),
            Origin::Pasted => t("Pasted link"),
        };
        d.stats = vec![
            (t("Downloaded"), fb(view.downloaded)),
            (t("Total size"), if view.size > 0 { fb(view.size) } else { "—".into() }),
            (t("Down speed"), speed(view.down)),
            (t("Connections"), streams),
            (t("Site"), it.site.clone()),
            (t("Source"), origin),
            (t("Save path"), it.dir.to_string_lossy().into_owned()),
            (t("Added"), date(it.added_at)),
            (t("Status"), view.status.clone()),
        ];
        d.segments = vec![(1.0, view.progress)];
        d.files = vec![crate::model::FileView { index: 0, path: it.name.clone(), size: view.size, progress: view.progress, wanted: true }];
        d.hist_down = self.web_hist(uid);
    }

    fn web_hist(&self, uid: u64) -> Vec<f32> {
        self.web().hist.lock().get(&uid).map(|q| q.iter().copied().collect()).unwrap_or_default()
    }

    pub fn inbox_count(&self) -> usize {
        self.web().items.lock().iter().filter(|i| i.inbox).count()
    }

    pub fn media_count(&self) -> usize {
        self.web().items.lock().iter().filter(|i| !i.inbox && i.kind == WebKind::Media).count()
    }

    pub fn browser_count(&self) -> usize {
        self.web().items.lock().iter().filter(|i| !i.inbox && matches!(i.origin, Origin::Browser(_))).count()
    }

    pub fn web_progress(&self, uid: u64) -> Option<(f32, u64)> {
        let it = self.web().item(uid)?;
        let rt = self.web().rt(uid);
        let done = rt.ctl.done.load(Ordering::Relaxed);
        let total = rt.ctl.total.load(Ordering::Relaxed).max(it.size);
        Some((if total > 0 { done as f32 / total as f32 } else { 0.0 }, rt.speed.load(Ordering::Relaxed)))
    }

    pub fn ytdlp_status(self: &Arc<Self>) -> Option<String> {
        self.web().ytdlp_version.lock().clone()
    }

    pub fn refresh_tools(self: &Arc<Self>, update: bool) {
        let m = self.clone();
        self.rt.spawn(async move {
            let v = if update {
                match m.web().tools.update_ytdlp(&m.http).await {
                    Ok(v) => Some(v),
                    Err(e) => {
                        m.emit(UiEvent::Notice(format!("{e:#}")));
                        None
                    }
                }
            } else {
                m.web().tools.ytdlp_version().await
            };
            *m.web().ytdlp_version.lock() = v;
        });
    }
}

impl Manager {
    /// An extension we don't know yet asked to connect: ask the user.
    pub(crate) fn ask_pairing(&self, id: &str, browser: &str) {
        {
            let mut asked = self.web.pair_asked.lock();
            if asked.get(id).is_some_and(|t| t.elapsed() < Duration::from_secs(45)) {
                return;
            }
            asked.insert(id.to_string(), Instant::now());
        }
        if browser == "HellDeck" {
            self.toast(
                ToastKind::Pair,
                None,
                id,
                "HellDeck".to_string(),
                t("Show your downloads in HellDeck?"),
                t("HellDeck will only read the download list (names, sizes, progress). Allow it if you use HellDeck."),
            );
            return;
        }
        self.toast(
            ToastKind::Pair,
            None,
            id,
            tf("Browser extension · {}", &[&browser]),
            t("Connect this browser to Clepsidra?"),
            t("Its downloads will come to Clepsidra. Only allow it if you just added the Clepsidra extension."),
        );
    }

    pub fn forget_browsers(&self) {
        let mut c = self.config();
        c.bridge_clients.clear();
        self.apply_config(c);
    }

    /// Sample Afluente items for the preview mode (CLEPSIDRA_DEMO=1).
    pub(crate) fn seed_demo_web(self: &Arc<Self>) {
        let base = now();
        let mk = |uid: u64, kind: WebKind, url: &str, name: &str, site: &str, origin: Origin, size: u64, phase: WebPhase, inbox: bool, ago: i64| WebItem {
            uid,
            kind,
            url: url.into(),
            name: name.into(),
            site: site.into(),
            origin,
            size,
            done_bytes: if phase == WebPhase::Done { size } else { 0 },
            dir: PathBuf::from(if kind == WebKind::Media { r"D:\Videos" } else { r"D:\Downloads" }),
            phase,
            error: None,
            added_at: base - ago,
            completed_at: None,
            media: None,
            choice: if kind == WebKind::Media { Some(self.default_choice()) } else { None },
            file: None,
            inbox,
            referrer: None,
            cookies: None,
            user_agent: None,
        };
        let mut spring = mk(9001, WebKind::Media, "https://www.youtube.com/watch?v=WhWc3b3KhnY", "Spring: Blender Open Movie", "youtube.com", Origin::Clipboard, 412_000_000, WebPhase::Ready, true, 60);
        spring.media = Some(MediaInfo {
            title: "Spring: Blender Open Movie".into(),
            duration: Some(464),
            uploader: Some("Blender Studio".into()),
            site: "youtube.com".into(),
            thumbnail: None,
            heights: vec![(2160, Some(1_480_000_000)), (1440, Some(820_000_000)), (1080, Some(412_000_000)), (720, Some(196_000_000)), (480, Some(98_000_000))],
            audio_size: Some(11_200_000),
            subtitles: vec!["en".into(), "pt".into(), "es".into()],
            is_live: false,
        });
        let mut charge = mk(9002, WebKind::Media, "https://x.com/blender/status/1894", "Charge — teaser", "x.com", Origin::Clipboard, 38_000_000, WebPhase::Ready, true, 240);
        charge.media = Some(MediaInfo {
            title: "Charge — teaser".into(),
            duration: Some(62),
            uploader: Some("Blender".into()),
            site: "x.com".into(),
            heights: vec![(1080, Some(38_000_000)), (720, Some(19_000_000))],
            audio_size: Some(1_000_000),
            ..Default::default()
        });
        let msi = mk(9003, WebKind::File, "https://download.blender.org/release/Blender4.5/blender-4.5.1-windows-x64.msi", "blender-4.5.1-windows-x64.msi", "download.blender.org", Origin::Clipboard, 386_000_000, WebPhase::Ready, true, 420);
        let mut reddit = mk(9004, WebKind::Media, "https://www.reddit.com/r/blender/comments/1abc", "r/blender: “My first animation, 3 months in”", "reddit.com", Origin::Clipboard, 0, WebPhase::Failed, true, 900);
        reddit.error = Some(t("The post was removed or is private."));
        let deb = mk(9005, WebKind::File, "https://cdimage.debian.org/debian-cd/current/amd64/iso-cd/debian-13.3.0-amd64-netinst.iso", "debian-13.3.0-amd64-netinst.iso", "cdimage.debian.org", Origin::Browser("Helium".into()), 754_000_000, WebPhase::Downloading, false, 30);
        let krita = mk(9006, WebKind::File, "https://download.kde.org/stable/krita/5.2.9/krita-x64-5.2.9-setup.exe", "krita-x64-5.2.9-setup.exe", "download.kde.org", Origin::Browser("Helium".into()), 162_000_000, WebPhase::Done, false, 600);
        let mut cosmos = mk(9007, WebKind::Media, "https://www.youtube.com/watch?v=Y-rmzh0PI3c", "Cosmos Laundromat — First Cycle", "youtube.com", Origin::Clipboard, 1_120_000_000, WebPhase::Downloading, false, 120);
        cosmos.media = spring.media.clone();
        {
            let mut items = self.web.items.lock();
            items.clear();
            items.extend([krita, cosmos, deb, reddit, msi, charge, spring]);
        }
        let rt = self.web.rt(9005);
        rt.ctl.total.store(754_000_000, Ordering::Relaxed);
        rt.ctl.done.store(92_000_000, Ordering::Relaxed);
        let rt2 = self.web.rt(9007);
        rt2.ctl.total.store(1_120_000_000, Ordering::Relaxed);
        rt2.ctl.done.store(610_000_000, Ordering::Relaxed);
        rt2.speed.store(23_400_000, Ordering::Relaxed);
        let m = self.clone();
        self.rt.spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_millis(250)).await;
                let rt = m.web.rt(9005);
                let d = rt.ctl.done.load(Ordering::Relaxed);
                rt.ctl.done.store(if d > 740_000_000 { 92_000_000 } else { d + 10_400_000 }, Ordering::Relaxed);
                let rt2 = m.web.rt(9007);
                let d2 = rt2.ctl.done.load(Ordering::Relaxed);
                rt2.ctl.done.store(if d2 > 1_100_000_000 { 610_000_000 } else { d2 + 5_800_000 }, Ordering::Relaxed);
            }
        });
    }
}

fn disposition_name(v: &str) -> Option<String> {
    if let Some(i) = v.find("filename*=") {
        let rest = &v[i + 10..];
        let rest = rest.split(';').next()?.trim();
        let enc = rest.split("''").nth(1).unwrap_or(rest);
        return classify::file_name_from_url(&format!("http://x/{}", enc.trim_matches('"')));
    }
    let i = v.find("filename=")?;
    let rest = v[i + 9..].split(';').next()?.trim().trim_matches('"');
    (!rest.is_empty()).then(|| rest.to_string())
}

/// `name.ext`, or `name (2).ext` if taken (unless resuming into it).
fn unique_path(p: &std::path::Path, resuming: bool) -> PathBuf {
    if resuming || !p.exists() {
        return p.to_path_buf();
    }
    let stem = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = p.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    for n in 2..1000 {
        let c = p.with_file_name(format!("{stem} ({n}){ext}"));
        if !c.exists() {
            return c;
        }
    }
    p.to_path_buf()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dispositions() {
        assert_eq!(disposition_name(r#"attachment; filename="a b.zip""#).as_deref(), Some("a b.zip"));
        assert_eq!(disposition_name("attachment; filename*=UTF-8''na%C3%AFve.txt").as_deref(), Some("naïve.txt"));
    }
}
