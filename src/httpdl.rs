//! Segmented, resumable HTTP downloader (Torbox files, browser downloads, copied links).
//!
//! The file is split into chunks; `streams` workers pull chunks from a shared
//! queue, so faster connections naturally take more work. Progress per chunk is
//! saved next to the file (`<name>.clep-part.json`) so an interrupted download
//! resumes where it stopped.

use std::collections::VecDeque;
use std::io::SeekFrom;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use anyhow::{Context, anyhow, bail};
use futures::StreamExt;
use parking_lot::Mutex;
use reqwest::StatusCode;
use reqwest::header::{CONTENT_LENGTH, CONTENT_RANGE, RANGE};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncSeekExt, AsyncWriteExt};

const MIN_CHUNK: u64 = 4 * 1024 * 1024;
const MAX_CHUNK: u64 = 64 * 1024 * 1024;
const RETRIES: u32 = 6;

/// Token-bucket limiter. `bps == 0` means unlimited. Allows short bursts of up
/// to one second worth of bytes.
pub struct Limiter {
    bps: AtomicU64,
    state: Mutex<(Instant, f64)>,
}

impl Limiter {
    pub fn new(bps: Option<u64>) -> Self {
        Self { bps: AtomicU64::new(bps.unwrap_or(0)), state: Mutex::new((Instant::now(), 0.0)) }
    }
    pub fn set(&self, bps: Option<u64>) {
        self.bps.store(bps.unwrap_or(0), Ordering::Relaxed);
    }
    pub fn get(&self) -> Option<u64> {
        match self.bps.load(Ordering::Relaxed) {
            0 => None,
            v => Some(v),
        }
    }
    pub async fn acquire(&self, n: usize) {
        let bps = self.bps.load(Ordering::Relaxed);
        if bps == 0 {
            return;
        }
        let wait = {
            let mut st = self.state.lock();
            let now = Instant::now();
            let elapsed = now.duration_since(st.0).as_secs_f64();
            st.0 = now;
            st.1 = (st.1 + elapsed * bps as f64).min(bps as f64);
            st.1 -= n as f64;
            if st.1 < 0.0 { Some(Duration::from_secs_f64(-st.1 / bps as f64)) } else { None }
        };
        if let Some(w) = wait {
            tokio::time::sleep(w).await;
        }
    }
}

#[derive(Default)]
pub struct Control {
    pub cancel: AtomicBool,
    pub done: AtomicU64,
    pub total: AtomicU64,
    /// Overall speed in bytes/s, kept up to date while downloading.
    pub rate: AtomicU64,
}

#[derive(Debug)]
pub enum DlError {
    Cancelled,
    /// A connection was too slow near the end and should be reopened.
    Slow,
    /// The signed link stopped working; ask Torbox for a new one and retry.
    LinkExpired,
    Other(anyhow::Error),
}

impl std::fmt::Display for DlError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DlError::Cancelled => f.write_str("cancelled"),
            DlError::Slow => f.write_str("slow connection"),
            DlError::LinkExpired => f.write_str("download link expired"),
            DlError::Other(e) => write!(f, "{e:#}"),
        }
    }
}

impl From<anyhow::Error> for DlError {
    fn from(e: anyhow::Error) -> Self {
        DlError::Other(e)
    }
}
impl From<std::io::Error> for DlError {
    fn from(e: std::io::Error) -> Self {
        DlError::Other(e.into())
    }
}

#[derive(Serialize, Deserialize)]
struct PartState {
    size: u64,
    chunk: u64,
    done: Vec<u64>,
}

fn part_paths(dest: &Path) -> (PathBuf, PathBuf) {
    let mut p = dest.as_os_str().to_owned();
    p.push(".clep-part");
    let part = PathBuf::from(p);
    let mut s = part.as_os_str().to_owned();
    s.push(".json");
    (part, PathBuf::from(s))
}

struct Probe {
    size: Option<u64>,
    ranges: bool,
}

async fn probe(client: &reqwest::Client, url: &str) -> Result<Probe, DlError> {
    let resp = client
        .get(url)
        .header(RANGE, "bytes=0-0")
        .send()
        .await
        .map_err(|e| DlError::Other(e.without_url().into()))?;
    match resp.status() {
        StatusCode::PARTIAL_CONTENT => {
            let total = resp
                .headers()
                .get(CONTENT_RANGE)
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.rsplit('/').next())
                .and_then(|s| s.parse().ok());
            Ok(Probe { size: total, ranges: total.is_some() })
        }
        StatusCode::OK => {
            let len = resp
                .headers()
                .get(CONTENT_LENGTH)
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.parse().ok());
            Ok(Probe { size: len, ranges: false })
        }
        StatusCode::FORBIDDEN | StatusCode::NOT_FOUND | StatusCode::GONE | StatusCode::UNAUTHORIZED => {
            Err(DlError::LinkExpired)
        }
        s => Err(DlError::Other(anyhow!("server answered HTTP {s}"))),
    }
}

pub struct Job<'a> {
    pub client: &'a reqwest::Client,
    pub url: &'a str,
    pub dest: &'a Path,
    pub streams: usize,
    pub ctl: &'a Control,
    pub job_limit: &'a Limiter,
    pub global_limit: &'a Limiter,
}

/// Download `url` to `dest`. On `Cancelled` or errors, partial data and state
/// are kept so the next call resumes.
pub async fn download(job: Job<'_>) -> Result<(), DlError> {
    if let Some(parent) = job.dest.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    let (part, state_path) = part_paths(job.dest);
    let p = probe(job.client, job.url).await?;

    let Some(size) = p.size.filter(|_| p.ranges) else {
        return single_stream(&job, &part, p.size).await;
    };
    job.ctl.total.store(size, Ordering::Relaxed);

    let chunk = (size / (job.streams.max(1) as u64 * 8)).clamp(MIN_CHUNK, MAX_CHUNK);
    let n_chunks = size.div_ceil(chunk).max(1) as usize;

    let mut state = tokio::fs::read(&state_path)
        .await
        .ok()
        .and_then(|b| serde_json::from_slice::<PartState>(&b).ok())
        .filter(|s| s.size == size && s.done.len() as u64 == size.div_ceil(s.chunk).max(1))
        .filter(|_| part.exists());
    if state.is_none() {
        let _ = tokio::fs::remove_file(&part).await;
    }
    let state = state.take().unwrap_or(PartState { size, chunk, done: vec![0; n_chunks] });
    let chunk = state.chunk;
    let n_chunks = state.done.len();

    {
        let f = tokio::fs::OpenOptions::new().create(true).write(true).truncate(false).open(&part).await?;
        if f.metadata().await?.len() != size {
            f.set_len(size).await?;
        }
    }

    let chunk_len = |i: usize| -> u64 { if i + 1 == n_chunks { size - chunk * i as u64 } else { chunk } };
    let already: u64 = state.done.iter().sum();
    job.ctl.done.store(already, Ordering::Relaxed);

    // Work is a list of segments (absolute byte ranges). Each starts as the
    // unfinished part of one chunk. When the queue runs dry, idle connections
    // split the biggest segment still in progress and take its second half,
    // and a connection that crawls at the end is replaced by a fresh one, so
    // the last megabytes don't trickle in over a single slow connection.
    let segs: Arc<Mutex<Vec<Arc<Seg>>>> = Arc::new(Mutex::new(
        (0..n_chunks)
            .filter(|&i| state.done[i] < chunk_len(i))
            .map(|i| {
                let start = chunk * i as u64 + state.done[i];
                Arc::new(Seg::new(i, start, chunk * i as u64 + chunk_len(i)))
            })
            .collect(),
    ));
    let queue: Mutex<VecDeque<Arc<Seg>>> = Mutex::new(segs.lock().iter().cloned().collect());
    let base_done = state.done.clone();
    let failed: Mutex<Option<DlError>> = Mutex::new(None);
    let stop = AtomicBool::new(false);
    let active = AtomicU64::new(0);

    // Bytes done per chunk, counting only what is contiguous from its start
    // (what can be resumed after a restart).
    let done_now = || -> Vec<u64> {
        let segs = segs.lock();
        let mut out = base_done.clone();
        for i in 0..n_chunks {
            let cs = chunk * i as u64;
            let mut mine: Vec<&Arc<Seg>> = segs.iter().filter(|g| g.chunk == i).collect();
            if mine.is_empty() {
                continue;
            }
            mine.sort_by_key(|g| g.start);
            let mut covered = base_done[i];
            for g in mine {
                if g.start > cs + covered {
                    break;
                }
                let pos = g.pos.load(Ordering::Relaxed);
                covered = covered.max(pos - cs);
                if pos < g.end.load(Ordering::Relaxed) {
                    break;
                }
            }
            out[i] = covered.min(chunk_len(i));
        }
        out
    };
    let save = |done: Vec<u64>| {
        let st = PartState { size, chunk, done };
        let path = state_path.clone();
        async move {
            if let Ok(b) = serde_json::to_vec(&st) {
                let _ = tokio::fs::write(path, b).await;
            }
        }
    };

    // Split the biggest unfinished segment that someone is working on.
    let steal = || -> Option<Arc<Seg>> {
        let mut segs = segs.lock();
        let victim = segs
            .iter()
            .filter(|g| g.busy.load(Ordering::Relaxed))
            .max_by_key(|g| g.remaining())?
            .clone();
        let rem = victim.remaining();
        if rem < 2 * MIN_SPLIT {
            return None;
        }
        let pos = victim.pos.load(Ordering::Relaxed);
        let end = victim.end.load(Ordering::Relaxed);
        let cut = pos + rem / 2;
        victim.end.store(cut, Ordering::Relaxed);
        let seg = Arc::new(Seg::new(victim.chunk, cut, end));
        segs.push(seg.clone());
        Some(seg)
    };

    let worker = || async {
        let mut file = match tokio::fs::OpenOptions::new().write(true).open(&part).await {
            Ok(f) => f,
            Err(e) => {
                failed.lock().get_or_insert(DlError::Other(e.into()));
                stop.store(true, Ordering::Relaxed);
                return;
            }
        };
        loop {
            if stop.load(Ordering::Relaxed) || job.ctl.cancel.load(Ordering::Relaxed) {
                return;
            }
            let next = queue.lock().pop_front();
            let Some(seg) = next.or_else(|| steal()) else { return };
            seg.busy.store(true, Ordering::Relaxed);
            active.fetch_add(1, Ordering::Relaxed);
            let mut attempt = 0;
            let mut swaps = 0;
            loop {
                if seg.remaining() == 0 {
                    break;
                }
                let endgame = queue.lock().is_empty();
                let watch = if swaps >= 12 { 0.0 } else if endgame { 0.25 } else { 0.1 };
                match fetch_range(&job, &mut file, &seg, watch, &active).await {
                    Ok(()) => {
                        if seg.remaining() == 0 {
                            break;
                        }
                    }
                    Err(DlError::Cancelled) => {
                        seg.busy.store(false, Ordering::Relaxed);
                        active.fetch_sub(1, Ordering::Relaxed);
                        return;
                    }
                    Err(DlError::LinkExpired) => {
                        failed.lock().get_or_insert(DlError::LinkExpired);
                        stop.store(true, Ordering::Relaxed);
                        seg.busy.store(false, Ordering::Relaxed);
                        active.fetch_sub(1, Ordering::Relaxed);
                        return;
                    }
                    // Too slow at the end: drop this connection, open a new one.
                    Err(DlError::Slow) => swaps += 1,
                    Err(e) => {
                        attempt += 1;
                        if attempt >= RETRIES {
                            failed.lock().get_or_insert(e);
                            stop.store(true, Ordering::Relaxed);
                            seg.busy.store(false, Ordering::Relaxed);
                            active.fetch_sub(1, Ordering::Relaxed);
                            return;
                        }
                        tokio::time::sleep(Duration::from_millis(500 * 2u64.pow(attempt))).await;
                    }
                }
            }
            seg.busy.store(false, Ordering::Relaxed);
            active.fetch_sub(1, Ordering::Relaxed);
        }
    };

    let workers = futures::future::join_all((0..job.streams.max(1)).map(|_| worker()));
    let saver = async {
        let mut last = (Instant::now(), job.ctl.done.load(Ordering::Relaxed));
        let mut tick = 0u32;
        loop {
            tokio::time::sleep(Duration::from_millis(500)).await;
            let now = job.ctl.done.load(Ordering::Relaxed);
            let dt = last.0.elapsed().as_secs_f64();
            if dt > 0.0 {
                let r = (now.saturating_sub(last.1) as f64 / dt) as u64;
                let prev = job.ctl.rate.load(Ordering::Relaxed);
                job.ctl.rate.store(if prev == 0 { r } else { (prev * 3 + r) / 4 }, Ordering::Relaxed);
            }
            last = (Instant::now(), now);
            tick += 1;
            if tick % 4 == 0 {
                save(done_now()).await;
            }
        }
    };
    tokio::select! {
        _ = workers => {}
        _ = saver => {}
    }
    save(done_now()).await;

    if let Some(e) = failed.lock().take() {
        return Err(e);
    }
    if job.ctl.cancel.load(Ordering::Relaxed) {
        return Err(DlError::Cancelled);
    }
    let complete = segs.lock().iter().all(|g| g.remaining() == 0);
    if !complete {
        return Err(DlError::Other(anyhow!("download stopped before finishing")));
    }
    job.ctl.done.store(size, Ordering::Relaxed);
    finish(&part, &state_path, job.dest).await
}

/// Smallest piece worth splitting off for another connection.
const MIN_SPLIT: u64 = 512 * 1024;

struct Seg {
    chunk: usize,
    start: u64,
    /// Next byte to fetch.
    pos: AtomicU64,
    /// One past the last byte; lowered when another connection takes the tail.
    end: AtomicU64,
    busy: AtomicBool,
}

impl Seg {
    fn new(chunk: usize, start: u64, end: u64) -> Self {
        Self { chunk, start, pos: AtomicU64::new(start), end: AtomicU64::new(end), busy: AtomicBool::new(false) }
    }
    fn remaining(&self) -> u64 {
        self.end.load(Ordering::Relaxed).saturating_sub(self.pos.load(Ordering::Relaxed))
    }
}

/// `watch` = fraction of a fair share below which the connection is swapped
/// (0 = never).
async fn fetch_range(job: &Job<'_>, file: &mut tokio::fs::File, seg: &Seg, watch: f64, active: &AtomicU64) -> Result<(), DlError> {
    let start = seg.pos.load(Ordering::Relaxed);
    let end = seg.end.load(Ordering::Relaxed);
    if start >= end {
        return Ok(());
    }
    // Ask for the whole rest of the chunk; we stop early if the end moves.
    let resp = job
        .client
        .get(job.url)
        .header(RANGE, format!("bytes={start}-{}", end - 1))
        .send()
        .await
        .map_err(|e| DlError::Other(e.without_url().into()))?;
    match resp.status() {
        StatusCode::PARTIAL_CONTENT => {}
        StatusCode::FORBIDDEN | StatusCode::NOT_FOUND | StatusCode::GONE | StatusCode::UNAUTHORIZED => {
            return Err(DlError::LinkExpired);
        }
        s => return Err(DlError::Other(anyhow!("server answered HTTP {s} for a range request"))),
    }
    file.seek(SeekFrom::Start(start)).await?;
    let mut stream = resp.bytes_stream();
    let mut pos = start;
    let mut window = (Instant::now(), pos);
    loop {
        let next = tokio::time::timeout(Duration::from_secs(20), stream.next()).await;
        let piece = match next {
            Ok(Some(p)) => p,
            Ok(None) => break,
            // Nothing for 20 s: treat the connection as dead.
            Err(_) => return Err(DlError::Other(anyhow!("connection stalled"))),
        };
        if job.ctl.cancel.load(Ordering::Relaxed) {
            file.flush().await?;
            return Err(DlError::Cancelled);
        }
        let piece = piece.map_err(|e| DlError::Other(e.without_url().into()))?;
        let limit = seg.end.load(Ordering::Relaxed);
        if pos >= limit {
            break;
        }
        let take = piece.len().min((limit - pos) as usize);
        job.global_limit.acquire(take).await;
        job.job_limit.acquire(take).await;
        file.write_all(&piece[..take]).await?;
        pos += take as u64;
        seg.pos.store(pos, Ordering::Relaxed);
        job.ctl.done.fetch_add(take as u64, Ordering::Relaxed);
        if pos >= seg.end.load(Ordering::Relaxed) {
            break;
        }
        // At the end of a download, a connection far slower than its share of
        // the total is swapped for a fresh one (the server often throttles
        // individual connections, or one route is congested).
        if watch > 0.0 {
            let dt = window.0.elapsed().as_secs_f64();
            if dt >= 2.5 {
                let rate = (pos - window.1) as f64 / dt;
                let peers = active.load(Ordering::Relaxed).max(1) as f64;
                let total_rate = job.ctl.rate.load(Ordering::Relaxed) as f64;
                let fair = total_rate / peers;
                let limited = job.global_limit.get().is_some() || job.job_limit.get().is_some();
                if !limited && seg.remaining() > 256 * 1024 && rate < (fair * watch).max(48.0 * 1024.0) {
                    file.flush().await?;
                    return Err(DlError::Slow);
                }
                window = (Instant::now(), pos);
            }
        }
    }
    file.flush().await?;
    if pos < seg.end.load(Ordering::Relaxed) {
        return Err(DlError::Other(anyhow!("connection closed early")));
    }
    Ok(())
}

/// Fallback for servers without range support: one stream, restarts from zero.
async fn single_stream(job: &Job<'_>, part: &Path, size: Option<u64>) -> Result<(), DlError> {
    let (_, state_path) = part_paths(job.dest);
    let resp = job.client.get(job.url).send().await.map_err(|e| DlError::Other(e.without_url().into()))?;
    if !resp.status().is_success() {
        if matches!(resp.status(), StatusCode::FORBIDDEN | StatusCode::NOT_FOUND | StatusCode::GONE) {
            return Err(DlError::LinkExpired);
        }
        return Err(DlError::Other(anyhow!("server answered HTTP {}", resp.status())));
    }
    job.ctl.total.store(size.or(resp.content_length()).unwrap_or(0), Ordering::Relaxed);
    job.ctl.done.store(0, Ordering::Relaxed);
    let mut file = tokio::fs::File::create(part).await?;
    let mut stream = resp.bytes_stream();
    while let Some(piece) = stream.next().await {
        if job.ctl.cancel.load(Ordering::Relaxed) {
            return Err(DlError::Cancelled);
        }
        let piece = piece.map_err(|e| DlError::Other(e.without_url().into()))?;
        job.global_limit.acquire(piece.len()).await;
        job.job_limit.acquire(piece.len()).await;
        file.write_all(&piece).await?;
        job.ctl.done.fetch_add(piece.len() as u64, Ordering::Relaxed);
    }
    file.flush().await?;
    drop(file);
    finish(part, &state_path, job.dest).await
}

async fn finish(part: &Path, state_path: &Path, dest: &Path) -> Result<(), DlError> {
    let _ = tokio::fs::remove_file(state_path).await;
    if dest.exists() {
        tokio::fs::remove_file(dest).await.context("could not replace the existing file")?;
    }
    tokio::fs::rename(part, dest).await.context("could not move the finished file into place")?;
    Ok(())
}

/// Remove leftovers of an abandoned download.
pub fn discard_partial(dest: &Path) {
    let (part, state) = part_paths(dest);
    let _ = std::fs::remove_file(part);
    let _ = std::fs::remove_file(state);
}

#[allow(dead_code)]
fn _assert_send() {
    fn is_send<T: Send>(_: T) {}
    let c = reqwest::Client::new();
    let ctl = Control::default();
    let l = Limiter::new(None);
    let p = PathBuf::new();
    is_send(download(Job { client: &c, url: "", dest: &p, streams: 1, ctl: &ctl, job_limit: &l, global_limit: &l }));
}

pub fn sanity(streams: u32) -> anyhow::Result<usize> {
    if streams == 0 || streams > 64 {
        bail!("streams must be between 1 and 64");
    }
    Ok(streams as usize)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs only with CLEPSIDRA_DL_TEST set to a local server that serves a
    /// file with range support and makes every third connection crawl.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn tail_does_not_crawl() {
        let Ok(url) = std::env::var("CLEPSIDRA_DL_TEST") else { return };
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let dir = std::env::temp_dir().join("clep-dl-test");
        let _ = std::fs::create_dir_all(&dir);
        let dest = dir.join("out.bin");
        let _ = std::fs::remove_file(&dest);
        discard_partial(&dest);
        let ctl = Control::default();
        let (a, b) = (Limiter::new(None), Limiter::new(None));
        let t = Instant::now();
        download(Job { client: &client, url: &url, dest: &dest, streams: 8, ctl: &ctl, job_limit: &a, global_limit: &b }).await.unwrap();
        let secs = t.elapsed().as_secs_f64();
        eprintln!("downloaded in {secs:.1}s");
        assert!(dest.exists());
        assert!(secs < 30.0, "took {secs}s");
    }
}
