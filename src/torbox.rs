//! Minimal Torbox API client (https://api.torbox.app/v1/api).
//!
//! Every response is wrapped as `{ success, error, detail, data }`. Field names
//! inside `data` are read defensively, since Torbox adds fields over time.

use std::time::Duration;

use anyhow::{Context, anyhow, bail};
use serde_json::Value;

const BASE: &str = "https://api.torbox.app/v1/api";

#[derive(Clone)]
pub struct Torbox {
    http: reqwest::Client,
    key: String,
}

#[derive(Debug, Clone)]
pub struct CachedFile {
    /// Path inside the torrent, `/`-separated, usually including the top folder.
    pub name: String,
    pub size: u64,
}

#[derive(Debug, Clone)]
pub struct CachedInfo {
    pub name: String,
    pub size: u64,
    pub files: Vec<CachedFile>,
}

#[derive(Debug, Clone)]
pub struct TbFile {
    pub id: i64,
    /// Full path inside the torrent (`Top/sub/file.ext`).
    pub name: String,
    pub short_name: String,
    pub size: u64,
}

#[derive(Debug, Clone)]
pub struct TbTorrent {
    pub id: i64,
    pub hash: String,
    pub name: String,
    pub size: u64,
    /// 0.0 ..= 1.0
    pub progress: f64,
    pub state: String,
    pub finished: bool,
    pub present: bool,
    pub download_speed: u64,
    pub eta_secs: i64,
    pub files: Vec<TbFile>,
}

impl TbTorrent {
    /// Ready to be fetched over HTTP.
    pub fn is_ready(&self) -> bool {
        self.present || self.finished || matches!(self.state.as_str(), "cached" | "completed" | "uploading")
    }
    pub fn is_failed(&self) -> bool {
        let s = self.state.to_ascii_lowercase();
        s.contains("error") || s.contains("failed")
    }
}

#[derive(Debug, Clone)]
pub struct Created {
    pub torrent_id: Option<i64>,
    pub queued_id: Option<i64>,
    pub hash: Option<String>,
}

pub enum Source<'a> {
    Magnet(&'a str),
    File { name: &'a str, bytes: Vec<u8> },
}

#[derive(Debug, Clone)]
pub struct Account {
    pub email: String,
    pub plan: i64,
}

fn as_u64(v: &Value) -> u64 {
    v.as_u64()
        .or_else(|| v.as_f64().map(|f| f as u64))
        .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
        .unwrap_or(0)
}
fn as_i64(v: &Value) -> Option<i64> {
    v.as_i64().or_else(|| v.as_str().and_then(|s| s.parse().ok()))
}
fn as_str(v: &Value) -> String {
    v.as_str().map(str::to_owned).unwrap_or_default()
}

impl Torbox {
    pub fn new(key: impl Into<String>) -> anyhow::Result<Self> {
        let http = reqwest::Client::builder()
            .user_agent(concat!("Clepsidra/", env!("CARGO_PKG_VERSION")))
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(60))
            .build()?;
        Ok(Self { http, key: key.into() })
    }

    pub fn key(&self) -> &str {
        &self.key
    }

    async fn unwrap(resp: reqwest::Response) -> anyhow::Result<Value> {
        let status = resp.status();
        let body: Value = resp
            .json()
            .await
            .map_err(|e| e.without_url())
            .with_context(|| format!("Torbox answered HTTP {status} without JSON"))?;
        if body.get("success").and_then(Value::as_bool) == Some(true) {
            Ok(body.get("data").cloned().unwrap_or(Value::Null))
        } else {
            let detail = body
                .get("detail")
                .and_then(Value::as_str)
                .or_else(|| body.get("error").and_then(Value::as_str))
                .unwrap_or("unknown error");
            bail!("Torbox: {detail}")
        }
    }

    async fn get(&self, path: &str, query: &[(&str, String)]) -> anyhow::Result<Value> {
        let resp = self
            .http
            .get(format!("{BASE}{path}"))
            .bearer_auth(&self.key)
            .query(query)
            .send()
            .await
            .map_err(|e| e.without_url())
            .context("could not reach Torbox")?;
        Self::unwrap(resp).await
    }

    pub async fn account(&self) -> anyhow::Result<Account> {
        let d = self.get("/user/me", &[]).await?;
        Ok(Account {
            email: as_str(&d["email"]),
            plan: as_i64(&d["plan"]).unwrap_or(0),
        })
    }

    /// Which of these hashes Torbox already has (up to 100 per call).
    pub async fn cached_set(&self, hashes: &[String]) -> anyhow::Result<std::collections::HashSet<String>> {
        let mut out = std::collections::HashSet::new();
        for chunk in hashes.chunks(100) {
            let joined = chunk.iter().map(|h| h.to_ascii_lowercase()).collect::<Vec<_>>().join(",");
            let d = self.get("/torrents/checkcached", &[("hash", joined), ("format", "list".into())]).await?;
            let hash_of = |v: &Value| v["hash"].as_str().map(|h| h.to_ascii_lowercase());
            match &d {
                Value::Array(a) => out.extend(a.iter().filter_map(hash_of)),
                Value::Object(m) => {
                    for (k, v) in m {
                        match hash_of(v) {
                            Some(h) => out.insert(h),
                            None if v.is_object() => out.insert(k.to_ascii_lowercase()),
                            None => false,
                        };
                    }
                }
                _ => {}
            }
        }
        Ok(out)
    }

    /// `None` means not cached.
    pub async fn check_cached(&self, info_hash: &str) -> anyhow::Result<Option<CachedInfo>> {
        let hash = info_hash.to_ascii_lowercase();
        let d = self
            .get(
                "/torrents/checkcached",
                &[
                    ("hash", hash.clone()),
                    ("format", "object".into()),
                    ("list_files", "true".into()),
                ],
            )
            .await?;
        let entry = match &d {
            Value::Object(map) => map
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(&hash))
                .map(|(_, v)| v.clone())
                .or_else(|| map.values().next().cloned()),
            Value::Array(arr) => arr.first().cloned(),
            _ => None,
        };
        let Some(e) = entry.filter(|e| !e.is_null()) else {
            return Ok(None);
        };
        let files = e["files"]
            .as_array()
            .map(|a| {
                a.iter()
                    .map(|f| CachedFile { name: as_str(&f["name"]), size: as_u64(&f["size"]) })
                    .collect()
            })
            .unwrap_or_default();
        Ok(Some(CachedInfo { name: as_str(&e["name"]), size: as_u64(&e["size"]), files }))
    }

    pub async fn create(&self, source: Source<'_>, name: Option<&str>) -> anyhow::Result<Created> {
        let mut form = reqwest::multipart::Form::new()
            .text("seed", "1")
            .text("allow_zip", "false");
        if let Some(n) = name {
            form = form.text("name", n.to_owned());
        }
        form = match source {
            Source::Magnet(m) => form.text("magnet", m.to_owned()),
            Source::File { name, bytes } => form.part(
                "file",
                reqwest::multipart::Part::bytes(bytes)
                    .file_name(name.to_owned())
                    .mime_str("application/x-bittorrent")?,
            ),
        };
        let resp = self
            .http
            .post(format!("{BASE}/torrents/createtorrent"))
            .bearer_auth(&self.key)
            .multipart(form)
            .send()
            .await
            .map_err(|e| e.without_url())
            .context("could not reach Torbox")?;
        let d = Self::unwrap(resp).await?;
        Ok(Created {
            torrent_id: as_i64(&d["torrent_id"]),
            queued_id: as_i64(&d["queued_id"]),
            hash: d["hash"].as_str().map(str::to_owned),
        })
    }

    fn parse_torrent(v: &Value) -> Option<TbTorrent> {
        let id = as_i64(&v["id"])?;
        let files = v["files"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|f| {
                        Some(TbFile {
                            id: as_i64(&f["id"])?,
                            name: as_str(&f["name"]),
                            short_name: as_str(&f["short_name"]),
                            size: as_u64(&f["size"]),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        Some(TbTorrent {
            id,
            hash: as_str(&v["hash"]),
            name: as_str(&v["name"]),
            size: as_u64(&v["size"]),
            progress: v["progress"].as_f64().unwrap_or(0.0),
            state: as_str(&v["download_state"]),
            finished: v["download_finished"].as_bool().unwrap_or(false),
            present: v["download_present"].as_bool().unwrap_or(false),
            download_speed: as_u64(&v["download_speed"]),
            eta_secs: as_i64(&v["eta"]).unwrap_or(0),
            files,
        })
    }

    pub async fn torrent(&self, id: i64) -> anyhow::Result<TbTorrent> {
        let d = self
            .get("/torrents/mylist", &[("id", id.to_string()), ("bypass_cache", "true".into())])
            .await?;
        let v = if d.is_array() { d[0].clone() } else { d };
        Self::parse_torrent(&v).ok_or_else(|| anyhow!("Torbox no longer lists this torrent"))
    }

    pub async fn list(&self) -> anyhow::Result<Vec<TbTorrent>> {
        let d = self.get("/torrents/mylist", &[("bypass_cache", "true".into())]).await?;
        Ok(d.as_array().map(|a| a.iter().filter_map(Self::parse_torrent).collect()).unwrap_or_default())
    }

    pub async fn find_by_hash(&self, info_hash: &str) -> anyhow::Result<Option<TbTorrent>> {
        Ok(self.list().await?.into_iter().find(|t| t.hash.eq_ignore_ascii_case(info_hash)))
    }

    pub async fn download_link(&self, torrent_id: i64, file_id: i64) -> anyhow::Result<String> {
        let d = self
            .get(
                "/torrents/requestdl",
                &[
                    ("token", self.key.clone()),
                    ("torrent_id", torrent_id.to_string()),
                    ("file_id", file_id.to_string()),
                    ("zip_link", "false".into()),
                ],
            )
            .await?;
        d.as_str().map(str::to_owned).ok_or_else(|| anyhow!("Torbox returned no download link"))
    }

    pub async fn delete(&self, torrent_id: i64) -> anyhow::Result<()> {
        let resp = self
            .http
            .post(format!("{BASE}/torrents/controltorrent"))
            .bearer_auth(&self.key)
            .json(&serde_json::json!({ "torrent_id": torrent_id, "operation": "delete" }))
            .send()
            .await
            .map_err(|e| e.without_url())?;
        Self::unwrap(resp).await.map(|_| ())
    }
}

/// Strip the top folder from a Torbox file path, so it can be compared with a
/// path relative to the torrent root.
pub fn relative_to_root(name: &str) -> String {
    let n = name.replace('\\', "/");
    match n.split_once('/') {
        Some((_, rest)) if !rest.is_empty() => rest.to_owned(),
        _ => n,
    }
}
