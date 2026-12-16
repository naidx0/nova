//! What another of the person's computers is shown of a thread this computer runs: its files (pictures, web pages and
//! text, only under the thread's own folder) and its artifacts, in pages that each fit one frame of the `env` channel.
//! Connect answers these (`seq_shell::peers::connect`), so the device circle and a current admission both stand before
//! any of them runs.
use super::*;
use std::path::Component;

/// Bytes of a file or an artifact one page gives at most: as base64 in JSON it stays well inside one frame.
pub const PAGE: usize = 256 * 1024;
/// Bytes of a whole file another computer is shown at most.
pub const FILE_MAX: u64 = 8 * 1024 * 1024;
/// Bytes of one artifact listing at most, as JSON.
const ARTIFACTS_BYTES: usize = 256 * 1024;

/// What a thread with no folder is told.
pub const NO_FOLDER: &str = "That thread has no folder on its computer.";
/// What a path that leads out of the thread's folder is told.
pub const NOT_IN_THREAD: &str = "That file is outside the thread's folder.";
/// What a file that is no picture, page or text is told.
pub const NOT_SHOWN: &str = "Only pictures, web pages and text open from another computer.";
/// What a file larger than [`FILE_MAX`] is told.
pub const TOO_LARGE: &str = "That file is too large to open from another computer.";
/// What a file whose bytes are not the picture its name says is told.
pub const NOT_A_PICTURE: &str = "That file is not the picture its name says.";

/// A page of a file or of an artifact: from byte `offset`, at most [`PAGE`] bytes of `total`.
#[derive(Debug, Clone, PartialEq)]
pub struct Page {
    /// The file's real path here, or the artifact's path.
    pub path: String,
    /// `image/png`, `image/jpeg`, `image/gif`, `image/webp`, `text/html` or `text/plain`.
    pub mime: &'static str,
    pub offset: u64,
    pub total: u64,
    pub bytes: Vec<u8>,
}

/// Thread `uid`, one this computer owns and that is not imported: its id here.
fn owned(store: &Store, uid: &str) -> Result<i64, ApiError> {
    let id = (store.thread_with_uid(uid).map_err(ApiError::invalid)?)
        .ok_or_else(|| ApiError::not_found(NO_THREAD))?;
    if store.imported_key(id)?.is_some() {
        return Err(ApiError::not_found(NO_THREAD));
    }
    if store.thread_owner(id).map_err(ApiError::invalid)?.is_some() {
        return Err(ApiError::refused(NOT_OWNED));
    }
    Ok(id)
}

/// The folder thread `uid` runs in here: its worktree, else its project.
pub fn thread_folder(store: &Store, uid: &str) -> Result<PathBuf, ApiError> {
    let t = store
        .thread(owned(store, uid)?)?
        .ok_or_else(|| ApiError::not_found(NO_THREAD))?;
    (t.worktree.map(|w| w.path).or(t.project))
        .map(PathBuf::from)
        .ok_or_else(|| ApiError::not_found(NO_FOLDER))
}

/// What a file is shown as, by its name and its first bytes: a picture only when its bytes are the picture its name
/// says, a page (`.html`, `.htm`) or text only with no zero byte in `head`.
pub fn shown_as(name: &Path, head: &[u8]) -> Result<&'static str, ApiError> {
    let ext = (name.extension().and_then(|e| e.to_str()))
        .unwrap_or("")
        .to_ascii_lowercase();
    let picture = match ext.as_str() {
        "png" => Some(("image/png", head.starts_with(b"\x89PNG\r\n\x1a\n"))),
        "jpg" | "jpeg" => Some(("image/jpeg", head.starts_with(&[0xFF, 0xD8, 0xFF]))),
        "gif" => Some((
            "image/gif",
            head.starts_with(b"GIF87a") || head.starts_with(b"GIF89a"),
        )),
        "webp" => Some((
            "image/webp",
            head.len() >= 12 && head.starts_with(b"RIFF") && &head[8..12] == b"WEBP",
        )),
        _ => None,
    };
    match picture {
        Some((mime, true)) => Ok(mime),
        Some(_) => Err(ApiError::refused(NOT_A_PICTURE)),
        None if head.contains(&0) => Err(ApiError::refused(NOT_SHOWN)),
        None if matches!(ext.as_str(), "html" | "htm") => Ok("text/html"),
        None => Ok("text/plain"),
    }
}

/// A page of the file `path` names (relative to `folder`, or absolute) from byte `offset`: only a regular file inside
/// `folder` once links are followed, never a secret nor inside one of Sequence's own folders (`own`) below it, at most
/// [`FILE_MAX`] bytes, shown as [`shown_as`] says.
pub fn thread_file(
    folder: &Path,
    path: &str,
    offset: u64,
    own: &[PathBuf],
) -> Result<Page, ApiError> {
    use std::io::{Read, Seek, SeekFrom};
    let root = real(folder).ok_or_else(|| ApiError::not_found(NO_FOLDER))?;
    // An own folder the thread runs inside (a worktree Sequence keeps) does not hide the thread's own files.
    let own: Vec<PathBuf> = (own.iter().filter_map(|o| real(o)))
        .filter(|o| !root.starts_with(o))
        .collect();
    let roots = Roots {
        home: None,
        projects: vec![root.clone()],
        own,
    };
    let outside = |e: ApiError| match e.message.as_str() {
        OUTSIDE => ApiError::refused(NOT_IN_THREAD),
        _ => e,
    };
    let named = Path::new(path.trim());
    let joined = if named.is_absolute() {
        named.to_path_buf()
    } else if (named.components()).all(|c| matches!(c, Component::Normal(_) | Component::CurDir)) {
        root.join(named)
    } else {
        return Err(ApiError::refused(NOT_IN_THREAD));
    };
    let real = roots.allows(&shown(&joined)).map_err(outside)?;
    let unreadable = |e: std::io::Error| ApiError::invalid(format!("Could not read {path}: {e}"));
    let mut f = match open_unlinked(&real) {
        Ok(f) => f,
        Err(_) if is_link(&real) => return Err(ApiError::refused(NOT_IN_THREAD)),
        Err(_) if std::fs::symlink_metadata(&real).is_ok_and(|m| m.is_dir()) => {
            return Err(ApiError::invalid(format!("{path} is not a file.")))
        }
        Err(_) => return Err(ApiError::not_found(format!("{path} is not there."))),
    };
    // What was opened, not the name again: a link swapped in after the check is not followed.
    let meta = f.metadata().map_err(unreadable)?;
    if meta.file_type().is_symlink() {
        return Err(ApiError::refused(NOT_IN_THREAD));
    }
    if !meta.is_file() {
        return Err(ApiError::invalid(format!("{path} is not a file.")));
    }
    let opened = opened_path(&f).ok_or_else(|| ApiError::refused(NOT_IN_THREAD))?;
    roots.shows(&opened).map_err(outside)?;
    let total = meta.len();
    if total > FILE_MAX {
        return Err(ApiError::refused(TOO_LARGE));
    }
    if offset > total {
        return Err(ApiError::invalid("That is past the end of the file."));
    }
    let mut head = Vec::new();
    (f.by_ref().take(TEXT_PROBE as u64))
        .read_to_end(&mut head)
        .map_err(unreadable)?;
    let mime = shown_as(&real, &head)?;
    f.seek(SeekFrom::Start(offset)).map_err(unreadable)?;
    let mut bytes = Vec::new();
    f.take(PAGE as u64)
        .read_to_end(&mut bytes)
        .map_err(unreadable)?;
    Ok(Page {
        path: shown(&real),
        mime,
        offset,
        total,
        bytes,
    })
}

/// Thread `uid`'s newest artifacts, oldest first, each with `turn`: the uid of the prompt whose turn made it (null when
/// none is known). At most [`ARTIFACTS_BYTES`] as JSON; content is read a page at a time ([`artifact_page`]).
pub fn thread_artifacts(store: &Store, uid: &str) -> Result<Vec<Value>, ApiError> {
    let id = owned(store, uid)?;
    let page = store.artifacts_meta_page(id, None)?.items;
    let (Some(first), Some(last)) = (page.first(), page.last()) else {
        return Ok(vec![]);
    };
    let turns = store.artifact_turns(id, first.id.min(last.id), first.id.max(last.id))?;
    let mut out = vec![];
    let mut bytes = 0;
    for a in page.iter().rev() {
        let turn = match turns.get(&a.id) {
            Some(m) => store.message_uid(*m)?,
            None => None,
        };
        let mut v = json!(a);
        v["turn"] = json!(turn);
        bytes += v.to_string().len();
        if bytes > ARTIFACTS_BYTES {
            break;
        }
        out.push(v);
    }
    out.reverse();
    Ok(out)
}

/// A page of artifact `artifact` of thread `uid` from byte `offset`: an HTML one as `text/html`, any other as text.
pub fn artifact_page(
    store: &Store,
    uid: &str,
    artifact: i64,
    offset: u64,
) -> Result<Page, ApiError> {
    let id = owned(store, uid)?;
    let a = (store.artifact(artifact)?)
        .filter(|a| a.thread_id == id)
        .ok_or_else(|| ApiError::not_found("That artifact is not in this thread."))?;
    let html = [&a.kind, &a.language]
        .iter()
        .any(|k| k.eq_ignore_ascii_case("html"))
        || a.path.to_ascii_lowercase().ends_with(".html");
    let bytes = a.content.into_bytes();
    let total = bytes.len() as u64;
    if offset > total {
        return Err(ApiError::invalid("That is past the end of the artifact."));
    }
    let start = offset as usize;
    let end = (start + PAGE).min(bytes.len());
    Ok(Page {
        path: a.path,
        mime: if html { "text/html" } else { "text/plain" },
        offset,
        total,
        bytes: bytes[start..end].to_vec(),
    })
}

#[cfg(test)]
mod tests;
