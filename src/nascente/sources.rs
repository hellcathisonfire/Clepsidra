//! Where Nascente searches.
//!
//! - Internet Archive: built in, public-domain and freely licensed material.
//! - Torznab: any Jackett / Prowlarr (or other Torznab) address the user adds.
//! (Torbox's separate Search API was retired in 2026; ⚡ Instant still comes
//! from the main Torbox API's cache check, see `Nascente::search`.)

use std::time::Duration;

use anyhow::{Context, bail};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SourceKind {
    InternetArchive,
    Torznab { url: String, api_key: String },
    /// A Stremio stream addon (Torrentio, a personal Debrid Media Manager
    /// addon, Comet…). Searched by IMDb id, found through Cinemeta.
    Stremio { url: String },
    /// Knaben, a public search engine over many trackers (JSON API).
    Knaben,
    /// Retired by Torbox (search-api.torbox.app no longer exists). Kept only so
    /// older saved source lists still load; it is dropped on load.
    TorboxSearch,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SourceDef {
    pub id: String,
    pub name: String,
    #[serde(flatten)]
    pub kind: SourceKind,
    pub enabled: bool,
}

impl SourceDef {
    pub fn describe(&self) -> String {
        match &self.kind {
            SourceKind::InternetArchive => "archive.org · public domain films, music, software".into(),
            SourceKind::Torznab { url, .. } => format!("Torznab · {}", url.split('?').next().unwrap_or(url)),
            SourceKind::TorboxSearch => "Retired by Torbox".into(),
            SourceKind::Stremio { url } => format!("Stremio addon · {}", stremio_base(url).trim_start_matches("https://").split('/').next().unwrap_or(url)),
            SourceKind::Knaben => "knaben.org · searches many public trackers at once".into(),
        }
    }
    pub fn builtin(&self) -> bool {
        matches!(self.kind, SourceKind::InternetArchive | SourceKind::Knaben) || self.id == "torrentio"
    }
}

pub fn default_sources() -> Vec<SourceDef> {
    vec![
        SourceDef { id: "ia".into(), name: "Internet Archive".into(), kind: SourceKind::InternetArchive, enabled: true },
        SourceDef { id: "torrentio".into(), name: "Torrentio".into(), kind: SourceKind::Stremio { url: TORRENTIO.into() }, enabled: true },
        SourceDef { id: "knaben".into(), name: "Knaben".into(), kind: SourceKind::Knaben, enabled: true },
    ]
}

#[derive(Debug, Clone, Default)]
pub struct Hit {
    pub title: String,
    pub size: u64,
    pub seeds: Option<u32>,
    pub peers: Option<u32>,
    pub info_hash: Option<String>,
    pub magnet: Option<String>,
    pub torrent_url: Option<String>,
    pub page_url: Option<String>,
    /// Display name of the site that listed it (an indexer behind Torznab, or the source itself)
    pub site: String,
    pub source_id: String,
    pub cached: Option<bool>,
    /// Always available over HTTP (Internet Archive web seeds)
    pub web_seeded: bool,
    pub media: Option<&'static str>,
}

fn http() -> reqwest::Client {
    reqwest::Client::builder()
        .user_agent(concat!("Clepsidra/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(8))
        .timeout(Duration::from_secs(25))
        .build()
        .unwrap_or_default()
}

pub async fn search(def: &SourceDef, query: &str, _torbox_key: Option<&str>) -> anyhow::Result<Vec<Hit>> {
    match &def.kind {
        SourceKind::InternetArchive => internet_archive(def, query).await,
        SourceKind::Torznab { url, api_key } => torznab(def, url, api_key, query).await,
        SourceKind::TorboxSearch => bail!("Torbox retired this search service"),
        SourceKind::Stremio { url } => stremio(def, url, query).await,
        SourceKind::Knaben => knaben(def, query).await,
    }
}

fn as_u64(v: &Value) -> Option<u64> {
    v.as_u64().or_else(|| v.as_f64().map(|f| f as u64)).or_else(|| v.as_str().and_then(|s| s.parse().ok()))
}

async fn internet_archive(def: &SourceDef, query: &str) -> anyhow::Result<Vec<Hit>> {
    let q = format!("({query}) AND (mediatype:movies OR mediatype:audio OR mediatype:software)");
    let resp: Value = http()
        .get("https://archive.org/advancedsearch.php")
        .query(&[
            ("q", q.as_str()),
            ("fl[]", "identifier"),
            ("fl[]", "title"),
            ("fl[]", "year"),
            ("fl[]", "item_size"),
            ("fl[]", "downloads"),
            ("fl[]", "mediatype"),
            ("rows", "40"),
            ("sort[]", "downloads desc"),
            ("output", "json"),
        ])
        .send()
        .await
        .map_err(|e| e.without_url())
        .context("Internet Archive didn't answer")?
        .json()
        .await
        .map_err(|e| e.without_url())
        .context("unexpected answer from Internet Archive")?;
    let docs = resp["response"]["docs"].as_array().cloned().unwrap_or_default();
    Ok(docs
        .into_iter()
        .filter_map(|d| {
            let id = d["identifier"].as_str()?.to_string();
            let mut title = match &d["title"] {
                Value::String(s) => s.clone(),
                Value::Array(a) => a.first().and_then(|v| v.as_str()).unwrap_or(&id).to_string(),
                _ => id.clone(),
            };
            if let Some(y) = as_u64(&d["year"]) {
                if !title.contains(&y.to_string()) {
                    title = format!("{title} ({y})");
                }
            }
            Some(Hit {
                title,
                size: as_u64(&d["item_size"]).unwrap_or(0),
                // Served by Internet Archive's own web seeds, so swarm size doesn't matter.
                seeds: None,
                peers: None,
                torrent_url: Some(format!("https://archive.org/download/{id}/{id}_archive.torrent")),
                page_url: Some(format!("https://archive.org/details/{id}")),
                site: def.name.clone(),
                source_id: def.id.clone(),
                web_seeded: true,
                media: match d["mediatype"].as_str() {
                    Some("movies") => Some("video"),
                    Some("audio") => Some("audio"),
                    Some("software") => Some("software"),
                    _ => None,
                },
                ..Default::default()
            })
        })
        .collect())
}

async fn torznab(def: &SourceDef, url: &str, api_key: &str, query: &str) -> anyhow::Result<Vec<Hit>> {
    let mut u = url::Url::parse(url.trim()).context("the Torznab address isn't valid")?;
    if u.path().ends_with('/') && !u.path().ends_with("/api/") {
        let p = format!("{}api", u.path());
        u.set_path(&p);
    }
    {
        let mut qp = u.query_pairs_mut();
        qp.append_pair("t", "search").append_pair("q", query);
        if !api_key.is_empty() && !url.contains("apikey=") {
            qp.append_pair("apikey", api_key);
        }
    }
    let body = http().get(u).send().await.map_err(|e| e.without_url()).context("the Torznab server didn't answer")?.text().await.map_err(|e| e.without_url())?;
    parse_torznab(&body, def)
}

/// Parse a Torznab RSS answer.
pub fn parse_torznab(xml: &str, def: &SourceDef) -> anyhow::Result<Vec<Hit>> {
    use quick_xml::events::Event;
    let mut reader = quick_xml::Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    let mut out = Vec::new();
    let mut cur: Option<Hit> = None;
    let mut tag = String::new();
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => {
                let name = String::from_utf8_lossy(e.name().as_ref()).to_string();
                if name == "item" {
                    cur = Some(Hit { site: def.name.clone(), source_id: def.id.clone(), ..Default::default() });
                }
                tag = name;
            }
            Ok(Event::Empty(e)) => {
                let name = String::from_utf8_lossy(e.name().as_ref()).to_string();
                if let Some(h) = cur.as_mut() {
                    let attr = |k: &str| {
                        e.attributes()
                            .flatten()
                            .find(|a| a.key.as_ref() == k.as_bytes())
                            .map(|a| String::from_utf8_lossy(&a.value).to_string())
                    };
                    if name == "enclosure" {
                        if let Some(u) = attr("url") {
                            if u.starts_with("magnet:") {
                                h.magnet = Some(u);
                            } else {
                                h.torrent_url.get_or_insert(u);
                            }
                        }
                        if h.size == 0 {
                            h.size = attr("length").and_then(|v| v.parse().ok()).unwrap_or(0);
                        }
                    } else if name.ends_with(":attr") || name == "attr" {
                        let (k, v) = (attr("name").unwrap_or_default(), attr("value").unwrap_or_default());
                        match k.as_str() {
                            "seeders" => h.seeds = v.parse().ok(),
                            "peers" => h.peers = v.parse().ok(),
                            "infohash" => h.info_hash = Some(v.to_ascii_lowercase()),
                            "magneturl" => h.magnet = Some(v),
                            "size" if h.size == 0 => h.size = v.parse().unwrap_or(0),
                            _ => {}
                        }
                    }
                }
            }
            Ok(Event::Text(t)) => {
                if let Some(h) = cur.as_mut() {
                    let text = t.unescape().map(|c| c.to_string()).unwrap_or_default();
                    match tag.as_str() {
                        "title" => h.title = text,
                        "size" => h.size = text.parse().unwrap_or(h.size),
                        "link" if text.starts_with("magnet:") => h.magnet = Some(text),
                        "link" => {
                            h.torrent_url.get_or_insert(text);
                        }
                        "comments" => h.page_url = Some(text),
                        "jackettindexer" | "prowlarrindexer" | "indexer" if !text.is_empty() => h.site = text,
                        _ => {}
                    }
                }
            }
            Ok(Event::End(e)) => {
                if e.name().as_ref() == b"item" {
                    if let Some(mut h) = cur.take() {
                        if h.info_hash.is_none() {
                            h.info_hash = h.magnet.as_deref().and_then(hash_from_magnet);
                        }
                        if !h.title.is_empty() {
                            out.push(h);
                        }
                    }
                }
                tag.clear();
            }
            Ok(Event::Eof) => break,
            Err(e) => bail!("couldn't read the Torznab answer: {e}"),
            _ => {}
        }
    }
    Ok(out)
}

pub const TORRENTIO: &str = "https://torrentio.strem.fun";

/// An addon address as people copy it (often ending in /manifest.json) → its base.
pub fn stremio_base(url: &str) -> String {
    let u = url.trim().trim_end_matches('/');
    let u = u.strip_suffix("/manifest.json").unwrap_or(u);
    let u = if u.starts_with("stremio://") { format!("https://{}", &u[10..]) } else { u.to_string() };
    u.trim_end_matches('/').to_string()
}

/// Parse "1.45 GB" / "820 MB" into bytes.
fn parse_size(s: &str) -> Option<u64> {
    let mut it = s.split_whitespace();
    let n: f64 = it.next()?.replace(',', ".").parse().ok()?;
    let mul = match it.next()?.to_ascii_uppercase().as_str() {
        "TB" | "TIB" => 1e12,
        "GB" | "GIB" => 1e9,
        "MB" | "MIB" => 1e6,
        "KB" | "KIB" => 1e3,
        _ => return None,
    };
    Some((n * mul) as u64)
}

/// The IMDb ids Cinemeta (Stremio's own catalog) finds for a query.
async fn cinemeta(query: &str) -> anyhow::Result<Vec<(String, &'static str, String, Option<u16>)>> {
    let p = super::parse::parse(query);
    let title = if p.title.is_empty() { query.trim().to_string() } else { p.title.clone() };
    let types: &[&'static str] = if p.season.is_some() || p.episode.is_some() { &["series"] } else { &["movie", "series"] };
    let mut out = Vec::new();
    for ty in types {
        let mut u = url::Url::parse("https://v3-cinemeta.strem.io/catalog/").unwrap();
        u.path_segments_mut().map_err(|_| anyhow::anyhow!("bad url"))?.pop_if_empty().push(ty).push("top").push(&format!("search={title}.json"));
        let v: Value = match http().get(u).send().await.map_err(|e| e.without_url()) {
            Ok(r) => r.json().await.map_err(|e| e.without_url()).unwrap_or(Value::Null),
            Err(_) => continue,
        };
        for m in v["metas"].as_array().cloned().unwrap_or_default().into_iter().take(4) {
            let Some(id) = m["id"].as_str().filter(|i| i.starts_with("tt")).map(str::to_owned) else { continue };
            let name = m["name"].as_str().unwrap_or_default().to_string();
            let year = m["releaseInfo"].as_str().and_then(|y| y.get(..4)).and_then(|y| y.parse().ok()).or_else(|| m["year"].as_u64().map(|y| y as u16));
            if super::parse::title_match(&title, &name) < 0.6 {
                continue;
            }
            if let (Some(a), Some(b)) = (p.year, year) {
                if ty == &"movie" && a != b {
                    continue;
                }
            }
            out.push((id, *ty, name, year));
        }
    }
    Ok(out)
}

async fn stremio(def: &SourceDef, url: &str, query: &str) -> anyhow::Result<Vec<Hit>> {
    let base = stremio_base(url);
    let p = super::parse::parse(query);
    let found = cinemeta(query).await?;
    if found.is_empty() {
        return Ok(vec![]);
    }
    let mut hits = Vec::new();
    for (id, ty, _name, _year) in found.into_iter().take(2) {
        let path = if ty == "series" {
            format!("{base}/stream/series/{id}:{}:{}.json", p.season.unwrap_or(1), p.episode.unwrap_or(1))
        } else {
            format!("{base}/stream/movie/{id}.json")
        };
        let v: Value = http()
            .get(&path)
            .send()
            .await
            .and_then(|r| r.error_for_status())
            .map_err(|e| e.without_url())
            .context("the addon didn't answer")?
            .json()
            .await
            .map_err(|e| e.without_url())?;
        hits.extend(parse_stremio(&v, def));
    }
    Ok(hits)
}

/// Stremio streams → hits. Only torrent streams (with an info hash) are used.
pub fn parse_stremio(v: &Value, def: &SourceDef) -> Vec<Hit> {
    v["streams"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|s| {
            let hash = s["infoHash"].as_str().filter(|h| h.len() == 40)?.to_ascii_lowercase();
            let text = s["title"].as_str().or_else(|| s["description"].as_str()).unwrap_or_default();
            let mut lines = text.lines();
            let title = lines
                .next()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .map(str::to_owned)
                .or_else(|| s["behaviorHints"]["filename"].as_str().map(str::to_owned))?;
            let (mut seeds, mut size, mut site) = (None, 0u64, None);
            for l in text.lines() {
                if let Some(i) = l.find('👤') {
                    seeds = l[i + '👤'.len_utf8()..].split_whitespace().next().and_then(|n| n.parse().ok());
                }
                if let Some(i) = l.find('💾') {
                    let rest: String = l[i + '💾'.len_utf8()..].split('⚙').next().unwrap_or("").trim().to_string();
                    size = parse_size(&rest).unwrap_or(0);
                }
                if let Some(i) = l.find('⚙') {
                    let rest = l[i + '⚙'.len_utf8()..].trim_start_matches('\u{fe0f}').trim();
                    if !rest.is_empty() {
                        site = Some(rest.to_string());
                    }
                }
            }
            if size == 0 {
                size = s["behaviorHints"]["videoSize"].as_u64().unwrap_or(0);
            }
            let dn: String = title.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '.' || *c == '-').collect();
            Some(Hit {
                title,
                size,
                seeds,
                peers: None,
                magnet: Some(format!("magnet:?xt=urn:btih:{hash}&dn={dn}")),
                info_hash: Some(hash),
                site: match site {
                    Some(s) => format!("{} · {s}", def.name),
                    None => def.name.clone(),
                },
                source_id: def.id.clone(),
                ..Default::default()
            })
        })
        .collect()
}

async fn knaben(def: &SourceDef, query: &str) -> anyhow::Result<Vec<Hit>> {
    let body = serde_json::json!({
        "search_type": "100%",
        "search_field": "title",
        "query": query.trim(),
        "order_by": "seeders",
        "order_direction": "desc",
        "from": 0,
        "size": 60,
        "hide_unsafe": true,
        "hide_xxx": true,
    });
    let v: Value = http()
        .post("https://api.knaben.org/v1")
        .json(&body)
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|e| e.without_url())
        .context("Knaben didn't answer")?
        .json()
        .await
        .map_err(|e| e.without_url())?;
    Ok(parse_knaben(&v, def))
}

pub fn parse_knaben(v: &Value, def: &SourceDef) -> Vec<Hit> {
    v["hits"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|h| {
            let title = h["title"].as_str()?.to_string();
            let magnet = h["magnetUrl"].as_str().filter(|m| m.starts_with("magnet:")).map(str::to_owned);
            let hash = h["hash"].as_str().filter(|x| x.len() == 40).map(|x| x.to_ascii_lowercase()).or_else(|| magnet.as_deref().and_then(hash_from_magnet));
            let torrent_url = h["link"].as_str().filter(|l| l.starts_with("http") && l.contains(".torrent")).map(str::to_owned);
            if hash.is_none() && magnet.is_none() && torrent_url.is_none() {
                return None;
            }
            let tracker = h["tracker"].as_str().filter(|t| !t.is_empty());
            Some(Hit {
                title,
                size: as_u64(&h["bytes"]).unwrap_or(0),
                seeds: as_u64(&h["seeders"]).map(|x| x as u32),
                peers: as_u64(&h["peers"]).map(|x| x as u32),
                info_hash: hash,
                magnet,
                torrent_url,
                page_url: h["details"].as_str().map(str::to_owned),
                site: match tracker {
                    Some(t) => format!("{} · {t}", def.name),
                    None => def.name.clone(),
                },
                source_id: def.id.clone(),
                ..Default::default()
            })
        })
        .collect()
}

pub fn hash_from_magnet(m: &str) -> Option<String> {
    let i = m.to_ascii_lowercase().find("xt=urn:btih:")?;
    let rest = &m[i + 12..];
    let h: String = rest.chars().take_while(|c| c.is_ascii_alphanumeric()).collect();
    if h.len() == 40 {
        Some(h.to_ascii_lowercase())
    } else if h.len() == 32 {
        // base32 → hex
        let mut bits = 0u64;
        let mut n = 0;
        let mut out = Vec::new();
        for c in h.to_ascii_uppercase().chars() {
            let v = match c {
                'A'..='Z' => c as u64 - 'A' as u64,
                '2'..='7' => c as u64 - '2' as u64 + 26,
                _ => return None,
            };
            bits = (bits << 5) | v;
            n += 5;
            if n >= 8 {
                n -= 8;
                out.push(((bits >> n) & 0xff) as u8);
            }
        }
        Some(out.iter().map(|b| format!("{b:02x}")).collect())
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn torznab_parses() {
        let xml = r#"<?xml version="1.0"?><rss xmlns:torznab="http://torznab.com/schemas/2015/feed"><channel>
        <item><title>Night.of.the.Living.Dead.1968.1080p</title><size>4400000000</size>
        <link>http://x/dl/1.torrent</link><jackettindexer>Some Indexer</jackettindexer>
        <torznab:attr name="seeders" value="87"/><torznab:attr name="peers" value="90"/>
        <torznab:attr name="infohash" value="ABCDEF0123456789ABCDEF0123456789ABCDEF01"/></item></channel></rss>"#;
        let def = SourceDef { id: "t".into(), name: "Jackett".into(), kind: SourceKind::InternetArchive, enabled: true };
        let h = parse_torznab(xml, &def).unwrap();
        assert_eq!(h.len(), 1);
        assert_eq!(h[0].seeds, Some(87));
        assert_eq!(h[0].site, "Some Indexer");
        assert_eq!(h[0].info_hash.as_deref(), Some("abcdef0123456789abcdef0123456789abcdef01"));
    }
    #[test]
    fn stremio_streams() {
        let v = serde_json::json!({"streams": [
            {"name": "Torrentio\n4k HDR", "title": "Nosferatu.1922.2160p.BluRay.x265-GRP\n👤 11 💾 18.79 GB ⚙️ 1337x\nMulti Audio",
             "infoHash": "ABCDEF0123456789ABCDEF0123456789ABCDEF01", "fileIdx": 0},
            {"name": "x", "title": "http only", "url": "https://example.org/a.mp4"}
        ]});
        let def = SourceDef { id: "torrentio".into(), name: "Torrentio".into(), kind: SourceKind::Stremio { url: TORRENTIO.into() }, enabled: true };
        let h = parse_stremio(&v, &def);
        assert_eq!(h.len(), 1);
        assert_eq!(h[0].seeds, Some(11));
        assert_eq!(h[0].size, 18_790_000_000);
        assert_eq!(h[0].site, "Torrentio · 1337x");
        assert_eq!(h[0].title, "Nosferatu.1922.2160p.BluRay.x265-GRP");
        assert_eq!(stremio_base("https://torrentio.strem.fun/manifest.json"), TORRENTIO);
    }

    #[test]
    fn knaben_hits() {
        let v = serde_json::json!({"hits": [{"title": "Nosferatu 1922", "hash": "ABCDEF0123456789ABCDEF0123456789ABCDEF01", "bytes": 1500000000u64, "seeders": 40, "peers": 5, "tracker": "Nyaa"}]});
        let def = SourceDef { id: "knaben".into(), name: "Knaben".into(), kind: SourceKind::Knaben, enabled: true };
        let h = parse_knaben(&v, &def);
        assert_eq!((h[0].seeds, h[0].site.as_str()), (Some(40), "Knaben · Nyaa"));
    }

    #[test]
    fn magnet_hashes() {
        assert_eq!(
            hash_from_magnet("magnet:?xt=urn:btih:ABCDEF0123456789ABCDEF0123456789ABCDEF01&dn=x").as_deref(),
            Some("abcdef0123456789abcdef0123456789abcdef01")
        );
    }
}
