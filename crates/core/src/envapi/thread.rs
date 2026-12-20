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
/// What a document, film or sound whose bytes are not the type its name says is told.
pub const NOT_ITS_TYPE: &str = "That file is not the type its name says.";

/// What a picture no prompt of the thread pasted (or one outside the attachments folder) is told.
pub const NOT_PASTED: &str = "That picture was not pasted into this thread.";

/// A page of a file or of an artifact: from byte `offset`, at most [`PAGE`] bytes of `total`.
#[derive(Debug, Clone, PartialEq)]
pub struct Page {
    /// The file's real path here, or the artifact's path.
    pub path: String,
    /// What [`shown_as`] says: a picture, a PDF, a film, a sound, `text/html` or `text/plain`.
    pub mime: &'static str,
    pub offset: u64,
    pub total: u64,
    pub bytes: Vec<u8>,
}

/// Thread `uid`, one this computer owns and that is not imported: its id here.
pub fn owned(store: &Store, uid: &str) -> Result<i64, ApiError> {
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

/// Keep the owner's spelling for display. Check both names without exposing a link's target.
pub fn display_folder(folder: &Path) -> Option<&str> {
    if !folder.is_absolute() || crate::secret_paths::secret_path(folder) {
        return None;
    }
    let real = folder.canonicalize().ok()?;
    (real.is_dir() && !crate::secret_paths::secret_path(&real)).then_some(folder.to_str()?)
}

/// The brands of an ISO media file's `ftyp` box (MP4, QuickTime, M4A, AVIF), major first; none when `head` has none.
fn brands(head: &[u8]) -> Vec<&[u8]> {
    if head.len() < 16 || &head[4..8] != b"ftyp" {
        return vec![];
    }
    let size = u32::from_be_bytes([head[0], head[1], head[2], head[3]]) as usize;
    if size < 16 || size > head.len() || !size.is_multiple_of(4) {
        return vec![];
    }
    let (compatible, _) = head[16..size].as_chunks::<4>();
    std::iter::once(&head[8..12])
        .chain(compatible.iter().map(|b| b.as_slice()))
        .collect()
}

/// What a file is shown as, by its name and its first bytes: a picture, a PDF, a film or a sound only when its bytes
/// start as that format does, a page (`.html`, `.htm`) or text (a drawing, a table and a notebook among them) only
/// with no zero byte in `head`.
pub fn shown_as(name: &Path, head: &[u8]) -> Result<&'static str, ApiError> {
    let ext = (name.extension().and_then(|e| e.to_str()))
        .unwrap_or("")
        .to_ascii_lowercase();
    let brands = brands(head);
    let avif = brands.iter().any(|b| matches!(*b, b"avif" | b"avis"));
    let iso = !avif
        && brands.iter().any(|b| {
            matches!(
                *b,
                b"isom"
                    | b"iso2"
                    | b"iso3"
                    | b"iso4"
                    | b"iso5"
                    | b"iso6"
                    | b"mp41"
                    | b"mp42"
                    | b"M4A "
                    | b"M4V "
                    | b"qt  "
                    | b"avc1"
                    | b"dash"
            )
        });
    let riff = |kind: &[u8]| head.len() >= 12 && head.starts_with(b"RIFF") && &head[8..12] == kind;
    let picture = match ext.as_str() {
        "png" => Some(("image/png", head.starts_with(b"\x89PNG\r\n\x1a\n"))),
        "jpg" | "jpeg" => Some(("image/jpeg", head.starts_with(&[0xFF, 0xD8, 0xFF]))),
        "gif" => Some((
            "image/gif",
            head.starts_with(b"GIF87a") || head.starts_with(b"GIF89a"),
        )),
        "webp" => Some(("image/webp", riff(b"WEBP"))),
        "avif" => Some(("image/avif", avif)),
        "bmp" => Some(("image/bmp", head.len() >= 14 && head.starts_with(b"BM"))),
        // An icon directory with at least one image in it.
        "ico" => Some((
            "image/x-icon",
            head.len() >= 6 && head.starts_with(&[0, 0, 1, 0]) && head[4..6] != [0, 0],
        )),
        _ => None,
    };
    // A MOV may start with a QuickTime atom of its own in place of `ftyp`.
    let atom = head.len() >= 8
        && matches!(
            &head[4..8],
            b"moov" | b"mdat" | b"wide" | b"free" | b"skip" | b"pnot"
        );
    // An MP3 starts with its tags or with a frame's sync bits and a layer (an AAC stream's layer is 0).
    let mp3 = head.starts_with(b"ID3")
        || (head.len() >= 2 && head[0] == 0xFF && head[1] & 0xE0 == 0xE0 && head[1] & 0x06 != 0);
    let media = match ext.as_str() {
        "pdf" => Some(("application/pdf", head.starts_with(b"%PDF-"))),
        "mp4" | "m4v" => Some(("video/mp4", iso)),
        "mov" => Some(("video/quicktime", iso || atom)),
        "webm" => Some(("video/webm", head.starts_with(&[0x1A, 0x45, 0xDF, 0xA3]))),
        "mp3" => Some(("audio/mpeg", mp3)),
        "wav" => Some(("audio/wav", riff(b"WAVE"))),
        "ogg" => Some(("audio/ogg", head.starts_with(b"OggS"))),
        "m4a" => Some(("audio/mp4", iso)),
        _ => None,
    };
    match (picture, media) {
        (Some((mime, true)), _) | (_, Some((mime, true))) => Ok(mime),
        (Some(_), _) => Err(ApiError::refused(NOT_A_PICTURE)),
        (_, Some(_)) => Err(ApiError::refused(NOT_ITS_TYPE)),
        _ if head.contains(&0) => Err(ApiError::refused(NOT_SHOWN)),
        _ if matches!(ext.as_str(), "html" | "htm") => Ok("text/html"),
        _ => Ok("text/plain"),
    }
}

fn thread_roots(root: &Path, own: &[PathBuf]) -> Roots {
    // An own folder the thread runs inside (a worktree Sequence keeps) does not hide the thread's own files.
    let own: Vec<PathBuf> = (own.iter().filter_map(|o| real(o)))
        .filter(|o| !root.starts_with(o))
        .collect();
    Roots {
        home: None,
        projects: vec![root.to_path_buf()],
        own,
    }
}

/// Check a card's name before following any links. Only an absent, allowed file can use a saved version.
pub fn output_missing(root: &Path, path: &Path, own: &[PathBuf]) -> Result<bool, ApiError> {
    thread_roots(root, own).shows(path)?;
    crate::worktree::refuse_links(root, path).map_err(|_| ApiError::refused(NOT_IN_THREAD))?;
    path.try_exists()
        .map(|exists| !exists)
        .map_err(|_| ApiError::refused(NOT_IN_THREAD))
}

/// The file `path` names (relative to `folder`, or absolute), open: only a regular file inside `folder` once links are
/// followed, checked again by the handle, never a secret nor inside one of Sequence's own folders (`own`) below it.
fn open_in(
    folder: &Path,
    path: &str,
    own: &[PathBuf],
) -> Result<(PathBuf, std::fs::File, std::fs::Metadata), ApiError> {
    let root = real(folder).ok_or_else(|| ApiError::not_found(NO_FOLDER))?;
    let roots = thread_roots(&root, own);
    let outside = |e: ApiError| match e.message.as_str() {
        OUTSIDE => ApiError::refused(NOT_IN_THREAD),
        _ => e,
    };
    let named = Path::new(path.trim());
    // Absolute paths are judged after resolution. Relative paths may never walk up.
    let joined = if named.is_absolute() {
        named.to_path_buf()
    } else if (named.components()).all(|c| matches!(c, Component::Normal(_) | Component::CurDir)) {
        root.join(named)
    } else {
        return Err(ApiError::refused(NOT_IN_THREAD));
    };
    let real = roots.allows(&shown(&joined)).map_err(outside)?;
    let (f, meta) = open_allowed(&roots, &real, path).map_err(outside)?;
    Ok((real, f, meta))
}

/// Locate even a file that may only be revealed. For a system-open candidate, bind the decision to the bytes
/// read from the validated handle so the host can check them again at the handoff.
pub fn thread_path(
    folder: &Path,
    path: &str,
    own: &[PathBuf],
) -> Result<(PathBuf, std::fs::Metadata, Option<String>), ApiError> {
    let (real, file, meta) = open_in(folder, path, own)?;
    let probe = system_probe(&real, file, &meta);
    Ok((real, meta, probe))
}

/// Only for an export Nova just materialized inside its private store. No general read access to the store.
pub fn verified_export(
    path: &Path,
    content: &[u8],
) -> std::io::Result<Option<(std::fs::Metadata, Option<String>)>> {
    use std::io::{Read, Seek};
    let mut file = open_exact(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() || !meta.permissions().readonly() || meta.len() != content.len() as u64 {
        return Ok(None);
    }
    let mut bytes = vec![0; content.len()];
    file.read_exact(&mut bytes)?;
    if bytes != content {
        return Ok(None);
    }
    file.rewind()?;
    let probe = system_probe(path, file, &meta);
    Ok(Some((meta, probe)))
}

fn system_probe(real: &Path, mut file: std::fs::File, meta: &std::fs::Metadata) -> Option<String> {
    use std::io::Read;
    #[cfg(unix)]
    if std::os::unix::fs::MetadataExt::mode(meta) & 0o111 != 0 {
        return None;
    }
    let mut head = vec![0; meta.len().min(TEXT_PROBE as u64) as usize];
    (file.read_exact(&mut head).is_ok()
        && opened_path(&file).as_deref() == Some(real)
        && opens_with_system(real, &head))
    .then(|| crate::proof::sha256_hex(&head))
}

/// Only a known extension with a matching header. Pages, scripts, shortcuts and unknown types are reveal-only.
fn opens_with_system(name: &Path, head: &[u8]) -> bool {
    let ext = name
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let text = head
        .strip_prefix(b"\xef\xbb\xbf")
        .unwrap_or(head)
        .trim_ascii_start();
    if text.starts_with(b"#!") || text.starts_with(b"MZ") || text.starts_with(b"\x7fELF") {
        return false;
    }
    let zip = head.starts_with(b"PK\x03\x04") || head.starts_with(b"PK\x05\x06");
    match ext.as_str() {
        "txt" | "md" | "csv" | "tsv" | "json" | "jsonl" | "ipynb" | "gltf" => {
            !head.contains(&0)
                && match std::str::from_utf8(head) {
                    Ok(_) => true,
                    // The probe can end inside a multibyte character.
                    Err(e) => head.len() == TEXT_PROBE && e.error_len().is_none(),
                }
        }
        "pdf" | "png" | "jpg" | "jpeg" | "gif" | "webp" | "avif" | "bmp" | "ico" | "mp4"
        | "m4v" | "mov" | "webm" | "mp3" | "wav" | "ogg" | "m4a" => shown_as(name, head).is_ok(),
        "docx" | "xlsx" | "pptx" | "odt" | "ods" | "odp" | "epub" | "pages" | "numbers" | "key"
        | "zip" => zip,
        "doc" | "xls" | "ppt" => head.starts_with(b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1"),
        "rtf" => head.starts_with(b"{\\rtf"),
        "tif" | "tiff" => head.starts_with(b"II*\0") || head.starts_with(b"MM\0*"),
        "heic" => brands(head).iter().any(|b| matches!(*b, b"heic" | b"heix")),
        "psd" => head.starts_with(b"8BPS"),
        "mkv" => head.starts_with(b"\x1a\x45\xdf\xa3"),
        "avi" => head.starts_with(b"RIFF") && head.get(8..12) == Some(b"AVI "),
        "flac" => head.starts_with(b"fLaC"),
        "aac" => head.len() >= 2 && head[0] == 0xff && head[1] & 0xf6 == 0xf0,
        "tar" => head.get(257..262) == Some(b"ustar"),
        "gz" | "tgz" => head.starts_with(b"\x1f\x8b\x08"),
        "7z" => head.starts_with(b"7z\xbc\xaf\x27\x1c"),
        "rar" => head.starts_with(b"Rar!\x1a\x07"),
        "parquet" => head.starts_with(b"PAR1"),
        "sqlite" | "db" => head.starts_with(b"SQLite format 3\0"),
        "stl" => text.starts_with(b"solid ") && !head.contains(&0),
        "glb" => head.starts_with(b"glTF"),
        "ttf" => head.starts_with(b"\0\x01\0\0"),
        "otf" => head.starts_with(b"OTTO"),
        "woff" => head.starts_with(b"wOFF"),
        "woff2" => head.starts_with(b"wOF2"),
        _ => false,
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
    let (real, mut f, meta) = open_in(folder, path, own)?;
    let unreadable = |e: std::io::Error| ApiError::invalid(format!("Could not read {path}: {e}"));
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

/// What a missing file a guest names is told: never the host's own path for it.
pub const NOT_THERE: &str = "That file is not there.";

/// The path a guest of a shared coding thread names: relative to the thread's folder and plain names only, so no
/// absolute path, drive, `.` or `..` ever reaches the file system. No name ends in a dot or a space or holds a colon:
/// Windows reads `deploy.pem.`, `.git /config` and `deploy.pem::$DATA` as the file without them.
pub fn guest_path(path: &str) -> Result<&Path, ApiError> {
    let p = Path::new(path);
    let plain = |c: Component| match c {
        Component::Normal(n) => n
            .to_str()
            .is_some_and(|n| !n.ends_with(['.', ' ']) && !n.contains(':')),
        _ => false,
    };
    if path.is_empty() || path.len() > 4096 || !p.components().all(plain) {
        return Err(ApiError::refused(NOT_IN_THREAD));
    }
    Ok(p)
}

/// A private key kept as a loose file in a project (`id_ed25519`, `server.pem`): never shown to a guest.
fn key_file(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    let ext = name.rsplit_once('.').map_or("", |(_, e)| e);
    matches!(ext, "pem" | "key" | "p12" | "pfx" | "jks" | "keystore")
        || (name.starts_with("id_") && !name.contains('.'))
}

/// A name under a thread's folder that is in git's own folder or is a private key.
fn hidden_name(rel: &Path) -> bool {
    let in_git = (rel.components()).any(|c| c.as_os_str().eq_ignore_ascii_case(".git"));
    let leaf = rel.file_name().and_then(|n| n.to_str()).unwrap_or("");
    in_git || key_file(leaf)
}

/// Whether a guest may see `name` (a [`guest_path`]) of the thread's folder `folder`: nothing in git's own folder,
/// no secret ([`crate::secret_paths::secret_path`]) or private key, nothing in one of Sequence's own folders (`own`)
/// unless the thread runs inside it.
pub fn guest_may_see(folder: &Path, name: &str, own: &[PathBuf]) -> bool {
    let Ok(rel) = guest_path(name) else {
        return false;
    };
    let Some(root) = real(folder) else {
        return false;
    };
    let at = root.join(rel);
    !hidden_name(rel)
        && !crate::secret_paths::secret_path(&at)
        && !(own.iter().filter_map(|o| real(o)))
            .any(|o| !root.starts_with(&o) && at.starts_with(&o))
}

/// A page of the file a guest names, from byte `offset`: a [`guest_path`] the guest may see ([`guest_may_see`]), then
/// [`thread_file`]'s checks (links followed, still inside the folder), at most `max` bytes in all. The page names the
/// file as the guest did, never by the host's own path.
pub fn guest_file(
    folder: &Path,
    path: &str,
    offset: u64,
    own: &[PathBuf],
    max: u64,
) -> Result<Page, ApiError> {
    guest_path(path)?;
    if !guest_may_see(folder, path, own) {
        return Err(ApiError::refused(SECRET));
    }
    let mut page = thread_file(folder, path, offset, own).map_err(|e| match e.code {
        "not_found" => ApiError::not_found(NOT_THERE),
        _ => e,
    })?;
    // The name as the file system resolved it (a link inside the folder, a Windows short name such as `GIT~1`) is held
    // to the same rules as the name the guest gave.
    let root = real(folder).ok_or_else(|| ApiError::not_found(NO_FOLDER))?;
    let resolved = real(Path::new(&page.path)).ok_or_else(|| ApiError::not_found(NOT_THERE))?;
    let rel = (resolved.strip_prefix(&root)).map_err(|_| ApiError::refused(NOT_IN_THREAD))?;
    if hidden_name(rel) {
        return Err(ApiError::refused(SECRET));
    }
    if page.total > max {
        return Err(ApiError::refused(TOO_LARGE));
    }
    // A guest's window opens text only: it is shown the text and the pictures it always was, never a document,
    // film or sound.
    if !(page.mime.starts_with("text/")
        || matches!(
            page.mime,
            "image/png" | "image/jpeg" | "image/gif" | "image/webp"
        ))
    {
        return Err(ApiError::refused(NOT_SHOWN));
    }
    page.path = path.to_owned();
    Ok(page)
}

/// Whether `name` is a picture's name as the app saves a pasted one: `<13 digits>-<24 hex>.<png|jpg|gif|webp>`.
fn pasted_name(name: &str) -> bool {
    let Some((stem, ext)) = name.split_once('.') else {
        return false;
    };
    let Some((time, id)) = stem.split_once('-') else {
        return false;
    };
    matches!(ext, "png" | "jpg" | "gif" | "webp")
        && time.len() == 13
        && time.bytes().all(|b| b.is_ascii_digit())
        && id.len() == 24
        && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// The paths `prompt` pastes: each `@path` or `@"path"` (JSON-quoted when it has a space) at the start of a line or
/// after a space, as the composer writes a pasted picture.
fn pasted_paths(prompt: &str) -> Vec<String> {
    let mut out = vec![];
    let mut rest = prompt;
    let mut start = true;
    while let Some(i) = rest.find('@') {
        let before = &rest[..i];
        let after = &rest[i + 1..];
        if (before.is_empty() && start) || before.ends_with(char::is_whitespace) {
            let path = if after.starts_with('"') {
                (serde_json::Deserializer::from_str(after).into_iter::<String>())
                    .next()
                    .and_then(Result::ok)
            } else {
                Some(
                    after
                        .split(char::is_whitespace)
                        .next()
                        .unwrap_or("")
                        .to_string(),
                )
            };
            out.extend(path.filter(|p| !p.is_empty()));
        }
        start = false;
        rest = after;
    }
    out
}

/// Whether a prompt of thread `id` pasted `path`, the picture named `name`. The prompts are found by the name, which
/// a prompt never escapes; a quoted path's backslashes are (`C:\\Users\\...`), so the path itself is compared only
/// once parsed.
fn pasted_by(store: &Store, id: i64, name: &str, path: &str) -> Result<bool, ApiError> {
    let prompts = store.prompts_containing(id, name)?;
    Ok((prompts.iter()).any(|p| pasted_paths(p).iter().any(|p| p == path)))
}

/// A page of the picture at `path` that a prompt of thread `id` pasted (its own `@path`), from byte `offset`: only a
/// file named as the app names a pasted picture, directly inside `dir` (the attachments folder) once links are
/// followed, a regular file, at most [`FILE_MAX`] bytes, and a picture by its bytes. Anything else is [`NOT_PASTED`].
pub fn pasted(
    store: &Store,
    id: i64,
    dir: Option<&Path>,
    path: &str,
    offset: u64,
) -> Result<Page, ApiError> {
    let no = || ApiError::refused(NOT_PASTED);
    let given = dir.ok_or_else(no)?;
    let dir = real(given).ok_or_else(no)?;
    let named = Path::new(path);
    let name = (named.file_name().and_then(|n| n.to_str()))
        .filter(|n| pasted_name(n))
        .ok_or_else(no)?;
    // Absolute, with no `.` or `..` part, named in the folder itself (as the app wrote it, or its real path) and still
    // there once links are followed: never through a link to it from elsewhere.
    let parent = named.parent();
    if !named.is_absolute()
        || !(named.components()).all(|c| {
            matches!(
                c,
                Component::RootDir | Component::Prefix(_) | Component::Normal(_)
            )
        })
        || (parent != Some(given) && parent != Some(dir.as_path()))
        || parent.and_then(real).as_deref() != Some(dir.as_path())
    {
        return Err(no());
    }
    if !pasted_by(store, id, name, path)? {
        return Err(no());
    }
    let page = thread_file(&dir, name, offset, &[]).map_err(|e| match e.message.as_str() {
        NOT_IN_THREAD => no(),
        _ => e,
    })?;
    if !page.mime.starts_with("image/") {
        return Err(ApiError::refused(NOT_A_PICTURE));
    }
    Ok(page)
}

/// [`pasted`] for thread `uid`, one this computer runs: what another computer of the circle is answered.
pub fn pasted_page(
    store: &Store,
    uid: &str,
    dir: Option<&Path>,
    path: &str,
    offset: u64,
) -> Result<Page, ApiError> {
    pasted(store, owned(store, uid)?, dir, path, offset)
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
