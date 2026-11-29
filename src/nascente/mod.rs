//! Nascente: one search box over every source the user has, merged into works
//! and versions, each version scored for trust before anything is downloaded.

pub mod parse;
pub mod run;
pub mod sources;
pub mod watch;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::{Mutex, RwLock};
use serde::{Deserialize, Serialize};

use parse::{Parsed, parse, title_key, title_match};
use sources::{Hit, SourceDef};
pub use watch::{WaitList, WaitMode};

#[derive(Debug, Clone, PartialEq)]
pub enum Severity {
    Good,
    Warn,
    Bad,
}

#[derive(Debug, Clone)]
pub struct Reason {
    pub sev: Severity,
    pub text: String,
}

#[derive(Debug, Clone)]
pub struct Version {
    pub key: String,
    pub raw_title: String,
    pub parsed: Parsed,
    pub size: u64,
    pub seeds: Option<u32>,
    pub peers: Option<u32>,
    pub sites: Vec<String>,
    pub source_ids: Vec<String>,
    pub info_hash: Option<String>,
    pub magnet: Option<String>,
    pub torrent_url: Option<String>,
    pub page_url: Option<String>,
    pub web_seeded: bool,
    pub instant: bool,
    pub media: Option<&'static str>,
    pub trust: u8,
    pub reasons: Vec<Reason>,
    pub score: f32,
    pub best: bool,
}

impl Version {
    pub fn quality(&self) -> String {
        let p = &self.parsed;
        let mut parts: Vec<String> = Vec::new();
        if let Some(r) = p.resolution {
            parts.push(if r == 2160 { "4K".into() } else { format!("{r}p") });
        }
        if let Some(s) = p.source {
            parts.push(s.into());
        }
        if let Some(c) = p.codec {
            parts.push(c.into());
        }
        if let Some(a) = p.audio_format {
            parts.push(a.into());
        }
        if parts.is_empty() {
            match self.media {
                Some("audio") => "Audio".into(),
                Some("software") => "Software".into(),
                _ => "Original".into(),
            }
        } else {
            parts.join(" · ")
        }
    }

    /// Short labels: HDR, DUAL AUDIO, PT AUDIO, PT SUBS…
    pub fn tags(&self) -> Vec<String> {
        let p = &self.parsed;
        let mut t = Vec::new();
        if p.hdr {
            t.push("HDR".into());
        }
        match p.audio {
            Some("multi") => t.push(crate::i18n::t("DUAL AUDIO")),
            Some(l) => t.push(crate::i18n::tf("{} AUDIO", &[&l.to_uppercase()])),
            None => {}
        }
        if let Some(l) = p.subs {
            t.push(crate::i18n::tf("{} SUBS", &[&l.to_uppercase()]));
        }
        if self.web_seeded {
            t.push(crate::i18n::t("WEB SEED"));
        }
        t
    }

    /// Rough time to have it on disk.
    pub fn eta_secs(&self) -> Option<u64> {
        if self.size == 0 {
            return None;
        }
        let bps: f64 = if self.instant {
            40e6
        } else if self.web_seeded {
            6e6
        } else {
            match self.seeds {
                Some(0) | None => return None,
                Some(s) => (s.min(60) as f64) * 0.35e6,
            }
        };
        Some((self.size as f64 / bps) as u64)
    }
}

#[derive(Debug, Clone)]
pub struct Work {
    pub title: String,
    pub year: Option<u16>,
    pub media: Option<&'static str>,
    pub versions: Vec<Version>,
}

#[derive(Debug, Clone)]
pub struct SourceRun {
    pub id: String,
    pub name: String,
    pub found: Result<usize, String>,
    pub ms: u64,
}

#[derive(Debug, Clone, Default)]
pub struct Results {
    pub query: String,
    pub understood: Parsed,
    pub works: Vec<Work>,
    pub runs: Vec<SourceRun>,
    pub releases: usize,
    pub elapsed_ms: u64,
}

impl Results {
    pub fn version(&self, key: &str) -> Option<&Version> {
        self.works.iter().flat_map(|w| &w.versions).find(|v| v.key == key)
    }
}

#[derive(Serialize, Deserialize, Default)]
struct Stored {
    #[serde(default)]
    sources: Vec<SourceDef>,
    #[serde(default)]
    lists: Vec<WaitList>,
}

pub struct Nascente {
    file: PathBuf,
    pub sources: RwLock<Vec<SourceDef>>,
    pub lists: Mutex<Vec<WaitList>>,
    pub last: RwLock<Option<Arc<Results>>>,
    pub searching: std::sync::atomic::AtomicBool,
}

impl Nascente {
    pub fn load(file: PathBuf) -> Self {
        let st: Stored = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let mut sources = st.sources;
        // Torbox retired its Search API; forget it if an older version saved it.
        sources.retain(|s| !matches!(s.kind, sources::SourceKind::TorboxSearch));
        for d in sources::default_sources() {
            if !sources.iter().any(|s| s.id == d.id) {
                sources.push(d);
            }
        }
        if crate::demo::enabled() {
            let tz = |id: &str, name: &str, url: &str| SourceDef {
                id: id.into(),
                name: name.into(),
                kind: sources::SourceKind::Torznab { url: url.into(), api_key: "demo".into() },
                enabled: true,
            };
            sources.push(tz("tz1", "Public Domain Torrents", "http://127.0.0.1:9117/api/v2.0/indexers/publicdomaintorrents/results/torznab/"));
            sources.push(tz("tz2", "Prowlarr · local", "http://127.0.0.1:9696/1/api"));
            sources.push(tz("tz3", "Jackett · local", "http://127.0.0.1:9117/api/v2.0/indexers/all/results/torznab/"));
        }
        Self {
            file,
            sources: RwLock::new(sources),
            lists: Mutex::new(st.lists),
            last: RwLock::new(None),
            searching: Default::default(),
        }
    }

    pub fn save(&self) {
        if crate::demo::enabled() {
            return;
        }
        let st = Stored { sources: self.sources.read().clone(), lists: self.lists.lock().clone() };
        if let Ok(b) = serde_json::to_vec_pretty(&st) {
            let tmp = self.file.with_extension("json.tmp");
            if std::fs::write(&tmp, b).is_ok() {
                let _ = std::fs::rename(tmp, &self.file);
            }
        }
    }

    pub fn add_stremio(&self, name: String, url: String) {
        let id = format!("st{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0));
        let name = if name.trim().is_empty() {
            url::Url::parse(&sources::stremio_base(&url)).ok().and_then(|u| u.host_str().map(str::to_owned)).unwrap_or_else(|| "Stremio addon".into())
        } else {
            name.trim().to_string()
        };
        self.sources.write().push(SourceDef { id, name, kind: sources::SourceKind::Stremio { url: sources::stremio_base(&url) }, enabled: true });
        self.save();
    }

    pub fn add_torznab(&self, name: String, url: String, api_key: String) {
        let id = format!("tz{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0));
        let name = if name.trim().is_empty() {
            url::Url::parse(&url).ok().and_then(|u| u.host_str().map(str::to_owned)).unwrap_or_else(|| "Torznab".into())
        } else {
            name.trim().to_string()
        };
        self.sources.write().push(SourceDef { id, name, kind: sources::SourceKind::Torznab { url, api_key }, enabled: true });
        self.save();
    }

    pub fn toggle_source(&self, id: &str, on: bool) {
        if let Some(s) = self.sources.write().iter_mut().find(|s| s.id == id) {
            s.enabled = on;
        }
        self.save();
    }

    pub fn remove_source(&self, id: &str) {
        self.sources.write().retain(|s| s.id != id || s.builtin());
        self.save();
    }

    /// Search every enabled source at once.
    pub async fn search(&self, query: &str, torbox: Option<crate::torbox::Torbox>, torbox_key: Option<String>) -> Results {
        let started = Instant::now();
        let understood = parse(query);
        let defs: Vec<SourceDef> = self.sources.read().iter().filter(|s| s.enabled).cloned().collect();
        let q = query.trim().to_string();
        let tasks = defs.iter().map(|d| {
            let d = d.clone();
            let q = q.clone();
            let key = torbox_key.clone();
            async move {
                let t0 = Instant::now();
                let r = tokio::time::timeout(Duration::from_secs(25), sources::search(&d, &q, key.as_deref())).await;
                let r = match r {
                    Ok(Ok(h)) => Ok(h),
                    Ok(Err(e)) => Err(format!("{e:#}")),
                    Err(_) => Err(crate::i18n::t("took too long")),
                };
                (d, r, t0.elapsed().as_millis() as u64)
            }
        });
        let done = futures::future::join_all(tasks).await;
        let mut runs = Vec::new();
        let mut hits = Vec::new();
        for (d, r, ms) in done {
            runs.push(SourceRun {
                id: d.id.clone(),
                name: d.name.clone(),
                found: r.as_ref().map(|h| h.len()).map_err(|e| e.clone()),
                ms,
            });
            if let Ok(h) = r {
                hits.extend(h);
            }
        }
        let releases = hits.len();
        let mut versions = merge(hits);

        // ⚡ Instant: ask Torbox which of these it already has.
        if let Some(tb) = torbox {
            let hashes: Vec<String> = versions.iter().filter(|v| !v.instant).filter_map(|v| v.info_hash.clone()).collect();
            if !hashes.is_empty() {
                if let Ok(Ok(set)) = tokio::time::timeout(Duration::from_secs(10), tb.cached_set(&hashes)).await {
                    for v in versions.iter_mut() {
                        if v.info_hash.as_ref().is_some_and(|h| set.contains(h)) {
                            v.instant = true;
                        }
                    }
                }
            }
        }
        for v in versions.iter_mut() {
            score(v, &understood, &q);
        }
        let works = group(versions, &understood);
        Results { query: q, understood, works, runs, releases, elapsed_ms: started.elapsed().as_millis() as u64 }
    }
}

/// Build results from hits already in hand (used by the preview mode).
pub fn from_hits(query: &str, hits: Vec<Hit>, runs: Vec<SourceRun>, instant: &[&str], elapsed_ms: u64) -> Results {
    let understood = parse(query);
    let releases = hits.len();
    let mut versions = merge(hits);
    for v in versions.iter_mut() {
        if v.info_hash.as_deref().is_some_and(|h| instant.contains(&h)) {
            v.instant = true;
        }
        score(v, &understood, query);
    }
    let works = group(versions, &understood);
    Results { query: query.to_string(), understood, works, runs, releases, elapsed_ms }
}

fn merge(hits: Vec<Hit>) -> Vec<Version> {
    let mut by_key: HashMap<String, Version> = HashMap::new();
    let mut order = Vec::new();
    for h in hits {
        let key = h
            .info_hash
            .clone()
            .or_else(|| h.torrent_url.clone())
            .or_else(|| h.magnet.clone())
            .unwrap_or_else(|| format!("{}:{}", h.source_id, h.title));
        match by_key.get_mut(&key) {
            Some(v) => {
                if !v.sites.contains(&h.site) {
                    v.sites.push(h.site.clone());
                }
                if !v.source_ids.contains(&h.source_id) {
                    v.source_ids.push(h.source_id.clone());
                }
                v.seeds = v.seeds.max(h.seeds);
                v.peers = v.peers.max(h.peers);
                if v.size == 0 {
                    v.size = h.size;
                }
                v.magnet = v.magnet.take().or(h.magnet);
                v.torrent_url = v.torrent_url.take().or(h.torrent_url);
                v.page_url = v.page_url.take().or(h.page_url);
                v.instant |= h.cached == Some(true);
            }
            None => {
                order.push(key.clone());
                by_key.insert(
                    key.clone(),
                    Version {
                        key,
                        parsed: parse(&h.title),
                        raw_title: h.title,
                        size: h.size,
                        seeds: h.seeds,
                        peers: h.peers,
                        sites: vec![h.site],
                        source_ids: vec![h.source_id],
                        info_hash: h.info_hash,
                        magnet: h.magnet,
                        torrent_url: h.torrent_url,
                        page_url: h.page_url,
                        web_seeded: h.web_seeded,
                        instant: h.cached == Some(true),
                        media: h.media,
                        trust: 50,
                        reasons: vec![],
                        score: 0.0,
                        best: false,
                    },
                );
            }
        }
    }
    order.into_iter().filter_map(|k| by_key.remove(&k)).collect()
}

const RISKY_EXT: &[&str] = &[".exe", ".scr", ".lnk", ".bat", ".cmd", ".msi", ".vbs", ".ps1", ".js", ".com", ".pif"];

fn looks_like_video_name(p: &Parsed) -> bool {
    p.resolution.is_some() || p.season.is_some() || matches!(p.source, Some("BluRay" | "WEB" | "Remux" | "HDTV" | "DVD"))
}

/// Trust 0..100 with the reasons, and the overall ranking score.
fn score(v: &mut Version, want: &Parsed, query: &str) {
    use crate::i18n::{t, tf};
    let mut trust: i32 = 50;
    let mut why = Vec::new();
    let n = v.sites.len();
    if n > 1 {
        trust += (n as i32 - 1).min(3) * 8;
        why.push(Reason { sev: Severity::Good, text: tf("Listed by {} sources", &[&n]) });
    }
    if v.web_seeded {
        trust += 30;
        why.push(Reason { sev: Severity::Good, text: t("Served by Internet Archive, an official library") });
    }
    match v.seeds {
        Some(s) if s >= 20 => {
            trust += 15;
            why.push(Reason { sev: Severity::Good, text: tf("{} people sharing it right now", &[&s]) });
        }
        Some(s) if s >= 3 => trust += 6,
        Some(0) if !v.web_seeded && !v.instant => {
            trust -= 12;
            why.push(Reason { sev: Severity::Warn, text: t("Nobody is sharing it right now") });
        }
        _ => {}
    }
    if v.instant {
        trust += 10;
        why.push(Reason { sev: Severity::Good, text: t("Torbox already has it (⚡ Instant)") });
    }
    let lower = v.raw_title.to_lowercase();
    if RISKY_EXT.iter().any(|e| lower.ends_with(e)) || lower.contains("password") || lower.contains("keygen") {
        trust -= 45;
        why.push(Reason { sev: Severity::Bad, text: t("The name points to a program or a locked archive") });
    }
    // Size plausibility for video
    if looks_like_video_name(&v.parsed) && v.size > 0 {
        let min = match v.parsed.resolution {
            Some(2160) => 2_000_000_000,
            Some(1080) if v.parsed.season.is_none() || v.parsed.episode.is_none() => 1_200_000_000,
            Some(1080) => 250_000_000,
            Some(720) => 150_000_000,
            _ => 60_000_000,
        };
        if v.size < min {
            trust -= 25;
            why.push(Reason { sev: Severity::Bad, text: t("Too small for the quality it claims") });
        } else {
            why.push(Reason { sev: Severity::Good, text: t("Size fits the quality") });
        }
    }
    let m = title_match(if want.title.is_empty() { query } else { &want.title }, &v.parsed.title_or(&v.raw_title));
    if m < 0.5 {
        trust -= 10;
        why.push(Reason { sev: Severity::Warn, text: t("The name only partly matches your search") });
    }
    v.trust = trust.clamp(0, 100) as u8;
    v.reasons = why;

    // Ranking: relevance first, then what was asked for, then trust and swarm.
    let mut s = m * 100.0 + v.trust as f32 * 0.6;
    if let (Some(a), Some(b)) = (want.resolution, v.parsed.resolution) {
        s += if a == b { 30.0 } else { -((a as f32 - b as f32).abs() / 100.0) };
    }
    if let (Some(a), Some(b)) = (want.year, v.parsed.year) {
        s += if a == b { 25.0 } else { -30.0 };
    }
    if want.audio.is_some() && v.parsed.audio == want.audio {
        s += 20.0;
    }
    if want.subs.is_some() && v.parsed.subs == want.subs {
        s += 15.0;
    }
    if want.season.is_some() && v.parsed.season == want.season {
        s += 20.0;
    }
    if want.episode.is_some() && v.parsed.episode == want.episode {
        s += 15.0;
    }
    s += (v.seeds.unwrap_or(0).min(500) as f32 + 1.0).ln() * 4.0;
    if v.instant {
        s += 12.0;
    }
    v.score = s;
}

impl Parsed {
    fn title_or(&self, raw: &str) -> String {
        if self.title.is_empty() { raw.to_string() } else { self.title.clone() }
    }
}

fn group(mut versions: Vec<Version>, _want: &Parsed) -> Vec<Work> {
    versions.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal));
    let mut works: Vec<(String, Work)> = Vec::new();
    for v in versions {
        let tk = title_key(&v.parsed.title_or(&v.raw_title));
        let year = v.parsed.year;
        let found = works.iter_mut().find(|(k, w)| *k == tk && (w.year == year || w.year.is_none() || year.is_none()));
        match found {
            Some((_, w)) => {
                if w.year.is_none() {
                    w.year = year;
                }
                w.versions.push(v);
            }
            None => {
                let title = pretty_title(&v.parsed.title_or(&v.raw_title));
                works.push((tk, Work { title, year, media: v.media.or(if looks_like_video_name(&v.parsed) { Some("video") } else { None }), versions: vec![v] }));
            }
        }
    }
    let mut out: Vec<Work> = works.into_iter().map(|(_, w)| w).collect();
    for w in out.iter_mut() {
        if let Some(b) = w.versions.iter_mut().filter(|v| v.trust >= 50).max_by(|a, b| a.score.partial_cmp(&b.score).unwrap_or(std::cmp::Ordering::Equal)) {
            b.best = true;
        }
    }
    out
}

fn pretty_title(t: &str) -> String {
    let t = t.trim();
    if t.chars().any(|c| c.is_uppercase()) {
        return t.to_string();
    }
    t.split_whitespace()
        .map(|w| {
            let mut c = w.chars();
            match c.next() {
                Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Look inside: re-score a version from its real file list.
pub fn inspect(v: &mut Version, files: &[(String, u64)]) {
    use crate::i18n::{t, tf};
    let lower: Vec<String> = files.iter().map(|(p, _)| p.to_lowercase()).collect();
    let risky: Vec<&String> = files.iter().map(|(p, _)| p).filter(|p| is_risky_file(p)).collect();
    let video = lower.iter().any(|p| [".mkv", ".mp4", ".avi", ".m4v", ".webm", ".mov", ".ogv", ".mpeg"].iter().any(|e| p.ends_with(e)));
    let archive = lower.iter().any(|p| [".rar", ".zip", ".7z"].iter().any(|e| p.ends_with(e)));
    let mut trust = v.trust as i32;
    v.reasons.retain(|r| r.sev != Severity::Bad || !r.text.contains("program"));
    if !risky.is_empty() && (looks_like_video_name(&v.parsed) || video || v.media == Some("video")) {
        trust -= 55;
        v.reasons.insert(0, Reason { sev: Severity::Bad, text: tf("Contains a program ({}) inside a video release", &[&risky[0].rsplit('/').next().unwrap_or(risky[0])]) });
    } else if !risky.is_empty() {
        v.reasons.push(Reason { sev: Severity::Warn, text: t("Contains programs — only run them if you trust the source") });
    }
    if looks_like_video_name(&v.parsed) && !video && archive {
        trust -= 20;
        v.reasons.insert(0, Reason { sev: Severity::Bad, text: t("Video packed inside an archive — a common trick") });
    }
    if looks_like_video_name(&v.parsed) && video && risky.is_empty() && !archive {
        trust += 8;
        v.reasons.push(Reason { sev: Severity::Good, text: t("Only video and subtitle files inside") });
    }
    v.trust = trust.clamp(0, 100) as u8;
}

pub fn is_risky_file(path: &str) -> bool {
    let p = path.to_lowercase();
    RISKY_EXT.iter().any(|e| p.ends_with(e))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn merges_and_groups() {
        let mk = |t: &str, h: &str, site: &str, seeds| Hit {
            title: t.into(),
            size: 1_500_000_000,
            seeds: Some(seeds),
            info_hash: Some(h.into()),
            site: site.into(),
            source_id: site.into(),
            ..Default::default()
        };
        let hits = vec![
            mk("Nosferatu.1922.1080p.BluRay.x264", "a", "One", 40),
            mk("Nosferatu.1922.1080p.BluRay.x264", "a", "Two", 50),
            mk("Nosferatu 1922 720p WEB", "b", "One", 3),
        ];
        let mut v = merge(hits);
        assert_eq!(v.len(), 2);
        let want = parse("nosferatu 1080p");
        for x in v.iter_mut() {
            score(x, &want, "nosferatu 1080p");
        }
        let w = group(v, &want);
        assert_eq!(w.len(), 1);
        assert_eq!(w[0].versions[0].sites.len(), 2);
        assert!(w[0].versions[0].best);
    }
}
