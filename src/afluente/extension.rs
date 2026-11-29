//! The browser extension, bundled inside the app and written out on request.

use std::path::{Path, PathBuf};

const SHARED: &[(&str, &[u8])] = &[
    ("background.js", include_bytes!("../../extension/background.js")),
    ("content.js", include_bytes!("../../extension/content.js")),
    ("popup.html", include_bytes!("../../extension/popup.html")),
    ("popup.css", include_bytes!("../../extension/popup.css")),
    ("popup.js", include_bytes!("../../extension/popup.js")),
    ("fonts/Geist-400.ttf", include_bytes!("../../extension/fonts/Geist-400.ttf")),
    ("fonts/Geist-500.ttf", include_bytes!("../../extension/fonts/Geist-500.ttf")),
    ("fonts/GeistMono-400.ttf", include_bytes!("../../extension/fonts/GeistMono-400.ttf")),
    ("fonts/Cormorant-600-sub.ttf", include_bytes!("../../extension/fonts/Cormorant-600-sub.ttf")),
    ("fonts/OFL-Geist.txt", include_bytes!("../../extension/fonts/OFL-Geist.txt")),
    ("fonts/OFL-CormorantGaramond.txt", include_bytes!("../../extension/fonts/OFL-CormorantGaramond.txt")),
    ("icons/icon-16.png", include_bytes!("../../extension/icons/icon-16.png")),
    ("icons/icon-32.png", include_bytes!("../../extension/icons/icon-32.png")),
    ("icons/icon-48.png", include_bytes!("../../extension/icons/icon-48.png")),
    ("icons/icon-128.png", include_bytes!("../../extension/icons/icon-128.png")),
];
const CHROMIUM: &[u8] = include_bytes!("../../extension/manifest.json");
const FIREFOX: &[u8] = include_bytes!("../../extension/manifest.firefox.json");

/// Write the extension for `browser` and return its folder.
pub fn install(tools_dir: &Path, browser: &str) -> anyhow::Result<PathBuf> {
    let firefox = browser.eq_ignore_ascii_case("firefox");
    let base = tools_dir.parent().unwrap_or(tools_dir).join("extension");
    let dir = base.join(if firefox { "firefox" } else { "chromium" });
    std::fs::create_dir_all(dir.join("icons"))?;
    std::fs::create_dir_all(dir.join("fonts"))?;
    for (name, bytes) in SHARED {
        std::fs::write(dir.join(name), bytes)?;
    }
    std::fs::write(dir.join("manifest.json"), if firefox { FIREFOX } else { CHROMIUM })?;
    Ok(dir)
}
