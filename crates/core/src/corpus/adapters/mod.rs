//! Sources that need no credentials, plus live sources over the person's own connectors.
//!
//! - [`folder::Folder`]: Markdown, text, HTML and CSV files (a Google Drive or Notion export, a wiki dump, a table).
//! - [`vtt::Transcripts`]: WebVTT transcripts, the file Zoom, Microsoft Teams and Google Meet all save.
//! - [`slack::SlackExport`]: a Slack workspace export folder.
//! - [`connector::ConnectorSource`]: one read-only tool of a registered connector (a live Slack, Drive or Zoom pull).
pub mod connector;
pub mod folder;
pub mod slack;
pub mod vtt;

use std::path::{Path, PathBuf};

/// Files one adapter reads at most, and bytes of one file (a larger file is skipped, never half read).
pub const FILES_MAX: usize = 20_000;
pub const FILE_MAX: u64 = 8 << 20;

/// Regular files under `root` (links are never followed), sorted by path, with `keep` deciding by file name.
pub(crate) fn walk(root: &Path, keep: &dyn Fn(&str) -> bool) -> Result<Vec<PathBuf>, String> {
    let mut out = vec![];
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let rd = std::fs::read_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        for ent in rd.flatten() {
            let Ok(ty) = ent.file_type() else { continue };
            let path = ent.path();
            if ty.is_symlink() {
                continue;
            }
            if ty.is_dir() {
                stack.push(path);
            } else if ty.is_file() {
                let name = ent.file_name().to_string_lossy().to_lowercase();
                if keep(&name) {
                    out.push(path);
                }
            }
        }
    }
    out.sort();
    out.truncate(FILES_MAX);
    Ok(out)
}

pub(crate) fn rel(root: &Path, p: &Path) -> String {
    p.strip_prefix(root)
        .unwrap_or(p)
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/")
}

pub(crate) fn mtime_ms(p: &Path) -> i64 {
    std::fs::metadata(p)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_millis() as i64)
}

/// Days since 1970-01-01 of a civil date (proleptic Gregorian).
pub(crate) fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

#[cfg(test)]
pub(crate) fn temp(tag: &str) -> PathBuf {
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let p = std::env::temp_dir().join(format!("seq-corpus-{tag}-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}
