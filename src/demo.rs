//! Preview data, enabled with the environment variable `CLEPSIDRA_DEMO=1`.
//! Used to check layouts without real torrents; never active otherwise.

use crate::model::*;

pub fn enabled() -> bool {
    std::env::var("CLEPSIDRA_DEMO").is_ok_and(|v| v == "1")
}

fn wave(seed: u32, t: u64, base: f32, amp: f32) -> Vec<f32> {
    (0..22)
        .map(|i| {
            let x = (t as f32 + i as f32) * 0.37 + seed as f32;
            (base + amp * (x.sin() * 0.6 + (x * 2.3).cos() * 0.4)).max(0.0)
        })
        .collect()
}

#[allow(clippy::too_many_arguments)]
fn item(
    key: &str, name: &str, size: u64, progress: f32, kind: Kind, status: &str, down: u64, up: u64, eta: Option<u64>,
    sp: Option<(u32, u32)>, ratio: Option<f64>, torbox: bool, extract: bool, label: Option<&str>, spark: Vec<f32>, age: i64,
) -> ItemView {
    ItemView {
        key: format!("demo:{key}"),
        name: name.into(),
        size,
        progress,
        progress_label: label.map(Into::into),
        kind,
        status: crate::i18n::t(status),
        down,
        up,
        eta,
        seeds: sp.map(|s| s.0),
        peers: sp.map(|s| s.0 + s.1),
        ratio,
        torbox,
        extract,
        save_dir: if torbox { r"D:\Media\Films".into() } else { r"D:\ISOs".into() },
        spark,
        info_hash: "1e23ed6401b157099a0536625164274f4d0991da".into(),
        added_at: 1_795_840_000 - age,
        downloaded: (size as f32 * progress) as u64,
        uploaded: 0,
    }
}

const G: u64 = 1024 * 1024 * 1024;
const M: u64 = 1024 * 1024;

pub fn items(t: u64) -> Vec<ItemView> {
    vec![
        item("arch", "archlinux-2026.11.01-x86_64.iso", 1_310_000_000, 0.57, Kind::Downloading, "Downloading", 12_400_000, 310_000, Some(47), Some((52, 15)), Some(0.02), false, false, None, wave(1, t, 12e6, 4e6), 1),
        item("cosmos", "Cosmos Laundromat (2015) 4K", 4 * G, 0.813, Kind::Downloading, "Torbox · HTTP × 16 streams", 94_200_000, 0, Some(8), None, None, true, false, None, wave(2, t, 90e6, 8e6), 2),
        item("ubuntu", "ubuntu-26.04.1-desktop-amd64.iso", 6 * G, 0.09, Kind::Downloading, "Downloading", 8_100_000, 1_200_000, Some(660), Some((81, 11)), Some(0.01), false, false, None, wave(3, t, 8e6, 3e6), 3),
        item("tears", "Tears of Steel (2012) 4K", 7 * G, 0.63, Kind::Waiting, "Waiting on Torbox · caching", 0, 0, Some(240), None, None, true, false, Some("TB 63%"), vec![], 4),
        item("spring", "Spring (2019) Open Movie.rar", 2 * G, 1.0, Kind::Extracting, "Extracting · 1 of 2", 0, 0, None, None, None, true, true, None, vec![], 5),
        item("debian", "debian-13.2.0-amd64-netinst.iso", 756 * M, 1.0, Kind::Seeding, "Seeding", 0, 2_400_000, None, Some((0, 38)), Some(1.84), false, false, None, wave(4, t, 2e6, 1e6), 6),
        item("bbb", "Big Buck Bunny (2008) 1080p", 263 * M, 1.0, Kind::Seeding, "Seeding", 0, 640_000, None, Some((2, 9)), Some(3.10), false, false, None, wave(5, t, 6e5, 3e5), 7),
        item("sintel", "Sintel (2010) 1080p", 123 * M, 1.0, Kind::Done, "Completed", 0, 0, None, None, Some(1.02), false, false, None, vec![], 8),
        item("mint", "linuxmint-22.2-cinnamon-64bit.iso", 3 * G, 0.346, Kind::Paused, "Paused", 0, 0, None, Some((0, 0)), Some(0.0), false, false, None, vec![], 9),
        item("fedora", "Fedora-Workstation-43-x86_64.iso", 2 * G + 300 * M, 0.122, Kind::Error, "Error · file moved or missing", 0, 0, None, None, Some(0.0), false, false, None, vec![], 10),
    ]
}

pub fn details(key: &str, t: u64) -> Details {
    let hist_down: Vec<f32> = (0..300)
        .map(|i| {
            let x = i as f32 / 300.0;
            (9e6 + 4e6 * (x * 9.0 + t as f32 * 0.05).sin() + 3e6 * x + 1.5e6 * (x * 37.0).cos()).max(0.0)
        })
        .collect();
    let hist_up: Vec<f32> = (0..300).map(|i| 3e5 + 1e5 * ((i as f32) * 0.21).sin()).collect();
    let stats = [
        ("Downloaded", "712.9 MiB"), ("Uploaded", "21.4 MiB"), ("Ratio", "0.02"),
        ("Down speed", "12.4 MB/s"), ("Up speed", "310 KB/s"), ("Connections", "67 live · 12 queued"),
        ("Seeds", "52"), ("Peers seen", "1594"), ("Total size", "1.22 GiB"),
        ("Save path", r"D:\ISOs"), ("Pieces", "2499 × 512.0 KiB"), ("Added", "28 Nov 2026 01:41"),
        ("Info hash", "1e23ed64…4d0991da"), ("Limit", "↓ ∞ · ↑ ∞"), ("Source", "Peer-to-peer"),
    ]
    .iter()
    .map(|(k, v)| (crate::i18n::t(k), v.to_string()))
    .collect();
    let files = vec![
        FileView { index: 0, path: "archlinux-2026.11.01-x86_64.iso".into(), size: 1_310_000_000, progress: 0.57, wanted: true },
        FileView { index: 1, path: "archlinux-2026.11.01-x86_64.iso.sig".into(), size: 141, progress: 1.0, wanted: true },
        FileView { index: 2, path: "b2sums.txt".into(), size: 238, progress: 1.0, wanted: true },
        FileView { index: 3, path: "sha256sums.txt".into(), size: 174, progress: 0.0, wanted: false },
    ];
    let peers = vec![
        PeerView { addr: "185.21.216.4:51413".into(), client: "qBittorrent 5.1.2".into(), kind: "TCP".into(), fetched: 231 * M, uploaded: 0 },
        PeerView { addr: "91.121.74.18:6881".into(), client: "Transmission 4.0.6".into(), kind: "UTP".into(), fetched: 184 * M, uploaded: 0 },
        PeerView { addr: "[2a01:4f8::1d2:9]:6881".into(), client: "libtorrent 2.0.11".into(), kind: "TCP".into(), fetched: 96 * M, uploaded: 11 * M },
    ];
    Details {
        key: key.into(),
        stats,
        files,
        peers,
        trackers: vec![
            ("DHT".into(), "812 nodes".into()),
            ("Peer exchange".into(), "Enabled".into()),
            ("udp://tracker.archlinux.org:6969/announce".into(), "Announcing".into()),
        ],
        segments: vec![(0.997, 0.57), (0.001, 1.0), (0.001, 1.0), (0.001, -1.0)],
        hist_down,
        hist_up,
        limit_down: None,
        limit_up: None,
        can_edit_files: true,
    }
}

// ------------------------------------------------------------------ Nascente

pub fn search(query: &str) -> crate::nascente::Results {
    use crate::nascente::{SourceRun, sources::Hit};
    let h = |title: &str, size: u64, seeds: Option<u32>, hash: &str, site: &str, src: &str, web: bool| Hit {
        title: title.into(),
        size,
        seeds,
        peers: seeds.map(|s| s + s / 3),
        info_hash: Some(hash.into()),
        magnet: Some(format!("magnet:?xt=urn:btih:{hash}")),
        site: site.into(),
        source_id: src.into(),
        web_seeded: web,
        media: Some("video"),
        ..Default::default()
    };
    let hits = vec![
        h("Night.of.the.Living.Dead.1968.1080p.BluRay.x264", 4_620_000_000, Some(212), "a1b2c3d4e5f60718293a4b5c6d7e8f9012345678", "Internet Archive", "ia", true),
        h("Night.of.the.Living.Dead.1968.1080p.BluRay.x264", 4_620_000_000, Some(198), "a1b2c3d4e5f60718293a4b5c6d7e8f9012345678", "Public Domain Torrents", "tz1", false),
        h("Night.of.the.Living.Dead.1968.1080p.BluRay.x264", 4_620_000_000, Some(205), "a1b2c3d4e5f60718293a4b5c6d7e8f9012345678", "Torbox Search", "torbox", false),
        h("Night of the Living Dead 1968 2160p Restored HDR", 18_400_000_000, Some(64), "b1b2c3d4e5f60718293a4b5c6d7e8f9012345678", "Public Domain Torrents", "tz1", false),
        h("Night of the Living Dead 1968 720p WEB Legendado", 1_350_000_000, Some(41), "c1b2c3d4e5f60718293a4b5c6d7e8f9012345678", "Prowlarr · local", "tz2", false),
        h("Night of the Living Dead (1968) DVDRip Original", 712_000_000, Some(9), "d1b2c3d4e5f60718293a4b5c6d7e8f9012345678", "Internet Archive", "ia", true),
        h("Night.of.the.Living.Dead.1968.1080p.BluRay.x264", 1_100_000_000, Some(3), "e1b2c3d4e5f60718293a4b5c6d7e8f9012345678", "Prowlarr · local", "tz2", false),
        h("Night of the Living Dead 1990 1080p BluRay", 9_100_000_000, Some(58), "f1b2c3d4e5f60718293a4b5c6d7e8f9012345678", "Public Domain Torrents", "tz1", false),
        h("Night of the Living Dead 1990 720p", 4_200_000_000, Some(22), "f2b2c3d4e5f60718293a4b5c6d7e8f9012345678", "Torbox Search", "torbox", false),
        h("Night of the Living Dead (1968) Colorized", 1_900_000_000, Some(14), "f3b2c3d4e5f60718293a4b5c6d7e8f9012345678", "Internet Archive", "ia", true),
    ];
    let hits = if query.to_lowercase().contains("nosferatu") {
        vec![
            h("Nosferatu.1922.1080p.BluRay.Restored.x264", 6_800_000_000, Some(143), "11b2c3d4e5f60718293a4b5c6d7e8f9012345678", "Internet Archive", "ia", true),
            h("Nosferatu.1922.1080p.BluRay.Restored.x264", 6_800_000_000, Some(120), "11b2c3d4e5f60718293a4b5c6d7e8f9012345678", "Torbox Search", "torbox", false),
            h("Nosferatu 1922 720p WEB", 1_900_000_000, Some(37), "12b2c3d4e5f60718293a4b5c6d7e8f9012345678", "Public Domain Torrents", "tz1", false),
            h("Nosferatu (1922) Original Silent", 980_000_000, Some(11), "13b2c3d4e5f60718293a4b5c6d7e8f9012345678", "Internet Archive", "ia", true),
        ]
    } else {
        hits
    };
    let runs = vec![
        SourceRun { id: "ia".into(), name: "Internet Archive".into(), found: Ok(14), ms: 640 },
        SourceRun { id: "tz1".into(), name: "Public Domain Torrents".into(), found: Ok(11), ms: 1220 },
        SourceRun { id: "tz2".into(), name: "Prowlarr · local".into(), found: Ok(9), ms: 1810 },
        SourceRun { id: "torbox".into(), name: "Torbox Search".into(), found: Ok(6), ms: 920 },
        SourceRun { id: "tz3".into(), name: "Jackett · local".into(), found: Err(crate::i18n::t("took too long")), ms: 25000 },
    ];
    crate::nascente::from_hits(query, hits, runs, &["a1b2c3d4e5f60718293a4b5c6d7e8f9012345678", "11b2c3d4e5f60718293a4b5c6d7e8f9012345678"], 2100)
}

pub fn inside(v: &crate::nascente::Version) -> (Vec<(String, u64)>, usize) {
    if v.size < 2_000_000_000 && v.parsed.resolution == Some(1080) {
        (
            vec![
                ("Night.of.the.Living.Dead.1968.1080p.BluRay.x264.mkv.exe".into(), 1_048_000_000),
                ("Codec Installer.lnk".into(), 2_100),
                ("README - Password.txt".into(), 400),
                ("Sample.rar".into(), 52_000_000),
            ],
            9,
        )
    } else {
        let base = v.raw_title.replace(' ', ".");
        (
            vec![
                (format!("{base}/{base}.mkv"), v.size.saturating_sub(180_000)),
                (format!("{base}/Subs/English.srt"), 92_000),
                (format!("{base}/Subs/Portuguese.srt"), 88_000),
            ],
            41,
        )
    }
}

pub fn wait_lists() -> Vec<crate::nascente::WaitList> {
    use crate::nascente::{WaitList, WaitMode};
    let mk = |id: u64, q: &str, mode: WaitMode, hours: u32, fresh: u32, ago: i64| WaitList {
        id,
        query: q.into(),
        mode,
        every_hours: hours,
        seen: Default::default(),
        last_run: 1_795_840_000 - ago,
        fresh,
        last_error: None,
    };
    vec![
        mk(1, "the cyclist blender studio 4k", WaitMode::AutoInstant, 6, 0, 3_600),
        mk(2, "nosferatu 1922 restored 4k", WaitMode::Ask, 12, 2, 7_200),
        mk(3, "debian 14 netinst", WaitMode::Auto, 24, 0, 40_000),
    ]
}
