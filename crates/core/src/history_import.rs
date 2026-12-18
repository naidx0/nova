//! Past sessions (836): only transcript names in the agents' own session folders are opened, never a credential file or
//! a link; tool calls are left out, so nothing imported can run again; an undocumented shape is skipped (fail closed).
use crate::brain::dirs;
use crate::brain::import_claude::{
    classify_user, content, field, flag, is_nova_cwd, read_line, signal_str,
};
use crate::brain::import_claude::{strip_harness, Content, Signals};
use crate::brain::{parse_ts, Author};
use crate::proof::redact_secrets;
use crate::setup_import::{apply::source_id, Source};
use crate::Store;
use serde::Serialize;
use serde_json::Value;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};

pub const FILE_MAX: u64 = 32 << 20;
pub const TOTAL_MAX: u64 = 512 << 20;
pub const FILES_MAX: usize = 10_000;
const TITLE_MAX: usize = 80;
/// Codex's count ([`session_count`]) looks into the newest `PEEK_FILES` rollouts at most, `PEEK_MAX` bytes of each.
pub const PEEK_FILES: usize = 2_000;
pub const PEEK_MAX: u64 = 64 << 10;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Line {
    pub role: &'static str,
    pub at: i64,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Session {
    pub key: String,
    pub title: String,
    pub at: i64,
    pub lines: Vec<Line>,
    /// Lines over brain's `LINE_MAX`, skipped without being held whole.
    pub long_lines: usize,
}

/// The transcripts Import reads, at most [`FILES_MAX`] (the listing stops there). Claude Code's project folders are
/// named after the run's folder, so Nova's own runs are left out here as they are on read ([`is_nova_cwd`]).
pub fn session_files(source: Source, root: &Path) -> Vec<PathBuf> {
    let regular = listed(source, root).filter(|e| e.file_type().is_ok_and(|t| t.is_file()));
    let mut out: Vec<PathBuf> = regular.map(|e| e.path()).take(FILES_MAX).collect();
    out.sort();
    out
}

/// Every entry named as a session in the agent's session folders, whatever it is (a file, a link); none is opened.
fn listed(source: Source, root: &Path) -> impl Iterator<Item = std::fs::DirEntry> {
    let claude = source == Source::Claude;
    let mut at = vec![root.join(if claude { "projects" } else { "sessions" })];
    // The folder of sessions is the agent's own, never a link out of its folder (878).
    at.retain(|d| !d.is_symlink());
    for &w in if claude { &[0][..] } else { &[4, 2, 2] } {
        let dated = |n: &str| n.len() == w && n.bytes().all(|c| c.is_ascii_digit());
        let ok = |d: &PathBuf| {
            if w == 0 {
                !named(d, is_nova_cwd)
            } else {
                named(d, dated)
            }
        };
        at = at.iter().flat_map(|d| dirs(d)).filter(ok).collect();
    }
    at.sort();
    at.into_iter()
        .flat_map(|d| std::fs::read_dir(d).into_iter().flatten().flatten())
        .filter(move |e| named(&e.path(), |n| is_session_name(source, n)))
}

/// How many of [`session_files`] are the person's (870). A rollout's name carries no folder, so Nova's own Codex runs
/// are told by the `cwd` in the first line (the `session_meta`), read through the same checks as [`open_session`] and
/// within the bounds above; a rollout past them, or with a first line that cannot be judged, is counted.
pub fn session_count(source: Source, root: &Path) -> usize {
    let files = session_files(source, root);
    if source == Source::Claude {
        return files.len();
    }
    let never = credential_ids(root);
    let newest = files.iter().rev().take(PEEK_FILES);
    files.len() - newest.filter(|p| nova_rollout(root, p, &never)).count()
}

fn nova_rollout(root: &Path, path: &Path, never: &[(u64, u64)]) -> bool {
    let Ok(file) = open_listed(root, path, never, FILE_MAX, "link") else {
        return false;
    };
    let mut raw = Vec::new();
    let read = BufReader::new(file.take(PEEK_MAX)).read_until(b'\n', &mut raw);
    let rec: Value = crate::json_from_slice(&raw).unwrap_or_default();
    let cwd = rec.get("payload").and_then(|p| field(p, "cwd"));
    read.is_ok() && field(&rec, "type") == Some("session_meta") && cwd.is_some_and(is_nova_cwd)
}

fn named(p: &Path, ok: impl Fn(&str) -> bool) -> bool {
    p.file_name().and_then(|n| n.to_str()).is_some_and(ok)
}

fn is_session_name(source: Source, n: &str) -> bool {
    let id = n.strip_suffix(".jsonl").unwrap_or_default();
    let id = match source {
        Source::Claude => (id.len() == 36).then_some(id),
        Source::Codex => id.strip_prefix("rollout-"),
    };
    let ok = |c: u8| c.is_ascii_alphanumeric() || c == b'-' || c == b'_';
    id.is_some_and(|id| !id.is_empty() && id.bytes().all(ok))
}

pub fn scan(
    source: Source,
    root: &Path,
    budget: u64,
    mut each: impl FnMut(usize, usize, Result<Option<Session>, &'static str>),
) {
    let paths = session_files(source, root);
    let never = credential_ids(root);
    let mut total = 0;
    for (i, p) in paths.iter().enumerate() {
        let len = std::fs::symlink_metadata(p).map_or(0, |m| m.len());
        total += if len <= FILE_MAX { len } else { 0 };
        let got = match total <= budget {
            true => read_in(source, root, p, &never),
            false => Err("total"),
        };
        each(i + 1, paths.len(), got);
    }
}

/// What [`import_sessions`] did: threads made, sessions already in the store (left as they are), and session names
/// that were refused or could not be read.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct Imported {
    pub added: usize,
    pub skipped_existing: usize,
    pub failed: usize,
}

/// Every past session under the agent's `root` into `store`, each as one read-only thread
/// ([`Store::import_session`]). A session imported before is skipped whole, also when its file grew since or its
/// thread was discarded: no second thread, no appended turns, nothing deleted comes back. A file that cannot be read, or a symlink named as a session (never opened), counts as
/// failed and the rest still come in; only the store failing stops the import.
pub fn import_sessions(store: &Store, source: Source, root: &Path) -> rusqlite::Result<Imported> {
    import_sessions_with(source, root, |s| store.import_session(source_id(source), s))
}

/// [`import_sessions`] with the write handed in: `put` stores one session (true when it made a thread) and is the only
/// moment a store is needed. Listing, reading, parsing and redacting all happen outside it, so a caller whose store sits
/// behind a lock takes the lock inside `put`, once per session, and the store stays free while the files are read.
pub fn import_sessions_with(
    source: Source,
    root: &Path,
    mut put: impl FnMut(&Session) -> rusqlite::Result<bool>,
) -> rusqlite::Result<Imported> {
    let link = |e: &std::fs::DirEntry| e.file_type().is_ok_and(|t| t.is_symlink());
    let mut done = Imported {
        failed: listed(source, root).filter(link).count(),
        ..Default::default()
    };
    let mut stopped = Ok(());
    scan(source, root, TOTAL_MAX, |_, _, got| match got {
        Ok(Some(s)) if stopped.is_ok() => match put(&s) {
            Ok(true) => done.added += 1,
            Ok(false) => done.skipped_existing += 1,
            Err(e) => stopped = Err(e),
        },
        Ok(_) => {}
        Err(_) => done.failed += 1,
    });
    stopped.map(|()| done)
}

/// Where the agents keep a login or a key: Claude Code's `.credentials.json` (OAuth tokens on Linux and Windows),
/// `.claude.json` (an API key login, MCP servers' env) and `settings*.json` (`env` may set a key); Codex's `auth.json` (its
/// key and ChatGPT tokens), `.credentials.json` (MCP OAuth tokens without a keyring) and `config.toml` (a provider's
/// bearer token). Looked for in the agent's folder, beside it in the home, and in each agent's own folder there.
const CREDENTIALS: [&str; 6] = [
    ".credentials.json",
    "auth.json",
    ".claude.json",
    "settings.json",
    "settings.local.json",
    "config.toml",
];

/// The (device, inode) of each credential file there is, by stat only: none is ever opened.
fn credential_ids(root: &Path) -> Vec<(u64, u64)> {
    credential_ids_in(root, crate::fakeguard::user_home().ok().as_deref())
}

/// [`credential_ids`] with the person's home given (`user`).
fn credential_ids_in(root: &Path, user: Option<&Path>) -> Vec<(u64, u64)> {
    let home = root.parent().unwrap_or(root);
    let mut near = vec![root.to_path_buf(), home.to_path_buf()];
    // The person's own agent folders too, wherever `root` is: a custom `--from` cannot drop them (#896).
    // And the home itself, for its own `.claude.json` (#902).
    near.extend(user.map(Path::to_path_buf));
    for h in [Some(home), user].into_iter().flatten() {
        near.extend([h.join(".claude"), h.join(".codex")]);
    }
    let files = near.iter().flat_map(|d| CREDENTIALS.map(|n| d.join(n)));
    files
        .filter_map(|p| std::fs::metadata(p).ok())
        .filter_map(|m| id(&m))
        .collect()
}

#[cfg(unix)]
fn id(m: &std::fs::Metadata) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    Some((m.dev(), m.ino()))
}

// A file's id is not stable on Windows (`file_index` is unstable): its link count is filed as #869.
#[cfg(not(unix))]
fn id(_: &std::fs::Metadata) -> Option<(u64, u64)> {
    None
}

/// A session file under the agent's `root`, open for reading only when it is the session's own (see [`vouch`]) and at
/// most `max` bytes. For any reader of the agents' transcripts (#874).
pub fn open_session(root: &Path, path: &Path, max: u64) -> Result<std::fs::File, &'static str> {
    Never::under(root).open(path, max)
}

/// The credential files never to be read under one agent's `root`, looked up once for a whole import or scan
/// instead of once per file (#902). By stat only.
pub struct Never(Vec<(u64, u64)>);

#[cfg(test)]
thread_local! {
    /// How many times this thread built a [`Never`]: each build stats every credential name in up to 7 folders.
    pub static NEVER_BUILT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

impl Never {
    pub fn under(root: &Path) -> Never {
        #[cfg(test)]
        NEVER_BUILT.with(|n| n.set(n.get() + 1));
        Never(credential_ids(root))
    }

    /// A caller with an explicit home (including an isolated profile) keeps both default CLI homes protected.
    pub fn for_home(root: &Path, home: &Path) -> Never {
        Never(credential_ids_in(root, Some(home)))
    }

    /// [`open_session`] with the list already made.
    pub fn open(&self, path: &Path, max: u64) -> Result<std::fs::File, &'static str> {
        open_checked(path, &self.0, max)
    }

    /// [`read_whole`] with the list already made.
    pub fn read_whole(&self, path: &Path, max: u64) -> Result<Vec<u8>, &'static str> {
        whole(self.open(path, max)?, max)
    }
}

/// A whole file of at most `max` bytes under the agent's `root`, read only through [`open_session`]'s checks (#896).
pub fn read_whole(root: &Path, path: &Path, max: u64) -> Result<Vec<u8>, &'static str> {
    Never::under(root).read_whole(path, max)
}

/// Read only the selected regular file, starting the no-follow walk at the volume root.
pub fn read_selected(path: &Path, max: u64) -> Result<Vec<u8>, &'static str> {
    if !path.is_absolute() {
        return Err("link or relative path");
    }
    let root = path.ancestors().last().ok_or("unreadable")?;
    let never = credential_ids(root);
    #[cfg(not(windows))]
    let f = open_listed(root, path, &never, max, "link")?;
    #[cfg(windows)]
    let f = open_checked(path, &never, max)?;
    #[cfg(windows)]
    {
        // Check the opened handle too. A parent can become a junction between lookup and open.
        use std::os::windows::io::AsRawHandle;
        #[link(name = "kernel32")]
        extern "system" {
            fn GetFinalPathNameByHandleW(
                h: *mut std::ffi::c_void,
                buf: *mut u16,
                len: u32,
                flags: u32,
            ) -> u32;
        }
        let mut buf = vec![0u16; 32768];
        // SAFETY: the file and the entire writable buffer live through the call.
        let n = unsafe {
            GetFinalPathNameByHandleW(f.as_raw_handle(), buf.as_mut_ptr(), buf.len() as u32, 0)
        } as usize;
        if n == 0 || n >= buf.len() {
            return Err("unreadable");
        }
        let name = String::from_utf16(&buf[..n]).map_err(|_| "unreadable")?;
        // Windows returns backslashes even when the picker joined a path with forward slashes.
        // Keep the exact handle comparison, including case, without resolving any parent links.
        let selected = path
            .to_str()
            .ok_or("unreadable")?
            .trim_start_matches(r"\\?\");
        if name.trim_start_matches(r"\\?\") != selected.replace('/', r"\") {
            return Err("link");
        }
    }
    whole(f, max)
}

fn whole(file: std::fs::File, max: u64) -> Result<Vec<u8>, &'static str> {
    let mut buf = Vec::new();
    file.take(max.saturating_add(1))
        .read_to_end(&mut buf)
        .map_err(|_| "unreadable")?;
    (buf.len() as u64 <= max)
        .then_some(buf)
        .ok_or("not_a_file_or_too_large")
}

/// The session file opened without following a link, never waiting for a writer (a FIFO is refused at once), then
/// judged by the opened file's own metadata ([`vouch`]).
fn open_checked(
    path: &Path,
    never: &[(u64, u64)],
    max: u64,
) -> Result<std::fs::File, &'static str> {
    let mut o = std::fs::OpenOptions::new();
    o.read(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::custom_flags(&mut o, libc::O_NOFOLLOW | libc::O_NONBLOCK);
    // FILE_FLAG_OPEN_REPARSE_POINT: a link is opened as itself, and its attributes say so below.
    #[cfg(windows)]
    std::os::windows::fs::OpenOptionsExt::custom_flags(&mut o, 0x0020_0000);
    let link = || std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink());
    let file = o
        .open(path)
        .map_err(|_| if link() { "link" } else { "unreadable" })?;
    vouch(file, path, never, max)
}

/// A session's file reached from the agent's `root` down, each folder opened from its parent's handle and never through
/// a link (878, as `gatehook::open_gate_dir_unix` walks): a folder swapped for a link after the listing is refused, not
/// followed out of `root`. Then judged like any other ([`vouch`]).
#[cfg(unix)]
fn open_listed(
    root: &Path,
    path: &Path,
    never: &[(u64, u64)],
    max: u64,
    invalid_path: &'static str,
) -> Result<std::fs::File, &'static str> {
    use std::os::fd::{AsRawFd, FromRawFd};
    use std::os::unix::ffi::OsStrExt;
    let rel = path.strip_prefix(root).map_err(|_| invalid_path)?;
    // The agent's folder itself may be a link (a dotfiles setup), so no O_NOFOLLOW here; but it must be a folder, and the
    // open must not wait: a FIFO put in its place mid-import would otherwise hang the import for ever (PR 1022 review).
    let mut at = {
        use std::os::unix::fs::OpenOptionsExt;
        std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_DIRECTORY | libc::O_NONBLOCK | libc::O_CLOEXEC)
            .open(root)
            .map_err(|_| "unreadable")?
    };
    let mut parts = rel.components().peekable();
    while let Some(part) = parts.next() {
        let std::path::Component::Normal(name) = part else {
            return Err(invalid_path);
        };
        let name = std::ffi::CString::new(name.as_bytes()).map_err(|_| "unreadable")?;
        let kind = match parts.peek() {
            Some(_) => libc::O_DIRECTORY,
            None => libc::O_NONBLOCK,
        };
        let flags = libc::O_RDONLY | libc::O_CLOEXEC | libc::O_NOFOLLOW | kind;
        let fd = unsafe { libc::openat(at.as_raw_fd(), name.as_ptr(), flags) };
        if fd < 0 {
            let e = std::io::Error::last_os_error().raw_os_error();
            let link = matches!(e, Some(libc::ELOOP | libc::ENOTDIR));
            return Err(if link { invalid_path } else { "unreadable" });
        }
        at = unsafe { std::fs::File::from_raw_fd(fd) };
    }
    vouch(at, path, never, max)
}

#[cfg(not(unix))]
fn open_listed(
    root: &Path,
    path: &Path,
    never: &[(u64, u64)],
    max: u64,
    invalid_path: &'static str,
) -> Result<std::fs::File, &'static str> {
    // Resolve only the CLI home. Resolving any child would bless a junction in the transcript tree.
    let rel = path.strip_prefix(root).map_err(|_| invalid_path)?;
    if !rel
        .components()
        .all(|c| matches!(c, std::path::Component::Normal(_)))
    {
        return Err(invalid_path);
    }
    let expected = crate::envapi::real(root).ok_or("unreadable")?.join(rel);
    let file = open_checked(path, never, max)?;
    check_transcript_target(
        cfg!(windows),
        &expected,
        crate::envapi::opened_path(&file).as_deref(),
    )
    .map_err(|_| invalid_path)?;
    Ok(file)
}

#[cfg(any(not(unix), test))]
fn check_transcript_target(
    windows: bool,
    expected: &Path,
    actual: Option<&Path>,
) -> Result<(), &'static str> {
    if !windows {
        return Ok(());
    }
    fn local(path: &Path) -> Result<String, &'static str> {
        let s = path.to_str().ok_or("unreadable")?;
        let mut name = s.strip_prefix(r"\\?\").unwrap_or(s).replace('/', r"\");
        if !matches!(
            name.as_bytes(),
            [b'a'..=b'z' | b'A'..=b'Z', b':', b'\\', ..]
        ) {
            return Err("link");
        }
        // Only the drive letter is always case insensitive.
        name[..1].make_ascii_uppercase();
        Ok(name)
    }
    if local(expected)? != local(actual.ok_or("unreadable")?)? {
        return Err("link");
    }
    Ok(())
}

/// The opened file is the session's own: a regular file of at most `max` bytes with one name only (a hard link is
/// refused), not one of the agents' credential files (`never`: a hard link whose other name was replaced between the
/// open and here has one name again), still named by `path`, and with its names unchanged from the first
/// look to the last (the fd's id, link count and ctime, read twice). Left open: a hard link made before a credential file
/// was rewritten or deleted keeps the old contents under one name, which no name or inode check can tell.
fn vouch(
    file: std::fs::File,
    path: &Path,
    never: &[(u64, u64)],
    max: u64,
) -> Result<std::fs::File, &'static str> {
    let first = file.metadata().map_err(|_| "unreadable")?;
    if !first.is_file() || first.len() > max {
        return Err("not_a_file_or_too_large");
    }
    #[cfg(not(unix))]
    let _ = path;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let look = |m: &std::fs::Metadata| (m.dev(), m.ino(), m.nlink(), m.ctime(), m.ctime_nsec());
        if first.nlink() != 1 {
            return Err("link");
        }
        if id(&first).is_some_and(|i| never.contains(&i)) {
            return Err("credential");
        }
        let named = std::fs::symlink_metadata(path).is_ok_and(|m| id(&m) == id(&first));
        let again = file.metadata().map_err(|_| "unreadable")?;
        if !named || look(&again) != look(&first) {
            return Err("link");
        }
    }
    // FILE_ATTRIBUTE_REPARSE_POINT and #869 hard-link count on Windows (matching unix's nlink != 1).
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle;
        use windows::Win32::Foundation::HANDLE;
        use windows::Win32::Storage::FileSystem::{
            GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
        };
        if std::os::windows::fs::MetadataExt::file_attributes(&first) & 0x400 != 0 {
            return Err("link");
        }
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        let handle = HANDLE(file.as_raw_handle());
        if unsafe { GetFileInformationByHandle(handle, &mut info) }.is_err() {
            return Err("unreadable");
        }
        if info.nNumberOfLinks != 1 {
            return Err("link");
        }
    }
    #[cfg(not(unix))]
    let _ = never;
    Ok(file)
}

/// One of [`session_files`]: the agent's folder is the one its layout puts the file in.
pub fn read_session(source: Source, path: &Path) -> Result<Option<Session>, &'static str> {
    let depth = if source == Source::Claude { 3 } else { 5 };
    let root = path.ancestors().nth(depth).unwrap_or(Path::new("/"));
    read_in(source, root, path, &credential_ids(root))
}

fn read_in(
    source: Source,
    root: &Path,
    path: &Path,
    never: &[(u64, u64)],
) -> Result<Option<Session>, &'static str> {
    let file = open_listed(root, path, never, FILE_MAX, "link")?;
    parse(source, path, file, false, |_| {})
}

impl Never {
    /// Read a candidate from log discovery. Validate its full relative layout here, before opening anything.
    /// A preview stops at the first visible message. Metadata shares the same decoded records as the text reader.
    pub fn read_project_session(
        &self,
        source: Source,
        root: &Path,
        path: &Path,
        preview: bool,
        observe: impl FnMut(&Value),
    ) -> Result<Option<Session>, &'static str> {
        let rel = path.strip_prefix(root).map_err(|_| "outside root")?;
        let parts: Vec<_> = rel.iter().map(|s| s.to_str().unwrap_or("")).collect();
        let date = |s: &str, n| s.len() == n && s.bytes().all(|b| b.is_ascii_digit());
        let valid = match (source, parts.as_slice()) {
            (Source::Claude, ["projects", dir, name]) => {
                !is_nova_cwd(dir) && is_session_name(source, name)
            }
            (Source::Codex, ["sessions", y, m, d, name]) => {
                date(y, 4) && date(m, 2) && date(d, 2) && is_session_name(source, name)
            }
            _ => false,
        };
        if !valid {
            return Err("not a transcript");
        }
        let file = open_listed(root, path, &self.0, FILE_MAX, "not a transcript")?;
        parse(source, path, file, preview, observe)
    }
}

fn parse(
    source: Source,
    path: &Path,
    file: std::fs::File,
    preview: bool,
    mut observe: impl FnMut(&Value),
) -> Result<Option<Session>, &'static str> {
    let id = path.file_stem().unwrap_or_default().to_string_lossy();
    let key = format!("{}:{id}", source_id(source));
    let mut acc = Acc::default();
    let (mut r, mut raw) = (BufReader::new(file.take(FILE_MAX)), Vec::new());
    loop {
        raw.clear();
        let (n, _, over) = read_line(&mut r, &mut raw).map_err(|_| "unreadable")?;
        if n == 0 {
            break;
        }
        acc.long_lines += usize::from(over);
        if let Ok(rec @ Value::Object(_)) = crate::json_from_slice(&raw) {
            match source {
                Source::Claude => acc.claude(&rec),
                Source::Codex => acc.codex(&rec)?,
            }
            observe(&rec);
            acc.records += 1;
            if preview && !acc.lines.is_empty() {
                break;
            }
        }
    }
    match (acc.records, acc.long_lines) {
        (0, 0) => Err("malformed"),
        (0, _) => Err("line_too_long"),
        _ => Ok(acc.finish(key)),
    }
}

#[derive(Default)]
struct Acc {
    records: usize,
    long_lines: usize,
    at: i64,
    titles: [Option<String>; 3],
    lines: Vec<Line>,
    nova: bool,
}

impl Acc {
    fn push(&mut self, role: &'static str, at: i64, text: &str) {
        let text = redact_secrets(text.trim());
        if !text.is_empty() {
            self.lines.push(Line { role, at, text });
        }
    }

    fn claude(&mut self, rec: &Value) {
        let at = field(rec, "timestamp").map_or(0, parse_ts);
        self.at = if self.at == 0 { at } else { self.at };
        self.nova |= field(rec, "cwd").is_some_and(is_nova_cwd);
        let (rank, key) = match field(rec, "type") {
            Some("custom-title") => (0, "customTitle"),
            Some("ai-title") => (1, "aiTitle"),
            Some("summary") => (2, "summary"),
            Some(kind @ ("user" | "assistant")) => return self.turn(rec, kind == "user", at),
            _ => return,
        };
        self.titles[rank] = field(rec, key).map(str::to_string);
    }

    /// Only the person's own prompts (brain's [`classify_user`] on the same signals it reads) and the main agent's
    /// replies: a sub-agent's reply is left out like its prompt, so its words never reach a thread as the agent's (#867).
    fn turn(&mut self, rec: &Value, user: bool, at: i64) {
        let (text, string_content) = match content(rec) {
            Some(Content::Text(t)) => (strip_harness(&t), true),
            Some(Content::Blocks { text, .. }) => (strip_harness(&text.join("\n\n")), false),
            None => return,
        };
        let pasted = user && pasted_image(rec);
        let sig = Signals {
            is_meta: flag(rec, "isMeta"),
            is_compact_summary: flag(rec, "isCompactSummary"),
            is_sidechain: flag(rec, "isSidechain"),
            turn_origin: signal_str(rec.get("turnOrigin")),
            prompt_source: signal_str(rec.get("promptSource")),
            // A typed prompt, as a string is: the classifier still rules on the rest (a sidechain, harness text).
            string_content: string_content || pasted,
            ..Default::default()
        };
        let theirs = match user {
            true => classify_user(&sig, &text).0 == Author::Human,
            false => !sig.is_sidechain,
        };
        if theirs {
            let text = if pasted { text + "\n\n[image]" } else { text };
            self.push(if user { "user" } else { "agent" }, at, &text);
        }
    }

    fn codex(&mut self, rec: &Value) -> Result<(), &'static str> {
        let p = rec.get("payload").unwrap_or(&Value::Null);
        let at = field(rec, "timestamp").map_or(0, parse_ts);
        let says = field(p, "message").unwrap_or_default();
        let plain = field(p, "kind").is_none_or(|k| k == "plain");
        match (field(rec, "type"), field(p, "type")) {
            (Some("session_meta"), _) if self.records == 0 => {
                field(p, "id").ok_or("malformed")?;
                self.at = field(p, "timestamp").map_or(at, parse_ts);
                self.nova = field(p, "cwd").is_some_and(is_nova_cwd);
            }
            _ if self.records == 0 => return Err("unknown_shape"),
            (Some("event_msg"), Some("user_message")) if plain => self.push("user", at, says),
            (Some("event_msg"), Some("agent_message")) => self.push("agent", at, says),
            _ => {}
        }
        Ok(())
    }

    fn finish(self, key: String) -> Option<Session> {
        let asked = self.lines.iter().find(|l| l.role == "user");
        let asked = asked.map(|l| l.text.clone());
        // Redacted before the cut, so a key that straddles the title's end is still found whole.
        let named = self.titles.into_iter().flatten().next();
        let title = redact_secrets(&named.or(asked).unwrap_or_default());
        let title = title.trim().lines().next().unwrap_or_default();
        let title = title.chars().take(TITLE_MAX).collect();
        let lines = self.lines;
        let some = !self.nova && !lines.is_empty();
        some.then_some(Session {
            key,
            title,
            at: self.at,
            lines,
            long_lines: self.long_lines,
        })
    }
}

/// A prompt the person typed with a pasted image on an older Claude Code, which wrote no `turnOrigin` (#937): blocks of
/// text and at least one image only (no tool result), no `isMeta`, and `promptSource` absent or "user". Anything else
/// stays out (fail closed); the image itself is never read.
fn pasted_image(rec: &Value) -> bool {
    let blocks = rec.pointer("/message/content").and_then(Value::as_array);
    let kinds: Vec<_> = blocks
        .into_iter()
        .flatten()
        .map(|b| field(b, "type"))
        .collect();
    let only =
        kinds.iter().all(|k| matches!(k, Some("text" | "image"))) && kinds.contains(&Some("image"));
    let source = rec.get("promptSource").map(Value::as_str);
    only && rec.get("turnOrigin").is_none()
        && rec.get("isMeta").is_none()
        && source.is_none_or(|s| s == Some("user"))
}

/// Test only (#901): `at` is swapped between a file holding `plain`, a symlink and a hard link to `cred` while `each` runs
/// 300 times; how many of those runs saw the credential file.
#[cfg(all(test, unix))]
pub(crate) fn racing(at: &Path, cred: &Path, plain: &str, mut each: impl FnMut() -> bool) -> usize {
    use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
    struct Stop<'a>(&'a AtomicBool);
    impl Drop for Stop<'_> {
        fn drop(&mut self) {
            self.0.store(true, Relaxed);
        }
    }
    let (stop, dir) = (AtomicBool::new(false), at.parent().unwrap());
    let (tmp, link) = (dir.join(".plain"), dir.join(".link"));
    let put = || std::fs::write(&tmp, plain).and_then(|_| std::fs::rename(&tmp, at));
    std::thread::scope(|s| {
        s.spawn(|| {
            while !stop.load(Relaxed) {
                std::os::unix::fs::symlink(cred, &link).unwrap();
                std::fs::rename(&link, at).unwrap();
                put().unwrap();
                std::fs::hard_link(cred, &link).unwrap();
                std::fs::rename(&link, at).unwrap();
                put().unwrap();
            }
        });
        let _stop = Stop(&stop);
        (0..300).filter(|_| each()).count()
    })
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::MetadataExt;

    /// On the product's check: the session name is a hard link to the credential file when it is opened
    /// (two names); a plain file is then renamed over the session name, so the opened file has one name again, its own
    /// `.credentials.json`. The check refuses it as a credential file, and (with no credential list) because the path no
    /// longer names it. Deterministic: the open and the swap happen in this order, then the check runs.
    #[test]
    fn a_credential_file_opened_through_a_hard_link_replaced_before_the_check_is_refused() {
        let dir = tempfile::Builder::new()
            .prefix("seq-history-r15-")
            .tempdir()
            .unwrap();
        let root = dir.path().join(".claude");
        let folder = root.join("projects/-Users-sam-app");
        std::fs::create_dir_all(&folder).unwrap();
        let cred = root.join(".credentials.json");
        std::fs::write(&cred, "{\"fake\":\"CRED-SENTINEL\"}\n").unwrap();
        let at = folder.join("0b6f4c2e-1a2b-4c3d-8e9f-0a1b2c3d4e5f.jsonl");
        let opened = |never: &[(u64, u64)]| {
            let _ = std::fs::remove_file(&at);
            std::fs::hard_link(&cred, &at).unwrap();
            let file = std::fs::File::open(&at).unwrap();
            assert_eq!(file.metadata().unwrap().nlink(), 2);
            let plain = folder.join("plain");
            std::fs::write(&plain, "{}\n").unwrap();
            std::fs::rename(&plain, &at).unwrap();
            let m = file.metadata().unwrap();
            assert_eq!(
                (m.nlink(), m.ino()),
                (1, std::fs::metadata(&cred).unwrap().ino())
            );
            vouch(file, &at, never, FILE_MAX).map(|_| ())
        };
        assert_eq!(opened(&credential_ids(&root)), Err("credential"));
        assert_eq!(opened(&[]), Err("link"));
        assert!(cred.exists());
    }

    /// A file that is one of the credential files (by id) is refused even with one name, still named by the path.
    #[test]
    fn a_file_whose_id_is_a_credential_files_is_refused() {
        let dir = tempfile::Builder::new()
            .prefix("seq-history-id-")
            .tempdir()
            .unwrap();
        let p = dir.path().join("x.jsonl");
        std::fs::write(&p, "{}\n").unwrap();
        let never = [(
            std::fs::metadata(&p).unwrap().dev(),
            std::fs::metadata(&p).unwrap().ino(),
        )];
        let file = std::fs::File::open(&p).unwrap();
        assert_eq!(
            vouch(file, &p, &never, FILE_MAX).map(|_| ()),
            Err("credential")
        );
        let file = std::fs::File::open(&p).unwrap();
        assert!(vouch(file, &p, &[], FILE_MAX).is_ok());
    }

    /// #902: with a custom root, the home's own credential file (beside the agents' folders, not in them) is listed
    /// too. The session name is a hard link to it when opened, then replaced (as in r15), so only the list refuses it.
    #[test]
    fn the_homes_own_credential_file_is_refused_under_a_custom_root() {
        let dir = tempfile::Builder::new()
            .prefix("seq-history-home-")
            .tempdir()
            .unwrap();
        let (home, root) = (dir.path().join("home"), dir.path().join("custom/agent"));
        let folder = root.join("projects/-Users-sam-app");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::create_dir_all(&home).unwrap();
        let cred = home.join(".claude.json");
        std::fs::write(&cred, "{\"fake\":\"CRED-SENTINEL\"}\n").unwrap();
        let at = folder.join("0b6f4c2e-1a2b-4c3d-8e9f-0a1b2c3d4e5f.jsonl");
        std::fs::hard_link(&cred, &at).unwrap();
        let file = std::fs::File::open(&at).unwrap();
        let plain = folder.join("plain");
        std::fs::write(&plain, "{}\n").unwrap();
        std::fs::rename(&plain, &at).unwrap();
        assert_eq!(file.metadata().unwrap().nlink(), 1);
        let never = credential_ids_in(&root, Some(&home));
        assert_eq!(
            vouch(file, &at, &never, FILE_MAX).map(|_| ()),
            Err("credential")
        );
        let none = credential_ids_in(&root, Some(&dir.path().join("nobody")));
        assert!(!none.contains(&id(&std::fs::metadata(&cred).unwrap()).unwrap()));
    }

    /// #902: the largest `max` there is does not overflow; the file is read whole.
    #[test]
    fn read_whole_takes_the_largest_max_without_overflow() {
        let dir = tempfile::Builder::new()
            .prefix("seq-history-max-")
            .tempdir()
            .unwrap();
        let p = dir.path().join("x.md");
        std::fs::write(&p, "note\n").unwrap();
        assert_eq!(read_whole(dir.path(), &p, u64::MAX), Ok(b"note\n".to_vec()));
        assert_eq!(
            read_whole(dir.path(), &p, 4),
            Err("not_a_file_or_too_large")
        );
    }

    /// Each credential file is found by stat in the agent's folder, beside it in the home, and in the other agent's folder.
    #[test]
    fn credential_files_are_found_in_both_agents_folders_and_the_home() {
        let dir = tempfile::Builder::new()
            .prefix("seq-history-creds-")
            .tempdir()
            .unwrap();
        let home = dir.path();
        let names = [
            ".claude/.credentials.json",
            ".codex/auth.json",
            ".claude.json",
            ".codex/config.toml",
        ];
        let mut want = vec![];
        for n in names {
            let p = home.join(n);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, "fake").unwrap();
            want.push(id(&std::fs::metadata(&p).unwrap()).unwrap());
        }
        for root in [home.join(".claude"), home.join(".codex")] {
            let got = credential_ids(&root);
            assert!(want.iter().all(|w| got.contains(w)), "{root:?}: {got:?}");
        }
    }
}

#[cfg(test)]
mod hardlink_tests {
    use super::*;

    /// #869: a hard-linked file (nlink > 1) is refused on Windows as on Unix, while a single-link file is read.
    #[test]
    fn a_hard_linked_file_is_refused_by_vouch() {
        let dir = tempfile::Builder::new()
            .prefix("seq-history-hardlink-")
            .tempdir()
            .unwrap();
        let plain = dir.path().join("plain.md");
        std::fs::write(&plain, "ok\n").unwrap();
        assert_eq!(
            read_whole(dir.path(), &plain, FILE_MAX),
            Ok(b"ok\n".to_vec())
        );

        let outside = dir.path().join("outside.md");
        let linked = dir.path().join("linked.md");
        std::fs::write(&outside, "secret\n").unwrap();
        std::fs::hard_link(&outside, &linked).unwrap();
        assert_eq!(read_whole(dir.path(), &linked, FILE_MAX), Err("link"));
        assert_eq!(read_whole(dir.path(), &outside, FILE_MAX), Err("link"));
    }
}

#[cfg(test)]
#[test]
fn project_history_windows_final_path_refuses_parent_junctions() {
    let expected = Path::new(r"C:\Users\demo\.codex\sessions\2026\12\09\rollout-1.jsonl");
    let check = |windows, actual: Option<&str>| {
        check_transcript_target(windows, expected, actual.map(Path::new))
    };
    assert!(
        check(false, None).is_ok(),
        "openat already walked the Unix components"
    );
    assert!(check(
        true,
        Some(r"\\?\c:\Users\demo\.codex\sessions\2026\12\09\rollout-1.jsonl")
    )
    .is_ok());
    for actual in [
        None,
        Some(r"C:\Users\demo\.codex\sessions-other\2026\12\09\rollout-1.jsonl"),
        Some(r"C:\Users\demo\.codex\sessions\other\rollout-1.jsonl"),
        Some(r"D:\Users\demo\.codex\sessions\2026\12\09\rollout-1.jsonl"),
        Some(r"\\server\share\rollout-1.jsonl"),
    ] {
        assert!(check(true, actual).is_err(), "{actual:?}");
    }
}
