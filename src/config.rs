//! User settings. Stored as TOML in the per-user config folder
//! (`%APPDATA%\Hellcath\Clepsidra\config\settings.toml` on Windows).
//! The Torbox API key is NOT stored here; see `secrets.rs`.

use std::path::{Path, PathBuf};

use anyhow::Context;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Config {
    /// Where new downloads go by default.
    pub download_dir: PathBuf,
    /// Optional folder scanned for new .torrent files.
    pub watch_dir: Option<PathBuf>,

    /// Global limits in MB/s. 0 = unlimited.
    pub limit_down_mbs: f64,
    pub limit_up_mbs: f64,
    /// Alternative ("alt speed") limits in MB/s. 0 = unlimited.
    pub alt_down_mbs: f64,
    pub alt_up_mbs: f64,
    pub alt_enabled: bool,

    /// Stop seeding when uploaded / size reaches this. 0 = seed forever.
    pub seed_ratio: f64,

    /// Pre-selected answer for "Download this with Torbox?".
    pub torbox_default_yes: bool,
    /// Seconds before a finished Torbox job starts downloading on its own.
    pub torbox_countdown_secs: u32,
    /// Parallel HTTP connections per file for Torbox downloads.
    pub torbox_streams: u32,
    /// Delete the torrent from Torbox once its files are on this PC.
    pub torbox_cleanup: bool,

    pub handle_magnets: bool,
    pub handle_torrent_files: bool,
    pub close_to_tray: bool,
    pub tray_speed: bool,
    pub start_with_windows: bool,

    /// "dark" or "light".
    pub theme: String,
    /// "auto" (follow Windows), "en", "pt" or "es".
    pub language: String,

    /// TCP/uTP listen port for incoming peers.
    pub listen_port: u16,
    pub upnp: bool,

    // ---- Afluente
    /// Take over downloads clicked in the browser (needs the extension).
    pub browser_takeover: bool,
    /// Files smaller than this stay in the browser.
    pub browser_min_mb: f64,
    /// Browser downloads wait in Ready to start instead of starting.
    pub browser_wait: bool,
    /// Sites where the browser keeps its downloads.
    pub browser_excluded: Vec<String>,
    /// Watch copied links. Copied links always wait in Ready to start.
    pub clipboard_watch: bool,
    pub notify_found: bool,
    pub notify_failed: bool,
    /// Connections per file for web downloads.
    pub web_streams: u32,
    pub media_dir: PathBuf,
    /// Highest video height by default (0 = best available).
    pub media_max_height: u32,
    /// "mp4" or "mkv" / "webm"
    pub media_container: String,
    /// "mp3", "m4a", "opus", "flac"
    pub media_audio_format: String,
    /// Subtitle languages to fetch ("en,pt").
    pub media_subs: String,
    /// Optional self-hosted cobalt server; its key lives in the credential store.
    pub cobalt_url: String,

    // ---- Nascente
    /// Hours between waiting-list checks.
    pub nascente_every_hours: u32,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            download_dir: default_download_dir(),
            watch_dir: None,
            limit_down_mbs: 0.0,
            limit_up_mbs: 0.0,
            alt_down_mbs: 8.0,
            alt_up_mbs: 1.0,
            alt_enabled: false,
            seed_ratio: 2.0,
            torbox_default_yes: true,
            torbox_countdown_secs: 10,
            torbox_streams: 16,
            torbox_cleanup: true,
            handle_magnets: true,
            handle_torrent_files: true,
            close_to_tray: true,
            tray_speed: true,
            start_with_windows: false,
            theme: "dark".into(),
            language: "auto".into(),
            listen_port: 51413,
            upnp: true,
            browser_takeover: true,
            browser_min_mb: 1.0,
            browser_wait: false,
            browser_excluded: vec![],
            clipboard_watch: true,
            notify_found: true,
            notify_failed: true,
            web_streams: 16,
            media_dir: default_media_dir(),
            media_max_height: 1080,
            media_container: "mp4".into(),
            media_audio_format: "mp3".into(),
            media_subs: String::new(),
            cobalt_url: String::new(),
            nascente_every_hours: 6,
        }
    }
}

fn default_download_dir() -> PathBuf {
    directories::UserDirs::new()
        .and_then(|u| u.download_dir().map(Path::to_path_buf))
        .or_else(|| directories::BaseDirs::new().map(|b| b.home_dir().join("Downloads")))
        .unwrap_or_else(|| PathBuf::from("Downloads"))
}

fn default_media_dir() -> PathBuf {
    directories::UserDirs::new()
        .and_then(|u| u.video_dir().map(Path::to_path_buf))
        .unwrap_or_else(default_download_dir)
}

pub struct Paths {
    pub config_file: PathBuf,
    /// librqbit session persistence + fastresume
    pub session_dir: PathBuf,
    /// Our own state (Torbox jobs, per-torrent extras)
    pub state_file: PathBuf,
    pub log_dir: PathBuf,
    /// yt-dlp, FFmpeg
    pub tools_dir: PathBuf,
    pub nascente_file: PathBuf,
    pub afluente_file: PathBuf,
}

impl Paths {
    pub fn resolve() -> anyhow::Result<Self> {
        let dirs = directories::ProjectDirs::from("app", "Hellcath", "Clepsidra")
            .context("could not determine the user data folder")?;
        let cfg = dirs.config_dir().to_path_buf();
        let data = dirs.data_local_dir().to_path_buf();
        std::fs::create_dir_all(&cfg)?;
        std::fs::create_dir_all(&data)?;
        Ok(Self {
            config_file: cfg.join("settings.toml"),
            session_dir: data.join("session"),
            state_file: data.join("state.json"),
            log_dir: data.join("logs"),
            tools_dir: data.join("tools"),
            nascente_file: data.join("nascente.json"),
            afluente_file: data.join("afluente.json"),
        })
    }
}

impl Config {
    pub fn load(path: &Path) -> Self {
        match std::fs::read_to_string(path) {
            Ok(s) => toml::from_str(&s).unwrap_or_else(|e| {
                tracing::warn!("settings.toml is invalid ({e}); using defaults");
                Self::default()
            }),
            Err(_) => Self::default(),
        }
    }

    pub fn save(&self, path: &Path) -> anyhow::Result<()> {
        let s = toml::to_string_pretty(self)?;
        let tmp = path.with_extension("toml.tmp");
        std::fs::write(&tmp, s)?;
        std::fs::rename(tmp, path)?;
        Ok(())
    }

    /// The limits currently in force, in bytes per second (None = unlimited).
    pub fn effective_limits(&self) -> (Option<u64>, Option<u64>) {
        let (d, u) = if self.alt_enabled {
            (self.alt_down_mbs, self.alt_up_mbs)
        } else {
            (self.limit_down_mbs, self.limit_up_mbs)
        };
        (mbs_to_bps(d), mbs_to_bps(u))
    }
}

pub fn mbs_to_bps(v: f64) -> Option<u64> {
    if v > 0.0 { Some((v * 1_000_000.0) as u64) } else { None }
}
