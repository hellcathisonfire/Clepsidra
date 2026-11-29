//! Decides what a copied or received link is.

use std::sync::LazyLock;

use regex::Regex;

#[derive(Debug, Clone, PartialEq)]
pub enum LinkKind {
    Magnet,
    TorrentFile,
    /// A page on a site the media engine understands (YouTube, X, Reddit…)
    Media,
    /// A direct link to a file
    File,
}

static URL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"^(?:https?://|magnet:\?)[^\s<>"]+$"#).unwrap());

/// Hosts handled by the media engine. yt-dlp supports far more, but only these
/// are probed automatically from the clipboard, so ordinary links stay quiet.
const MEDIA_HOSTS: &[&str] = &[
    "youtube.com", "youtu.be", "music.youtube.com", "x.com", "twitter.com", "reddit.com", "redd.it", "v.redd.it",
    "instagram.com", "tiktok.com", "vimeo.com", "twitch.tv", "clips.twitch.tv", "soundcloud.com", "bandcamp.com",
    "dailymotion.com", "bsky.app", "facebook.com", "fb.watch", "streamable.com", "bilibili.com", "pinterest.com",
    "tumblr.com", "rutube.ru", "ok.ru", "vk.com", "loom.com", "newgrounds.com",
];

const FILE_EXT: &[&str] = &[
    "zip", "7z", "rar", "tar", "gz", "xz", "bz2", "zst", "iso", "img", "dmg", "exe", "msi", "msix", "appx", "deb", "rpm",
    "apk", "pdf", "epub", "mobi", "mp4", "mkv", "webm", "mov", "avi", "m4v", "mp3", "flac", "wav", "ogg", "m4a", "opus",
    "aac", "jpg", "jpeg", "png", "gif", "webp", "psd", "blend", "bin", "cue", "jar", "whl", "nupkg", "ttf", "otf", "srt",
    "csv", "xlsx", "docx", "pptx", "AppImage",
];

pub fn host_of(url: &str) -> Option<String> {
    url::Url::parse(url).ok()?.host_str().map(|h| h.trim_start_matches("www.").trim_start_matches("m.").to_ascii_lowercase())
}

pub fn host_matches(host: &str, list: &[&str]) -> bool {
    list.iter().any(|d| host == *d || host.ends_with(&format!(".{d}")))
}

/// The copied text, if it is exactly one link.
pub fn single_link(text: &str) -> Option<String> {
    let t = text.trim();
    if t.len() > 4096 || t.contains(char::is_whitespace) {
        return None;
    }
    URL.is_match(t).then(|| t.to_string())
}

pub fn file_name_from_url(url: &str) -> Option<String> {
    let u = url::Url::parse(url).ok()?;
    let last = u.path_segments()?.next_back()?.to_string();
    let decoded = percent_decode(&last);
    (!decoded.is_empty()).then_some(decoded)
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub fn extension(name: &str) -> Option<String> {
    let (_, ext) = name.rsplit_once('.')?;
    (ext.len() <= 8 && !ext.is_empty()).then(|| ext.to_ascii_lowercase())
}

pub fn classify(url: &str) -> Option<LinkKind> {
    if url.starts_with("magnet:?") {
        return Some(LinkKind::Magnet);
    }
    let host = host_of(url)?;
    let name = file_name_from_url(url).unwrap_or_default();
    let ext = extension(&name);
    if ext.as_deref() == Some("torrent") {
        return Some(LinkKind::TorrentFile);
    }
    if host_matches(&host, MEDIA_HOSTS) {
        return Some(LinkKind::Media);
    }
    if let Some(e) = ext {
        if FILE_EXT.iter().any(|x| x.eq_ignore_ascii_case(&e)) {
            return Some(LinkKind::File);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn kinds() {
        assert_eq!(classify("https://www.youtube.com/watch?v=WhWc3b3KhnY"), Some(LinkKind::Media));
        assert_eq!(classify("https://download.blender.org/release/Blender4.5/blender-4.5.1-windows-x64.msi"), Some(LinkKind::File));
        assert_eq!(classify("https://example.org/a.torrent"), Some(LinkKind::TorrentFile));
        assert_eq!(classify("magnet:?xt=urn:btih:abc"), Some(LinkKind::Magnet));
        assert_eq!(classify("https://blender.org/about"), None);
        assert_eq!(single_link("hello world"), None);
        assert_eq!(file_name_from_url("https://x.org/My%20File.zip").as_deref(), Some("My File.zip"));
    }
}
