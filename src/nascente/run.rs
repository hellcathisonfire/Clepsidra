//! Nascente actions on the manager: search, look inside, download, and the
//! waiting lists that run in the background.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use bytes::Bytes;

use super::{Results, Version, WaitList, WaitMode};
use crate::engine::Source;
use crate::i18n::{t, tf};
use crate::manager::Manager;
use crate::model::UiEvent;

/// What Look inside found.
#[derive(Debug, Clone, Default)]
pub struct Inside {
    pub key: String,
    pub version: Option<Version>,
    pub files: Vec<(String, u64)>,
    pub peers: usize,
    pub error: Option<String>,
    pub loading: bool,
}

impl Manager {
    pub fn search(self: &Arc<Self>, query: String) {
        if query.trim().is_empty() {
            return;
        }
        self.nascente.searching.store(true, Ordering::Relaxed);
        self.emit(UiEvent::SearchDone);
        let m = self.clone();
        self.rt.spawn(async move {
            let r = if crate::demo::enabled() {
                tokio::time::sleep(Duration::from_millis(700)).await;
                crate::demo::search(&query)
            } else {
                let tb = m.torbox.read().clone();
                let key = tb.as_ref().map(|t| t.key().to_string());
                m.nascente.search(&query, tb, key).await
            };
            *m.nascente.last.write() = Some(Arc::new(r));
            m.nascente.searching.store(false, Ordering::Relaxed);
            m.emit(UiEvent::SearchDone);
        });
    }

    pub fn last_results(&self) -> Option<Arc<Results>> {
        self.nascente.last.read().clone()
    }

    fn version_source(&self, v: &Version) -> Option<Source> {
        v.magnet.clone().map(Source::Magnet).or_else(|| v.info_hash.as_ref().map(|h| Source::Magnet(format!("magnet:?xt=urn:btih:{h}"))))
    }

    async fn version_torrent(&self, v: &Version) -> anyhow::Result<Source> {
        if let Some(url) = &v.torrent_url {
            if url.starts_with("magnet:") {
                return Ok(Source::Magnet(url.clone()));
            }
            let b = self.http.get(url).send().await.and_then(|r| r.error_for_status()).map_err(|e| e.without_url())?.bytes().await.map_err(|e| e.without_url())?;
            if b.starts_with(b"d") {
                let name = format!("{}.torrent", crate::manager::sanitize_name(&v.raw_title));
                return Ok(Source::File { name, bytes: Bytes::from(b.to_vec()) });
            }
            // Some indexers redirect the torrent link to a magnet.
            let s = String::from_utf8_lossy(&b);
            if let Some(i) = s.find("magnet:?") {
                let m: String = s[i..].chars().take_while(|c| !c.is_whitespace() && *c != '"').collect();
                return Ok(Source::Magnet(m));
            }
        }
        self.version_source(v).ok_or_else(|| anyhow::anyhow!("{}", t("This result has no download link.")))
    }

    /// Open the regular add dialog for a result.
    pub fn search_download(self: &Arc<Self>, key: String) {
        let Some(v) = self.last_results().and_then(|r| r.version(&key).cloned()) else { return };
        let m = self.clone();
        self.rt.spawn(async move {
            match m.version_torrent(&v).await {
                Ok(src) => {
                    m.begin_add(src);
                }
                Err(e) => m.emit(UiEvent::Notice(format!("{e:#}"))),
            }
        });
    }

    /// Read the file list without downloading anything.
    pub fn look_inside(self: &Arc<Self>, key: String) {
        let Some(v) = self.last_results().and_then(|r| r.version(&key).cloned()) else { return };
        *self.inside.lock() = Inside { key: key.clone(), version: Some(v.clone()), loading: true, ..Default::default() };
        self.emit(UiEvent::LookInside(key.clone()));
        let m = self.clone();
        self.rt.spawn(async move {
            let res = if crate::demo::enabled() {
                tokio::time::sleep(Duration::from_millis(600)).await;
                Ok(crate::demo::inside(&v))
            } else {
                async {
                    let src = m.version_torrent(&v).await?;
                    let l = tokio::time::timeout(Duration::from_secs(60), m.engine.list(&src))
                        .await
                        .map_err(|_| anyhow::anyhow!("{}", t("Nobody answered with the file list in time.")))??;
                    Ok::<_, anyhow::Error>((l.files.into_iter().map(|f| (f.path, f.size)).collect::<Vec<_>>(), l.seen_peers.len()))
                }
                .await
            };
            let mut ins = m.inside.lock();
            if ins.key != key {
                return;
            }
            ins.loading = false;
            match res {
                Ok((files, peers)) => {
                    let mut v2 = v.clone();
                    super::inspect(&mut v2, &files);
                    ins.files = files;
                    ins.peers = peers;
                    ins.version = Some(v2);
                }
                Err(e) => ins.error = Some(format!("{e:#}")),
            }
            drop(ins);
            m.emit(UiEvent::LookInside(key));
        });
    }

    pub fn inside(&self) -> Inside {
        self.inside.lock().clone()
    }

    // ------------------------------------------------------------ waiting lists

    pub fn add_wait_list(self: &Arc<Self>, query: String) {
        let mut wl = WaitList::new(query.trim().to_string());
        wl.every_hours = self.config().nascente_every_hours.max(1);
        // What's already there now isn't "new".
        if let Some(r) = self.last_results().filter(|r| r.query.eq_ignore_ascii_case(query.trim())) {
            wl.seen = r.works.iter().flat_map(|w| w.versions.iter().map(|v| v.key.clone())).collect();
            wl.last_run = now();
        }
        self.nascente.lists.lock().push(wl);
        self.nascente.save();
        self.emit(UiEvent::Notice(tf("Saved. Clepsidra will look for “{}” every {} hours.", &[&query.trim(), &self.config().nascente_every_hours.max(1)])));
    }

    pub fn set_wait_mode(&self, id: u64, mode: WaitMode) {
        if let Some(l) = self.nascente.lists.lock().iter_mut().find(|l| l.id == id) {
            l.mode = mode;
        }
        self.nascente.save();
    }

    pub fn remove_wait_list(&self, id: u64) {
        self.nascente.lists.lock().retain(|l| l.id != id);
        self.nascente.save();
    }

    pub fn wait_lists(&self) -> Vec<WaitList> {
        if crate::demo::enabled() {
            return crate::demo::wait_lists();
        }
        self.nascente.lists.lock().clone()
    }

    pub fn wait_seen(&self, id: u64) {
        if let Some(l) = self.nascente.lists.lock().iter_mut().find(|l| l.id == id) {
            l.fresh = 0;
        }
        self.nascente.save();
    }

    pub fn run_wait_list_now(self: &Arc<Self>, id: u64) {
        let m = self.clone();
        self.rt.spawn(async move { m.check_list(id).await });
    }

    async fn check_list(self: &Arc<Self>, id: u64) {
        let Some(wl) = self.nascente.lists.lock().iter().find(|l| l.id == id).cloned() else { return };
        let tb = self.torbox.read().clone();
        let key = tb.as_ref().map(|t| t.key().to_string());
        let r = self.nascente.search(&wl.query, tb, key).await;
        let failed_all = !r.runs.is_empty() && r.runs.iter().all(|x| x.found.is_err());
        let fresh: Vec<Version> = r
            .works
            .iter()
            .flat_map(|w| w.versions.iter())
            .filter(|v| !wl.seen.contains(&v.key) && v.trust >= 50 && super::parse::title_match(&r.understood.title, &v.raw_title) >= 0.8)
            .cloned()
            .collect();
        {
            let mut lists = self.nascente.lists.lock();
            if let Some(l) = lists.iter_mut().find(|l| l.id == id) {
                l.last_run = now();
                l.last_error = failed_all.then(|| t("No source answered"));
                for v in r.works.iter().flat_map(|w| w.versions.iter()) {
                    l.seen.insert(v.key.clone());
                }
                l.fresh += fresh.len() as u32;
            }
        }
        self.nascente.save();
        if fresh.is_empty() {
            return;
        }
        let best = fresh.iter().max_by(|a, b| a.score.partial_cmp(&b.score).unwrap_or(std::cmp::Ordering::Equal)).cloned();
        let auto = match wl.mode {
            WaitMode::Ask => None,
            WaitMode::Auto => best.clone(),
            WaitMode::AutoInstant => best.clone().filter(|v| v.instant),
        };
        *self.nascente.last.write() = Some(Arc::new(r));
        if let Some(v) = auto {
            if let Ok(src) = self.version_torrent(&v).await {
                self.begin_add(src);
                self.emit(UiEvent::Notice(tf("Waiting list “{}”: found {} and opened it.", &[&wl.query, &v.quality()])));
                return;
            }
        }
        self.emit(UiEvent::Notice(tf("Waiting list “{}”: {} new version(s).", &[&wl.query, &fresh.len()])));
    }

    pub(crate) fn spawn_wait_lists(self: &Arc<Self>) {
        let m = self.clone();
        self.rt.spawn(async move {
            tokio::time::sleep(Duration::from_secs(45)).await;
            loop {
                let due: Vec<u64> = m.nascente.lists.lock().iter().filter(|l| l.due(now())).map(|l| l.id).collect();
                for id in due {
                    m.check_list(id).await;
                    tokio::time::sleep(Duration::from_secs(5)).await;
                }
                tokio::time::sleep(Duration::from_secs(600)).await;
            }
        });
    }
}

fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}
