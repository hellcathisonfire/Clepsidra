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
