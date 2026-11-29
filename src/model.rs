//! Plain data passed between the backend and the UI, plus our persisted state.

use std::collections::HashMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

// ---------------------------------------------------------------- persisted

/// Extra information we keep for each peer-to-peer torrent, keyed by info hash.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct P2pExtra {
    pub added_at: i64,
    pub extract: bool,
    pub delete_archive: bool,
    /// File index -> new path relative to the output folder.
    pub renames: Vec<(usize, String)>,
    /// Post-processing (renames / extraction) already ran.
    pub post_done: bool,
    /// Paused automatically because the seed ratio was reached.
    pub ratio_stopped: bool,
    /// The user resumed it after it finished: keep seeding, ignore the ratio.
    pub ignore_ratio: bool,
    pub limit_down: Option<u64>,
    pub limit_up: Option<u64>,
    pub completed_at: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum JobPhase {
    /// Being sent to Torbox.
    Submitting,
    /// Torbox is downloading it.
    Caching,
    /// Finished on Torbox, waiting for the user's answer (or the countdown).
    Ready,
    /// The user chose "Later".
    Held,
    Downloading,
    Paused,
    Extracting,
    Done,
    Failed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TorboxJob {
    pub uid: u64,
    pub info_hash: String,
    pub name: String,
    /// Final folder the files land in.
    pub save_dir: PathBuf,
    pub magnet: Option<String>,
    pub torbox_id: Option<i64>,
    /// Relative paths to download; `None` = everything.
    pub wanted: Option<Vec<String>>,
    /// Relative path -> new relative path.
    pub renames: HashMap<String, String>,
    pub extract: bool,
    pub delete_archive: bool,
    pub cleanup: bool,
    /// Skip the prompt (it was already cached when added).
    pub auto_start: bool,
    pub phase: JobPhase,
    pub added_at: i64,
    pub total_bytes: u64,
    pub done_bytes: u64,
    /// Files fully downloaded so far (relative paths).
    pub finished_files: Vec<String>,
    pub error: Option<String>,
    pub limit_down: Option<u64>,
    pub completed_at: Option<i64>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Persisted {
    pub extras: HashMap<String, P2pExtra>,
    pub jobs: Vec<TorboxJob>,
    pub next_uid: u64,
}

// -------------------------------------------------------------------- views

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Downloading,
    Waiting,
    Extracting,
    Seeding,
    Done,
    Paused,
    Error,
}

impl Kind {
    pub fn code(self) -> &'static str {
        match self {
            Kind::Downloading => "dl",
            Kind::Waiting => "wait",
            Kind::Extracting => "ext",
            Kind::Seeding => "seed",
            Kind::Done => "done",
            Kind::Paused => "paused",
            Kind::Error => "err",
        }
    }
}

#[derive(Debug, Clone)]
pub struct ItemView {
    /// "p:<infohash>" for peer-to-peer, "t:<uid>" for Torbox jobs.
    pub key: String,
    pub name: String,
    pub size: u64,
    pub progress: f32,
    /// Shown instead of a percentage when set (e.g. "TB 63%").
    pub progress_label: Option<String>,
    pub kind: Kind,
    pub status: String,
    pub down: u64,
    pub up: u64,
    pub eta: Option<u64>,
    pub seeds: Option<u32>,
    pub peers: Option<u32>,
    pub ratio: Option<f64>,
    pub torbox: bool,
    pub extract: bool,
    pub save_dir: String,
    pub spark: Vec<f32>,
    pub info_hash: String,
    pub added_at: i64,
    pub downloaded: u64,
    pub uploaded: u64,
}

#[derive(Debug, Clone, Default)]
pub struct Snapshot {
    pub items: Vec<ItemView>,
    pub down: u64,
    pub up: u64,
    pub dht_nodes: usize,
    pub port: Option<u16>,
    pub engine_error: Option<String>,
    pub free_space: Option<u64>,
    pub torbox: TorboxStatus,
    pub hist_down: Vec<f32>,
    pub hist_up: Vec<f32>,
    pub alt: bool,
    pub limit_text: (String, String),
}

#[derive(Debug, Clone, Default)]
pub struct TorboxStatus {
    pub configured: bool,
    pub connected: bool,
    pub active: usize,
    pub error: Option<String>,
}

#[derive(Debug, Clone)]
pub struct FileView {
    pub index: usize,
    pub path: String,
    pub size: u64,
    pub progress: f32,
    pub wanted: bool,
}

#[derive(Debug, Clone)]
pub struct PeerView {
    pub addr: String,
    pub client: String,
    pub kind: String,
    pub fetched: u64,
    pub uploaded: u64,
}

#[derive(Debug, Clone, Default)]
pub struct Details {
    pub key: String,
    pub stats: Vec<(String, String)>,
    pub files: Vec<FileView>,
    pub peers: Vec<PeerView>,
    pub trackers: Vec<(String, String)>,
    /// (weight, fill) per file, for the progress strip.
    pub segments: Vec<(f32, f32)>,
    pub hist_down: Vec<f32>,
    pub hist_up: Vec<f32>,
    pub limit_down: Option<u64>,
    pub limit_up: Option<u64>,
    pub can_edit_files: bool,
}

// ------------------------------------------------------------------ add flow

#[derive(Debug, Clone, PartialEq)]
pub enum CacheState {
    Unknown,
    NoKey,
    Checking,
    Cached,
    NotCached,
    Error(String),
}

#[derive(Debug, Clone)]
pub struct PreviewFile {
    pub index: Option<usize>,
    pub path: String,
    pub size: u64,
}

#[derive(Debug, Clone)]
pub struct Preview {
    pub token: u64,
    pub from_magnet: bool,
    pub info_hash: Option<String>,
    pub name: String,
    pub files: Vec<PreviewFile>,
    pub has_metadata: bool,
    pub resolving: bool,
    pub meta_error: Option<String>,
    pub cache: CacheState,
}

#[derive(Debug, Clone)]
pub struct AddFile {
    pub index: Option<usize>,
    pub path: String,
    pub size: u64,
    pub wanted: bool,
    pub rename: Option<String>,
}

#[derive(Debug, Clone)]
pub struct AddRequest {
    pub token: u64,
    pub name: String,
    pub save_dir: PathBuf,
    pub files: Vec<AddFile>,
    pub use_torbox: bool,
    pub cleanup: bool,
    pub start_now: bool,
    pub extract: bool,
    pub delete_archive: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastKind {
    Video,
    Audio,
    File,
    Browser,
    Torrent,
    Checking,
    Failed,
    Nothing,
    Done,
    /// A browser extension asks to connect.
    Pair,
}

impl ToastKind {
    /// Accent used by the UI: ok / info / text / mute / err / warn
    pub fn accent(self) -> &'static str {
        match self {
            ToastKind::Video | ToastKind::Audio | ToastKind::File | ToastKind::Done => "ok",
            ToastKind::Browser => "info",
            ToastKind::Torrent | ToastKind::Pair => "text",
            ToastKind::Checking => "mute",
            ToastKind::Failed => "err",
            ToastKind::Nothing => "warn",
        }
    }
}

/// An on-screen notification (bottom-right, above other windows).
#[derive(Debug, Clone)]
pub struct Toast {
    pub id: u64,
    pub kind: ToastKind,
    /// Afluente item it refers to
    pub item: Option<u64>,
    pub cap: String,
    pub title: String,
    pub body: String,
    pub thumb: String,
    pub primary: String,
    pub secondary: Option<String>,
}

/// Things the backend asks the UI to do.
#[derive(Debug, Clone)]
pub enum UiEvent {
    Preview(Preview),
    PromptReady { uid: u64, name: String, size: u64, dest: String, countdown: u32 },
    ShowWindow,
    Notice(String),
    Toast(Toast),
    CloseToast(u64),
    /// Open Ready to start with this item selected.
    ShowInbox(u64),
    /// Nascente finished a search.
    SearchDone,
    /// Look inside finished for this version key.
    LookInside(String),
}
