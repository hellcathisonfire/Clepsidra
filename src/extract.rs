//! Archive extraction for finished downloads: .zip, .7z and .rar
//! (including multi-volume `.part1.rar` / `.rar + .r00` sets).
//! Archives are extracted next to themselves.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use anyhow::{Context, bail};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Zip,
    SevenZ,
    Rar,
}

fn lower_name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default()
}

/// Is this the file to open for its archive set? Skips secondary volumes.
fn archive_kind(p: &Path) -> Option<Kind> {
    let n = lower_name(p);
    if n.ends_with(".zip") {
        return Some(Kind::Zip);
    }
    if n.ends_with(".7z") || n.ends_with(".7z.001") {
        return Some(Kind::SevenZ);
    }
    if n.ends_with(".rar") {
        // name.part01.rar / name.part1.rar: only the first volume
        if let Some(stem) = n.strip_suffix(".rar") {
            if let Some(idx) = stem.rfind(".part") {
                let num = &stem[idx + 5..];
                if !num.is_empty() && num.chars().all(|c| c.is_ascii_digit()) {
                    return (num.trim_start_matches('0') == "1").then_some(Kind::Rar);
                }
            }
        }
        return Some(Kind::Rar);
    }
    None
}

/// All files that belong to the archive set starting at `first`.
fn volume_set(first: &Path) -> Vec<PathBuf> {
    let mut out = vec![first.to_path_buf()];
    let Some(dir) = first.parent() else { return out };
    let n = lower_name(first);
    let base = if let Some(i) = n.rfind(".part") {
        n[..i].to_string()
    } else if let Some(s) = n.strip_suffix(".7z.001") {
        s.to_string()
    } else {
        n.trim_end_matches(".rar").to_string()
    };
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let p = e.path();
            if p == first {
                continue;
            }
            let ln = lower_name(&p);
            let is_part = ln.starts_with(&format!("{base}.part")) && ln.ends_with(".rar")
                || ln.starts_with(&format!("{base}.r")) && ln.len() == base.len() + 4 && ln[base.len() + 2..].chars().all(|c| c.is_ascii_digit())
                || ln.starts_with(&format!("{base}.7z.")) && ln[base.len() + 4..].chars().all(|c| c.is_ascii_digit());
            if is_part {
                out.push(p);
            }
        }
    }
    out
}

/// Find archives among `files` (absolute paths).
pub fn find_archives(files: &[PathBuf]) -> Vec<PathBuf> {
    files.iter().filter(|p| archive_kind(p).is_some()).cloned().collect()
}

#[derive(Default)]
pub struct Progress {
    pub done: AtomicU32,
    pub total: AtomicU32,
}

/// Extract each archive into its own folder. Runs on a blocking thread.
pub fn extract_all(archives: &[PathBuf], delete_after: bool, progress: Arc<Progress>) -> anyhow::Result<()> {
    progress.total.store(archives.len() as u32, Ordering::Relaxed);
    for a in archives {
        let kind = archive_kind(a).context("not an archive")?;
        let dest = a.parent().context("archive has no folder")?.to_path_buf();
        match kind {
            Kind::Zip => extract_zip(a, &dest)?,
            Kind::SevenZ => sevenz_rust2::decompress_file(a, &dest)
                .with_context(|| format!("could not extract {}", a.display()))?,
            Kind::Rar => extract_rar(a, &dest)?,
        }
        if delete_after {
            for v in volume_set(a) {
                let _ = std::fs::remove_file(v);
            }
        }
        progress.done.fetch_add(1, Ordering::Relaxed);
    }
    Ok(())
}

fn extract_zip(path: &Path, dest: &Path) -> anyhow::Result<()> {
    let f = std::fs::File::open(path)?;
    let mut z = zip::ZipArchive::new(std::io::BufReader::new(f))
        .with_context(|| format!("{} is not a valid zip", path.display()))?;
    z.extract(dest).with_context(|| format!("could not extract {}", path.display()))?;
    Ok(())
}

fn extract_rar(path: &Path, dest: &Path) -> anyhow::Result<()> {
    let mut archive = unrar::Archive::new(path)
        .open_for_processing()
        .with_context(|| format!("could not open {}", path.display()))?;
    while let Some(header) = archive.read_header()? {
        let entry = header.entry();
        // Refuse entries that would escape the destination folder.
        let name = entry.filename.clone();
        if name.is_absolute() || name.components().any(|c| matches!(c, std::path::Component::ParentDir)) {
            bail!("{} contains an unsafe path: {}", path.display(), name.display());
        }
        archive = if entry.is_file() { header.extract_with_base(dest)? } else { header.skip()? };
    }
    Ok(())
}
