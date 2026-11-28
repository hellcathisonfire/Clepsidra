//! Human-readable formatting for sizes, speeds, durations and dates.

pub fn bytes(b: u64) -> String {
    const U: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut v = b as f64;
    let mut i = 0;
    while v >= 1024.0 && i < U.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    match i {
        0 => format!("{b} B"),
        _ if v >= 100.0 => format!("{v:.1} {}", U[i]),
        _ => format!("{v:.2} {}", U[i]),
    }
}

/// Speeds use decimal units, like the limits in Settings.
pub fn speed(bps: u64) -> String {
    let v = bps as f64;
    if bps == 0 {
        "0 B/s".into()
    } else if v < 1_000.0 {
        format!("{bps} B/s")
    } else if v < 1_000_000.0 {
        format!("{:.0} KB/s", v / 1_000.0)
    } else if v < 1_000_000_000.0 {
        format!("{:.1} MB/s", v / 1_000_000.0)
    } else {
        format!("{:.2} GB/s", v / 1_000_000_000.0)
    }
}

pub fn speed_or_dash(bps: u64) -> String {
    if bps == 0 { "—".into() } else { speed(bps) }
}

pub fn eta(secs: Option<u64>) -> String {
    let Some(s) = secs else { return "—".into() };
    if s == 0 {
        return "—".into();
    }
    if s < 60 {
        format!("{s}s")
    } else if s < 3600 {
        format!("{}m", s / 60)
    } else if s < 86_400 {
        format!("{}h {}m", s / 3600, (s % 3600) / 60)
    } else if s < 86_400 * 100 {
        format!("{}d {}h", s / 86_400, (s % 86_400) / 3600)
    } else {
        "∞".into()
    }
}

/// Unix seconds -> "28 Nov 2026 01:41" (UTC-agnostic local approximation is
/// avoided: we format in local time via the OS offset when available).
pub fn date(ts: i64) -> String {
    if ts <= 0 {
        return "—".into();
    }
    let offset = local_offset_secs();
    let t = ts + offset;
    let days = t.div_euclid(86_400);
    let secs = t.rem_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    format!("{d} {} {y} {:02}:{:02}", MONTHS[(m - 1) as usize], secs / 3600, (secs % 3600) / 60)
}

fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

#[cfg(windows)]
fn local_offset_secs() -> i64 {
    crate::platform::utc_offset_secs()
}

#[cfg(not(windows))]
fn local_offset_secs() -> i64 {
    std::env::var("CLEPSIDRA_UTC_OFFSET").ok().and_then(|v| v.parse().ok()).unwrap_or(0)
}

/// Parse a limit typed in Settings: "Unlimited", "", "0" -> 0; "8", "8.5 MB/s" -> MB/s.
pub fn parse_mbs(s: &str) -> Option<f64> {
    let t = s.trim().to_ascii_lowercase();
    if t.is_empty() || t.starts_with("unl") || t == "∞" {
        return Some(0.0);
    }
    let num: String = t.chars().take_while(|c| c.is_ascii_digit() || *c == '.' || *c == ',').collect();
    let v: f64 = num.replace(',', ".").parse().ok()?;
    let v = if t.contains("kb") { v / 1000.0 } else if t.contains("gb") { v * 1000.0 } else { v };
    (v >= 0.0).then_some(v)
}

pub fn mbs_text(v: f64) -> String {
    if v <= 0.0 { "Unlimited".into() } else { format!("{v:.1}") }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn formats() {
        assert_eq!(bytes(1536), "1.50 KiB");
        assert_eq!(speed(12_400_000), "12.4 MB/s");
        assert_eq!(eta(Some(47)), "47s");
        assert_eq!(parse_mbs("Unlimited"), Some(0.0));
        assert_eq!(parse_mbs("8.0 MB/s"), Some(8.0));
        assert_eq!(parse_mbs("500 KB/s"), Some(0.5));
        assert_eq!(civil_from_days(20_785), (2026, 11, 28));
    }
}
