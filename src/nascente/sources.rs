//! Where Nascente searches.
//!
//! - Internet Archive: built in, public-domain and freely licensed material.
//! - Torznab: any Jackett / Prowlarr (or other Torznab) address the user adds.
//! - Torbox Search: only when the user has connected Torbox.

use std::time::Duration;

use anyhow::{Context, bail};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SourceKind {
    InternetArchive,
    Torznab { url: String, api_key: String },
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
            SourceKind::TorboxSearch => "Uses your Torbox key · adds ⚡ Instant".into(),
        }
    }
    pub fn builtin(&self) -> bool {
        matches!(self.kind, SourceKind::InternetArchive)
    }
}

pub fn default_sources() -> Vec<SourceDef> {
    vec![
        SourceDef { id: "ia".into(), name: "Internet Archive".into(), kind: SourceKind::InternetArchive, enabled: true },
        SourceDef { id: "torbox".into(), name: "Torbox Search".into(), kind: SourceKind::TorboxSearch, enabled: true },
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

pub async fn search(def: &SourceDef, query: &str, torbox_key: Option<&str>) -> anyhow::Result<Vec<Hit>> {
    match &def.kind {
        SourceKind::InternetArchive => internet_archive(def, query).await,
        SourceKind::Torznab { url, api_key } => torznab(def, url, api_key, query).await,
        SourceKind::TorboxSearch => match torbox_key {
            Some(k) => torbox_search(def, k, query).await,
            None => bail!("Torbox isn't connected"),
        },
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

async fn torbox_search(def: &SourceDef, key: &str, query: &str) -> anyhow::Result<Vec<Hit>> {
    let mut u = url::Url::parse("https://search-api.torbox.app/torrents/search/").unwrap();
    u.path_segments_mut().map_err(|_| anyhow::anyhow!("bad url"))?.pop_if_empty().push(query);
    u.query_pairs_mut().append_pair("metadata", "false").append_pair("check_cache", "true");
    let v: Value = http().get(u).bearer_auth(key).send().await.map_err(|e| e.without_url()).context("Torbox Search didn't answer")?.json().await.map_err(|e| e.without_url())?;
    let list = v["data"]["torrents"].as_array().cloned().unwrap_or_default();
    Ok(list
        .into_iter()
        .filter_map(|t| {
            let hash = t["hash"].as_str()?.to_ascii_lowercase();
            let title = t["raw_title"].as_str().or_else(|| t["title"].as_str())?.to_string();
            let tracker = t["tracker"].as_str().filter(|s| !s.is_empty()).map(str::to_owned);
            Some(Hit {
                title,
                size: as_u64(&t["size"]).unwrap_or(0),
                seeds: as_u64(&t["last_known_seeders"]).map(|v| v as u32),
                peers: as_u64(&t["last_known_peers"]).map(|v| v as u32),
                magnet: t["magnet"].as_str().filter(|m| m.starts_with("magnet:")).map(str::to_owned),
                info_hash: Some(hash),
                site: tracker.unwrap_or_else(|| def.name.clone()),
                source_id: def.id.clone(),
                cached: t["cached"].as_bool(),
                ..Default::default()
            })
        })
        .collect())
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
        let def = SourceDef { id: "t".into(), name: "Jackett".into(), kind: SourceKind::TorboxSearch, enabled: true };
        let h = parse_torznab(xml, &def).unwrap();
        assert_eq!(h.len(), 1);
        assert_eq!(h[0].seeds, Some(87));
        assert_eq!(h[0].site, "Some Indexer");
        assert_eq!(h[0].info_hash.as_deref(), Some("abcdef0123456789abcdef0123456789abcdef01"));
    }
    #[test]
    fn magnet_hashes() {
        assert_eq!(
            hash_from_magnet("magnet:?xt=urn:btih:ABCDEF0123456789ABCDEF0123456789ABCDEF01&dn=x").as_deref(),
            Some("abcdef0123456789abcdef0123456789abcdef01")
        );
    }
}
