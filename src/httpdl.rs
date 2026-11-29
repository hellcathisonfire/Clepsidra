//! Segmented, resumable HTTP downloader used for Torbox files.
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
}

#[derive(Debug)]
pub enum DlError {
    Cancelled,
    /// The signed link stopped working; ask Torbox for a new one and retry.
    LinkExpired,
    Other(anyhow::Error),
}

impl std::fmt::Display for DlError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DlError::Cancelled => f.write_str("cancelled"),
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

    let queue: Mutex<VecDeque<usize>> =
        Mutex::new((0..n_chunks).filter(|&i| state.done[i] < chunk_len(i)).collect());
    let done = Arc::new(Mutex::new(state.done));
    let failed: Mutex<Option<DlError>> = Mutex::new(None);
    let stop = AtomicBool::new(false);

    let save = |done: &Mutex<Vec<u64>>| {
        let st = PartState { size, chunk, done: done.lock().clone() };
        let path = state_path.clone();
        async move {
            if let Ok(b) = serde_json::to_vec(&st) {
                let _ = tokio::fs::write(path, b).await;
            }
        }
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
            let Some(i) = queue.lock().pop_front() else { return };
            let mut attempt = 0;
            loop {
                let start = chunk * i as u64 + done.lock()[i];
                let end = chunk * i as u64 + chunk_len(i) - 1;
                if start > end {
                    break;
                }
                match fetch_range(&job, &mut file, start, end, i, &done).await {
                    Ok(()) => break,
                    Err(DlError::Cancelled) => return,
                    Err(DlError::LinkExpired) => {
                        failed.lock().get_or_insert(DlError::LinkExpired);
                        stop.store(true, Ordering::Relaxed);
                        return;
                    }
                    Err(e) => {
                        attempt += 1;
                        if attempt >= RETRIES {
                            failed.lock().get_or_insert(e);
                            stop.store(true, Ordering::Relaxed);
                            return;
                        }
                        tokio::time::sleep(Duration::from_millis(500 * 2u64.pow(attempt))).await;
                    }
                }
            }
        }
    };

    let workers = futures::future::join_all((0..job.streams.max(1)).map(|_| worker()));
    let saver = async {
        loop {
            tokio::time::sleep(Duration::from_secs(2)).await;
            save(&done).await;
        }
    };
    tokio::select! {
        _ = workers => {}
        _ = saver => {}
    }
    save(&done).await;

    if let Some(e) = failed.lock().take() {
        return Err(e);
    }
    if job.ctl.cancel.load(Ordering::Relaxed) {
        return Err(DlError::Cancelled);
    }
    let complete = {
        let d = done.lock();
        (0..n_chunks).all(|i| d[i] >= chunk_len(i))
    };
    if !complete {
        return Err(DlError::Other(anyhow!("download stopped before finishing")));
    }
    finish(&part, &state_path, job.dest).await
}

async fn fetch_range(
    job: &Job<'_>,
    file: &mut tokio::fs::File,
    start: u64,
    end: u64,
    idx: usize,
    done: &Mutex<Vec<u64>>,
) -> Result<(), DlError> {
    let resp = job
        .client
        .get(job.url)
        .header(RANGE, format!("bytes={start}-{end}"))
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
    while let Some(piece) = stream.next().await {
        if job.ctl.cancel.load(Ordering::Relaxed) {
            file.flush().await?;
            return Err(DlError::Cancelled);
        }
        let piece = piece.map_err(|e| DlError::Other(e.without_url().into()))?;
        let take = piece.len().min((end + 1 - pos) as usize);
        job.global_limit.acquire(take).await;
        job.job_limit.acquire(take).await;
        file.write_all(&piece[..take]).await?;
        pos += take as u64;
        done.lock()[idx] += take as u64;
        job.ctl.done.fetch_add(take as u64, Ordering::Relaxed);
        if pos > end {
            break;
        }
    }
    file.flush().await?;
    if pos <= end {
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
