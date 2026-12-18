//! What one of the person's computers tells the others about itself, so every computer on the account can show the
//! others: its name and system, its threads, its projects, and its folders and files under the roots it allows. The
//! person's other computers ask over the sealed `env` channel (`seq_peer::env`, served by `seq_shell::peers::env`),
//! which answers only the device circle. One command name and one JSON argument object in, one JSON value or
//! `{ code, message }` out, as [`crate::chatapi`]; the names and shapes are docs/CORE-API.md "Your computers as one
//! place", and a test keeps [`COMMANDS`] and that table the same set.
//!
//! Browsing is bounded: a listing gives at most [`DIR_MAX`] entries and a read at most [`READ_PAGE`] bytes. A path is
//! answered only under the computer's [`Roots`] (its home folder and its project folders), never inside a folder
//! Sequence keeps its own data in, and never a place people keep secrets (`secret_paths::secret_path`), after links are
//! followed.
use crate::chatapi::ApiError;
use crate::store::Store;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

pub const COMMANDS: &[&str] = &[
    "env_describe",
    "threads_list",
    "thread_messages",
    "projects_list",
    "dir_list",
    "file_read",
];

/// Entries one `dir_list` gives at most; `more` says the folder holds more.
pub const DIR_MAX: usize = 500;
/// Entries one `dir_list` looks at at most; past them `more` says there may be more.
pub const SCAN_MAX: usize = 4 * DIR_MAX;
/// Bytes of a file one `file_read` gives at most; `total` says how long it is.
pub const READ_PAGE: usize = 64 * 1024;
/// Threads one `threads_list` gives at most, and a computer's shell holds at most.
pub const THREADS_MAX: usize = 200;
/// Questions a computer's shell holds at most (there are few).
pub const APPROVALS_MAX: usize = 32;
/// Bytes a whole shell takes as JSON at most, so it always fits one item of a watch: what bounds it is the counts
/// above and the characters below (each at most six bytes as JSON).
pub const SHELL_BYTES: usize = 320 * 1024;
/// Characters of a thread's title, and of a question's label, a shell gives at most.
const SHELL_TEXT_MAX: usize = 120;
/// Characters of a status, a question's id and its tool a shell gives at most.
const SHELL_WORD_MAX: usize = 64;

/// `s`, cut to its first `max` characters.
fn clip(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}
/// Finished messages one `thread_messages` gives at most.
pub const MESSAGES_PAGE: usize = 100;
/// Bytes of message bodies one `thread_messages` gives at most (the first message always goes), so a page fits a frame.
pub const MESSAGES_BYTES: usize = 256 * 1024;
/// Bytes of one message's body a page gives at most; a longer one is cut and says so (`cut`).
pub const MESSAGE_MAX: usize = 64 * 1024;

/// What a thread this computer does not hold is told.
pub const NO_THREAD: &str = "That thread is not on this computer.";
/// What a copy of another computer's thread is told: its owner answers for it.
pub const NOT_OWNED: &str = "That thread runs on another of your computers.";

/// What a path outside the roots is told.
pub const OUTSIDE: &str =
    "That is outside the folders this computer shares with your other computers.";
/// What a place people keep secrets in is told.
pub const SECRET: &str = "That holds secrets, so it stays on this computer.";

/// The computer answering: its name as the person's devices list it.
pub struct Here<'a> {
    pub name: &'a str,
    pub roots: &'a Roots,
}

/// The folders another of the person's computers may browse here: the home folder and every project folder, wherever
/// it is, each as the file system resolves it. Nothing inside a folder Sequence keeps its own data in (`own`) is
/// answered, whatever root it is under.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Roots {
    home: Option<PathBuf>,
    projects: Vec<PathBuf>,
    own: Vec<PathBuf>,
}

/// `p` as the file system resolves it (links followed), without the verbatim prefix Windows adds; `None` when it is
/// not there or is a network path.
pub fn real(p: &Path) -> Option<PathBuf> {
    plain(std::fs::canonicalize(p).ok()?)
}

/// A resolved path as the roots hold one: a drive path without Windows' `\\?\` prefix; a network path is none.
fn plain(r: PathBuf) -> Option<PathBuf> {
    let s = r.to_string_lossy();
    if s.starts_with(r"\\?\UNC\") || (s.starts_with(r"\\") && !s.starts_with(r"\\?\")) {
        return None;
    }
    Some(match s.strip_prefix(r"\\?\") {
        Some(rest) => PathBuf::from(rest),
        None => r,
    })
}

impl Roots {
    /// The roots of a computer whose home is `home`, whose projects are at `projects` and whose own data folders are
    /// `own`. A folder that is not there is left out.
    pub fn new(home: Option<&Path>, projects: &[PathBuf], own: &[PathBuf]) -> Roots {
        Roots {
            home: home.and_then(real),
            projects: projects.iter().filter_map(|p| real(p)).collect(),
            own: own.iter().filter_map(|p| real(p)).collect(),
        }
    }

    /// This computer's: the person's home, the projects `store` keeps, Sequence's own folders
    /// (`runfolder::own_folders`).
    pub fn here(store: &Store) -> Roots {
        let home = crate::fakeguard::user_home().ok();
        let own = crate::runfolder::own_folders()
            .map(|(_, own)| own)
            .unwrap_or_default();
        let projects: Vec<PathBuf> = (store.projects().unwrap_or_default().into_iter())
            .map(|p| PathBuf::from(p.path))
            .collect();
        Roots::new(home.as_deref(), &projects, &own)
    }

    /// The folders browsing starts from: the home folder, then each project folder outside it.
    pub fn list(&self) -> Vec<PathBuf> {
        let mut out: Vec<PathBuf> = self.home.iter().cloned().collect();
        for p in &self.projects {
            if !out.iter().any(|r| p.starts_with(r)) {
                out.push(p.clone());
            }
        }
        out
    }

    /// Whether `real` (resolved) may be named to another computer: inside a root, not inside Sequence's own folders,
    /// not a secret.
    fn shows(&self, real: &Path) -> Result<(), ApiError> {
        if !self.list().iter().any(|r| real.starts_with(r)) {
            return Err(ApiError::refused(OUTSIDE));
        }
        if self.own.iter().any(|o| real.starts_with(o)) || crate::secret_paths::secret_path(real) {
            return Err(ApiError::refused(SECRET));
        }
        Ok(())
    }

    /// The path `path` names, resolved, when another computer may have it ([`Roots`]); else why not.
    pub fn allows(&self, path: &str) -> Result<PathBuf, ApiError> {
        let p = Path::new(path.trim());
        if !p.is_absolute() {
            return Err(ApiError::invalid("Name the full path."));
        }
        let r = real(p).ok_or_else(|| ApiError::not_found(format!("{path} is not there.")))?;
        self.shows(&r)?;
        Ok(r)
    }
}

fn arg<T: serde::de::DeserializeOwned>(args: &Value, key: &str) -> Result<T, ApiError> {
    serde_json::from_value(args.get(key).cloned().unwrap_or(Value::Null))
        .map_err(|e| ApiError::invalid(format!("{key}: {e}")))
}

fn out(v: impl Serialize) -> Result<Value, ApiError> {
    serde_json::to_value(v).map_err(|e| ApiError::invalid(e.to_string()))
}

/// One thread this computer runs.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct EnvThread {
    /// Its portable id (`Store::sync_uid`), the same thread on every computer that holds a copy, once it has one: the
    /// device sync or an ask to run it elsewhere gives it one, a listing never does.
    pub uid: Option<String>,
    pub title: String,
    pub agent: String,
    pub kind: String,
    /// `running`, `queued`, `waiting`, `idle`, `done`, `failed`, ...
    pub status: String,
    /// Its folder on this computer.
    pub project: Option<String>,
    pub updated_at: i64,
    pub archived: bool,
}

/// One finished message of a thread, as the device sync carries it: its portable uid, so a computer that holds it already
/// knows it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EnvMessage {
    pub uid: String,
    pub role: String,
    pub kind: String,
    pub body: String,
    pub created_at: i64,
    /// The body was longer than [`MESSAGE_MAX`] and is cut.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cut: bool,
}

/// A page of a thread's finished messages, oldest first; `more`: others follow the last.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EnvMessages {
    pub messages: Vec<EnvMessage>,
    pub more: bool,
}

/// One thread of a computer's shell: what the person's other computers show of it without opening it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShellThread {
    pub uid: String,
    pub title: String,
    /// `running`, `queued`, `waiting`, `idle`, `done`, `failed`, ...
    pub status: String,
    pub updated_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pilot_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub room_uid: Option<String>,
}

/// A question a run on this computer waits on the person for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShellApproval {
    pub id: String,
    /// The thread it is asked in, by its portable id.
    pub thread: String,
    pub label: String,
    pub tool: String,
}

/// A computer's shell: the threads it owns that its other computers know (each with a portable id), newest first and at
/// most [`THREADS_MAX`], and the questions its runs wait on.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnvShell {
    pub threads: Vec<ShellThread>,
    pub approvals: Vec<ShellApproval>,
}

/// One project folder of this computer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EnvProject {
    pub name: String,
    pub path: String,
    /// Its git remote (`host/owner/repo`), when it has one.
    pub remote: Option<String>,
}

/// One entry of a folder.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EnvEntry {
    pub name: String,
    pub path: String,
    pub dir: bool,
}

/// A folder's listing: its entries, folders first; the roots when no path was named (`path` null).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EnvDir {
    pub path: Option<String>,
    /// The folder above, while it is still one another computer may browse; else browsing goes back to the roots.
    pub parent: Option<String>,
    pub entries: Vec<EnvEntry>,
    /// The folder holds more than [`DIR_MAX`] entries that may be shown.
    pub more: bool,
}

/// A page of a file: from byte `offset`, at most [`READ_PAGE`] bytes, cut on a character boundary.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct EnvFile {
    pub path: String,
    pub offset: usize,
    pub text: String,
    /// Bytes of the whole file.
    pub total: u64,
    /// Not text: nothing is shown.
    pub binary: bool,
}

fn shown(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

/// The threads this computer owns, newest first (a copy of another computer's thread is that computer's to list).
pub fn threads_list(store: &Store, limit: Option<usize>) -> Result<Vec<EnvThread>, ApiError> {
    let limit = limit.unwrap_or(THREADS_MAX).clamp(1, THREADS_MAX);
    let mut list = vec![];
    for t in store.threads()? {
        if list.len() >= limit {
            break;
        }
        if store
            .thread_owner(t.id)
            .map_err(ApiError::invalid)?
            .is_some()
        {
            continue;
        }
        let uid = store.thread_uid(t.id).map_err(ApiError::invalid)?;
        list.push(EnvThread {
            uid,
            title: t.title,
            agent: t.agent,
            kind: t.kind,
            status: t.status,
            project: t.project,
            updated_at: t.updated_at,
            archived: t.archived,
        });
    }
    Ok(list)
}

/// The finished messages of thread `uid`, one this computer owns, after the message `after` (its uid): the first
/// [`MESSAGES_PAGE`] and at most [`MESSAGES_BYTES`] of bodies, `more` when others follow; with no `after`, or one the
/// thread does not hold, its newest page. A reply still streaming is not finished (the live watch carries it).
pub fn thread_messages(
    store: &Store,
    uid: &str,
    after: Option<&str>,
) -> Result<EnvMessages, ApiError> {
    let id = (store.thread_with_uid(uid).map_err(ApiError::invalid)?)
        .ok_or_else(|| ApiError::not_found(NO_THREAD))?;
    // An imported thread's lines never travel (each has a uid of its own here, never logged).
    if store.imported_key(id)?.is_some() {
        return Err(ApiError::not_found(NO_THREAD));
    }
    if store.thread_owner(id).map_err(ApiError::invalid)?.is_some() {
        return Err(ApiError::refused(NOT_OWNED));
    }
    let (rows, mut more) = store
        .finished_messages(id, after, MESSAGES_PAGE)
        .map_err(ApiError::invalid)?;
    let mut messages = vec![];
    let mut bytes = 0;
    let total = rows.len();
    for m in rows {
        let cut = m.body.len() > MESSAGE_MAX;
        let body = match cut {
            true => {
                let mut end = MESSAGE_MAX;
                while !m.body.is_char_boundary(end) {
                    end -= 1;
                }
                m.body[..end].to_string()
            }
            false => m.body,
        };
        if !messages.is_empty() && bytes + body.len() > MESSAGES_BYTES {
            break;
        }
        bytes += body.len();
        messages.push(EnvMessage {
            uid: m.uid,
            role: m.role,
            kind: m.kind,
            body,
            created_at: m.created_at,
            cut,
        });
    }
    more |= messages.len() < total;
    Ok(EnvMessages { messages, more })
}

/// This computer's shell ([`EnvShell`]): its own threads that have a portable id, and the questions `waiting` (each
/// with the thread it is asked in, by local id) whose thread has one; bounded to [`SHELL_BYTES`].
pub fn shell(store: &Store, waiting: &[(i64, ShellApproval)]) -> Result<EnvShell, ApiError> {
    let mut threads = vec![];
    for t in store.threads()? {
        if threads.len() >= THREADS_MAX {
            break;
        }
        if store
            .thread_owner(t.id)
            .map_err(ApiError::invalid)?
            .is_some()
        {
            continue;
        }
        if let Some(uid) = store.thread_uid(t.id).map_err(ApiError::invalid)? {
            let pilot_id = store
                .thread_teammate(t.id)
                .map(|m| m.pilot_uid.unwrap_or(m.id));
            let room_uid = store
                .room_by_thread_id(t.id)
                .ok()
                .flatten()
                .map(|r| r.room_uid);
            threads.push(ShellThread {
                uid,
                title: clip(&t.title, SHELL_TEXT_MAX),
                status: clip(&t.status, SHELL_WORD_MAX),
                updated_at: t.updated_at,
                pilot_id: pilot_id.map(|p| clip(&p, SHELL_WORD_MAX)),
                room_uid: room_uid.map(|r| clip(&r, SHELL_WORD_MAX)),
            });
        }
    }
    let mut approvals = vec![];
    for (thread, a) in waiting {
        if approvals.len() >= APPROVALS_MAX {
            break;
        }
        if let Some(uid) = store.thread_uid(*thread).map_err(ApiError::invalid)? {
            approvals.push(ShellApproval {
                id: clip(&a.id, SHELL_WORD_MAX),
                thread: uid,
                label: clip(&a.label, SHELL_TEXT_MAX),
                tool: clip(&a.tool, SHELL_WORD_MAX),
            });
        }
    }
    Ok(EnvShell { threads, approvals })
}

/// This computer's project folders, with their git remote: the first [`DIR_MAX`].
pub fn projects_list(store: &Store) -> Result<Vec<EnvProject>, ApiError> {
    Ok((store.projects()?.into_iter())
        .take(DIR_MAX)
        .map(|p| {
            let key = crate::memlayers::project_key(&p.path);
            let remote = key
                .strip_prefix("git:")
                .map(|r| r.split('#').next().unwrap_or(r).to_string());
            EnvProject {
                name: p.name,
                path: p.path,
                remote,
            }
        })
        .collect())
}

/// The folder `path` names (the roots with none), bounded ([`DIR_MAX`]). Entries that may not be shown (Sequence's own
/// folders, secrets) are left out.
pub fn dir_list(roots: &Roots, path: Option<&str>) -> Result<EnvDir, ApiError> {
    let Some(path) = path.filter(|p| !p.trim().is_empty()) else {
        let all = roots.list();
        let more = all.len() > DIR_MAX;
        let entries = (all.into_iter().take(DIR_MAX))
            .map(|r| EnvEntry {
                name: (r.file_name())
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| shown(&r)),
                path: shown(&r),
                dir: true,
            })
            .collect();
        return Ok(EnvDir {
            path: None,
            parent: None,
            entries,
            more,
        });
    };
    let dir = roots.allows(path)?;
    let read = std::fs::read_dir(&dir)
        .map_err(|_| ApiError::invalid(format!("{path} is not a folder.")))?;
    let mut entries: Vec<EnvEntry> = vec![];
    let mut cut = false;
    for (i, e) in read.enumerate() {
        if i == SCAN_MAX {
            cut = true;
            break;
        }
        let Ok(e) = e else { continue };
        let p = e.path();
        // A link is shown as what it leads to, and only when that may be shown too.
        let Some(r) = real(&p) else { continue };
        if roots.shows(&r).is_err() || crate::secret_paths::secret_path(&p) {
            continue;
        }
        entries.push(EnvEntry {
            name: e.file_name().to_string_lossy().into_owned(),
            path: shown(&p),
            dir: r.is_dir(),
        });
    }
    crate::sort::by_key(&mut entries, |e| (!e.dir, e.name.to_lowercase()));
    let more = cut || entries.len() > DIR_MAX;
    entries.truncate(DIR_MAX);
    let parent = (dir.parent()).filter(|p| roots.shows(p).is_ok()).map(shown);
    Ok(EnvDir {
        path: Some(shown(&dir)),
        parent,
        entries,
        more,
    })
}

/// A page of the file `path` names ([`READ_PAGE`] bytes from `offset`); only a regular file.
pub fn file_read(roots: &Roots, path: &str, offset: usize) -> Result<EnvFile, ApiError> {
    read_allowed(roots, &roots.allows(path)?, path, offset)
}

/// The regular file `real` (which `path` names) opened, once [`Roots::allows`] passed it, and its metadata: never a
/// link, and still inside `roots` by the handle, so a link swapped in after the check is not followed. A file outside
/// is refused as [`OUTSIDE`].
pub(crate) fn open_allowed(
    roots: &Roots,
    real: &Path,
    path: &str,
) -> Result<(std::fs::File, std::fs::Metadata), ApiError> {
    let f = match open_unlinked(real) {
        Ok(f) => f,
        Err(_) if is_link(real) => return Err(ApiError::refused(OUTSIDE)),
        // Windows does not open a folder as a file, so a folder is told here, not taken for a missing file.
        Err(_) if std::fs::symlink_metadata(real).is_ok_and(|m| m.is_dir()) => {
            return Err(ApiError::invalid(format!("{path} is not a file.")))
        }
        Err(_) => return Err(ApiError::not_found(format!("{path} is not there."))),
    };
    // What was opened, not the name again: a link swapped in after the check is not followed.
    let meta =
        (f.metadata()).map_err(|e| ApiError::invalid(format!("Could not read {path}: {e}")))?;
    if meta.file_type().is_symlink() {
        return Err(ApiError::refused(OUTSIDE));
    }
    if !meta.is_file() {
        return Err(ApiError::invalid(format!("{path} is not a file.")));
    }
    // And where it really is, by the handle: a folder above swapped for a link after the check is caught here.
    roots.shows(&opened_path(&f).ok_or_else(|| ApiError::refused(OUTSIDE))?)?;
    Ok((f, meta))
}

/// [`file_read`] of `real`, the file `path` names, once [`Roots::allows`] passed it.
fn read_allowed(
    roots: &Roots,
    real: &Path,
    path: &str,
    offset: usize,
) -> Result<EnvFile, ApiError> {
    use std::io::{Read, Seek, SeekFrom};
    let unreadable = |e: std::io::Error| ApiError::invalid(format!("Could not read {path}: {e}"));
    let (mut f, meta) = open_allowed(roots, real, path)?;
    let total = meta.len();
    // Text or not is the file's first 8 KiB, whatever page is asked for.
    let mut head = Vec::new();
    f.by_ref()
        .take(TEXT_PROBE as u64)
        .read_to_end(&mut head)
        .map_err(unreadable)?;
    let start = (offset as u64).min(total);
    f.seek(SeekFrom::Start(start)).map_err(unreadable)?;
    // Three bytes more than a page, so a character cut at the end can be finished.
    let mut buf = Vec::new();
    f.take(READ_PAGE as u64 + 3)
        .read_to_end(&mut buf)
        .map_err(unreadable)?;
    if head.contains(&0) {
        return Ok(EnvFile {
            path: shown(real),
            offset: start as usize,
            text: String::new(),
            total,
            binary: true,
        });
    }
    // Start on a character, end on one.
    let skip = buf
        .iter()
        .take(3)
        .take_while(|b| (**b & 0xC0) == 0x80)
        .count();
    let mut end = (skip + READ_PAGE).min(buf.len());
    while end > skip && end < buf.len() && (buf[end] & 0xC0) == 0x80 {
        end -= 1;
    }
    Ok(EnvFile {
        path: shown(real),
        offset: start as usize + skip,
        text: String::from_utf8_lossy(&buf[skip..end]).into_owned(),
        total,
        binary: false,
    })
}

/// The bytes from a file's start that say whether it is text: none of them is a zero byte.
const TEXT_PROBE: usize = 8192;

/// `real` opened to read, never through a link at its last part (a link there is refused on Unix and opened as the
/// link itself on Windows, which [`read_allowed`] then refuses). Non-blocking on Unix, so a named pipe opens at once
/// and is refused as no file instead of waiting for a writer; a regular file reads as ever.
fn open_unlinked(real: &Path) -> std::io::Result<std::fs::File> {
    let mut o = std::fs::OpenOptions::new();
    o.read(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::custom_flags(&mut o, libc::O_NOFOLLOW | libc::O_NONBLOCK);
    #[cfg(windows)]
    std::os::windows::fs::OpenOptionsExt::custom_flags(
        &mut o,
        windows::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT.0,
    );
    o.open(real)
}

/// Open a file at its expected absolute path, detecting a parent swapped for a link or junction.
pub(crate) fn open_exact(real: &Path) -> std::io::Result<std::fs::File> {
    let file = open_unlinked(real)?;
    if opened_path(&file).as_deref() != Some(real) {
        return Err(std::io::ErrorKind::InvalidData.into());
    }
    Ok(file)
}

/// The path the open file `f` really is, read from its handle, never its name again (`F_GETPATH` on macOS,
/// `/proc/self/fd` on Linux, `GetFinalPathNameByHandleW` on Windows); none where it cannot be told, which refuses.
#[cfg(target_os = "macos")]
fn opened_path(f: &std::fs::File) -> Option<PathBuf> {
    use std::os::unix::{ffi::OsStringExt, io::AsRawFd};
    let mut buf = vec![0u8; libc::PATH_MAX as usize];
    // SAFETY: F_GETPATH writes a NUL-terminated path of at most PATH_MAX bytes into a buffer of that size.
    if unsafe { libc::fcntl(f.as_raw_fd(), libc::F_GETPATH, buf.as_mut_ptr()) } == -1 {
        return None;
    }
    buf.truncate(buf.iter().position(|&b| b == 0)?);
    Some(PathBuf::from(std::ffi::OsString::from_vec(buf)))
}

#[cfg(target_os = "linux")]
fn opened_path(f: &std::fs::File) -> Option<PathBuf> {
    use std::os::unix::io::AsRawFd;
    std::fs::read_link(format!("/proc/self/fd/{}", f.as_raw_fd())).ok()
}

#[cfg(windows)]
pub(crate) fn opened_path(f: &std::fs::File) -> Option<PathBuf> {
    use std::os::windows::{ffi::OsStringExt, io::AsRawHandle};
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Storage::FileSystem::{GetFinalPathNameByHandleW, VOLUME_NAME_DOS};
    let mut buf = vec![0u16; 32_768];
    // SAFETY: the handle is the open file's for the call, and the buffer is passed with its length.
    let n =
        unsafe { GetFinalPathNameByHandleW(HANDLE(f.as_raw_handle()), &mut buf, VOLUME_NAME_DOS) }
            as usize;
    if n == 0 || n >= buf.len() {
        return None;
    }
    plain(PathBuf::from(std::ffi::OsString::from_wide(&buf[..n])))
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
pub(crate) fn opened_path(_: &std::fs::File) -> Option<PathBuf> {
    None
}

fn is_link(p: &Path) -> bool {
    std::fs::symlink_metadata(p).is_ok_and(|m| m.file_type().is_symlink())
}

/// Run one command for another of the person's computers. The store is locked only for what it holds: a folder is
/// listed and a file read with it free.
pub fn call(
    store: &crate::sync::Mutex<Store>,
    here: &Here,
    cmd: &str,
    args: &Value,
) -> Result<Value, ApiError> {
    let store = || store.lock().unwrap_or_else(|e| e.into_inner());
    match cmd {
        "env_describe" => Ok(json!({
            "name": here.name,
            "os": std::env::consts::OS,
            "online": true,
        })),
        "threads_list" => {
            let limit = arg(args, "limit")?;
            out(json!({ "threads": threads_list(&store(), limit)? }))
        }
        "thread_messages" => {
            let thread: String = arg(args, "thread")?;
            let after: Option<String> = arg(args, "after")?;
            out(thread_messages(&store(), &thread, after.as_deref())?)
        }
        "projects_list" => out(json!({ "projects": projects_list(&store())? })),
        "dir_list" => {
            let path: Option<String> = arg(args, "path")?;
            out(dir_list(here.roots, path.as_deref())?)
        }
        "file_read" => {
            let path: String = arg(args, "path")?;
            let offset: Option<usize> = arg(args, "offset")?;
            out(file_read(here.roots, &path, offset.unwrap_or(0))?)
        }
        other => Err(ApiError {
            code: "unknown_command",
            message: format!("No command {other}."),
        }),
    }
}

pub mod thread;

#[cfg(test)]
mod tests;
