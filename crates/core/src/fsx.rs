//! Reading files that may be hostile: a link to `/dev/zero`, a FIFO, a file of any size.

/// What [`read_capped`] found.
#[derive(Debug, Default, PartialEq)]
pub enum Capped {
    /// Not there, or not readable.
    #[default]
    Missing,
    /// More than `max` bytes, or not a regular file (a device, a FIFO): nothing was read.
    TooLarge,
    Bytes(Vec<u8>),
}

/// The bytes of a regular file of at most `max` bytes. The kind is checked on the path before it is opened (opening a
/// FIFO waits for a writer), and the read stops at `max + 1` bytes even if the file grows while it is read.
pub fn read_capped(path: &std::path::Path, max: usize) -> Capped {
    use std::io::Read;
    let Ok(meta) = std::fs::metadata(path) else {
        return Capped::Missing;
    };
    if !meta.is_file() || meta.len() > max as u64 {
        return Capped::TooLarge;
    }
    let Ok(f) = std::fs::File::open(path) else {
        return Capped::Missing;
    };
    let mut buf = Vec::new();
    if f.take(max as u64 + 1).read_to_end(&mut buf).is_err() {
        return Capped::Missing;
    }
    if buf.len() > max {
        return Capped::TooLarge;
    }
    Capped::Bytes(buf)
}

/// The last `max` bytes of a regular file, read from the end (a 50 MB log costs one small read).
pub fn read_tail(path: &std::path::Path, max: u64) -> Vec<u8> {
    use std::io::{Read, Seek, SeekFrom};
    let Ok(meta) = std::fs::metadata(path) else {
        return vec![];
    };
    if !meta.is_file() {
        return vec![];
    }
    let Ok(mut f) = std::fs::File::open(path) else {
        return vec![];
    };
    if f.seek(SeekFrom::Start(meta.len().saturating_sub(max)))
        .is_err()
    {
        return vec![];
    }
    let mut buf = Vec::new();
    let _ = f.take(max).read_to_end(&mut buf);
    buf
}

/// A file the pane may show.
#[derive(Debug, Clone, serde::Serialize, PartialEq)]
pub struct Preview {
    /// The path from the project folder, `/` separated.
    pub path: String,
    pub text: String,
    /// The file is longer than what is shown (the first 256 KB are).
    pub truncated: bool,
    /// The file is not text: nothing is shown.
    pub binary: bool,
}

const PREVIEW_MAX: usize = 256 * 1024;

/// `path` (relative to `root`, or absolute) when it is a regular file inside `root` after links are followed: the
/// real file, its metadata and its path from `root`, `/` separated. Anything else (outside, missing, a FIFO or
/// device) is an error with a plain sentence.
fn contained(
    root: &std::path::Path,
    path: &str,
) -> Result<(std::path::PathBuf, std::fs::Metadata, String), String> {
    let root = std::fs::canonicalize(root).map_err(|_| "The project folder is gone".to_string())?;
    let wanted = std::path::Path::new(path);
    let joined = if wanted.is_absolute() {
        wanted.to_path_buf()
    } else {
        root.join(wanted)
    };
    let real =
        std::fs::canonicalize(&joined).map_err(|_| format!("{path} is not in this project"))?;
    if !real.starts_with(&root) {
        return Err(format!("{path} is outside this project"));
    }
    let meta = std::fs::metadata(&real).map_err(|_| format!("{path} is not in this project"))?;
    if !meta.is_file() {
        return Err(format!("{path} is not a file"));
    }
    let rel = real
        .strip_prefix(&root)
        .map(|p| p.to_string_lossy().replace('\\', "/"))
        .unwrap_or_default();
    Ok((real, meta, rel))
}

/// Open `path` when it is a regular file inside `root` ([`contained`]).
pub fn preview_in(root: &std::path::Path, path: &str) -> Result<Preview, String> {
    use std::io::Read;
    let (real, meta, rel) = contained(root, path)?;
    let mut buf = Vec::new();
    std::fs::File::open(&real)
        .and_then(|f| f.take(PREVIEW_MAX as u64).read_to_end(&mut buf))
        .map_err(|e| format!("Could not read {path}: {e}"))?;
    let truncated = meta.len() > PREVIEW_MAX as u64;
    if buf[..buf.len().min(8192)].contains(&0) {
        return Ok(Preview {
            path: rel,
            text: String::new(),
            truncated,
            binary: true,
        });
    }
    Ok(Preview {
        path: rel,
        text: String::from_utf8_lossy(&buf).into_owned(),
        truncated,
        binary: false,
    })
}

const IMAGE_MAX: u64 = 8 * 1024 * 1024;

/// The picture at `path` when it is an image file inside `root` ([`contained`]), by its extension: its MIME type and
/// its bytes, at most 8 MB.
pub fn image_in(root: &std::path::Path, path: &str) -> Result<(&'static str, Vec<u8>), String> {
    let (real, meta, _) = contained(root, path)?;
    let ext = real
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let mime = match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "avif" => "image/avif",
        _ => return Err(format!("{path} is not an image")),
    };
    if meta.len() > IMAGE_MAX {
        return Err(format!("{path} is too large to show"));
    }
    let bytes = std::fs::read(&real).map_err(|e| format!("Could not read {path}: {e}"))?;
    Ok((mime, bytes))
}
