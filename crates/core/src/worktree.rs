//! Worktrees for writing agents (docs/POLISH-PLAN.md 3.1). A writing side thread works in its own git
//! worktree, outside the repository, in the Sequence data folder: `<data>/worktrees/<repo name>-<hash>/<thread>`, on the
//! branch `seq/<thread>`. The hash of the repository's path keeps the folder short on Windows (`MAX_PATH`) and apart from
//! another repository of the same name. Creation is `git worktree add`: only tracked files are checked out, so nothing
//! like `node_modules` or `target` is copied.
//!
//! The agents drive the rest: [`diff`] against the merge base, [`commit`] (the author is the repository's own git
//! config), [`merge`] (the project's push and merge gates first, then a fast-forward, else a merge commit) and [`remove`],
//! which takes only a clean, merged worktree. [`discard`] drops a clean worktree whatever it holds; only the person may
//! force it over uncommitted changes.
//!
//! Every git call goes through [`crate::process::run_bounded`] with a timeout and no console window, with the
//! repository environment variables (`GIT_DIR` and the like) removed. The folders under the data folder are checked for
//! links and junctions before anything is made or removed there. Calls on one repository are serialised in this process.
use crate::control::{Gate, NewGateRun};
use crate::process::{hide_console, run_bounded, run_bounded_input, BoundedOutput};
use crate::sync::Mutex;
use crate::writing::Written;
use serde::Serialize;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{self, ErrorKind::InvalidData, Read};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

/// A new worktree's branch starts with this unless Settings, Source control, "Branch prefix" names another; worktrees
/// made under it before are always recognised.
pub const BRANCH_PREFIX: &str = "seq/";
/// The longest branch prefix Settings takes.
pub const PREFIX_MAX: usize = 40;
/// The folder under the data folder that holds the worktrees.
pub const FOLDER: &str = "worktrees";
const QUICK: Duration = Duration::from_secs(30);
/// A checkout, a commit (its hooks) or a merge.
const SLOW: Duration = Duration::from_secs(300);
const OUT_MAX: usize = 8 * 1024 * 1024;
/// Repository names are cut to this many characters in the folder name; the hash keeps them apart.
const NAME_MAX: usize = 24;
const HASH_LEN: usize = 10;
const THREAD_MAX: usize = 40;
const MESSAGE_MAX: usize = 8_000;

/// One thread's worktree.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Worktree {
    /// The checkout it was made from and merges into (git's top level).
    pub repo: PathBuf,
    /// `<data>/worktrees/<repo name>-<hash>/<thread>`.
    pub path: PathBuf,
    /// `<prefix><thread>`: the branch prefix in force when it was made (`seq/` by default).
    pub branch: String,
    pub thread_id: String,
    /// The data folder it lives under, as resolved when it was made (links below it are refused).
    #[serde(skip)]
    data: PathBuf,
}

/// One file of a [`Diff`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FileChange {
    pub path: String,
    /// added, modified, deleted, renamed, copied or changed (its type).
    pub status: String,
    /// Lines; `None` for a binary file.
    pub added: Option<u64>,
    pub removed: Option<u64>,
    /// Not committed yet.
    pub uncommitted: bool,
}

/// What a worktree changed against the merge base with the branch it merges into, uncommitted changes included.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Diff {
    pub branch: String,
    /// The branch it merges into: the one checked out in the folder it was made from.
    pub into: String,
    /// The merge base.
    pub base: String,
    /// Commits on the branch since the base.
    pub commits: u32,
    pub files: Vec<FileChange>,
    /// `2 files changed, +12 -3`, and how many are uncommitted.
    pub stat: String,
    /// The unified diff against the base, at most the size asked for.
    pub patch: String,
    pub patch_truncated: bool,
}

/// One gate a merge ran.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GateCheck {
    pub name: String,
    pub event: String,
    /// pass, fail, timeout or error.
    pub outcome: String,
    pub blocking: bool,
    /// The end of its output.
    pub output: String,
}

/// What [`merge`] did.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MergeReport {
    /// fast_forward, merge_commit, up_to_date, conflict or gate_failed.
    pub outcome: String,
    pub into: String,
    /// The new head of `into`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sha: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub conflicts: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub gates: Vec<GateCheck>,
    /// Each gate run, for the caller to keep in the project's gate history.
    #[serde(skip)]
    pub runs: Vec<NewGateRun>,
}

impl MergeReport {
    /// The branch is in `into` now (or already was).
    pub fn merged(&self) -> bool {
        matches!(
            self.outcome.as_str(),
            "fast_forward" | "merge_commit" | "up_to_date"
        )
    }
}

/// One Sequence worktree of a repository, as [`list`] gives it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Listed {
    pub thread_id: String,
    pub branch: String,
    pub path: String,
    pub head: String,
    /// The folder is gone (deleted by hand); `git worktree prune` forgets it.
    pub missing: bool,
}

// ---- git ----------------------------------------------------------------------------------------------------------

pub(crate) fn git_with(
    dir: &Path,
    args: &[&str],
    timeout: Duration,
    env: &[(&str, &Path)],
    max_out: usize,
) -> Result<BoundedOutput, String> {
    git_with_input(dir, args, None, timeout, env, max_out)
}

/// [`git_with`], with `input` (when given) on git's stdin.
pub(crate) fn git_with_input(
    dir: &Path,
    args: &[&str],
    input: Option<&[u8]>,
    timeout: Duration,
    env: &[(&str, &Path)],
    max_out: usize,
) -> Result<BoundedOutput, String> {
    let c = git_command(dir, args, env);
    let out = run_bounded_input(c, input, timeout, max_out)
        .map_err(|e| format!("git is not available: {e}"))?;
    if out.timed_out {
        return Err(format!(
            "git {} took longer than {} seconds and was stopped",
            args.first().copied().unwrap_or_default(),
            timeout.as_secs()
        ));
    }
    Ok(out)
}

fn git_command(dir: &Path, args: &[&str], env: &[(&str, &Path)]) -> Command {
    let mut c = Command::new("git");
    hide_console(&mut c);
    // The repository is the folder named here, never one an inherited variable points at.
    for k in [
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_INDEX_FILE",
        "GIT_COMMON_DIR",
        "GIT_OBJECT_DIRECTORY",
        "GIT_ALTERNATE_OBJECT_DIRECTORIES",
        "GIT_NAMESPACE",
        "GIT_PREFIX",
    ] {
        c.env_remove(k);
    }
    c.env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_MERGE_AUTOEDIT", "no")
        .env("LC_ALL", "C");
    for (k, v) in env {
        c.env(k, v);
    }
    c.arg("-C")
        .arg(dir)
        .args(["-c", "core.longpaths=true", "-c", "core.quotepath=false"])
        .args(args);
    c
}

fn git(dir: &Path, args: &[&str], timeout: Duration) -> Result<BoundedOutput, String> {
    git_with(dir, args, timeout, &[], OUT_MAX)
}

/// Who commits in `dir` when git knows no one there: a computer with no `user.name` and `user.email` (a fresh Windows
/// install, a CI runner) cannot commit at all, so a run's commit and its merge commit are made as the app. Empty when
/// git has an identity: the person's own wins.
fn stand_in(dir: &Path) -> Vec<String> {
    match git(dir, &["var", "GIT_COMMITTER_IDENT"], QUICK) {
        Ok(o) if o.success() => vec![],
        _ => [
            "-c".to_string(),
            format!("user.name={}", crate::brand::APP_NAME),
            "-c".to_string(),
            format!(
                "user.email={}@app.invalid",
                crate::brand::APP_NAME.to_lowercase()
            ),
        ]
        .into(),
    }
}

/// The last lines of what git said, for an error.
fn said(out: &BoundedOutput) -> String {
    let text = String::from_utf8_lossy(if out.stderr.is_empty() {
        &out.stdout
    } else {
        &out.stderr
    })
    .trim()
    .to_string();
    let chars: Vec<char> = text.chars().collect();
    chars[chars.len().saturating_sub(600)..].iter().collect()
}

/// `git <args>` in `dir`, which must succeed; its standard output, trimmed.
fn run(dir: &Path, args: &[&str], timeout: Duration) -> Result<String, String> {
    let out = git(dir, args, timeout)?;
    if !out.success() {
        return Err(format!(
            "git {} failed: {}",
            args.first().copied().unwrap_or_default(),
            said(&out)
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn ok(dir: &Path, args: &[&str]) -> Result<bool, String> {
    Ok(git(dir, args, QUICK)?.success())
}

fn nul_fields(bytes: &[u8]) -> Vec<String> {
    bytes
        .split(|b| *b == 0)
        .filter(|s| !s.is_empty())
        .map(|s| String::from_utf8_lossy(s).into_owned())
        .collect()
}

// ---- paths --------------------------------------------------------------------------------------------------------

/// A path as one comparable string: forward slashes, no `\\?\`, no trailing slash, and on Windows lower case.
fn normalize(p: &Path) -> String {
    let s = p.to_string_lossy().replace('\\', "/");
    let s = s.strip_prefix("//?/").unwrap_or(&s);
    let s = s.trim_end_matches('/');
    if cfg!(windows) {
        s.to_lowercase()
    } else {
        s.to_string()
    }
}

/// The canonical form of a folder that exists, without the `\\?\` prefix Windows adds to a drive path (git and the
/// agents' CLIs are given ordinary paths).
fn real(p: &Path) -> Result<PathBuf, String> {
    let c =
        std::fs::canonicalize(p).map_err(|e| format!("Could not resolve {}: {e}", p.display()))?;
    let s = c.to_string_lossy();
    Ok(match s.strip_prefix(r"\\?\") {
        Some(rest) if !rest.starts_with("UNC") => PathBuf::from(rest),
        _ => c,
    })
}

/// `<repo name>-<hash>`: the name cut to [`NAME_MAX`] plain characters, the hash of the repository's path.
fn folder_key(top: &Path) -> String {
    use sha2::{Digest, Sha256};
    let name: String = top
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
        .chars()
        .filter_map(|c| match c {
            'a'..='z' | 'A'..='Z' | '0'..='9' | '-' | '_' => Some(c),
            ' ' | '.' => Some('-'),
            _ => None,
        })
        .take(NAME_MAX)
        .collect();
    let digest = Sha256::digest(normalize(top).as_bytes());
    let hash: String = digest
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>()
        .chars()
        .take(HASH_LEN)
        .collect();
    let name = name.trim_matches('-');
    if name.is_empty() {
        hash
    } else {
        format!("{name}-{hash}")
    }
}

/// The worktree name of the chat an approved bot proposal starts: `bot-<bot>-<proposal>`, so its folder and its branch
/// (`seq/bot-...`) say whose they are. The bot id is cut to fit and the proposal id, unique, always ends the name.
pub fn bot_key(bot: &str, proposal: i64) -> String {
    let mut slug = String::new();
    for c in bot.chars().map(|c| c.to_ascii_lowercase()) {
        match c {
            'a'..='z' | '0'..='9' | '_' => slug.push(c),
            _ if !slug.ends_with('-') => slug.push('-'),
            _ => {}
        }
    }
    let tail = format!("-{proposal}");
    let room = THREAD_MAX - "bot-".len() - tail.len();
    let slug: String = slug.chars().take(room).collect();
    let slug = slug.trim_matches('-');
    format!("bot-{}{tail}", if slug.is_empty() { "x" } else { slug })
}

/// Whether `prefix` can start a branch name (Settings, Source control, "Branch prefix"): 1 to [`PREFIX_MAX`] letters,
/// digits, `-`, `_`, `.` and `/`, starting with a letter or digit, with no `//`, `..`, `/.` or `.lock/`. A missing
/// trailing `/` is added by [`branch_prefix`].
pub fn valid_prefix(prefix: &str) -> bool {
    let p = branch_prefix(prefix);
    !prefix.trim().is_empty()
        && p.len() <= PREFIX_MAX + 1
        && p.starts_with(|c: char| c.is_ascii_alphanumeric())
        && p.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '/'))
        && !["//", "..", "/.", ".lock/", "./"]
            .iter()
            .any(|bad| p.contains(bad))
}

/// The branch prefix `setting` names, trimmed and ending in `/` ("t3" and "t3/" both give "t3/", T3 Code's rule).
pub fn branch_prefix(setting: &str) -> String {
    let p = setting.trim();
    if p.ends_with('/') {
        p.to_string()
    } else {
        format!("{p}/")
    }
}

/// The branch checked out in the worktree that holds `dir` (or a folder under it), read from git's own files with no
/// process: `None` for a folder outside a Git checkout, or a detached HEAD.
pub fn branch_at(dir: &Path) -> Option<String> {
    let head = git_head(&git_dir(dir).ok()??).ok()?;
    head.trim()
        .strip_prefix("ref: refs/heads/")
        .map(str::to_string)
}

/// Missing loose refs are normal (packed refs or an unborn branch). Unsafe files must disable the fast path.
pub fn git_text(dir: &Path, name: &str) -> io::Result<Option<String>> {
    const MAX: u64 = 64 * 1024;
    if !Path::new(name)
        .components()
        .all(|c| matches!(c, std::path::Component::Normal(_)))
    {
        return Err(InvalidData.into());
    }
    let path = dir.join(name);
    refuse_links(dir, path.parent().ok_or(InvalidData)?).map_err(io::Error::other)?;
    let meta = match path.symlink_metadata() {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        result => result?,
    };
    if !meta.is_file() || is_link(&meta) || meta.len() > MAX {
        return Err(InvalidData.into());
    }
    let file = crate::envapi::open_exact(&path)?;
    let meta = file.metadata()?;
    if !meta.is_file() || is_link(&meta) {
        return Err(InvalidData.into());
    }
    let mut text = String::new();
    file.take(MAX + 1).read_to_string(&mut text)?;
    if text.len() > MAX as usize {
        return Err(InvalidData.into());
    }
    Ok(Some(text))
}

/// Only a detached object ID or a safe relative ref can be used without asking Git.
pub fn git_head(dir: &Path) -> io::Result<String> {
    let head = git_text(dir, "HEAD")?.ok_or(InvalidData)?;
    let value = head.trim();
    let valid = match value.strip_prefix("ref: refs/") {
        Some(name) => {
            !name.contains("..")
                && !name.contains(['\\', ':', ' '])
                && !name.chars().any(char::is_control)
                && name
                    .split('/')
                    .all(|part| !part.is_empty() && !part.ends_with('.'))
        }
        None => matches!(value.len(), 40 | 64) && value.bytes().all(|b| b.is_ascii_hexdigit()),
    };
    if !valid {
        return Err(InvalidData.into());
    }
    Ok(head)
}

/// The git folder of the checkout `dir` is in (the nearest `.git` at or above it): that folder, or the one a linked
/// worktree's `.git` file names. `None` outside a checkout, an error when Git needs to resolve it.
pub fn git_dir(dir: &Path) -> io::Result<Option<PathBuf>> {
    for root in dir.ancestors() {
        let meta = match root.join(".git").symlink_metadata() {
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            result => result?,
        };
        let root = real(root).map_err(io::Error::other)?;
        if meta.is_dir() && !is_link(&meta) {
            return Ok(Some(root.join(".git")));
        }
        let link = git_text(&root, ".git")?.ok_or(InvalidData)?;
        let name = link
            .trim()
            .strip_prefix("gitdir:")
            .ok_or(InvalidData)?
            .trim();
        if name.is_empty() {
            return Err(InvalidData.into());
        }
        return linked_git_dir(&root.join(name)).map(Some);
    }
    Ok(None)
}

/// Check each directory before resolving a later `..`. Keep the expected path so `open_exact`
/// can detect a redirect even if a parent changes after this walk.
fn linked_git_dir(path: &Path) -> io::Result<PathBuf> {
    use std::path::Component;
    if !path.is_absolute() {
        return Err(InvalidData.into());
    }
    let mut at = PathBuf::new();
    for part in path.components() {
        match part {
            Component::ParentDir => {
                at.pop();
            }
            Component::Normal(name) => {
                at.push(name);
                let meta = at.symlink_metadata()?;
                if !meta.is_dir() || is_link(&meta) {
                    return Err(InvalidData.into());
                }
            }
            _ => at.push(part),
        }
    }
    Ok(at)
}

fn check_thread(id: &str) -> Result<(), String> {
    let plain = id
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    if id.is_empty() || id.len() > THREAD_MAX || !plain || id.starts_with('-') {
        return Err(format!(
            "A worktree's thread id is 1 to {THREAD_MAX} letters, digits, - or _"
        ));
    }
    Ok(())
}

#[cfg(windows)]
fn is_link(m: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

#[cfg(not(windows))]
fn is_link(m: &std::fs::Metadata) -> bool {
    m.file_type().is_symlink()
}

/// Refuse `path` when a folder between `root` (not included) and it is a symbolic link or a junction (a reparse point),
/// so a worktree is never made in, or removed through, a folder that points somewhere else.
pub(crate) fn refuse_links(root: &Path, path: &Path) -> Result<(), String> {
    let rel = path
        .strip_prefix(root)
        .map_err(|_| format!("{} is outside the data folder", path.display()))?;
    let mut at = root.to_path_buf();
    for part in rel.components() {
        at.push(part);
        match std::fs::symlink_metadata(&at) {
            Ok(m) if is_link(&m) => {
                return Err(format!(
                    "{} is a link or junction; Sequence keeps worktrees only in real folders",
                    at.display()
                ))
            }
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(format!("Could not inspect {}: {e}", at.display())),
        }
    }
    Ok(())
}

/// Calls on one repository (by its git folder) run one at a time in this process: two merges never race for its index.
fn repo_lock(top: &Path) -> Arc<Mutex<()>> {
    static LOCKS: OnceLock<Mutex<HashMap<String, Arc<Mutex<()>>>>> = OnceLock::new();
    let key = git(top, &["rev-parse", "--git-common-dir"], QUICK)
        .ok()
        .filter(|o| o.success())
        .map(|o| {
            let p = PathBuf::from(String::from_utf8_lossy(&o.stdout).trim());
            normalize(&if p.is_absolute() { p } else { top.join(p) })
        })
        .unwrap_or_else(|| normalize(top));
    LOCKS
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .entry(key)
        .or_default()
        .clone()
}

fn hold(lock: &Mutex<()>) -> std::sync::MutexGuard<'_, ()> {
    lock.lock().unwrap_or_else(|e| e.into_inner())
}

// ---- repository facts ---------------------------------------------------------------------------------------------

/// The top level of the work tree `dir` is in.
pub fn toplevel(dir: &Path) -> Result<PathBuf, String> {
    let out = git(dir, &["rev-parse", "--show-toplevel"], QUICK)?;
    if !out.success() {
        return Err(format!("{} is not in a git repository", dir.display()));
    }
    let top = PathBuf::from(String::from_utf8_lossy(&out.stdout).trim());
    Ok(real(&top).unwrap_or(top))
}

/// Whether `dir` is in a git work tree with at least one commit (a branch can be made from it).
pub fn is_repo(dir: &Path) -> bool {
    dir.is_dir() && ok(dir, &["rev-parse", "--verify", "--quiet", "HEAD^{commit}"]).unwrap_or(false)
}

/// Where `dir` sits inside its repository (empty at the top level), so a project folder inside a repository maps to the
/// same folder inside a worktree of it.
pub fn subdir(dir: &Path) -> Result<PathBuf, String> {
    let prefix = run(dir, &["rev-parse", "--show-prefix"], QUICK)?;
    Ok(PathBuf::from(prefix.trim_end_matches('/')))
}

/// The branch checked out in `dir`.
pub fn current_branch(dir: &Path) -> Result<String, String> {
    let out = git(dir, &["symbolic-ref", "--quiet", "--short", "HEAD"], QUICK)?;
    if !out.success() {
        return Err(format!("{} is not on a branch", dir.display()));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn sha_of(dir: &Path, rev: &str) -> Result<String, String> {
    run(
        dir,
        &[
            "rev-parse",
            "--verify",
            "--quiet",
            &format!("{rev}^{{commit}}"),
        ],
        QUICK,
    )
    .map_err(|_| format!("{rev} is not a commit"))
}

fn is_ancestor(dir: &Path, a: &str, b: &str) -> Result<bool, String> {
    let out = git(dir, &["merge-base", "--is-ancestor", a, b], QUICK)?;
    match out.code {
        Some(0) => Ok(true),
        Some(1) => Ok(false),
        _ => Err(format!("git merge-base failed: {}", said(&out))),
    }
}

/// One entry of `git worktree list --porcelain`.
struct Entry {
    path: PathBuf,
    head: String,
    /// The short branch name; `None` when detached.
    branch: Option<String>,
    prunable: bool,
}

fn entries(top: &Path) -> Result<Vec<Entry>, String> {
    let text = run(top, &["worktree", "list", "--porcelain"], QUICK)?;
    let mut list = vec![];
    for block in text.replace("\r\n", "\n").split("\n\n") {
        let mut e = Entry {
            path: PathBuf::new(),
            head: String::new(),
            branch: None,
            prunable: false,
        };
        for line in block.lines() {
            if let Some(p) = line.strip_prefix("worktree ") {
                e.path = PathBuf::from(p);
            } else if let Some(h) = line.strip_prefix("HEAD ") {
                e.head = h.into();
            } else if let Some(b) = line.strip_prefix("branch ") {
                e.branch = Some(b.strip_prefix("refs/heads/").unwrap_or(b).into());
            } else if line.starts_with("prunable") {
                e.prunable = true;
            }
        }
        if !e.path.as_os_str().is_empty() {
            list.push(e);
        }
    }
    Ok(list)
}

/// The paths with uncommitted changes in `dir`: staged, unstaged and untracked (ignored files are not changes).
fn uncommitted(dir: &Path) -> Result<Vec<String>, String> {
    changed(dir, true)
}

/// The paths with changes in `dir`, untracked files only when `untracked`.
fn changed(dir: &Path, untracked: bool) -> Result<Vec<String>, String> {
    let which = if untracked {
        "--untracked-files=all"
    } else {
        "--untracked-files=no"
    };
    let out = git(
        dir,
        &["status", "--porcelain=v1", "-z", which, "--", "."],
        SLOW,
    )?;
    if !out.success() {
        return Err(format!("git status failed: {}", said(&out)));
    }
    let mut paths = vec![];
    let mut fields = nul_fields(&out.stdout).into_iter();
    while let Some(f) = fields.next() {
        if f.len() < 4 {
            continue;
        }
        let (code, path) = f.split_at(3);
        paths.push(path.to_string());
        // A rename or copy is followed by its old path.
        if code.starts_with('R') || code.starts_with('C') {
            fields.next();
        }
    }
    Ok(paths)
}

/// `a, b and 3 more`.
fn names(paths: &[String]) -> String {
    const SHOWN: usize = 5;
    let mut s = paths
        .iter()
        .take(SHOWN)
        .cloned()
        .collect::<Vec<_>>()
        .join(", ");
    if paths.len() > SHOWN {
        s.push_str(&format!(" and {} more", paths.len() - SHOWN));
    }
    s
}

// ---- worktrees ----------------------------------------------------------------------------------------------------

fn path_in(data: &Path, top: &Path, thread_id: &str) -> PathBuf {
    data.join(FOLDER).join(folder_key(top)).join(thread_id)
}

/// Thread `thread_id`'s worktree: on the branch its folder is registered on when git has one, else `<prefix><thread>`.
fn worktree_of(data: &Path, top: &Path, thread_id: &str, prefix: &str) -> Result<Worktree, String> {
    let path = path_in(data, top, thread_id);
    let want = normalize(&path);
    let registered = entries(top)?
        .into_iter()
        .find(|e| normalize(&e.path) == want)
        .and_then(|e| e.branch);
    Ok(Worktree {
        repo: top.to_path_buf(),
        branch: registered.unwrap_or_else(|| format!("{prefix}{thread_id}")),
        path,
        thread_id: thread_id.to_string(),
        data: data.to_path_buf(),
    })
}

/// The data folder, made if needed, resolved.
fn data_dir(data: &Path) -> Result<PathBuf, String> {
    std::fs::create_dir_all(data).map_err(|e| format!("Could not make {}: {e}", data.display()))?;
    real(data)
}

/// The registration of `wt`'s folder: `None` when git has none, else the branch checked out there (`None` inside:
/// detached).
fn registration(wt: &Worktree) -> Result<Option<Option<String>>, String> {
    let want = normalize(&wt.path);
    Ok(entries(&wt.repo)?
        .into_iter()
        .find(|e| normalize(&e.path) == want)
        .map(|e| e.branch))
}

/// A worktree this module made, still registered and on its branch, else the reason. One left detached by a trial merge
/// that did not finish (the process ended in it) is put back on its branch first.
fn checked(wt: &Worktree) -> Result<(), String> {
    refuse_links(&wt.data, &wt.path)?;
    if !wt.path.is_dir() {
        return Err(format!("The worktree {} is gone", wt.path.display()));
    }
    let mut on = registration(wt)?;
    if on == Some(None) {
        restore(wt);
        on = registration(wt)?;
    }
    match on {
        Some(Some(b)) if b == wt.branch => Ok(()),
        Some(Some(b)) => Err(format!(
            "The worktree {} is on {b}, not {}",
            wt.path.display(),
            wt.branch
        )),
        _ => Err(format!(
            "{} is not the worktree of {} (it may have been removed)",
            wt.path.display(),
            wt.branch
        )),
    }
}

/// Make thread `thread_id`'s worktree of the repository `repo` is in: `<data>/worktrees/<repo name>-<hash>/<thread>`, on
/// the branch `seq/<thread>` from `base` (HEAD when `None`). The thread's worktree when it already has one; its branch,
/// when that is left from an earlier worktree. Refused for a folder that is not in a repository with a commit, and for a
/// link or junction under the data folder.
pub fn create(
    data: &Path,
    repo: &Path,
    thread_id: &str,
    base: Option<&str>,
) -> Result<Worktree, String> {
    create_from(data, repo, thread_id, base, false, BRANCH_PREFIX)
}

/// The remote copy of the branch `base` names (the checked-out branch for `HEAD`), fetched now: its tracked upstream even
/// when that has another name, else the same-named branch on `origin` (T3 Code's "New worktrees start from origin").
/// `None` with neither, a detached HEAD, a base that is not a branch, or a fetch that fails (offline): the caller keeps
/// the local base.
fn origin_base(top: &Path, base: &str) -> Option<String> {
    let branch = if base == "HEAD" {
        run(top, &["branch", "--show-current"], QUICK).ok()?
    } else {
        base.to_string()
    };
    if branch.is_empty()
        || !ok(
            top,
            &[
                "show-ref",
                "--verify",
                "--quiet",
                &format!("refs/heads/{branch}"),
            ],
        )
        .ok()?
    {
        return None;
    }
    let upstream = run(
        top,
        &[
            "rev-parse",
            "--abbrev-ref",
            "--symbolic-full-name",
            &format!("{branch}@{{upstream}}"),
        ],
        QUICK,
    )
    .ok()
    .filter(|u| !u.is_empty());
    let (remote, theirs) = match upstream.as_deref().and_then(|u| u.split_once('/')) {
        Some((r, b)) => (r.to_string(), b.to_string()),
        None => ("origin".to_string(), branch.clone()),
    };
    if remote.starts_with('-')
        || theirs.starts_with('-')
        || !ok(top, &["remote", "get-url", &remote]).ok()?
    {
        return None;
    }
    let fetched = git(
        top,
        &["fetch", "--quiet", "--no-tags", &remote, &theirs],
        SLOW,
    )
    .ok()?;
    if !fetched.success() {
        return None;
    }
    sha_of(top, &format!("refs/remotes/{remote}/{theirs}")).ok()
}

/// [`create`], and when `from_origin` (Settings, Source control, "New worktrees start from origin") a new branch starts
/// from `origin`'s copy of the base, fetched first; offline or with no `origin`, from the local base as before. A new
/// branch is `<prefix><thread>` (Settings, Source control, "Branch prefix"); a worktree that already exists keeps the
/// branch it was made on.
pub fn create_from(
    data: &Path,
    repo: &Path,
    thread_id: &str,
    base: Option<&str>,
    from_origin: bool,
    prefix: &str,
) -> Result<Worktree, String> {
    create_inner(data, repo, thread_id, base, from_origin, prefix, false)
}

/// Only Git writes the remote checkout. Never follow a checked-in link to write workspace notes.
pub fn prepare_remote(
    data: &Path,
    repo: &Path,
    id: &str,
    revision: &str,
) -> Result<Worktree, String> {
    if !subdir(repo)?.as_os_str().is_empty() || sha_of(repo, revision)? != revision {
        return Err("Expected a repository root and full commit ID".into());
    }
    create_inner(data, repo, id, Some(revision), false, BRANCH_PREFIX, true)
}

fn create_inner(
    data: &Path,
    repo: &Path,
    thread_id: &str,
    base: Option<&str>,
    from_origin: bool,
    prefix: &str,
    remote: bool,
) -> Result<Worktree, String> {
    check_thread(thread_id)?;
    if !valid_prefix(prefix) {
        return Err(format!("{prefix} is not a branch prefix"));
    }
    let prefix = branch_prefix(prefix);
    let base = base.unwrap_or("HEAD");
    if base.starts_with('-') {
        return Err(format!("{base} is not a commit"));
    }
    let top = toplevel(repo)?;
    let base_sha = sha_of(&top, base).map_err(|_| {
        format!(
            "{base} is not a commit in {}; a worktree needs one to branch from",
            top.display()
        )
    })?;
    let data = data_dir(data)?;
    let wt = worktree_of(&data, &top, thread_id, &prefix)?;
    refuse_links(&data, &wt.path)?;
    let lock = repo_lock(&top);
    let _held = hold(&lock);
    if wt.path.exists() {
        if remote {
            return Err("Remote checkout already exists".into());
        }
        return match checked(&wt) {
            Ok(()) => {
                crate::workspace_md::created(&wt);
                Ok(wt)
            }
            Err(e) => Err(format!(
                "{e}; {} is not thread {thread_id}'s worktree",
                wt.path.display()
            )),
        };
    }
    // This thread's folder deleted by hand is still registered: `--force` takes that one path back (git's own
    // `worktree prune` would also forget the person's other missing worktrees).
    let stale = registration(&wt)?.is_some();
    let parent = wt.path.parent().unwrap_or(&data).to_path_buf();
    std::fs::create_dir_all(&parent)
        .map_err(|e| format!("Could not make {}: {e}", parent.display()))?;
    refuse_links(&data, &wt.path)?;
    let path = wt.path.to_string_lossy().into_owned();
    let branch_ref = format!("refs/heads/{}", wt.branch);
    let reuse = ok(&top, &["show-ref", "--verify", "--quiet", &branch_ref])?;
    if remote && (reuse || stale) {
        return Err("Remote branch or registration already exists".into());
    }
    let mut args = vec!["worktree", "add", "--quiet"];
    if stale {
        args.push("--force");
    }
    let start = if from_origin && !reuse {
        origin_base(&top, base).unwrap_or(base_sha)
    } else {
        base_sha
    };
    if reuse {
        args.extend([path.as_str(), wt.branch.as_str()]);
    } else {
        args.extend(["-b", wt.branch.as_str(), path.as_str(), start.as_str()]);
    }
    let out = git(&top, &args, SLOW)?;
    if !out.success() {
        let _ = std::fs::remove_dir(&parent);
        return Err(format!("Could not make the worktree: {}", said(&out)));
    }
    if !remote {
        crate::workspace_md::created(&wt);
    }
    Ok(wt)
}

/// The local branches of the repository `repo` is in, for a New worktree's base: the checked-out branch first, then the
/// rest by their newest commit. Branches checked out in another worktree (every Sequence thread's) and the legacy
/// `seq/...` thread branches are left out.
pub fn branches(repo: &Path) -> Result<Vec<String>, String> {
    let top = toplevel(repo)?;
    let current = run(&top, &["branch", "--show-current"], QUICK).unwrap_or_default();
    let all = run(
        &top,
        &[
            "for-each-ref",
            "--sort=-committerdate",
            "--format=%(refname:short)",
            "refs/heads",
        ],
        QUICK,
    )?;
    let busy: HashSet<String> = entries(&top)?
        .into_iter()
        .skip(1)
        .filter_map(|e| e.branch)
        .collect();
    let mut out: Vec<String> = Vec::new();
    if !current.is_empty() {
        out.push(current.clone());
    }
    out.extend(
        all.lines()
            .map(str::trim)
            .filter(|b| {
                !b.is_empty()
                    && *b != current
                    && !b.starts_with(BRANCH_PREFIX)
                    && !busy.contains(*b)
            })
            .map(str::to_string),
    );
    Ok(out)
}

/// Whether `name` is a local branch of the repository `repo` is in (a New worktree's base must be one).
pub fn is_branch(repo: &Path, name: &str) -> bool {
    if name.is_empty() || name.starts_with('-') {
        return false;
    }
    toplevel(repo)
        .and_then(|top| {
            ok(
                &top,
                &[
                    "show-ref",
                    "--verify",
                    "--quiet",
                    &format!("refs/heads/{name}"),
                ],
            )
        })
        .unwrap_or(false)
}

/// Thread `thread_id`'s worktree of the repository `repo` is in, when it has one.
pub fn open(data: &Path, repo: &Path, thread_id: &str) -> Result<Worktree, String> {
    check_thread(thread_id)?;
    let top = toplevel(repo)?;
    let data = real(data)?;
    let wt = worktree_of(&data, &top, thread_id, BRANCH_PREFIX)?;
    checked(&wt)?;
    Ok(wt)
}

/// The Sequence worktrees of the repository `repo` is in, oldest first.
pub fn list(data: &Path, repo: &Path) -> Result<Vec<Listed>, String> {
    let top = toplevel(repo)?;
    let Ok(data) = real(data) else {
        return Ok(vec![]);
    };
    let dir = format!("{}/", normalize(&data.join(FOLDER).join(folder_key(&top))));
    Ok(entries(&top)?
        .into_iter()
        .filter_map(|e| {
            let branch = e.branch?;
            let path = normalize(&e.path);
            let thread_id = path.strip_prefix(&dir)?.to_string();
            // Its branch is `<any prefix><thread>`: made under the prefix in force then (`seq/` before the setting).
            let named = branch
                .strip_suffix(&thread_id)
                .is_some_and(|p| p.ends_with('/') && p.len() > 1);
            (named && check_thread(&thread_id).is_ok()).then(|| Listed {
                thread_id,
                branch: branch.clone(),
                path: e.path.to_string_lossy().into_owned(),
                head: e.head,
                missing: e.prunable || !e.path.is_dir(),
            })
        })
        .collect())
}

fn status_word(letter: char) -> &'static str {
    match letter {
        'A' => "added",
        'D' => "deleted",
        'R' => "renamed",
        'C' => "copied",
        'T' => "changed",
        _ => "modified",
    }
}

/// A copy of a checkout's index, deleted when dropped: [`changes_since`] marks untracked files in it (intent to add, which writes
/// no file content), so `git diff` counts them, and the real index is never touched.
struct TempIndex(PathBuf);
impl Drop for TempIndex {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn temp_index(dir: &Path) -> Result<TempIndex, String> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    let index = run(dir, &["rev-parse", "--git-path", "index"], QUICK)?;
    let index = PathBuf::from(index);
    let index = if index.is_absolute() {
        index
    } else {
        dir.join(index)
    };
    let copy = std::env::temp_dir().join(format!(
        "seq-wt-index-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    let temp = TempIndex(copy.clone());
    if index.is_file() {
        std::fs::copy(&index, &copy).map_err(|e| format!("Could not read the index: {e}"))?;
    }
    let out = git_with(
        dir,
        &["add", "-A", "-N", "--", "."],
        SLOW,
        &[("GIT_INDEX_FILE", &copy)],
        OUT_MAX,
    )?;
    if !out.success() {
        return Err(format!("git add failed: {}", said(&out)));
    }
    Ok(temp)
}

/// What the worktree changed against the merge base with the branch it merges into (the one checked out where it was
/// made), uncommitted and untracked files included, with the patch cut at `patch_max` bytes (0: no patch).
pub fn diff(wt: &Worktree, patch_max: usize) -> Result<Diff, String> {
    let lock = repo_lock(&wt.repo);
    let _held = hold(&lock);
    checked(wt)?;
    let into = current_branch(&wt.repo).unwrap_or_else(|_| "HEAD".into());
    let target = sha_of(&wt.repo, "HEAD")?;
    let base = run(&wt.path, &["merge-base", "HEAD", &target], QUICK)?;
    let commits: u32 = run(
        &wt.path,
        &["rev-list", "--count", &format!("{base}..HEAD")],
        QUICK,
    )?
    .parse()
    .unwrap_or(0);
    let (files, stat, patch, patch_truncated) = changes_since(&wt.path, &base, patch_max)?;
    Ok(Diff {
        branch: wt.branch.clone(),
        into,
        base,
        commits,
        files,
        stat,
        patch,
        patch_truncated,
    })
}

/// What `dir`, a checkout worked in with no worktree of its own, changed against its `HEAD`: uncommitted and new files,
/// with the patch cut at `patch_max` bytes. Its branch is both `branch` and `into`, with no commits since `base`.
pub fn folder_diff(dir: &Path, patch_max: usize) -> Result<Diff, String> {
    let base = sha_of(dir, "HEAD")?;
    let branch = current_branch(dir).unwrap_or_else(|_| "HEAD".into());
    let (files, stat, patch, patch_truncated) = changes_since(dir, &base, patch_max)?;
    Ok(Diff {
        into: branch.clone(),
        branch,
        base,
        commits: 0,
        files,
        stat,
        patch,
        patch_truncated,
    })
}

type Changes = (Vec<FileChange>, String, String, bool);

/// What `dir` changed since commit `base`, uncommitted and untracked files included: its files, the stat line, and the
/// patch cut at `patch_max` bytes (0: no patch) with whether it was cut.
fn changes_since(dir: &Path, base: &str, patch_max: usize) -> Result<Changes, String> {
    let open: HashSet<String> = uncommitted(dir)?.into_iter().collect();
    let index = temp_index(dir)?;
    let env: [(&str, &Path); 1] = [("GIT_INDEX_FILE", &index.0)];
    // Keep repository-relative names even when diff.relative is set, but only inspect this folder.
    let stat = |kind: &str| {
        git_with(
            dir,
            &["diff", kind, "-z", "-M", "--no-relative", base, "--", "."],
            SLOW,
            &env,
            OUT_MAX,
        )
    };
    let numstat = stat("--numstat")?;
    let status = stat("--name-status")?;
    if !numstat.success() || !status.success() {
        return Err(format!("git diff failed: {}", said(&numstat)));
    }
    // --name-status -z: "R100\0old\0new\0" or "M\0path\0".
    let mut kinds: BTreeMap<String, String> = BTreeMap::new();
    let mut fields = nul_fields(&status.stdout).into_iter();
    while let Some(code) = fields.next() {
        let letter = code.chars().next().unwrap_or('M');
        let path = if matches!(letter, 'R' | 'C') {
            fields.next();
            fields.next()
        } else {
            fields.next()
        };
        if let Some(p) = path {
            kinds.insert(p, status_word(letter).into());
        }
    }
    // --numstat -z: "a\tr\tpath\0", or for a rename "a\tr\t\0old\0new\0".
    let mut files = vec![];
    let mut fields = nul_fields(&numstat.stdout).into_iter();
    while let Some(f) = fields.next() {
        let mut parts = f.splitn(3, '\t');
        let added = parts.next().and_then(|n| n.parse().ok());
        let removed = parts.next().and_then(|n| n.parse().ok());
        let mut path = parts.next().unwrap_or_default().to_string();
        if path.is_empty() {
            fields.next();
            path = fields.next().unwrap_or_default();
        }
        if path.is_empty() {
            continue;
        }
        files.push(FileChange {
            status: kinds
                .get(&path)
                .cloned()
                .unwrap_or_else(|| "modified".into()),
            uncommitted: open.contains(&path),
            path,
            added,
            removed,
        });
    }
    let (patch, patch_truncated) = if patch_max == 0 {
        (String::new(), false)
    } else {
        let command = git_command(dir, &["diff", "-M", "--no-relative", base, "--", "."], &env);
        // Keep one extra byte to distinguish a cut patch from an exact fit. Git must still finish successfully.
        let mut out = crate::process::run_with_stdout_prefix(
            command,
            SLOW,
            patch_max.saturating_add(1),
            OUT_MAX,
        )
        .map_err(|e| format!("git is not available: {e}"))?;
        if out.timed_out {
            return Err(format!(
                "git diff took longer than {} seconds and was stopped",
                SLOW.as_secs()
            ));
        }
        if !out.success() {
            out.stdout.clear();
            return Err(format!("git diff failed: {}", said(&out)));
        }
        let cut = out.stdout.len() > patch_max;
        out.stdout.truncate(patch_max);
        (String::from_utf8_lossy(&out.stdout).into_owned(), cut)
    };
    let added: u64 = files.iter().filter_map(|f| f.added).sum();
    let removed: u64 = files.iter().filter_map(|f| f.removed).sum();
    let pending = files.iter().filter(|f| f.uncommitted).count();
    let mut stat = match files.len() {
        0 => "no changes".to_string(),
        1 => format!("1 file changed, +{added} -{removed}"),
        n => format!("{n} files changed, +{added} -{removed}"),
    };
    if pending > 0 {
        stat.push_str(&format!(", {pending} uncommitted"));
    }
    Ok((files, stat, patch, patch_truncated))
}

/// Stage everything in the worktree and commit it on its branch, through the repository's hooks; the author is the
/// repository's own git config. `None` when there was nothing to commit.
pub fn commit(wt: &Worktree, message: &str) -> Result<Option<String>, String> {
    let message = message.trim();
    if message.is_empty() {
        return Err("A commit needs a message".into());
    }
    if message.len() > MESSAGE_MAX || message.contains('\0') {
        return Err(format!(
            "A commit message is at most {MESSAGE_MAX} bytes of text"
        ));
    }
    let lock = repo_lock(&wt.repo);
    let _held = hold(&lock);
    checked(wt)?;
    run(&wt.path, &["add", "-A"], SLOW)?;
    if ok(&wt.path, &["diff", "--cached", "--quiet"])? {
        return Ok(None);
    }
    let who = stand_in(&wt.path);
    let args: Vec<&str> = who
        .iter()
        .map(String::as_str)
        .chain(["commit", "--quiet", "-m", message])
        .collect();
    let out = git(&wt.path, &args, SLOW)?;
    if !out.success() {
        return Err(format!("git commit failed: {}", said(&out)));
    }
    sha_of(&wt.path, "HEAD").map(Some)
}

/// Run the project's enabled push and merge gates for `into` in `dir`: the checks, the runs, and whether a blocking one
/// failed. A gate that cannot start or runs past its timeout fails.
fn run_gates(dir: &Path, gates: &[Gate], into: &str) -> (Vec<GateCheck>, Vec<NewGateRun>, bool) {
    let mut checks = vec![];
    let mut runs = vec![];
    let mut blocked = false;
    for g in gates
        .iter()
        .filter(|g| g.enabled && crate::control::EVENTS.contains(&g.event.as_str()))
    {
        if !crate::gatehook::gate_branch_matches(&g.branch, into).unwrap_or(false) {
            continue;
        }
        let mut run = crate::gatehook::run_gate(dir, g, into).unwrap_or_else(|e| NewGateRun {
            gate_id: g.id.clone(),
            event: g.event.clone(),
            branch: into.to_string(),
            sha: String::new(),
            exit_code: None,
            outcome: "error".into(),
            blocked: false,
            duration_ms: 0,
            output: e,
            source: String::new(),
            at: crate::store::now(),
        });
        run.source = "worktree".into();
        run.blocked = run.outcome != "pass" && g.blocking;
        blocked |= run.blocked;
        let chars: Vec<char> = run.output.chars().collect();
        checks.push(GateCheck {
            name: g.name.clone(),
            event: g.event.clone(),
            outcome: run.outcome.clone(),
            blocking: g.blocking,
            output: chars[chars.len().saturating_sub(1_000)..].iter().collect(),
        });
        runs.push(run);
    }
    (checks, runs, blocked)
}

/// Back on its own branch after a trial merge; what the gates wrote to tracked files there is dropped.
fn restore(wt: &Worktree) {
    let _ = git(&wt.path, &["merge", "--abort"], QUICK);
    let _ = git(&wt.path, &["checkout", "--quiet", "-f", &wt.branch], SLOW);
}

/// Merge the worktree's branch into `into` (when `None`, the branch checked out where it was made). The worktree must be
/// clean. When the branch is ahead of `into` the result is `into` fast-forwarded to it; otherwise a merge commit, made in
/// the worktree first (a conflict stays there and is reported, never left in the person's checkout). `gates` (the
/// project's) run on that result in the worktree, and a failing blocking one refuses the merge. Only then is the checkout
/// of `into`, which must have no uncommitted changes to tracked files, fast-forwarded to the result.
pub fn merge(wt: &Worktree, into: Option<&str>, gates: &[Gate]) -> Result<MergeReport, String> {
    let lock = repo_lock(&wt.repo);
    let _held = hold(&lock);
    checked(wt)?;
    let into = match into.map(str::trim).filter(|b| !b.is_empty()) {
        Some(b) => {
            if b.starts_with('-') || !ok(&wt.repo, &["check-ref-format", "--branch", b])? {
                return Err(format!("{b} is not a branch name"));
            }
            b.to_string()
        }
        None => current_branch(&wt.repo)?,
    };
    if into == wt.branch {
        return Err(format!("{} cannot be merged into itself", wt.branch));
    }
    let left = uncommitted(&wt.path)?;
    if !left.is_empty() {
        return Err(format!(
            "{} has uncommitted changes in {}: commit or discard them first",
            wt.branch,
            names(&left)
        ));
    }
    let target = entries(&wt.repo)?
        .into_iter()
        .find(|e| e.branch.as_deref() == Some(into.as_str()) && !e.prunable)
        .map(|e| e.path)
        .ok_or_else(|| {
            format!(
                "{into} is not checked out; check it out in the project folder to merge into it"
            )
        })?;
    let mut report = MergeReport {
        outcome: String::new(),
        into: into.clone(),
        sha: None,
        conflicts: vec![],
        gates: vec![],
        runs: vec![],
    };
    let into_sha = sha_of(&target, "HEAD")?;
    let tip = sha_of(&wt.path, "HEAD")?;
    if is_ancestor(&wt.path, &tip, &into_sha)? {
        report.outcome = "up_to_date".into();
        report.sha = Some(into_sha);
        return Ok(report);
    }
    let dirty = changed(&target, false)?;
    if !dirty.is_empty() {
        return Err(format!(
            "{into} has uncommitted changes in {} ({}): commit or stash them before merging",
            names(&dirty),
            target.display()
        ));
    }
    let fast = is_ancestor(&wt.path, &into_sha, &tip)?;
    let result = if fast {
        tip.clone()
    } else {
        // The merge commit as `git merge --no-ff` in the person's checkout would make it, made here first.
        run(
            &wt.path,
            &["checkout", "--quiet", "--detach", &into_sha],
            SLOW,
        )?;
        let message = format!("Merge branch '{}' into {into}", wt.branch);
        let who = stand_in(&wt.path);
        let args: Vec<&str> = who
            .iter()
            .map(String::as_str)
            .chain(["merge", "--no-ff", "--no-edit", "-m", &message, &wt.branch])
            .collect();
        let out = git(&wt.path, &args, SLOW)?;
        if !out.success() {
            let conflicts = git(
                &wt.path,
                &["diff", "--name-only", "-z", "--diff-filter=U"],
                QUICK,
            )
            .map(|o| nul_fields(&o.stdout))
            .unwrap_or_default();
            restore(wt);
            if conflicts.is_empty() {
                return Err(format!("git merge failed: {}", said(&out)));
            }
            report.outcome = "conflict".into();
            report.conflicts = conflicts;
            return Ok(report);
        }
        match sha_of(&wt.path, "HEAD") {
            Ok(sha) => sha,
            Err(e) => {
                restore(wt);
                return Err(e);
            }
        }
    };
    let (checks, runs, blocked) = run_gates(&wt.path, gates, &into);
    report.gates = checks;
    report.runs = runs;
    if blocked {
        if !fast {
            restore(wt);
        }
        report.outcome = "gate_failed".into();
        return Ok(report);
    }
    let out = git(&target, &["merge", "--ff-only", "--quiet", &result], SLOW);
    if !fast {
        restore(wt);
    }
    let out = out?;
    if !out.success() {
        return Err(format!("Could not move {into}: {}", said(&out)));
    }
    report.outcome = if fast { "fast_forward" } else { "merge_commit" }.into();
    report.sha = Some(result);
    Ok(report)
}

/// Remove the worktree and its branch: only when it is clean and its branch is merged into the branch checked out where
/// it was made. Otherwise the error names what is left.
pub fn remove(wt: &Worktree) -> Result<(), String> {
    let lock = repo_lock(&wt.repo);
    let _held = hold(&lock);
    checked(wt)?;
    let left = uncommitted(&wt.path)?;
    if !left.is_empty() {
        return Err(format!(
            "{} has uncommitted changes in {}; it was not removed",
            wt.branch,
            names(&left)
        ));
    }
    let into = current_branch(&wt.repo)?;
    let pending = run(
        &wt.repo,
        &[
            "log",
            "--format=%s",
            "-n",
            "6",
            &format!("{into}..{}", wt.branch),
        ],
        QUICK,
    )?;
    if !pending.is_empty() {
        let subjects: Vec<String> = pending.lines().map(String::from).collect();
        return Err(format!(
            "Commits on {} are not merged into {into}: {}; it was not removed",
            wt.branch,
            names(&subjects)
        ));
    }
    drop_worktree(wt, false)
}

/// What [`finish`] did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Finished {
    /// The folder and its `seq/<id>` branch are gone.
    pub removed: bool,
    /// Why they are still there: what is uncommitted, or the commits not merged yet. `None` once removed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub left: Option<String>,
}

/// Wrap up a worktree whose work was merged or whose thread ended: remove it and its
/// branch when it is clean and its branch is merged ([`remove`]), so merged and finished worktrees do not pile up on disk.
/// Anything else stays exactly as it is, never forced, and `left` says why, for the person and the lead to see.
pub fn finish(wt: &Worktree) -> Finished {
    match remove(wt) {
        Ok(()) => Finished {
            removed: true,
            left: None,
        },
        Err(why) => Finished {
            removed: false,
            left: Some(why),
        },
    }
}

/// Remove the worktree and delete its branch whatever it holds; with uncommitted changes only when `force` (the
/// person's choice, never the model's).
pub fn discard(wt: &Worktree, force: bool) -> Result<(), String> {
    let lock = repo_lock(&wt.repo);
    let _held = hold(&lock);
    checked(wt)?;
    if !force {
        let left = uncommitted(&wt.path)?;
        if !left.is_empty() {
            return Err(format!(
                "{} has uncommitted changes in {}; only the person can discard them",
                wt.branch,
                names(&left)
            ));
        }
    }
    drop_worktree(wt, force)
}

fn drop_worktree(wt: &Worktree, force: bool) -> Result<(), String> {
    let path = wt.path.to_string_lossy().into_owned();
    let mut args = vec!["worktree", "remove"];
    if force {
        args.push("--force");
    }
    args.push(&path);
    run(&wt.repo, &args, SLOW)?;
    run(&wt.repo, &["branch", "-D", "--quiet", &wt.branch], QUICK)?;
    if let Some(parent) = wt.path.parent() {
        // Only an empty folder goes.
        let _ = std::fs::remove_dir(parent);
    }
    Ok(())
}

/// What [`ship`] did (#1237).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Shipped {
    /// The branch pushed to `origin`: the thread's own.
    pub branch: String,
    /// The commit made of what was left uncommitted; `None` when everything was committed already.
    pub sha: Option<String>,
    /// The pull request `gh` opened.
    pub pr: Option<String>,
    /// One plain line for the person.
    pub message: String,
}

/// Ship a thread (#1237): commit what is uncommitted with `message`, push the thread's own branch to `origin` (never
/// forced, never another branch), then `gh pr create --fill` when `gh` is on `path` and `gh auth status` passes.
/// Without `gh`, or signed out, the branch is pushed and no pull request is opened. `gh` handles its own sign-in.
/// `gh_off` lists the hosts switched off in Settings, Source control: for an `origin` on one of them, gh is not run.
pub fn ship(
    wt: &Worktree,
    message: &str,
    path: &std::ffi::OsStr,
    gh_off: &[String],
    written: Option<&Written>,
) -> Result<Shipped, String> {
    let sha = if uncommitted(&wt.path)?.is_empty() {
        None
    } else {
        // A model's message when Settings, Source control asked for one and it answered; else the caller's.
        let own = written.map(Written::message);
        commit(wt, own.as_deref().unwrap_or(message))?
    };
    {
        let lock = repo_lock(&wt.repo);
        let _held = hold(&lock);
        checked(wt)?;
        // No `+`, no `--force`: a branch that moved on the remote is refused.
        let spec = format!("refs/heads/{0}:refs/heads/{0}", wt.branch);
        let out = git(
            &wt.path,
            &[
                "push",
                "--porcelain",
                "--no-follow-tags",
                "-u",
                "origin",
                &spec,
            ],
            SLOW,
        )?;
        if !out.success() {
            return Err(format!("git push failed: {}", said(&out)));
        }
    }
    let b = &wt.branch;
    let shipped = |pr: Option<String>, message: String| Shipped {
        branch: b.clone(),
        sha: sha.clone(),
        pr,
        message,
    };
    // From here the branch is pushed: a gh that fails or cannot start is "pushed, no PR", never a failed ship.
    let no_pr = |why: String| Ok(shipped(None, format!("Pushed {b}, no PR ({why}).")));
    if let Some(why) = gh_off_for(&wt.path, gh_off) {
        return no_pr(why);
    }
    let Some(bin) = gh_bin(path) else {
        return no_pr("gh is not installed".into());
    };
    match gh_at(&bin, &wt.path, path, &["auth", "status"]) {
        Err(e) => return no_pr(e),
        Ok(out) if out.success() => {}
        Ok(_) => return no_pr("gh is not signed in".into()),
    }
    // The written title and body when there are some, else gh's own fill from the commits.
    let create: Vec<&str> = match written {
        Some(w) => vec![
            "pr", "create", "--title", &w.subject, "--body", &w.body, "--head", b,
        ],
        None => vec!["pr", "create", "--fill", "--head", b],
    };
    let out = match gh_at(&bin, &wt.path, path, &create) {
        Ok(out) => out,
        Err(e) => return no_pr(e),
    };
    let url = String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(str::trim)
        .rfind(|l| l.starts_with("https://"))
        .map(String::from);
    match url {
        Some(url) if out.success() => Ok(shipped(
            Some(url.clone()),
            format!("Pushed {b} and opened {url}"),
        )),
        _ => no_pr(format!("gh could not open a pull request: {}", said(&out))),
    }
}

/// What the writer reads to describe a ship (`writing::prompt`'s change): the uncommitted work as a stat, the new files
/// and the diff of what is tracked; when nothing is uncommitted, the subjects and bodies of the branch's last commits.
/// Capped by the prompt, not here.
pub fn writing_context(wt: &Worktree) -> Result<String, String> {
    let mut text = String::new();
    if !uncommitted(&wt.path)?.is_empty() {
        let stat = git(&wt.path, &["diff", "HEAD", "--stat"], SLOW)?;
        text.push_str(String::from_utf8_lossy(&stat.stdout).trim());
        let new = git(
            &wt.path,
            &["ls-files", "--others", "--exclude-standard"],
            SLOW,
        )?;
        let new = String::from_utf8_lossy(&new.stdout);
        if !new.trim().is_empty() {
            text.push_str("\n\nNew files:\n");
            text.push_str(new.trim());
        }
        let diff = git(&wt.path, &["diff", "HEAD"], SLOW)?;
        text.push_str("\n\n");
        text.push_str(String::from_utf8_lossy(&diff.stdout).trim());
    } else {
        let log = git(&wt.path, &["log", "-n", "20", "--format=%s%n%b%n---"], SLOW)?;
        text.push_str("Commits on the branch, newest first:\n");
        text.push_str(String::from_utf8_lossy(&log.stdout).trim());
    }
    // What "Repository conventions" follows: how this repository's recent commits read (none on a new repository).
    if let Ok(recent) = git(&wt.path, &["log", "-n", "10", "--format=%s"], SLOW) {
        let recent = String::from_utf8_lossy(&recent.stdout);
        if !recent.trim().is_empty() {
            text.push_str("\n\nRecent commit subjects in this repository:\n");
            text.push_str(recent.trim());
        }
    }
    Ok(text)
}

/// The host `repo`'s `origin` is configured with (`https://host/o/r`, `ssh://git@host:22/o/r`, `git@host:o/r`),
/// lowercased; `None` for a local path or no `origin`. The raw setting, so an `insteadOf` rewrite does not change it.
pub fn origin_host(repo: &Path) -> Option<String> {
    let out = git(repo, &["config", "--get", "remote.origin.url"], QUICK).ok()?;
    if !out.success() {
        return None;
    }
    url_host(String::from_utf8_lossy(&out.stdout).trim())
}

/// The host a git remote URL names, lowercased, without user or port; `None` for a local path.
pub fn url_host(url: &str) -> Option<String> {
    let rest = match url.split_once("://") {
        Some((scheme, rest)) if scheme != "file" => rest,
        Some(_) => return None,
        // scp-like `user@host:path`; a bare path or a Windows drive (`C:\r`) has no host.
        None => match url.split_once(':') {
            Some((h, _)) if h.len() > 1 && !h.contains('/') && !h.contains('\\') => h,
            _ => return None,
        },
    };
    let auth = rest.split(['/', '?', '#']).next()?;
    let host = auth.rsplit('@').next()?;
    let host = host.split(':').next()?.to_ascii_lowercase();
    (!host.is_empty()).then_some(host)
}

/// Why gh work in `repo` is refused: its `origin` host is switched off in Settings, Source control (T3 Code's
/// per-host on/off). `None` when it may run.
fn gh_off_for(repo: &Path, gh_off: &[String]) -> Option<String> {
    // No host turned off: the answer is none, without starting `git` for the origin.
    if gh_off.is_empty() {
        return None;
    }
    let host = origin_host(repo)?;
    gh_off
        .iter()
        .any(|h| h.eq_ignore_ascii_case(&host))
        .then(|| format!("GitHub is off for {host} in Settings, Source control"))
}

/// `gh` resolved on `path`: the CLI handles its own sign-in; a token never passes through us.
fn gh_bin(path: &std::ffi::OsStr) -> Option<PathBuf> {
    let names: &[&str] = if cfg!(windows) {
        &["gh.exe", "gh.cmd"]
    } else {
        &["gh"]
    };
    std::env::split_paths(path)
        .filter(|d| !d.as_os_str().is_empty())
        .flat_map(|d| names.iter().map(move |n| d.join(n)))
        .find(|p| p.is_file())
}

/// One `gh` call in `dir`, prompts off, bounded like a merge.
/// Where Nova's own gh runs get a github.com token from when the person signed in with the Nova GitHub App
/// (`seq_shell::github_app::token`, which keeps it in the OS credential store only). `None`: gh uses its own login.
type AppTokenSource = std::sync::Arc<dyn Fn() -> Option<String> + Send + Sync>;
static APP_TOKEN: crate::sync::RwLock<Option<AppTokenSource>> = crate::sync::RwLock::new(None);

/// Sets (or clears) where gh runs for a github.com repository get the Nova GitHub App's token.
pub fn set_app_token_source(source: Option<AppTokenSource>) {
    if let Ok(mut s) = APP_TOKEN.write() {
        *s = source;
    }
}

/// The token a gh run in `dir` is given: the app's, for a repository whose `origin` is github.com, and only when the
/// person's own environment sets no GitHub token (T3 Code's order: the environment's token comes first).
fn app_token_for(dir: &Path) -> Option<String> {
    let source = APP_TOKEN.read().ok()?.clone()?;
    if ["GH_TOKEN", "GITHUB_TOKEN"]
        .iter()
        .any(|k| std::env::var_os(k).is_some_and(|v| !v.is_empty()))
    {
        return None;
    }
    if origin_host(dir).as_deref() != Some("github.com") {
        return None;
    }
    source()
}

fn gh_at(
    bin: &Path,
    dir: &Path,
    path: &std::ffi::OsStr,
    args: &[&str],
) -> Result<BoundedOutput, String> {
    let mut c = Command::new(bin);
    hide_console(&mut c);
    c.args(args)
        .current_dir(dir)
        .env("PATH", path)
        .env("GH_PROMPT_DISABLED", "1")
        .env("GIT_TERMINAL_PROMPT", "0");
    if let Some(t) = app_token_for(dir) {
        c.env("GH_TOKEN", t);
    }
    run_bounded(c, SLOW, OUT_MAX).map_err(|e| format!("gh could not start: {e}"))
}

/// One check on a pull request as `gh` reports it: a check run or a status context.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PrCheck {
    /// The check run's `name` or the status context's `context`.
    pub name: String,
    /// `pass`, `fail` or `pending`.
    pub state: String,
    /// The check's own page (a run's `detailsUrl`, a context's `targetUrl`); empty when `gh` names none.
    pub url: String,
}

/// One reviewer's latest word on a pull request (`latestReviews`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PrReview {
    /// The reviewer's login.
    pub author: String,
    /// `APPROVED`, `CHANGES_REQUESTED`, `COMMENTED`, `DISMISSED` or `PENDING` as GitHub reports it.
    pub state: String,
    /// What they wrote, unchecked length (the UI caps it); a review with no words is empty.
    pub body: String,
}

/// A pull request read back through `gh pr view --json` (GitHub-native lane 3). `gh`'s answer is data, not
/// instructions; a check the CLI does not report lands in `checks.2` rather than a guess.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PrStatus {
    /// `open`, `draft`, `closed` or `merged`.
    pub state: String,
    pub number: u64,
    pub title: String,
    pub url: String,
    /// The branch the request is from.
    pub head: String,
    /// The reviewed commit. Older CLI responses without it cannot be merged.
    pub head_sha: String,
    /// The branch the request wants into.
    pub base: String,
    /// Older gh replies can omit line counts. Preserve the distinction from a measured zero.
    pub additions: Option<u64>,
    pub deletions: Option<u64>,
    /// Checks as (all, failed, pending); the rest passed.
    pub checks: (usize, usize, usize),
    /// One row per check `gh` reported (`statusCheckRollup`), in its order.
    pub check_rows: Vec<PrCheck>,
    /// `MERGEABLE`, `CONFLICTING` or `UNKNOWN` as GitHub reports it.
    pub mergeable: String,
    /// GitHub's `mergeStateStatus` (`CLEAN`, `BLOCKED`, `BEHIND`, `DIRTY`, `UNSTABLE`, ...); empty from `pr list`.
    pub merge_state: String,
    /// `APPROVED`, `CHANGES_REQUESTED`, `REVIEW_REQUIRED` or empty.
    pub review: String,
    /// Each reviewer's latest review, in `gh`'s order.
    pub reviews: Vec<PrReview>,
    /// When the request opened, ISO 8601 as GitHub wrote it.
    pub created_at: String,
    /// The request's body, unchecked length (the UI caps it).
    pub body: String,
    /// Who opened it.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub author: String,
    /// The head belongs to a fork or gh did not establish that it belongs to the base repository.
    pub cross_repo: bool,
    /// The repository its branch is in, `owner/name`; empty when gh names none.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub head_repo: String,
    /// When it last changed, ISO 8601 (`pr list` only; empty from `pr view`).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub updated_at: String,
}

/// Read one pull request's state: `gh pr view <url>` when `url` is known, else the PR `repo`'s checked-out branch is
/// for. Errors in plain words; `gh is not signed in` means the person's `gh` is signed out, nothing for us to fix.
pub fn pr_status(
    repo: &Path,
    url: Option<&str>,
    path: &std::ffi::OsStr,
    gh_off: &[String],
) -> Result<PrStatus, String> {
    if let Some(why) = gh_off_for(repo, gh_off) {
        return Err(why);
    }
    let Some(bin) = gh_bin(path) else {
        return Err("gh is not installed".into());
    };
    match gh_at(&bin, repo, path, &["auth", "status"])? {
        out if out.success() => {}
        _ => return Err("gh is not signed in".into()),
    }
    const FIELDS: &str = "number,title,url,state,isDraft,mergeable,mergeStateStatus,additions,deletions,createdAt,author,headRefName,headRefOid,baseRefName,reviewDecision,latestReviews,statusCheckRollup,body,isCrossRepository,headRepository,headRepositoryOwner";
    let mut args = vec!["pr", "view"];
    if let Some(u) = url {
        args.push(u);
    }
    args.extend(["--json", FIELDS]);
    let out = gh_at(&bin, repo, path, &args)?;
    if !out.success() {
        let why = said(&out);
        return Err(if why.contains("no pull") {
            "no pull request".into()
        } else {
            format!("gh could not read the pull request: {why}")
        });
    }
    let v: serde_json::Value =
        crate::json_from_slice(&out.stdout).map_err(|e| format!("gh answered unreadably: {e}"))?;
    Ok(pr_of_json(&v))
}

/// The open pull requests of the repository `repo` is in (`gh pr list`), newest first, at most 50: what a station
/// across the person's projects lists. Errors in plain words, as `pr_status` says them.
pub fn pr_list(
    repo: &Path,
    path: &std::ffi::OsStr,
    gh_off: &[String],
) -> Result<Vec<PrStatus>, String> {
    pr_list_signed(repo, path, gh_off, |bin| gh_signed_in(bin, repo, path))
}

/// [`pr_list`] with `signed_in` saying whether `gh auth status` passes for the `gh` found on `path`: a caller that lists
/// often can keep that answer instead of starting `gh` for it on every list.
pub fn pr_list_signed(
    repo: &Path,
    path: &std::ffi::OsStr,
    gh_off: &[String],
    signed_in: impl FnOnce(&Path) -> Result<bool, String>,
) -> Result<Vec<PrStatus>, String> {
    if let Some(why) = gh_off_for(repo, gh_off) {
        return Err(why);
    }
    let Some(bin) = gh_bin(path) else {
        return Err("gh is not installed".into());
    };
    if !signed_in(&bin)? {
        return Err("gh is not signed in".into());
    }
    const FIELDS: &str = "number,title,url,state,isDraft,mergeable,additions,deletions,createdAt,updatedAt,author,headRefName,baseRefName,reviewDecision,latestReviews,statusCheckRollup,isCrossRepository,headRepository,headRepositoryOwner";
    let out = gh_at(
        &bin,
        repo,
        path,
        &[
            "pr", "list", "--state", "open", "--limit", "50", "--json", FIELDS,
        ],
    )?;
    if !out.success() {
        return Err(format!("gh could not list pull requests: {}", said(&out)));
    }
    let v: serde_json::Value =
        crate::json_from_slice(&out.stdout).map_err(|e| format!("gh answered unreadably: {e}"))?;
    Ok(v.as_array()
        .map(|rows| rows.iter().map(pr_of_json).collect())
        .unwrap_or_default())
}

/// Whether `gh auth status` passes for `bin` run in `dir`: gh's own status command, never its token.
pub fn gh_signed_in(bin: &Path, dir: &Path, path: &std::ffi::OsStr) -> Result<bool, String> {
    Ok(gh_at(bin, dir, path, &["auth", "status"])?.success())
}

/// One pull request from `gh`'s `--json` answer (`pr view` or a `pr list` row).
fn pr_of_json(v: &serde_json::Value) -> PrStatus {
    let str_at = |k: &str| v[k].as_str().unwrap_or_default().to_string();
    let state = if v["isDraft"].as_bool().unwrap_or(false) && v["state"] == "OPEN" {
        "draft"
    } else {
        match v["state"].as_str().unwrap_or_default() {
            "MERGED" => "merged",
            "CLOSED" => "closed",
            _ => "open",
        }
    };
    let mut checks = (0usize, 0usize, 0usize);
    let mut check_rows = vec![];
    if let Some(rows) = v["statusCheckRollup"].as_array() {
        checks.0 = rows.len();
        for c in rows {
            let state = check_state(c);
            match state {
                "fail" => checks.1 += 1,
                "pending" => checks.2 += 1,
                _ => {}
            }
            let name = c["name"]
                .as_str()
                .or_else(|| c["context"].as_str())
                .unwrap_or_default();
            let url = c["detailsUrl"]
                .as_str()
                .or_else(|| c["targetUrl"].as_str())
                .unwrap_or_default();
            check_rows.push(PrCheck {
                name: name.into(),
                state: state.into(),
                url: url.into(),
            });
        }
    }
    let reviews = v["latestReviews"]
        .as_array()
        .map(|rows| {
            rows.iter()
                .map(|r| PrReview {
                    author: r["author"]["login"].as_str().unwrap_or_default().into(),
                    state: r["state"].as_str().unwrap_or_default().into(),
                    body: r["body"].as_str().unwrap_or_default().into(),
                })
                .collect()
        })
        .unwrap_or_default();
    let url = str_at("url");
    let owner = v["headRepositoryOwner"]["login"]
        .as_str()
        .unwrap_or_default();
    let name = v["headRepository"]["name"].as_str().unwrap_or_default();
    // An absent fork flag cannot establish ownership, even on a same-named branch.
    let same_repo = v["isCrossRepository"].as_bool() == Some(false)
        && pr_url_parts(&url).is_some_and(|(_, base_owner, base_name, _)| {
            owner.eq_ignore_ascii_case(base_owner) && name.eq_ignore_ascii_case(base_name)
        });
    PrStatus {
        state: state.into(),
        number: v["number"].as_u64().unwrap_or_default(),
        title: str_at("title"),
        url,
        head: str_at("headRefName"),
        head_sha: str_at("headRefOid"),
        base: str_at("baseRefName"),
        additions: v["additions"].as_u64(),
        deletions: v["deletions"].as_u64(),
        checks,
        check_rows,
        mergeable: str_at("mergeable"),
        merge_state: str_at("mergeStateStatus"),
        review: str_at("reviewDecision"),
        reviews,
        created_at: str_at("createdAt"),
        body: str_at("body"),
        author: v["author"]["login"].as_str().unwrap_or_default().into(),
        updated_at: str_at("updatedAt"),
        cross_repo: !same_repo,
        head_repo: if owner.is_empty() || name.is_empty() {
            String::new()
        } else {
            format!("{owner}/{name}")
        },
    }
}

/// The one word a pull request's panel draws for whether it can merge now ([`PrStatus::mergeability`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Mergeability {
    Merged,
    Closed,
    Draft,
    Conflicts,
    ChecksFailing,
    /// A check is still running, or GitHub has not worked out whether it can merge.
    Waiting,
    /// A review is required or asked for changes, or branch protection holds it (`BLOCKED`, `BEHIND`).
    Blocked,
    Ready,
}

impl PrStatus {
    /// Whether it can merge now, the first that holds: merged, closed, draft, conflicts, a failed check, something
    /// still pending, a review or branch protection in the way, else ready.
    pub fn mergeability(&self) -> Mergeability {
        match self.state.as_str() {
            "merged" => Mergeability::Merged,
            "closed" => Mergeability::Closed,
            "draft" => Mergeability::Draft,
            _ if self.mergeable == "CONFLICTING" => Mergeability::Conflicts,
            _ if self.checks.1 > 0 => Mergeability::ChecksFailing,
            _ if self.checks.2 > 0 || self.mergeable != "MERGEABLE" => Mergeability::Waiting,
            _ if matches!(
                self.review.as_str(),
                "CHANGES_REQUESTED" | "REVIEW_REQUIRED"
            ) || matches!(self.merge_state.as_str(), "BLOCKED" | "BEHIND") =>
            {
                Mergeability::Blocked
            }
            _ => Mergeability::Ready,
        }
    }
}

/// How a hosted pull request is merged: `gh pr merge --merge`, `--squash` or `--rebase`. There is no default: a method
/// is the one the repository allows, never a guess.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MergeMethod {
    Merge,
    Squash,
    Rebase,
}

impl MergeMethod {
    fn flag(self) -> &'static str {
        match self {
            MergeMethod::Merge => "--merge",
            MergeMethod::Squash => "--squash",
            MergeMethod::Rebase => "--rebase",
        }
    }
}

/// The first GitHub pull request link in a reply that belongs to this checkout's origin.
pub fn linked_pr(repo: &Path, reply: &str) -> Option<(String, u64)> {
    let out = git(repo, &["config", "--get", "remote.origin.url"], QUICK).ok()?;
    let raw = std::str::from_utf8(&out.stdout).ok()?.trim();
    if !out.success() || url_host(raw).as_deref() != Some("github.com") {
        return None;
    }
    let origin = crate::memlayers::git_remote_identity(raw)?;
    reply.split_whitespace().find_map(|word| {
        let link = word
            .rsplit_once("](")
            .map_or(word, |(_, url)| url)
            .trim_matches([
                '<', '>', '(', ')', '[', ']', '`', '*', '"', ',', '.', '!', ';',
            ]);
        let (host, owner, name, n) = pr_url_parts(link)?;
        let full = format!("{host}/{owner}/{name}");
        (n > 0 && full.eq_ignore_ascii_case(&origin))
            .then(|| (format!("https://{full}/pull/{n}"), n))
    })
}

/// A pull request's page, `https://<host>/<owner>/<name>/pull/<number>`, as `(host, owner, name, number)`.
pub fn pr_url_parts(url: &str) -> Option<(&str, &str, &str, u64)> {
    let rest = url.strip_prefix("https://")?;
    let mut parts = rest.split('/');
    let (host, owner, name, pull, number) = (
        parts.next()?,
        parts.next()?,
        parts.next()?,
        parts.next()?,
        parts.next()?,
    );
    let number = number.split(['?', '#']).next()?.parse().ok()?;
    let plain = |s: &str| {
        !s.is_empty()
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    };
    (pull == "pull" && plain(host) && plain(owner) && plain(name))
        .then_some((host, owner, name, number))
}

/// One comment on a pull request: in a review thread, or a review's own words.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PrComment {
    /// GitHub's id for it, the same on every read: what a watch remembers it sent.
    pub id: String,
    pub author: String,
    pub body: String,
    pub url: String,
    /// A review's `CHANGES_REQUESTED` or `COMMENTED`; empty for a comment in a thread.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub state: String,
    /// The author's tie to the repository as GitHub says it: `OWNER`, `MEMBER`, `COLLABORATOR`, `CONTRIBUTOR`, `NONE`...
    /// What the panel shows; never what a watch trusts ([`pr_can_push`] is).
    pub association: String,
    /// Who last edited it, when that is someone other than its author; empty when nobody else did.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub edited_by: String,
    /// Written by an app (GitHub's `Bot`), not a person.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub bot: bool,
}

impl PrComment {
    /// Its words are its author's own: a person's (not an app's, nor a deleted account's, `ghost`), and edited by nobody
    /// else. Only such a comment can be traced, by its author's permission ([`pr_can_push`]), to someone who can push.
    pub fn own_words(&self) -> bool {
        !self.bot && !self.author.is_empty() && self.author != "ghost" && self.edited_by.is_empty()
    }
}

/// One unresolved review thread: where it points and what was said, oldest first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PrThread {
    pub path: String,
    /// The line it is on now; `None` once the code it pointed at changed (`outdated`).
    pub line: Option<u64>,
    pub outdated: bool,
    pub comments: Vec<PrComment>,
}

/// What a pull request's panel reads beyond `gh pr view`: its unresolved review threads, reviews with words, who took
/// part, and how its repository merges it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Default)]
pub struct PrDetail {
    pub threads: Vec<PrThread>,
    pub reviews: Vec<PrComment>,
    pub participants: Vec<String>,
    /// The person's default merge method on the repository when it allows it, else the first it allows; `None` when
    /// GitHub reported none allowed or no settings at all (fail closed: nothing is merged on a guess).
    pub method: Option<MergeMethod>,
    /// Every method the repository allows, exactly as GitHub reported them (merge, squash, rebase order).
    pub methods: Vec<MergeMethod>,
    /// The repository deletes a branch once its request merges.
    pub delete_branch: bool,
    /// GitHub reports a merge queue entry or an auto-merge request for it.
    pub queued: bool,
    /// Its base branch requires a merge queue (`isMergeQueueEnabled`): gh then refuses `--delete-branch`.
    pub merge_queue: bool,
}

// One line per query so a Windows gh shim can forward it.
const DETAIL_QUERY: &str = "query($owner:String!,$name:String!,$number:Int!){repository(owner:$owner,name:$name){mergeCommitAllowed squashMergeAllowed rebaseMergeAllowed deleteBranchOnMerge viewerDefaultMergeMethod pullRequest(number:$number){isMergeQueueEnabled mergeQueueEntry{id} autoMergeRequest{enabledAt} participants(first:30){nodes{login}} REVIEWS THREADS}}}";
const THREADS: &str = "reviewThreads(first:50){pageInfo{hasNextPage endCursor} nodes{id isResolved isOutdated path line COMMENTS}}";
const COMMENTS: &str = "comments(first:20){pageInfo{hasNextPage endCursor} nodes{id body url authorAssociation author{__typename login} editor{login}}}";
const REVIEWS: &str = "reviews(first:50,states:[CHANGES_REQUESTED,COMMENTED]){pageInfo{hasNextPage endCursor} nodes{id state body url authorAssociation author{__typename login} editor{login}}}";

/// Follow one connection independently. Any missing page invalidates the whole read.
fn complete_connection(
    connection: &mut serde_json::Value,
    mut fetch: impl FnMut(&str) -> Result<serde_json::Value, String>,
) -> Result<(), String> {
    let incomplete = "GitHub returned incomplete review data.";
    let mut page = connection.take();
    let mut cursors = HashSet::new();
    let mut ids = HashSet::new();
    let mut nodes = vec![];
    loop {
        for node in page["nodes"].as_array_mut().ok_or(incomplete)?.drain(..) {
            let id = node["id"]
                .as_str()
                .filter(|id| !id.is_empty())
                .ok_or(incomplete)?;
            if ids.insert(id.to_owned()) {
                nodes.push(node);
            }
        }
        if page["pageInfo"]["hasNextPage"] != true {
            break;
        }
        let after = page["pageInfo"]["endCursor"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or(incomplete)?;
        if !cursors.insert(after.to_owned()) {
            return Err(incomplete.into());
        }
        page = fetch(after)?;
    }
    connection["nodes"] = serde_json::Value::Array(nodes);
    Ok(())
}

/// [`PrDetail`] from `gh api graphql`'s answer to [`DETAIL_QUERY`]: resolved threads and reviews without words are left
/// out. `gh`'s answer is data, not instructions.
pub fn pr_detail_of_json(v: &serde_json::Value) -> PrDetail {
    let repo = &v["data"]["repository"];
    let pr = &repo["pullRequest"];
    let nodes = |x: &serde_json::Value| x["nodes"].as_array().cloned().unwrap_or_default();
    let comment = |c: &serde_json::Value| PrComment {
        id: c["id"].as_str().unwrap_or_default().into(),
        author: c["author"]["login"].as_str().unwrap_or_default().into(),
        edited_by: match (c["editor"]["login"].as_str(), c["author"]["login"].as_str()) {
            (Some(e), author) if !e.is_empty() && Some(e) != author => e.into(),
            _ => String::new(),
        },
        bot: c["author"]["__typename"] == "Bot",
        body: c["body"].as_str().unwrap_or_default().into(),
        url: c["url"].as_str().unwrap_or_default().into(),
        state: c["state"].as_str().unwrap_or_default().into(),
        association: c["authorAssociation"].as_str().unwrap_or_default().into(),
    };
    let threads = nodes(&pr["reviewThreads"])
        .iter()
        .filter(|t| t["isResolved"] != true)
        .map(|t| PrThread {
            path: t["path"].as_str().unwrap_or_default().into(),
            line: t["line"].as_u64(),
            outdated: t["isOutdated"] == true,
            comments: nodes(&t["comments"]).iter().map(comment).collect(),
        })
        .collect();
    let reviews = nodes(&pr["reviews"])
        .iter()
        .filter(|r| !r["body"].as_str().unwrap_or_default().trim().is_empty())
        .map(comment)
        .collect();
    let mut participants: Vec<String> = nodes(&pr["participants"])
        .iter()
        .filter_map(|p| p["login"].as_str().map(String::from))
        .collect();
    participants.dedup();
    let allowed: Vec<MergeMethod> = [
        ("mergeCommitAllowed", MergeMethod::Merge),
        ("squashMergeAllowed", MergeMethod::Squash),
        ("rebaseMergeAllowed", MergeMethod::Rebase),
    ]
    .into_iter()
    .filter(|(k, _)| repo[*k] == true)
    .map(|(_, m)| m)
    .collect();
    let preferred = match repo["viewerDefaultMergeMethod"].as_str() {
        Some("SQUASH") => Some(MergeMethod::Squash),
        Some("REBASE") => Some(MergeMethod::Rebase),
        Some("MERGE") => Some(MergeMethod::Merge),
        _ => None,
    };
    let method = preferred
        .filter(|m| allowed.contains(m))
        .or(allowed.first().copied());
    PrDetail {
        threads,
        reviews,
        participants,
        method,
        methods: allowed,
        delete_branch: repo["deleteBranchOnMerge"] == true,
        queued: pr["mergeQueueEntry"].is_object() || pr["autoMergeRequest"].is_object(),
        merge_queue: pr["isMergeQueueEnabled"] == true,
    }
}

/// Read the review threads, reviews and people of the pull request at `url` with paged `gh api graphql`
/// calls in `repo`. Errors in plain words, as `pr_status` says them.
pub fn pr_detail(
    repo: &Path,
    url: &str,
    path: &std::ffi::OsStr,
    gh_off: &[String],
) -> Result<PrDetail, String> {
    if let Some(why) = gh_off_for(repo, gh_off) {
        return Err(why);
    }
    let (host, owner, name, number) =
        pr_url_parts(url).ok_or("This pull request's link is not one gh can read.")?;
    let bin = gh_bin(path).ok_or("gh is not installed")?;
    let (owner, name, number) = (
        format!("owner={owner}"),
        format!("name={name}"),
        format!("number={number}"),
    );
    let read = |query: &str,
                thread: Option<&str>,
                after: Option<&str>|
     -> Result<serde_json::Value, String> {
        let query = format!("query={query}")
            .replace("REVIEWS", REVIEWS)
            .replace("THREADS", THREADS)
            .replace("COMMENTS", COMMENTS);
        let mut args = vec!["api", "graphql", "-f", &query];
        if host != "github.com" {
            args.extend(["--hostname", host]);
        }
        let id;
        if let Some(thread) = thread {
            id = format!("thread={thread}");
            args.extend(["-f", &id]);
        } else {
            args.extend(["-f", &owner, "-f", &name, "-F", &number]);
        }
        let cursor;
        if let Some(after) = after {
            cursor = format!("after={after}");
            args.extend(["-f", &cursor]);
        }
        let out = gh_at(&bin, repo, path, &args)?;
        if !out.success() {
            return Err(format!(
                "gh could not read the review comments: {}",
                said(&out)
            ));
        }
        let v: serde_json::Value = crate::json_from_slice(&out.stdout)
            .map_err(|e| format!("gh answered unreadably: {e}"))?;
        if !v["errors"].is_null() || v["data"].is_null() {
            return Err("gh could not read the review comments.".into());
        }
        Ok(v)
    };
    let mut v = read(DETAIL_QUERY, None, None)?;
    let pr = v
        .pointer_mut("/data/repository/pullRequest")
        .filter(|p| p.is_object())
        .ok_or("GitHub returned no request.")?;
    for (field, selection) in [("reviews", REVIEWS), ("reviewThreads", THREADS)] {
        let query = "query($owner:String!,$name:String!,$number:Int!,$after:String!){repository(owner:$owner,name:$name){pullRequest(number:$number){FIELD}}}"
            .replace("FIELD",&selection.replacen("(first:", "(after:$after,first:",1));
        complete_connection(&mut pr[field], |after| {
            Ok(read(&query, None, Some(after))?["data"]["repository"]["pullRequest"][field].take())
        })?;
    }
    let query = "query($thread:ID!,$after:String!){node(id:$thread){... on PullRequestReviewThread{FIELD}}}"
        .replace("FIELD",&COMMENTS.replace("(first:", "(after:$after,first:"));
    for thread in pr["reviewThreads"]["nodes"]
        .as_array_mut()
        .ok_or("Missing review threads.")?
    {
        if thread["isResolved"] == true {
            continue;
        }
        let id = thread["id"]
            .as_str()
            .ok_or("Missing thread id.")?
            .to_owned();
        complete_connection(&mut thread["comments"], |after| {
            Ok(read(&query, Some(&id), Some(after))?["data"]["node"]["comments"].take())
        })?;
    }
    Ok(pr_detail_of_json(&v))
}

/// Whether `login` can push to the repository of the pull request at `url`, as GitHub's collaborator permission says
/// (`gh api repos/<owner>/<name>/collaborators/<login>/permission`): write, maintain or admin. `Ok(false)` for less, for
/// someone who is not a collaborator (GitHub's 404) and for a login that is not a plain GitHub name; `Err` when GitHub
/// could not say.
pub fn pr_can_push(
    repo: &Path,
    url: &str,
    login: &str,
    path: &std::ffi::OsStr,
    gh_off: &[String],
) -> Result<bool, String> {
    if let Some(why) = gh_off_for(repo, gh_off) {
        return Err(why);
    }
    let (host, owner, name, _) =
        pr_url_parts(url).ok_or("This pull request's link is not one gh can read.")?;
    if login.is_empty()
        || !login
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    {
        return Ok(false);
    }
    let bin = gh_bin(path).ok_or("gh is not installed")?;
    let endpoint = format!("repos/{owner}/{name}/collaborators/{login}/permission");
    let mut args = vec!["api"];
    if host != "github.com" {
        args.extend(["--hostname", host]);
    }
    args.push(&endpoint);
    let out = gh_at(&bin, repo, path, &args)?;
    if !out.success() {
        let why = said(&out);
        return if why.contains("HTTP 404") {
            Ok(false)
        } else {
            Err(format!("gh could not check who can push: {why}"))
        };
    }
    let v: serde_json::Value =
        crate::json_from_slice(&out.stdout).map_err(|e| format!("gh answered unreadably: {e}"))?;
    match v["permission"].as_str() {
        Some("admin" | "maintain" | "write") => Ok(true),
        Some("read" | "triage" | "none") => Ok(false),
        _ => Err("GitHub did not report an effective permission.".into()),
    }
}

/// Merge the hosted request at `url` by `method`, only at `head`: `--match-head-commit` makes GitHub refuse a head
/// that moved since it was reviewed. `delete_branch` deletes the branch on GitHub only: `--repo` keeps gh away from
/// the local checkout. Whether to merge is the caller's (the engine's merge book, `seq_shell::pr_merge`); this only
/// asks GitHub. Errors in plain words.
pub fn pr_merge(
    repo: &Path,
    url: &str,
    head: &str,
    method: MergeMethod,
    delete_branch: bool,
    path: &std::ffi::OsStr,
    gh_off: &[String],
) -> Result<(), String> {
    let Some((host, owner, name, _)) = pr_url_parts(url) else {
        return Err("This pull request's link is not one gh can read.".into());
    };
    if head.len() != 40 || !head.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("Refresh the pull request before merging.".into());
    }
    if let Some(why) = gh_off_for(repo, gh_off) {
        return Err(why);
    }
    let bin = gh_bin(path).ok_or("gh is not installed")?;
    let mut args = vec![
        "pr",
        "merge",
        url,
        method.flag(),
        "--match-head-commit",
        head,
    ];
    let named = format!("{host}/{owner}/{name}");
    if delete_branch {
        args.extend(["--delete-branch", "--repo", &named]);
    }
    let out = gh_at(&bin, repo, path, &args)?;
    if out.success() {
        Ok(())
    } else {
        Err(format!("GitHub refused the merge: {}", said(&out)))
    }
}

/// Mark the draft pull request at `url` ready for review (`gh pr ready <url>`), run in `repo`. Errors in plain
/// words, as `pr_status` says them.
pub fn pr_ready(
    repo: &Path,
    url: &str,
    path: &std::ffi::OsStr,
    gh_off: &[String],
) -> Result<(), String> {
    if let Some(why) = gh_off_for(repo, gh_off) {
        return Err(why);
    }
    let Some(bin) = gh_bin(path) else {
        return Err("gh is not installed".into());
    };
    match gh_at(&bin, repo, path, &["auth", "status"])? {
        out if out.success() => {}
        _ => return Err("gh is not signed in".into()),
    }
    let out = gh_at(&bin, repo, path, &["pr", "ready", url])?;
    if out.success() {
        Ok(())
    } else {
        Err(format!("gh could not mark it ready: {}", said(&out)))
    }
}

/// How much of a check's log is kept: its end, where the failure is.
pub const CHECK_LOG_MAX: usize = 48 * 1024;

/// The GitHub Actions job a check's page names (`.../actions/runs/<run>/job/<job>`), if it is one.
pub fn check_job(url: &str) -> Option<&str> {
    let rest = url.split_once("/actions/runs/")?.1;
    let job = rest.split_once("/job/")?.1;
    let id = job.split(['?', '#', '/']).next()?;
    (!id.is_empty() && id.chars().all(|c| c.is_ascii_digit())).then_some(id)
}

/// A check's log as `gh` prints it, without each line's job, step and timestamp columns: the message only, the
/// step named once where it changes. The end is kept when it is longer than [`CHECK_LOG_MAX`].
pub fn check_log_text(raw: &str) -> String {
    let mut out = String::new();
    let mut step = "";
    for line in raw.lines() {
        let mut cols = line.splitn(3, '\t');
        let (a, b, c) = (cols.next(), cols.next(), cols.next());
        let (now, msg) = match (a, b, c) {
            (Some(_), Some(s), Some(m)) => (s, m),
            _ => (step, line),
        };
        // The message starts with an ISO timestamp and a space; a line without one is kept whole.
        let msg = msg.trim_start_matches('\u{feff}');
        let msg = match msg.split_once(' ') {
            Some((t, rest)) if t.len() >= 20 && t.ends_with('Z') && t.as_bytes()[4] == b'-' => rest,
            _ => msg,
        };
        if now != step {
            step = now;
            out.push_str(&format!("== {step}\n"));
        }
        out.push_str(msg.trim_end());
        out.push('\n');
    }
    if out.len() > CHECK_LOG_MAX {
        let mut cut = out.len() - CHECK_LOG_MAX;
        while !out.is_char_boundary(cut) {
            cut += 1;
        }
        let from = out[cut..].find('\n').map_or(cut, |i| cut + i + 1);
        out = out[from..].to_string();
    }
    out.trim_end().to_string()
}

/// The log of the check whose page is `url`, read with `gh run view --job <id> --log-failed` in `repo` (the failed
/// steps; the whole log when none failed). Errors in plain words: a check that is not a GitHub Actions job has no log
/// `gh` can read.
pub fn pr_check_log(
    repo: &Path,
    url: &str,
    path: &std::ffi::OsStr,
    gh_off: &[String],
) -> Result<String, String> {
    if let Some(why) = gh_off_for(repo, gh_off) {
        return Err(why);
    }
    let job = check_job(url).ok_or_else(|| {
        "This check does not run on GitHub Actions, so its log is on its own page.".to_string()
    })?;
    let Some(bin) = gh_bin(path) else {
        return Err("gh is not installed".into());
    };
    match gh_at(&bin, repo, path, &["auth", "status"])? {
        out if out.success() => {}
        _ => return Err("gh is not signed in".into()),
    }
    for which in ["--log-failed", "--log"] {
        let out = gh_at(&bin, repo, path, &["run", "view", "--job", job, which])?;
        if !out.success() {
            return Err(format!("gh could not read the log: {}", said(&out)));
        }
        let text = check_log_text(&String::from_utf8_lossy(&out.stdout));
        if !text.is_empty() {
            return Ok(text);
        }
    }
    Err("The log is empty: the check may still be starting.".into())
}

/// One rollup row's word: a check run answers `status`/`conclusion`, a status context answers `state`
/// (`SUCCESS`, `PENDING`, `FAILURE`, `ERROR`). Anything else is `pending`, never a guess.
fn check_state(c: &serde_json::Value) -> &'static str {
    let concl = c["conclusion"].as_str().unwrap_or_default();
    let stat = c["status"].as_str().unwrap_or_default();
    let ctx = c["state"].as_str().unwrap_or_default();
    if matches!(
        concl,
        "FAILURE" | "TIMED_OUT" | "CANCELLED" | "ACTION_REQUIRED" | "STARTUP_FAILURE"
    ) || matches!(ctx, "FAILURE" | "ERROR")
    {
        "fail"
    } else if !stat.is_empty() && stat != "COMPLETED" {
        "pending"
    } else if !ctx.is_empty() {
        if ctx == "SUCCESS" {
            "pass"
        } else {
            "pending"
        }
    } else if matches!(concl, "SUCCESS" | "SKIPPED" | "NEUTRAL") {
        "pass"
    } else {
        "pending"
    }
}

#[test]
fn pull_request_line_counts_keep_missing_distinct_from_zero() {
    use serde_json::json;
    let row = pr_of_json(&json!({"additions": 43, "deletions": 0}));
    let wire = json!(row);
    assert_eq!(wire["additions"], 43);
    assert_eq!(wire["deletions"], 0);
    let older = json!(pr_of_json(&json!({"deletions": -1})));
    assert!(older["additions"].is_null());
    assert!(older["deletions"].is_null());
}

/// One trusted build output. Capture immediately after a successful build for this revision and toolchain.
#[derive(Debug)]
pub struct WarmSeed {
    source: PathBuf,
    revision: String,
    digest: [u8; 32],
}

fn artifact_digest(path: &Path) -> std::io::Result<[u8; 32]> {
    use sha2::{Digest, Sha256};
    if !path.symlink_metadata()?.is_file() {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    let mut hash = Sha256::new();
    std::io::copy(&mut std::fs::File::open(path)?, &mut hash)?;
    Ok(hash.finalize().into())
}

impl WarmSeed {
    pub fn capture(source: &Path, revision: &str) -> Result<Self, String> {
        let digest = artifact_digest(source).map_err(|e| e.to_string())?;
        Ok(Self {
            source: real(source)?,
            revision: revision.into(),
            digest,
        })
    }

    #[cfg(target_os = "macos")]
    fn clone_into(&self, wt: &Worktree) -> bool {
        use std::{ffi::CString, os::unix::ffi::OsStrExt};
        let cache = wt.path.join(".nova-cache");
        let Some(name) = self.source.file_name() else {
            return false;
        };
        let dest = cache.join(name);
        let (Ok(src), Ok(dst)) = (
            CString::new(self.source.as_os_str().as_bytes()),
            CString::new(dest.as_os_str().as_bytes()),
        ) else {
            return false;
        };
        if std::fs::create_dir(&cache).is_err() {
            return false;
        }
        // SAFETY: both strings stay alive and NUL-terminated. clonefile creates exclusively or fails.
        if unsafe { libc::clonefile(src.as_ptr(), dst.as_ptr(), 0) } == 0 {
            if artifact_digest(&dest).ok() == Some(self.digest) {
                return true;
            }
            let _ = std::fs::remove_file(dest);
        }
        let _ = std::fs::remove_dir(cache);
        false
    }
}

/// Opt in to seeding an ignored cache. A miss leaves the ordinary Git checkout usable.
pub fn create_warm(
    data: &Path,
    repo: &Path,
    thread_id: &str,
    base: &str,
    seed: &WarmSeed,
) -> Result<(Worktree, bool), String> {
    let wt = create(data, repo, thread_id, Some(base))?;
    #[cfg(target_os = "macos")]
    let hit = matches!(seed.revision.len(), 40 | 64)
        && sha_of(&wt.path, "HEAD").ok().as_ref() == Some(&seed.revision)
        && ok(&wt.path, &["check-ignore", "-q", ".nova-cache/"]).unwrap_or(false)
        && uncommitted(&wt.path).is_ok_and(|v| v.is_empty())
        && seed.clone_into(&wt);
    #[cfg(not(target_os = "macos"))]
    let hit = {
        let _ = (&seed.source, &seed.revision, &seed.digest);
        false
    };
    Ok((wt, hit))
}

/// Verify the actual checkout after a remote preparation, including a pre-existing branch.
pub fn verify_revision(wt: &Worktree, revision: &str) -> bool {
    refuse_links(&wt.data, &wt.path).is_ok()
        && registration(wt).is_ok_and(|b| b == Some(Some(wt.branch.clone())))
        && sha_of(&wt.path, "HEAD").is_ok_and(|head| head == revision)
        && uncommitted(&wt.path).is_ok_and(|v| v.is_empty())
}
