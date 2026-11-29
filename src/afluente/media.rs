//! The video & audio engine: yt-dlp (fetched on first use), FFmpeg (fetched
//! when a download needs merging or conversion) and, optionally, the user's own
//! cobalt server.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::Ordering;

use anyhow::{Context, anyhow, bail};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, BufReader};

use crate::httpdl::Control;

#[cfg(windows)]
const YTDLP_NAME: &str = "yt-dlp.exe";
#[cfg(not(windows))]
const YTDLP_NAME: &str = "yt-dlp";
#[cfg(windows)]
const YTDLP_URL: &str = "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe";
#[cfg(not(windows))]
const YTDLP_URL: &str = "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp";
#[cfg(windows)]
const FFMPEG_ZIP: &str = "https://github.com/yt-dlp/FFmpeg-Builds/releases/download/latest/ffmpeg-master-latest-win64-gpl.zip";
#[cfg(windows)]
const FFMPEG_NAME: &str = "ffmpeg.exe";
#[cfg(not(windows))]
const FFMPEG_NAME: &str = "ffmpeg";

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct MediaInfo {
    pub title: String,
    pub duration: Option<u64>,
    pub uploader: Option<String>,
    pub site: String,
    pub thumbnail: Option<String>,
    /// (height, estimated bytes with audio)
    pub heights: Vec<(u32, Option<u64>)>,
    pub audio_size: Option<u64>,
    pub subtitles: Vec<String>,
    pub is_live: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MediaChoice {
    pub audio_only: bool,
    /// 0 = best
    pub max_height: u32,
    pub container: String,
    pub audio_format: String,
    pub subs: String,
}

fn cmd(program: &Path) -> tokio::process::Command {
    let mut c = tokio::process::Command::new(program);
    c.stdin(Stdio::null()).kill_on_drop(true);
    #[cfg(windows)]
    {
        // CREATE_NO_WINDOW: no console flashing up.
        c.creation_flags(0x0800_0000);
    }
    c
}

pub struct Tools {
    pub dir: PathBuf,
}

impl Tools {
    pub fn ytdlp(&self) -> PathBuf {
        self.dir.join(YTDLP_NAME)
    }
    pub fn ffmpeg(&self) -> PathBuf {
        self.dir.join(FFMPEG_NAME)
    }
    pub fn has_ytdlp(&self) -> bool {
        self.ytdlp().exists()
    }
    pub fn has_ffmpeg(&self) -> bool {
        self.ffmpeg().exists()
    }

    pub async fn ensure_ytdlp(&self, http: &reqwest::Client) -> anyhow::Result<PathBuf> {
        let p = self.ytdlp();
        if !p.exists() {
            fetch_to(http, YTDLP_URL, &p).await.context("couldn't get the video engine (yt-dlp)")?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755));
            }
        }
        Ok(p)
    }

    pub async fn update_ytdlp(&self, http: &reqwest::Client) -> anyhow::Result<String> {
        let p = self.ytdlp();
        let _ = std::fs::remove_file(&p);
        self.ensure_ytdlp(http).await?;
        Ok(self.ytdlp_version().await.unwrap_or_default())
    }

    pub async fn ytdlp_version(&self) -> Option<String> {
        if !self.has_ytdlp() {
            return None;
        }
        let out = cmd(&self.ytdlp()).arg("--version").output().await.ok()?;
        Some(String::from_utf8_lossy(&out.stdout).trim().to_string()).filter(|s| !s.is_empty())
    }

    pub async fn ensure_ffmpeg(&self, http: &reqwest::Client) -> anyhow::Result<()> {
        if self.has_ffmpeg() {
            return Ok(());
        }
        #[cfg(windows)]
        {
            let zip_path = self.dir.join("ffmpeg.zip");
            fetch_to(http, FFMPEG_ZIP, &zip_path).await.context("couldn't get FFmpeg")?;
            let dir = self.dir.clone();
            let zp = zip_path.clone();
            tokio::task::spawn_blocking(move || -> anyhow::Result<()> {
                let f = std::fs::File::open(&zp)?;
                let mut z = zip::ZipArchive::new(f)?;
                for i in 0..z.len() {
                    let mut e = z.by_index(i)?;
                    let name = e.name().rsplit('/').next().unwrap_or("").to_string();
                    if name == "ffmpeg.exe" || name == "ffprobe.exe" {
                        let mut out = std::fs::File::create(dir.join(&name))?;
                        std::io::copy(&mut e, &mut out)?;
                    }
                }
                Ok(())
            })
            .await??;
            let _ = std::fs::remove_file(zip_path);
            Ok(())
        }
        #[cfg(not(windows))]
        {
            let _ = http;
            // Use the system FFmpeg when there is one.
            if let Ok(o) = std::process::Command::new("which").arg("ffmpeg").output() {
                let p = String::from_utf8_lossy(&o.stdout).trim().to_string();
                if !p.is_empty() {
                    std::fs::create_dir_all(&self.dir)?;
                    let _ = std::os::unix::fs::symlink(p, self.ffmpeg());
                    return Ok(());
                }
            }
            bail!("FFmpeg isn't installed")
        }
    }

    pub async fn probe(&self, http: &reqwest::Client, url: &str) -> anyhow::Result<MediaInfo> {
        let bin = self.ensure_ytdlp(http).await?;
        let out = cmd(&bin)
            .args(["-J", "--no-playlist", "--no-warnings", "--socket-timeout", "15", url])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .await
            .context("couldn't run the video engine")?;
        if !out.status.success() {
            bail!("{}", friendly_error(&String::from_utf8_lossy(&out.stderr)));
        }
        let v: Value = serde_json::from_slice(&out.stdout).context("unexpected answer from the video engine")?;
        Ok(parse_info(&v))
    }

    /// Download with yt-dlp; progress goes into `ctl`. Returns the final file.
    pub async fn download(
        &self,
        http: &reqwest::Client,
        url: &str,
        dir: &Path,
        choice: &MediaChoice,
        ctl: &Control,
        speed: &std::sync::atomic::AtomicU64,
        limit_bps: Option<u64>,
    ) -> anyhow::Result<PathBuf> {
        let bin = self.ensure_ytdlp(http).await?;
        let needs_ffmpeg = choice.audio_only || choice.max_height == 0 || choice.max_height > 720 || !choice.subs.is_empty();
        let have_ffmpeg = if needs_ffmpeg { self.ensure_ffmpeg(http).await.is_ok() } else { self.has_ffmpeg() };
        std::fs::create_dir_all(dir)?;
        let mut c = cmd(&bin);
        c.args(["--no-playlist", "--newline", "--no-warnings", "--no-mtime", "-N", "8", "--restrict-filenames"]);
        c.args(["--progress-template", "download:CLEP %(progress.downloaded_bytes)s %(progress.total_bytes)s %(progress.total_bytes_estimate)s %(progress.speed)s"]);
        c.args(["--print", "after_move:CLEPFILE %(filepath)s"]);
        c.arg("-o").arg(dir.join("%(title).180B [%(id)s].%(ext)s"));
        if have_ffmpeg {
            c.arg("--ffmpeg-location").arg(&self.dir);
        }
        if let Some(l) = limit_bps {
            c.args(["-r", &l.to_string()]);
        }
        let h = if choice.max_height == 0 { String::new() } else { format!("[height<={}]", choice.max_height) };
        if choice.audio_only {
            c.args(["-f", "ba/b"]);
            if have_ffmpeg {
                c.args(["-x", "--audio-format", &choice.audio_format, "--audio-quality", "0"]);
            }
        } else if have_ffmpeg {
            let pref = if choice.container == "mp4" { "[ext=mp4]" } else { "" };
            c.args(["-f", &format!("bv*{h}{pref}+ba[ext=m4a]/bv*{h}+ba/b{h}/b")]);
            c.args(["--merge-output-format", &choice.container]);
            if !choice.subs.is_empty() {
                c.args(["--write-subs", "--sub-langs", &choice.subs, "--embed-subs"]);
            }
        } else {
            // No FFmpeg: a single file that already has sound.
            c.args(["-f", &format!("b{h}[acodec!=none][vcodec!=none]/b")]);
        }
        c.arg(url);
        c.stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = c.spawn().context("couldn't run the video engine")?;
        let stdout = child.stdout.take().unwrap();
        let stderr = child.stderr.take().unwrap();
        let err_task = tokio::spawn(async move {
            let mut s = String::new();
            let mut r = BufReader::new(stderr).lines();
            while let Ok(Some(l)) = r.next_line().await {
                s.push_str(&l);
                s.push('\n');
            }
            s
        });
        let mut lines = BufReader::new(stdout).lines();
        let mut file = None;
        // Separate streams (video, then audio) report progress one after the other.
        let mut base = 0u64;
        let mut last_total = 0u64;
        let mut last_done = 0u64;
        loop {
            tokio::select! {
                l = lines.next_line() => {
                    let Ok(Some(l)) = l else { break };
                    if let Some(rest) = l.strip_prefix("CLEP ") {
                        let f: Vec<&str> = rest.split_whitespace().collect();
                        let num = |i: usize| f.get(i).and_then(|v| v.parse::<f64>().ok()).map(|v| v as u64);
                        let done = num(0).unwrap_or(0);
                        let total = num(1).or(num(2)).unwrap_or(0);
                        if done + 1024 < last_done && total != last_total {
                            base += last_total.max(last_done);
                        }
                        last_done = done;
                        last_total = total;
                        ctl.done.store(base + done, Ordering::Relaxed);
                        ctl.total.store((base + total).max(ctl.total.load(Ordering::Relaxed)), Ordering::Relaxed);
                        speed.store(num(3).unwrap_or(0), Ordering::Relaxed);
                    } else if let Some(p) = l.strip_prefix("CLEPFILE ") {
                        file = Some(PathBuf::from(p.trim()));
                    }
                }
                _ = tokio::time::sleep(std::time::Duration::from_millis(300)) => {
                    if ctl.cancel.load(Ordering::Relaxed) {
                        let _ = child.kill().await;
                        bail!("cancelled");
                    }
                }
            }
        }
        let status = child.wait().await?;
        let err = err_task.await.unwrap_or_default();
        speed.store(0, Ordering::Relaxed);
        if !status.success() {
            bail!("{}", friendly_error(&err));
        }
        let t = ctl.total.load(Ordering::Relaxed);
        ctl.done.store(t, Ordering::Relaxed);
        file.ok_or_else(|| anyhow!("the video engine didn't say where it saved the file"))
    }
}

async fn fetch_to(http: &reqwest::Client, url: &str, dest: &Path) -> anyhow::Result<()> {
    use futures::StreamExt;
    use tokio::io::AsyncWriteExt;
    if let Some(p) = dest.parent() {
        tokio::fs::create_dir_all(p).await?;
    }
    let resp = http.get(url).send().await.and_then(|r| r.error_for_status()).map_err(|e| e.without_url())?;
    let tmp = dest.with_extension("download");
    let mut f = tokio::fs::File::create(&tmp).await?;
    let mut s = resp.bytes_stream();
    while let Some(b) = s.next().await {
        f.write_all(&b.map_err(|e| e.without_url())?).await?;
    }
    f.flush().await?;
    drop(f);
    tokio::fs::rename(tmp, dest).await?;
    Ok(())
}

fn friendly_error(stderr: &str) -> String {
    let line = stderr.lines().rev().find(|l| l.contains("ERROR")).unwrap_or(stderr.lines().last().unwrap_or("")).to_string();
    let l = line.to_lowercase();
    use crate::i18n::t;
    if l.contains("private") || l.contains("removed") || l.contains("unavailable") || l.contains("deleted") {
        t("The post was removed or is private.")
    } else if l.contains("sign in") || l.contains("login") || l.contains("age") {
        t("This needs you to be signed in on the site.")
    } else if l.contains("unsupported url") || l.contains("no video") {
        t("No video or audio here.")
    } else if l.contains("getaddrinfo") || l.contains("timed out") || l.contains("connection") {
        t("The site couldn't be reached.")
    } else if line.is_empty() {
        t("The video engine stopped unexpectedly.")
    } else {
        line.replace("ERROR: ", "").chars().take(160).collect()
    }
}

fn parse_info(v: &Value) -> MediaInfo {
    let s = |k: &str| v[k].as_str().map(str::to_owned).filter(|s| !s.is_empty());
    let formats = v["formats"].as_array().cloned().unwrap_or_default();
    let size_of = |f: &Value| f["filesize"].as_u64().or_else(|| f["filesize_approx"].as_u64());
    let best_audio = formats
        .iter()
        .filter(|f| f["vcodec"].as_str() == Some("none") && f["acodec"].as_str().is_some_and(|a| a != "none"))
        .filter_map(size_of)
        .max();
    let mut heights: Vec<(u32, Option<u64>)> = Vec::new();
    for h in [2160u32, 1440, 1080, 720, 480, 360] {
        let fs: Vec<&Value> = formats
            .iter()
            .filter(|f| f["height"].as_u64() == Some(h as u64) && f["vcodec"].as_str().is_some_and(|c| c != "none"))
            .collect();
        if fs.is_empty() {
            continue;
        }
        let video = fs.iter().filter_map(|f| size_of(f)).max();
        heights.push((h, video.map(|v| v + best_audio.unwrap_or(0))));
    }
    if heights.is_empty() {
        if let Some(h) = v["height"].as_u64() {
            heights.push((h as u32, v["filesize"].as_u64().or_else(|| v["filesize_approx"].as_u64())));
        }
    }
    let mut subs: Vec<String> = v["subtitles"].as_object().map(|m| m.keys().filter(|k| *k != "live_chat").cloned().collect()).unwrap_or_default();
    subs.sort();
    MediaInfo {
        title: s("title").or_else(|| s("fulltitle")).unwrap_or_else(|| "Untitled".into()),
        duration: v["duration"].as_f64().map(|d| d as u64),
        uploader: s("uploader").or_else(|| s("channel")),
        site: s("webpage_url_domain").or_else(|| s("extractor_key")).unwrap_or_default(),
        thumbnail: s("thumbnail"),
        heights,
        audio_size: best_audio,
        subtitles: subs,
        is_live: v["is_live"].as_bool().unwrap_or(false),
    }
}

// ------------------------------------------------------------------ cobalt

pub struct CobaltLink {
    pub url: String,
    pub filename: Option<String>,
}

/// Ask the user's own cobalt server for a download link.
pub async fn cobalt(http: &reqwest::Client, server: &str, key: Option<&str>, url: &str, choice: &MediaChoice) -> anyhow::Result<CobaltLink> {
    let mut body = serde_json::json!({
        "url": url,
        "downloadMode": if choice.audio_only { "audio" } else { "auto" },
        "audioFormat": choice.audio_format,
        "filenameStyle": "pretty",
    });
    if choice.max_height > 0 {
        body["videoQuality"] = Value::String(choice.max_height.to_string());
    }
    let mut req = http.post(server.trim_end_matches('/').to_string() + "/").header("Accept", "application/json").json(&body);
    if let Some(k) = key {
        req = req.header("Authorization", format!("Api-Key {k}"));
    }
    let v: Value = req.send().await.map_err(|e| e.without_url()).context("your cobalt server didn't answer")?.json().await.map_err(|e| e.without_url())?;
    match v["status"].as_str() {
        Some("tunnel") | Some("redirect") => Ok(CobaltLink {
            url: v["url"].as_str().context("no link in cobalt's answer")?.to_string(),
            filename: v["filename"].as_str().map(str::to_owned),
        }),
        Some("picker") => {
            let first = v["picker"].as_array().and_then(|a| a.first()).context("cobalt returned nothing")?;
            Ok(CobaltLink { url: first["url"].as_str().context("no link")?.to_string(), filename: None })
        }
        _ => bail!("cobalt: {}", v["error"]["code"].as_str().unwrap_or("unknown error")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_info() {
        let v = serde_json::json!({
            "title": "Spring", "duration": 464.0, "uploader": "Blender Studio", "webpage_url_domain": "youtube.com",
            "formats": [
                {"height": 1080, "vcodec": "vp9", "acodec": "none", "filesize": 100},
                {"height": 720, "vcodec": "avc1", "acodec": "none", "filesize": 50},
                {"vcodec": "none", "acodec": "opus", "filesize": 10}
            ],
            "subtitles": {"en": [], "pt": []}
        });
        let i = parse_info(&v);
        assert_eq!(i.heights, vec![(1080, Some(110)), (720, Some(60))]);
        assert_eq!(i.subtitles, vec!["en", "pt"]);
    }
}
