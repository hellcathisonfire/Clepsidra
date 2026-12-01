//! The local bridge the browser extension talks to: 127.0.0.1 only, and only
//! answers browser extensions (web pages can't reach it, because every call
//! needs a custom header that pages can't send without a preflight we refuse).
//! Each extension also has to be approved once by the user: it sends a random
//! id of its own, and nothing but a bare "are you there?" is answered until
//! that id is allowed. Other extensions can't read that id.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};

use super::{Origin, classify};
use crate::manager::Manager;

pub const PORT: u16 = 47614;

pub fn spawn(m: Arc<Manager>) {
    let rt = m.rt.clone();
    rt.spawn(async move {
        let listener = match TcpListener::bind(("127.0.0.1", PORT)).await {
            Ok(l) => l,
            Err(e) => {
                tracing::warn!("browser bridge unavailable: {e}");
                return;
            }
        };
        loop {
            let Ok((sock, peer)) = listener.accept().await else { continue };
            if !peer.ip().is_loopback() {
                continue;
            }
            let m = m.clone();
            tokio::spawn(async move {
                let _ = tokio::time::timeout(Duration::from_secs(20), serve(sock, m)).await;
            });
        }
    });
}

fn allowed_origin(o: &str) -> bool {
    o.starts_with("chrome-extension://") || o.starts_with("moz-extension://") || o.starts_with("extension://")
}

async fn serve(sock: TcpStream, m: Arc<Manager>) -> anyhow::Result<()> {
    let mut r = BufReader::new(sock);
    let mut line = String::new();
    r.read_line(&mut line).await?;
    let mut parts = line.split_whitespace();
    let method = parts.next().unwrap_or("").to_string();
    let path = parts.next().unwrap_or("").to_string();
    let mut origin = String::new();
    let mut marker = false;
    let mut client = String::new();
    let mut len = 0usize;
    loop {
        let mut h = String::new();
        if r.read_line(&mut h).await? == 0 || h == "\r\n" || h == "\n" {
            break;
        }
        if let Some((k, v)) = h.split_once(':') {
            let (k, v) = (k.trim().to_ascii_lowercase(), v.trim());
            match k.as_str() {
                "origin" => origin = v.to_string(),
                "x-clepsidra" => marker = v == "1",
                "x-clepsidra-id" => client = v.chars().filter(|c| c.is_ascii_alphanumeric()).take(64).collect(),
                "content-length" => len = v.parse().unwrap_or(0).min(256 * 1024),
                _ => {}
            }
        }
    }
    let mut body = vec![0u8; len];
    if len > 0 {
        r.read_exact(&mut body).await?;
    }
    let mut sock = r.into_inner();

    // A page on the web has an http(s) origin: refuse it. Extensions (or no
    // origin, from a background worker in some browsers) are fine.
    let origin_ok = origin.is_empty() || allowed_origin(&origin);
    let cors = if origin_ok && !origin.is_empty() {
        format!("Access-Control-Allow-Origin: {origin}\r\nAccess-Control-Allow-Headers: content-type, x-clepsidra, x-clepsidra-id\r\nAccess-Control-Allow-Methods: GET, POST\r\nVary: Origin\r\n")
    } else {
        String::new()
    };
    if method == "OPTIONS" {
        let status = if origin_ok { "204 No Content" } else { "403 Forbidden" };
        sock.write_all(format!("HTTP/1.1 {status}\r\n{cors}Content-Length: 0\r\nConnection: close\r\n\r\n").as_bytes()).await?;
        return Ok(());
    }
    let (status, out) = if !origin_ok || !marker {
        ("403 Forbidden", json!({"error": "forbidden"}))
    } else {
        let v: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
        let paired = client.len() >= 16 && m.config().bridge_clients.iter().any(|c| c == &client);
        if paired {
            handle(&m, &method, &path, v).await
        } else if path.starts_with("/v1/ping") || path == "/v1/pair" {
            // Unknown extension: say we're here, ask the user, share nothing else.
            if client.len() >= 16 && path == "/v1/pair" {
                let browser = s(&v, "browser").unwrap_or_else(|| "browser".into());
                m.ask_pairing(&client, &browser);
            }
            ("200 OK", json!({"app": "clepsidra", "paired": false}))
        } else {
            ("401 Unauthorized", json!({"error": "not_paired"}))
        }
    };
    let body = serde_json::to_vec(&out)?;
    sock.write_all(
        format!("HTTP/1.1 {status}\r\n{cors}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).as_bytes(),
    )
    .await?;
    sock.write_all(&body).await?;
    Ok(())
}

fn s(v: &Value, k: &str) -> Option<String> {
    v[k].as_str().map(str::to_owned).filter(|s| !s.is_empty())
}

async fn handle(m: &Arc<Manager>, method: &str, path: &str, v: Value) -> (&'static str, Value) {
    let cfg = m.config();
    let browser = s(&v, "browser").unwrap_or_else(|| "browser".into());
    // Read-only list of every transfer (torrents, Torbox, web), for desktop widgets such as
    // HellDeck. Paired clients only, like everything else here; it changes nothing.
    if method == "GET" && path.starts_with("/v1/transfers") {
        let snap = m.snapshot();
        let items: Vec<Value> = snap
            .items
            .iter()
            .map(|i| {
                json!({
                    "key": i.key,
                    "name": i.name,
                    "size": i.size,
                    "downloaded": i.downloaded,
                    "progress": i.progress,
                    "progress_label": i.progress_label,
                    "state": i.kind.code(),
                    "status": i.status,
                    "down": i.down,
                    "up": i.up,
                    "eta": i.eta,
                    "torbox": i.torbox,
                    "added_at": i.added_at,
                })
            })
            .collect();
        return ("200 OK", json!({"app": "clepsidra", "version": env!("CARGO_PKG_VERSION"), "down": snap.down, "up": snap.up, "items": items}));
    }
    if method == "GET" || path == "/v1/ping" {
        if path.starts_with("/v1/ping") || path.starts_with("/v1/state") {
            if let Some(b) = s(&v, "browser").or_else(|| path.split("browser=").nth(1).map(|b| b.replace("%20", " "))) {
                *m.web.browser_seen.lock() = Some((b, Instant::now()));
            } else {
                *m.web.browser_seen.lock() = Some(("browser".into(), Instant::now()));
            }
            let recent: Vec<Value> = m
                .browser_recent()
                .into_iter()
                .map(|(uid, name, info, p, speed)| {
                    json!({"id": uid, "name": name, "info": info, "progress": p, "speed": speed, "speed_text": if speed > 0 { crate::fmt::speed(speed) } else { String::new() }})
                })
                .collect();
            return (
                "200 OK",
                json!({
                    "app": "clepsidra",
                    "paired": true,
                    "version": env!("CARGO_PKG_VERSION"),
                    "codename": crate::CODENAME,
                    "takeover": cfg.browser_takeover,
                    "min_bytes": (cfg.browser_min_mb * 1_000_000.0) as u64,
                    "excluded": cfg.browser_excluded,
                    "wait": cfg.browser_wait,
                    "recent": recent,
                }),
            );
        }
        return ("404 Not Found", json!({"error": "not found"}));
    }
    *m.web.browser_seen.lock() = Some((browser.clone(), Instant::now()));
    match path {
        "/v1/download" => {
            let Some(url) = s(&v, "url").filter(|u| u.starts_with("http")) else {
                return ("400 Bad Request", json!({"taken": false}));
            };
            if m.web.given_back.lock().remove(&url) {
                return ("200 OK", json!({"taken": false, "reason": "given_back"}));
            }
            let host = classify::host_of(&url).unwrap_or_default();
            let page_host = s(&v, "referrer").and_then(|r| classify::host_of(&r)).unwrap_or_default();
            let excluded = cfg.browser_excluded.iter().any(|e| {
                let e = e.trim().trim_start_matches("www.").to_ascii_lowercase();
                !e.is_empty() && [&host, &page_host].iter().any(|h| *h == &e || h.ends_with(&format!(".{e}")))
            });
            let size = v["size"].as_i64().filter(|s| *s > 0).map(|s| s as u64);
            let small = size.is_some_and(|s| (s as f64) < cfg.browser_min_mb * 1_000_000.0);
            if !cfg.browser_takeover || excluded || small {
                return ("200 OK", json!({"taken": false}));
            }
            let name = s(&v, "filename");
            if name.as_deref().is_some_and(|n| n.to_ascii_lowercase().ends_with(".torrent")) || s(&v, "mime").as_deref() == Some("application/x-bittorrent") {
                m.handle_link_torrent(url, s(&v, "cookies"), s(&v, "referrer"), browser);
                return ("200 OK", json!({"taken": true, "torrent": true}));
            }
            let start = !cfg.browser_wait;
            let uid = m.add_file(url, Origin::Browser(browser), name, size, s(&v, "cookies"), s(&v, "referrer"), start);
            if let Some(ua) = s(&v, "user_agent") {
                m.web.items.lock().iter_mut().filter(|i| i.uid == uid).for_each(|i| i.user_agent = Some(ua.clone()));
            }
            ("200 OK", json!({"taken": true, "id": uid}))
        }
        "/v1/torrent" => match s(&v, "url") {
            Some(url) => {
                m.handle_link_torrent(url, s(&v, "cookies"), s(&v, "referrer"), browser);
                ("200 OK", json!({"ok": true}))
            }
            None => ("400 Bad Request", json!({"ok": false})),
        },
        "/v1/media" => match s(&v, "url") {
            Some(url) => {
                let audio = v["audio"].as_bool().unwrap_or(false);
                m.add_media(url.clone(), Origin::Browser(browser));
                if audio {
                    let uid = m.web.items.lock().iter().rev().find(|i| i.url == url).map(|i| i.uid);
                    if let Some(uid) = uid {
                        m.web_set_choice(uid, |c| c.audio_only = true);
                    }
                }
                ("200 OK", json!({"ok": true}))
            }
            None => ("400 Bad Request", json!({"ok": false})),
        },
        "/v1/pair" => ("200 OK", json!({"paired": true})),
        "/v1/show" => {
            m.emit_show();
            ("200 OK", json!({"ok": true}))
        }
        "/v1/exclude" => {
            if let Some(site) = s(&v, "site") {
                let on = v["excluded"].as_bool().unwrap_or(true);
                let mut c = m.config();
                c.browser_excluded.retain(|e| !e.eq_ignore_ascii_case(&site));
                if on {
                    c.browser_excluded.push(site);
                }
                m.apply_config(c);
            }
            ("200 OK", json!({"ok": true}))
        }
        "/v1/takeover" => {
            let mut c = m.config();
            c.browser_takeover = v["on"].as_bool().unwrap_or(true);
            m.apply_config(c);
            ("200 OK", json!({"ok": true}))
        }
        _ => ("404 Not Found", json!({"error": "not found"})),
    }
}
