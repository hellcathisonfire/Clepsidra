//! Thin wrapper around a librqbit `Session`.

use std::collections::HashSet;
use std::net::{Ipv6Addr, SocketAddr};
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, bail};
use bytes::Bytes;
use librqbit::{
    AddTorrent, AddTorrentOptions, AddTorrentResponse, ListenerMode, ListenerOptions, ManagedTorrent, Session,
    SessionOptions, SessionPersistenceConfig, TorrentStatsState, limits::LimitsConfig,
};

pub type Handle = Arc<ManagedTorrent>;

#[derive(Clone)]
pub enum Source {
    Magnet(String),
    File { name: String, bytes: Bytes },
}

#[derive(Debug, Clone)]
pub struct ListedFile {
    pub index: usize,
    /// Relative path inside the torrent, `/`-separated.
    pub path: String,
    pub size: u64,
}

pub struct Listing {
    pub info_hash: String,
    pub name: String,
    pub files: Vec<ListedFile>,
    pub torrent_bytes: Bytes,
    pub seen_peers: Vec<SocketAddr>,
}

/// The engine may fail to start (e.g. no usable network stack). The app still
/// runs then, for Torbox, and every peer-to-peer call reports the error.
pub struct Engine {
    session: Option<Arc<Session>>,
    pub error: Option<String>,
}

fn nz(v: Option<u64>) -> Option<NonZeroU32> {
    v.and_then(|b| NonZeroU32::new(b.min(u32::MAX as u64) as u32))
}

pub fn limits(down: Option<u64>, up: Option<u64>) -> LimitsConfig {
    LimitsConfig { download_bps: nz(down), upload_bps: nz(up) }
}

impl Engine {
    pub async fn start(
        default_dir: PathBuf,
        session_dir: PathBuf,
        port: u16,
        upnp: bool,
        down: Option<u64>,
        up: Option<u64>,
    ) -> Self {
        let _ = std::fs::create_dir_all(&session_dir);
        std::fs::create_dir_all(&default_dir).ok();
        let make = |ipv4_only: bool, port: u16| SessionOptions {
            fastresume: true,
            persistence: Some(SessionPersistenceConfig::Json { folder: Some(session_dir.clone()) }),
            listen: Some(ListenerOptions {
                mode: ListenerMode::TcpAndUtp,
                listen_addr: if ipv4_only {
                    SocketAddr::from((std::net::Ipv4Addr::UNSPECIFIED, port))
                } else {
                    SocketAddr::from((Ipv6Addr::UNSPECIFIED, port))
                },
                enable_upnp_port_forwarding: upnp,
                ipv4_only,
                ..Default::default()
            }),
            ipv4_only,
            ratelimits: limits(down, up),
            peer_limit: Some(200),
            concurrent_init_limit: Some(4),
            client_name_and_version: Some(concat!("Clepsidra ", env!("CARGO_PKG_VERSION")).into()),
            ..Default::default()
        };
        // Dual-stack first; then IPv4 only (IPv6 disabled on this PC); then any free port.
        let attempts = [(false, port), (true, port), (true, 0)];
        let mut last_err = None;
        let mut session = None;
        for (v4, p) in attempts {
            match Session::new_with_opts(default_dir.clone(), make(v4, p)).await {
                Ok(s) => {
                    session = Some(s);
                    break;
                }
                Err(e) => {
                    tracing::warn!("engine start (ipv4_only={v4}, port={p}) failed: {e:#}");
                    last_err = Some(e);
                }
            }
        }
        match session {
            Some(s) => Self { session: Some(s), error: None },
            None => Self {
                session: None,
                error: Some(last_err.map(|e| format!("{e:#}")).unwrap_or_else(|| "engine did not start".into())),
            },
        }
    }

    fn s(&self) -> anyhow::Result<&Arc<Session>> {
        self.session
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("peer-to-peer is unavailable: {}", self.error.as_deref().unwrap_or("unknown error")))
    }

    pub async fn stop(&self) {
        if let Some(s) = &self.session {
            s.stop().await;
        }
    }

    pub fn set_global_limits(&self, down: Option<u64>, up: Option<u64>) {
        if let Some(s) = &self.session {
            s.ratelimits.set_download_bps(nz(down));
            s.ratelimits.set_upload_bps(nz(up));
        }
    }

    /// Resolve the file list without starting the download. For magnets this
    /// asks peers for the metadata, which can take a while.
    pub async fn list(&self, src: &Source) -> anyhow::Result<Listing> {
        // .torrent files are parsed locally: instant, and works without the network.
        if let Source::File { bytes, .. } = src {
            let t = librqbit::torrent_from_bytes(bytes).map_err(|e| anyhow::anyhow!("not a valid .torrent file: {e}"))?;
            let info_hash = t.info_hash.as_string();
            let v = t.info.data.validate().context("the .torrent file is damaged")?;
            let files = v
                .iter_file_details()
                .enumerate()
                .map(|(index, d)| ListedFile { index, path: d.filename.to_vec().join("/"), size: d.len })
                .collect();
            return Ok(Listing {
                info_hash,
                name: v.name().map(|n| n.into_owned()).unwrap_or_else(|| "Untitled".into()),
                files,
                torrent_bytes: bytes.clone(),
                seen_peers: vec![],
            });
        }
        let add = match src {
            Source::Magnet(m) => AddTorrent::from_url(m.clone()),
            Source::File { bytes, .. } => AddTorrent::from_bytes(bytes.clone()),
        };
        let resp = self
            .s()?
            .add_torrent(add, Some(AddTorrentOptions { list_only: true, ..Default::default() }))
            .await?;
        let AddTorrentResponse::ListOnly(l) = resp else { bail!("unexpected response while listing files") };
        let files = l
            .info
            .iter_file_details()
            .enumerate()
            .map(|(index, d)| ListedFile { index, path: d.filename.to_vec().join("/"), size: d.len })
            .collect();
        Ok(Listing {
            info_hash: l.info_hash.as_string(),
            name: l.info.name().map(|n| n.into_owned()).unwrap_or_else(|| "Untitled".into()),
            files,
            torrent_bytes: l.torrent_bytes,
            seen_peers: l.seen_peers,
        })
    }

    pub async fn add(
        &self,
        add: AddTorrent<'_>,
        output_folder: &Path,
        only_files: Option<Vec<usize>>,
        paused: bool,
        trackers: Option<Vec<String>>,
        initial_peers: Option<Vec<SocketAddr>>,
        lim: LimitsConfig,
    ) -> anyhow::Result<Handle> {
        let opts = AddTorrentOptions {
            paused,
            only_files,
            output_folder: Some(output_folder.to_string_lossy().into_owned()),
            overwrite: true,
            trackers,
            initial_peers,
            ratelimits: lim,
            ..Default::default()
        };
        let resp = self.s()?.add_torrent(add, Some(opts)).await?;
        match resp {
            AddTorrentResponse::Added(_, h) | AddTorrentResponse::AlreadyManaged(_, h) => Ok(h),
            AddTorrentResponse::ListOnly(_) => bail!("torrent was only listed"),
        }
    }

    pub fn handles(&self) -> Vec<Handle> {
        match &self.session {
            Some(s) => s.with_torrents(|it| it.map(|(_, h)| h.clone()).collect()),
            None => vec![],
        }
    }

    pub fn by_hash(&self, hash: &str) -> Option<Handle> {
        self.handles().into_iter().find(|h| h.info_hash().as_string().eq_ignore_ascii_case(hash))
    }

    pub async fn pause(&self, h: &Handle) -> anyhow::Result<()> {
        if !h.is_paused() {
            self.s()?.pause(h).await?;
        }
        Ok(())
    }

    pub async fn resume(&self, h: &Handle) -> anyhow::Result<()> {
        if h.is_paused() || matches!(h.stats().state, TorrentStatsState::Error) {
            self.s()?.unpause(h).await?;
        }
        Ok(())
    }

    pub async fn remove(&self, h: &Handle, delete_files: bool) -> anyhow::Result<()> {
        self.s()?.delete(h.id().into(), delete_files).await
    }

    pub async fn set_wanted(&self, h: &Handle, wanted: &HashSet<usize>) -> anyhow::Result<()> {
        self.s()?.update_only_files(h, wanted).await
    }

    /// Per-torrent limits can only be given when a torrent is added, so changing
    /// them re-adds the torrent (fast: fastresume keeps the verified pieces).
    pub async fn readd_with_limits(&self, h: &Handle, down: Option<u64>, up: Option<u64>) -> anyhow::Result<Handle> {
        let bytes = h.with_metadata(|m| m.torrent_bytes.clone()).context("metadata not ready yet")?;
        let only = h.only_files();
        let out = h.output_folder().to_path_buf();
        let paused = h.is_paused();
        let trackers: Vec<String> = h.shared().trackers.iter().map(|u| u.to_string()).collect();
        self.s()?.delete(h.id().into(), false).await?;
        tokio::time::sleep(Duration::from_millis(200)).await;
        self.add(
            AddTorrent::from_bytes(bytes),
            &out,
            only,
            paused,
            (!trackers.is_empty()).then_some(trackers),
            None,
            limits(down, up),
        )
        .await
    }

    pub fn dht_nodes(&self) -> usize {
        self.session.as_ref().and_then(|s| s.get_dht()).map(|d| d.stats().routing_table_size).unwrap_or(0)
    }

    pub fn port(&self) -> Option<u16> {
        let s = self.session.as_ref()?;
        s.announce_port().or_else(|| s.listen_addr().map(|a| a.port()))
    }
}

/// Info hash of a magnet link, lowercase hex.
pub fn magnet_hash(m: &str) -> Option<(String, Option<String>, Vec<String>)> {
    let mg = librqbit::Magnet::parse(m).ok()?;
    let h = mg.as_id20()?.as_string();
    Some((h, mg.name.clone(), mg.trackers.clone()))
}
