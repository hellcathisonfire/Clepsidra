//! Understands search queries and release names:
//! "duna parte 2 4k dublado" → title "duna parte 2", 2160p, Portuguese audio.
//! "Night.of.the.Living.Dead.1968.1080p.BluRay.x264" → title, year, 1080p, BluRay, H.264.

use std::sync::LazyLock;

use regex::Regex;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Parsed {
    pub title: String,
    pub year: Option<u16>,
    pub season: Option<u16>,
    pub episode: Option<u16>,
    /// 2160 / 1080 / 720 / 480
    pub resolution: Option<u16>,
    pub codec: Option<&'static str>,
    pub source: Option<&'static str>,
    pub hdr: bool,
    /// Audio language wanted / found ("pt", "es", "en"), "multi" for dual audio
    pub audio: Option<&'static str>,
    /// Subtitle language
    pub subs: Option<&'static str>,
    pub audio_format: Option<&'static str>,
}

static YEAR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\b(19[0-9]{2}|20[0-9]{2})\b").unwrap());
static SXXEYY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\bs(\d{1,2})[ ._-]?e(\d{1,3})\b").unwrap());
static SEASON_WORD: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\b(?:season|temporada|s)[ ._-]?(\d{1,2})\b").unwrap());
static EPISODE_WORD: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\b(?:episode|episodio|episódio|ep|e)[ ._-]?(\d{1,3})\b").unwrap());
static RES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\b(2160p|4k|uhd|1080p|1080i|720p|576p|480p|360p)\b").unwrap());

fn has(words: &[String], any: &[&str]) -> bool {
    words.iter().any(|w| any.contains(&w.as_str()))
}

fn normalize(s: &str) -> String {
    s.replace(['.', '_', '[', ']', '(', ')', '{', '}'], " ")
}

/// Parse a release name or a typed query.
pub fn parse(input: &str) -> Parsed {
    let norm = normalize(input);
    let lower = norm.to_lowercase();
    let words: Vec<String> = lower.split(|c: char| c.is_whitespace() || c == '-').filter(|w| !w.is_empty()).map(|w| w.trim_matches(|c: char| !c.is_alphanumeric()).to_string()).collect();
    let mut p = Parsed::default();

    if let Some(c) = SXXEYY.captures(&lower) {
        p.season = c[1].parse().ok();
        p.episode = c[2].parse().ok();
    } else {
        if let Some(c) = SEASON_WORD.captures(&lower) {
            p.season = c[1].parse().ok();
        }
        if let Some(c) = EPISODE_WORD.captures(&lower) {
            p.episode = c[1].parse().ok();
        }
    }
    p.resolution = RES.captures(&lower).map(|c| match &c[1].to_lowercase()[..] {
        "2160p" | "4k" | "uhd" => 2160,
        "1080p" | "1080i" => 1080,
        "720p" => 720,
        "576p" => 576,
        "480p" => 480,
        _ => 360,
    });
    p.codec = if has(&words, &["x265", "h265", "hevc"]) || lower.contains("h 265") {
        Some("H.265")
    } else if has(&words, &["x264", "h264", "avc"]) || lower.contains("h 264") {
        Some("H.264")
    } else if has(&words, &["av1"]) {
        Some("AV1")
    } else {
        None
    };
    p.source = if lower.contains("remux") {
        Some("Remux")
    } else if has(&words, &["bluray", "blu-ray", "bdrip", "brrip"]) {
        Some("BluRay")
    } else if lower.contains("web-dl") || lower.contains("web dl") || has(&words, &["webdl", "webrip", "web", "dl"]) && lower.contains("web") {
        Some("WEB")
    } else if has(&words, &["hdtv"]) {
        Some("HDTV")
    } else if has(&words, &["dvdrip", "dvd"]) {
        Some("DVD")
    } else if has(&words, &["restored", "restaurado", "restaurada"]) {
        Some("Restored")
    } else {
        None
    };
    p.hdr = has(&words, &["hdr", "hdr10", "dv", "dolby", "hdr10+"]);
    p.audio = if has(&words, &["dual", "multi", "multiaudio"]) {
        Some("multi")
    } else if has(&words, &["dublado", "dub", "dubbed", "ptbr", "pt-br", "portugues", "português", "nacional"]) && !has(&words, &["legendado", "leg"]) {
        Some("pt")
    } else if has(&words, &["doblado", "latino", "castellano", "español", "espanol", "spanish"]) && !has(&words, &["subtitulado", "sub"]) {
        Some("es")
    } else {
        None
    };
    p.subs = if has(&words, &["legendado", "leg", "legenda", "legendas"]) {
        Some("pt")
    } else if has(&words, &["subtitulado", "subtitulos", "subtítulos"]) {
        Some("es")
    } else if has(&words, &["subs", "subbed", "subtitles"]) {
        Some("en")
    } else {
        None
    };
    p.audio_format = if has(&words, &["flac"]) {
        Some("FLAC")
    } else if has(&words, &["mp3"]) {
        Some("MP3")
    } else if has(&words, &["aac"]) {
        Some("AAC")
    } else {
        None
    };

    // Title: everything before the first technical marker (year, SxxEyy, resolution...).
    let markers: Vec<usize> = [
        YEAR.find(&norm).map(|m| m.start()),
        SXXEYY.find(&norm).map(|m| m.start()),
        RES.find(&norm).map(|m| m.start()),
    ]
    .into_iter()
    .flatten()
    .collect();
    p.year = YEAR.captures(&norm).and_then(|c| c[1].parse().ok());
    let mut title = match markers.iter().min() {
        Some(&i) if i > 0 => norm[..i].to_string(),
        _ => norm.clone(),
    };
    // Drop words that only describe language/quality.
    const NOISE: &[&str] = &[
        "dublado", "legendado", "doblado", "subtitulado", "dual", "audio", "multi", "latino", "castellano", "nacional",
        "x264", "x265", "hevc", "h264", "h265", "bluray", "webrip", "web-dl", "remux", "hdr", "4k", "uhd", "flac",
        "mp3", "aac", "torrent", "download", "baixar", "descargar", "temporada", "season",
    ];
    title = title
        .split_whitespace()
        .filter(|w| !NOISE.contains(&w.to_lowercase().as_str()))
        .collect::<Vec<_>>()
        .join(" ");
    p.title = title.trim_matches(|c: char| c == '-' || c.is_whitespace()).to_string();
    p
}

/// Words that should match, lowercase, for comparing titles.
pub fn title_key(title: &str) -> String {
    let t = normalize(title).to_lowercase();
    let t: String = t
        .chars()
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            'ñ' => 'n',
            c if c.is_alphanumeric() || c == ' ' => c,
            _ => ' ',
        })
        .collect();
    t.split_whitespace().filter(|w| !["the", "a", "an", "o", "a", "os", "as", "el", "la", "los", "las"].contains(w)).collect::<Vec<_>>().join(" ")
}

/// How well a release title matches the query title, 0..1.
pub fn title_match(query: &str, release: &str) -> f32 {
    let q = title_key(query);
    let r = title_key(release);
    if q.is_empty() {
        return 0.5;
    }
    let qw: Vec<&str> = q.split_whitespace().collect();
    let hit = qw.iter().filter(|w| r.split_whitespace().any(|x| x == **w || (w.len() > 4 && x.starts_with(**w)))).count();
    hit as f32 / qw.len() as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queries() {
        let p = parse("night of the living dead 1968 1080p legendado");
        assert_eq!(p.title, "night of the living dead");
        assert_eq!(p.year, Some(1968));
        assert_eq!(p.resolution, Some(1080));
        assert_eq!(p.subs, Some("pt"));
        let p = parse("duna parte 2 4k dublado");
        assert_eq!(p.title, "duna parte 2");
        assert_eq!(p.resolution, Some(2160));
        assert_eq!(p.audio, Some("pt"));
    }

    #[test]
    fn releases() {
        let p = parse("Night.of.the.Living.Dead.1968.1080p.BluRay.x264-GRP");
        assert_eq!(p.title, "Night of the Living Dead");
        assert_eq!((p.year, p.resolution, p.source, p.codec), (Some(1968), Some(1080), Some("BluRay"), Some("H.264")));
        let p = parse("Some.Show.S02E05.720p.WEB.h264");
        assert_eq!((p.season, p.episode, p.resolution), (Some(2), Some(5), Some(720)));
        assert!(title_match("living dead", "Night.of.the.Living.Dead.1968") > 0.99);
    }
}
