//! "Bring my setup", the writing half (ticket 143): carry what [`super::scan`] previews into one workspace. Read-only on
//! the source, local only, no network and no model. Ported from the `feat/t143-bringsetup` branch with the fixes its
//! security review (`docs/factory/review/SECURITY_134_143.md`) required:
//!
//! - memory files and instructions (`CLAUDE.md`, `AGENTS.md`) are the default sections; they become notes tagged with
//!   the workspace's own linked folders (a folder another workspace also links is left out), redacted
//!   ([`crate::brain::scrub`]) and never pinned (M5: a model-written memory file is not made part of every prompt);
//! - skills and agent profiles carry capability and are written into the person's repository, so they are opt-in (H1).
//!   A skill's text files are redacted, its scripts, binaries and links are left out and named, the tools a skill or
//!   profile asks for are named, and every copied path is added to the repository's `.git/info/exclude`;
//! - a `.claude`, `.claude/skills` or `.claude/agents` that is a link is refused, and the written path must stay inside
//!   the linked folder (M1);
//! - one ledger per run (`<data>/imports/<id>.json`, id `setup-<ms>-<8 hex>`) lists each note and file with the hash
//!   of what was written; [`undo`] validates the id, takes back only what is still byte for byte as written, and only
//!   paths inside a linked folder's `.claude/skills` or `.claude/agents` (M2);
//! - chat history is not imported here (M3: an undo could not take it back).

use super::Source;
use crate::brain::scrub;
use crate::fsx::{read_capped, Capped};
use crate::store::{MemoryTags, NewNote};
use crate::workspaces::Workspace;
use crate::Store;
use serde::{Deserialize, Serialize};
use std::path::{Component, Path, PathBuf};

/// The sections an import can carry, in the order a checklist shows them.
pub const SECTIONS: [&str; 4] = ["memory", "instructions", "skills", "agents"];
/// What an import carries when no section is named: the notes only (H2). Skills and agents are opt-in (H1).
pub const DEFAULT_SECTIONS: [&str; 2] = ["memory", "instructions"];

const FILE_MAX: usize = 128 * 1024;
const NOTE_MAX: usize = 20_000;
const SKILL_FILES_MAX: usize = 200;
const SKILL_BYTES_MAX: usize = 4 * 1024 * 1024;
const SKILL_DEPTH_MAX: usize = 8;
/// The author every imported note carries; [`undo`] forgets only notes that still carry it.
const AUTHOR: &str = "imported setup";
const SCOPE: &str = "personal";
/// File names a skill may hold that run when used: left out of a copy and named.
const SCRIPT_EXTS: &[&str] = &[
    "sh", "bash", "zsh", "fish", "ps1", "psm1", "bat", "cmd", "py", "js", "mjs", "cjs", "ts", "rb",
    "pl", "php", "exe", "dll", "so", "dylib", "jar", "com", "vbs", "lua",
];

pub fn source_id(source: Source) -> &'static str {
    match source {
        Source::Claude => "claude",
        Source::Codex => "codex",
    }
}

pub fn parse_source(s: &str) -> Option<Source> {
    match s.trim().to_ascii_lowercase().as_str() {
        "claude" => Some(Source::Claude),
        "codex" => Some(Source::Codex),
        _ => None,
    }
}

/// The environment variable that moves the tool's folder out of the home.
pub fn home_var(source: Source) -> &'static str {
    match source {
        Source::Claude => "CLAUDE_CONFIG_DIR",
        Source::Codex => "CODEX_HOME",
    }
}

/// The folder the tool keeps its files in: `set` (what [`home_var`] names, read by the caller) when the person moved
/// it, or `<home>/.claude` / `<home>/.codex`.
pub fn source_root(source: Source, home: &Path, set: Option<&Path>) -> PathBuf {
    let dir = match source {
        Source::Claude => ".claude",
        Source::Codex => ".codex",
    };
    set.map_or_else(|| home.join(dir), Path::to_path_buf)
}

/// What one section did.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Counts {
    pub found: u64,
    pub added: u64,
    pub updated: u64,
    pub unchanged: u64,
    pub skipped: u64,
    pub redactions: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Outcome {
    pub dry_run: bool,
    pub sections: Vec<String>,
    pub memory: Option<Counts>,
    pub instructions: Option<Counts>,
    pub skills: Option<Counts>,
    pub agents: Option<Counts>,
    /// The skills and agent profiles this run copies (or would copy), by name, so the person sees what is carried.
    pub copied: Vec<String>,
    /// Why anything was left out or what to look at, one line each.
    pub notes: Vec<String>,
    /// The ledger this run wrote; `None` for a dry run or a run that added nothing.
    pub ledger: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteMark {
    pub id: i64,
    pub sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileMark {
    pub path: String,
    pub sha256: String,
}

/// What a run added, kept so [`undo`] can take exactly that back.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ledger {
    pub id: String,
    pub at: i64,
    pub source: String,
    pub workspace: String,
    pub sections: Vec<String>,
    pub notes: Vec<NoteMark>,
    pub files: Vec<FileMark>,
    /// Folders this run created, outermost first.
    pub dirs: Vec<String>,
    pub undone: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Undone {
    pub id: String,
    pub notes: u64,
    pub files: u64,
    /// Notes and files changed since the import (or no longer where the ledger says): kept.
    pub kept: u64,
}

fn sha(bytes: &[u8]) -> String {
    crate::proof::sha256_hex(bytes)
}

/// A ledger id this module writes: `setup-<digits>-<8 lower-case hex>`. Anything else (`../x`, `setup-1`) is refused.
pub fn valid_ledger_id(id: &str) -> bool {
    let Some(rest) = id.strip_prefix("setup-") else {
        return false;
    };
    let Some((ms, tag)) = rest.split_once('-') else {
        return false;
    };
    !ms.is_empty()
        && ms.len() <= 20
        && ms.bytes().all(|b| b.is_ascii_digit())
        && tag.len() == 8
        && tag.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn new_ledger_id() -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tag = sha(format!("{nanos}-{}-{n}", std::process::id()).as_bytes());
    format!("setup-{}-{}", nanos / 1_000_000, &tag[..8])
}

fn ledger_dir(data: &Path) -> PathBuf {
    data.join("imports")
}

fn save_ledger(data: &Path, l: &Ledger) -> Result<(), String> {
    if !valid_ledger_id(&l.id) {
        return Err(format!("{} is not an import id", l.id));
    }
    let dir = ledger_dir(data);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let text = crate::json_to_vec_pretty(l).map_err(|e| e.to_string())?;
    let tmp = dir.join(format!("{}.tmp", l.id));
    std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, dir.join(format!("{}.json", l.id))).map_err(|e| e.to_string())
}

fn load_ledger(path: &Path) -> Option<Ledger> {
    let meta = std::fs::symlink_metadata(path).ok()?;
    if !meta.is_file() {
        return None;
    }
    let stem = path.file_stem()?.to_str()?;
    if !valid_ledger_id(stem) {
        return None;
    }
    let l: Ledger = match read_capped(path, 4 * 1024 * 1024) {
        Capped::Bytes(b) => crate::json_from_slice(&b).ok()?,
        _ => return None,
    };
    (l.id == stem).then_some(l)
}

/// The past imports, newest first. A file whose name or id is not one this module writes is not listed.
pub fn history(data: &Path) -> Vec<Ledger> {
    let mut v: Vec<Ledger> = std::fs::read_dir(ledger_dir(data))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
        .filter_map(|e| load_ledger(&e.path()))
        .collect();
    crate::sort::by(&mut v, &|a, b| b.at.cmp(&a.at).then(b.id.cmp(&a.id)));
    v
}

/// A folder as compared between workspaces: forward slashes, no trailing slash, and on Windows (whose paths ignore
/// case) lower case.
fn normalize_project(project: &str) -> String {
    let p = project.replace('\\', "/");
    let p = p.trim_end_matches('/');
    if cfg!(windows) {
        p.to_lowercase()
    } else {
        p.to_string()
    }
}

/// The workspace's linked folders no other workspace links: imported notes are tagged with these only.
pub fn exclusive_projects(store: &Store, ws: &Workspace) -> Result<Vec<String>, String> {
    let others = store.workspaces(None).map_err(|e| format!("{e:?}"))?;
    Ok(ws
        .projects
        .iter()
        .filter(|project| {
            let key = normalize_project(project);
            !others.iter().any(|other| {
                other.id != ws.id
                    && other
                        .projects
                        .iter()
                        .any(|shared| normalize_project(shared) == key)
            })
        })
        .cloned()
        .collect())
}

/// A workspace by id, else by name (ignoring case). There is no default: an unknown or ambiguous name is refused.
pub fn find_workspace(store: &Store, name: &str) -> Result<Workspace, String> {
    if let Some(ws) = store.workspace(name).map_err(|e| format!("{e:?}"))? {
        return Ok(ws);
    }
    let all = store.workspaces(None).map_err(|e| format!("{e:?}"))?;
    let mut hits = all
        .into_iter()
        .filter(|w| w.name.trim().eq_ignore_ascii_case(name.trim()));
    match (hits.next(), hits.next()) {
        (Some(w), None) => Ok(w),
        (Some(_), Some(_)) => Err(format!(
            "more than one workspace is called {name}; use its id"
        )),
        _ => Err(format!("unknown workspace: {name}")),
    }
}

/// A regular file's text under the agent's folder `root`, read only through the hardened open (#901: no link, one name,
/// never a credential file): at most `max` bytes, no NUL byte, valid UTF-8.
fn read_regular(root: &Path, path: &Path, max: usize) -> Result<String, &'static str> {
    let meta = std::fs::symlink_metadata(path).map_err(|_| "unreadable")?;
    if meta.file_type().is_symlink() {
        return Err("a link");
    }
    if !meta.is_file() {
        return Err("not a file");
    }
    let bytes = crate::history_import::read_whole(root, path, max as u64).map_err(|e| match e {
        "link" => "a link",
        "credential" => "a credential file",
        "not_a_file_or_too_large" => "too large",
        _ => "unreadable",
    })?;
    if bytes.contains(&0) {
        return Err("binary");
    }
    String::from_utf8(bytes).map_err(|_| "not UTF-8 text")
}

/// The entries of a real folder (not a link), with their own (not followed) types, sorted.
fn entries(dir: &Path) -> Vec<(PathBuf, std::fs::FileType)> {
    let Ok(meta) = std::fs::symlink_metadata(dir) else {
        return vec![];
    };
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return vec![];
    }
    let mut v: Vec<_> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| Some((e.path(), e.file_type().ok()?)))
        .collect();
    crate::sort::by(&mut v, &|a, b| a.0.cmp(&b.0));
    v
}

fn md_files(dir: &Path) -> Vec<PathBuf> {
    entries(dir)
        .into_iter()
        .filter(|(p, t)| t.is_file() && p.extension().is_some_and(|x| x.eq_ignore_ascii_case("md")))
        .map(|(p, _)| p)
        .collect()
}

fn name_of(p: &Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// The project folder a Claude Code project directory stands for: the `cwd` its own transcripts record. The directory
/// name is not read back (`C--dev-next` is both `C:/dev-next` and `C:/dev/next`), so a directory with no transcript
/// that names its folder imports nothing. Only through the hardened open (#901), and only the head is read.
fn project_of(root: &Path, dir: &Path) -> Option<String> {
    use std::io::{BufRead, Read};
    let sessions: Vec<PathBuf> = entries(dir)
        .into_iter()
        .filter(|(p, t)| t.is_file() && p.extension().is_some_and(|x| x == "jsonl"))
        .map(|(p, _)| p)
        .collect();
    for p in sessions.iter().take(3) {
        let Ok(f) = crate::history_import::open_session(root, p, u64::MAX) else {
            continue;
        };
        for line in std::io::BufReader::new(f.take(crate::history_import::FILE_MAX))
            .lines()
            .take(40)
            .map_while(Result::ok)
        {
            if !line.contains("\"cwd\"") {
                continue;
            }
            let cwd = crate::json_from_str::<serde_json::Value>(&line)
                .ok()
                .and_then(|v| v.get("cwd")?.as_str().map(str::to_string));
            if let Some(c) = cwd.filter(|c| !c.trim().is_empty()) {
                return Some(c);
            }
        }
    }
    None
}

struct MemFile {
    path: PathBuf,
    cite: String,
    /// The linked folder the note is tagged with.
    project: String,
}

fn cite(root: &Path, p: &Path, source: Source) -> String {
    let rel = p
        .strip_prefix(root)
        .unwrap_or(p)
        .to_string_lossy()
        .replace('\\', "/");
    format!("~/.{}/{rel}", source_id(source))
}

/// The memory files to import for `projects` (the workspace's own folders), and how many were left out. Claude Code
/// keeps memory per folder: only a folder the workspace links is taken. Codex keeps one memory: it is tagged with
/// each linked folder.
fn memory_files(source: Source, root: &Path, projects: &[String]) -> (Vec<MemFile>, u64) {
    let wanted: Vec<String> = projects.iter().map(|p| normalize_project(p)).collect();
    let mut out = vec![];
    let mut left = 0u64;
    match source {
        Source::Claude => {
            for (dir, t) in entries(&root.join("projects")) {
                if !t.is_dir() {
                    continue;
                }
                let files = md_files(&dir.join("memory"));
                let linked = project_of(root, &dir).and_then(|p| {
                    let key = normalize_project(&p);
                    projects
                        .iter()
                        .zip(&wanted)
                        .find(|(_, w)| **w == key)
                        .map(|(p, _)| p.clone())
                });
                match linked {
                    Some(project) => out.extend(files.into_iter().map(|p| MemFile {
                        cite: cite(root, &p, source),
                        path: p,
                        project: project.clone(),
                    })),
                    None => left += files.len() as u64,
                }
            }
        }
        Source::Codex => {
            let mut files = md_files(&root.join("memories"));
            files.extend(md_files(&root.join("memories").join("rollout_summaries")));
            if projects.is_empty() {
                left += files.len() as u64;
            }
            for project in projects {
                out.extend(files.iter().map(|p| MemFile {
                    cite: cite(root, p, source),
                    path: p.clone(),
                    project: project.clone(),
                }));
            }
        }
    }
    (out, left)
}

fn instruction_files(source: Source, root: &Path) -> Vec<PathBuf> {
    let names: &[&str] = match source {
        Source::Claude => &["CLAUDE.md"],
        Source::Codex => &["AGENTS.md"],
    };
    names
        .iter()
        .map(|n| root.join(n))
        .filter(|p| std::fs::symlink_metadata(p).is_ok_and(|m| m.is_file()))
        .collect()
}

fn cut(text: &str) -> String {
    if text.len() <= NOTE_MAX {
        return text.to_string();
    }
    let mut at = NOTE_MAX;
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    format!("{}\n(shortened on import)", &text[..at])
}

fn existing(store: &Store, key: &str, project: &str) -> Option<(i64, String)> {
    use rusqlite::OptionalExtension;
    store
        .conn
        .query_row(
            "SELECT id, body FROM memory WHERE scope=?1 AND key=?2 AND project=?3",
            rusqlite::params![SCOPE, key, project],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .ok()
        .flatten()
}

struct Notes<'a> {
    store: &'a Store,
    write: bool,
    created: Vec<NoteMark>,
    /// The flat ids this run wrote, new or updated.
    wrote: Vec<i64>,
}

impl Notes<'_> {
    /// Keep `body` under `key` for `project`; counts what happened. An existing note the person changed is updated,
    /// but only a note this run created is listed for [`undo`].
    fn put(&mut self, c: &mut Counts, key: &str, project: &str, body: &str) {
        let had = existing(self.store, key, project);
        match &had {
            Some((_, b)) if b == body => {
                c.unchanged += 1;
                return;
            }
            Some(_) => c.updated += 1,
            None => c.added += 1,
        }
        if !self.write {
            return;
        }
        let note = NewNote {
            scope: SCOPE,
            key,
            body,
            source_agent: AUTHOR,
            kind: None,
            tags: MemoryTags {
                project: Some(project.to_string()),
                chat: None,
                thread: None,
            },
        };
        if self.store.remember_note(&note).is_err() {
            c.skipped += 1;
            if had.is_some() {
                c.updated -= 1;
            } else {
                c.added -= 1;
            }
            return;
        }
        if let Some((id, _)) = existing(self.store, key, project) {
            self.wrote.push(id);
            if had.is_none() {
                self.created.push(NoteMark {
                    id,
                    sha256: sha(body.as_bytes()),
                });
            }
        }
    }
}

/// A destination under `folder` (`.claude/<kind>`), refused when `.claude` or `.claude/<kind>` is a link or not a
/// folder, or when it resolves outside the folder or onto the source being imported (M1). Returns the canonical
/// `.claude/<kind>` path (it may not exist yet).
fn safe_dest(folder: &Path, kind: &str, source_root: &Path) -> Result<PathBuf, String> {
    let base = std::fs::canonicalize(folder)
        .map_err(|_| format!("{} is not a folder that exists", folder.display()))?;
    if !base.is_dir() {
        return Err(format!("{} is not a folder", folder.display()));
    }
    let mut at = base.clone();
    for part in [".claude", kind] {
        at = at.join(part);
        match std::fs::symlink_metadata(&at) {
            Ok(m) if m.file_type().is_symlink() => {
                return Err(format!("refused: {} is a link", at.display()))
            }
            Ok(m) if !m.is_dir() => {
                return Err(format!("refused: {} is not a folder", at.display()))
            }
            _ => {}
        }
    }
    if let Ok(src) = std::fs::canonicalize(source_root) {
        if base.join(".claude").starts_with(&src) || src.starts_with(base.join(".claude")) {
            return Err("refused: the destination is the setup being imported".into());
        }
    }
    Ok(at)
}

/// Create `dir` and every missing parent below `stop`, recording the ones created (outermost first); a created path
/// that resolves outside `stop` is refused.
fn make_dirs(stop: &Path, dir: &Path, made: &mut Vec<String>) -> Result<(), String> {
    let rel = dir
        .strip_prefix(stop)
        .map_err(|_| "outside the folder".to_string())?;
    let mut at = stop.to_path_buf();
    for part in rel.components() {
        let Component::Normal(p) = part else {
            return Err("refused: not a plain path".into());
        };
        at.push(p);
        match std::fs::symlink_metadata(&at) {
            Ok(m) if m.file_type().is_symlink() || !m.is_dir() => {
                return Err(format!("refused: {} is not a plain folder", at.display()))
            }
            Ok(_) => {}
            Err(_) => {
                std::fs::create_dir(&at).map_err(|e| e.to_string())?;
                made.push(at.to_string_lossy().into_owned());
            }
        }
    }
    let real = std::fs::canonicalize(&at).map_err(|e| e.to_string())?;
    if !real.starts_with(stop) {
        return Err("refused: the destination resolves outside the folder".into());
    }
    Ok(())
}

/// Write a new file (never over one) and list it in the ledger.
fn write_new(path: &Path, bytes: &[u8], ledger: &mut Ledger) -> Result<(), String> {
    use std::io::Write;
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|e| e.to_string())?;
    f.write_all(bytes).map_err(|e| e.to_string())?;
    ledger.files.push(FileMark {
        path: path.to_string_lossy().into_owned(),
        sha256: sha(bytes),
    });
    Ok(())
}

fn is_script(rel: &Path, text: Option<&str>) -> bool {
    rel.extension().is_some_and(|x| {
        let x = x.to_string_lossy().to_ascii_lowercase();
        SCRIPT_EXTS.contains(&x.as_str())
    }) || text.is_some_and(|t| t.starts_with("#!"))
}

/// The tools a skill's or profile's front matter asks for (`allowed-tools:` or `tools:`), when it names any.
fn asked_tools(text: &str) -> Option<String> {
    let head = text.strip_prefix("---")?.split("\n---").next()?;
    head.lines().find_map(|l| {
        let l = l.trim();
        l.strip_prefix("allowed-tools:")
            .or_else(|| l.strip_prefix("tools:"))
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
    })
}

/// A skill folder's files to carry: text files, redacted; scripts, binaries, links and anything over the caps are left
/// out and named in `left`.
fn skill_plan(
    root: &Path,
    dir: &Path,
    rel: &Path,
    depth: usize,
    out: &mut Vec<(PathBuf, String)>,
    left: &mut Vec<String>,
    bytes: &mut usize,
) {
    for (p, t) in entries(&dir.join(rel)) {
        let r = rel.join(name_of(&p));
        let shown = r.to_string_lossy().replace('\\', "/");
        if t.is_symlink() {
            left.push(format!("{shown} (a link)"));
        } else if t.is_dir() {
            if depth >= SKILL_DEPTH_MAX {
                left.push(format!("{shown} (too deep)"));
            } else {
                skill_plan(root, dir, &r, depth + 1, out, left, bytes);
            }
        } else if !t.is_file() {
            left.push(format!("{shown} (not a file)"));
        } else if out.len() >= SKILL_FILES_MAX {
            left.push(format!("{shown} (too many files)"));
        } else if is_script(&r, None) {
            left.push(format!("{shown} (a script)"));
        } else {
            match read_regular(root, &p, FILE_MAX) {
                Ok(text) if is_script(&r, Some(&text)) => left.push(format!("{shown} (a script)")),
                Ok(text) if *bytes + text.len() > SKILL_BYTES_MAX => {
                    left.push(format!("{shown} (over the size cap)"))
                }
                Ok(text) => {
                    *bytes += text.len();
                    out.push((r, text));
                }
                Err(why) => left.push(format!("{shown} ({why})")),
            }
        }
    }
}

/// Add `lines` to the repository's `.git/info/exclude` (when `folder` is a git repository's root with a real `.git`
/// folder), so nothing copied is committed by accident. `false` when it could not.
fn exclude(folder: &Path, lines: &[String]) -> bool {
    let git = folder.join(".git");
    if !std::fs::symlink_metadata(&git).is_ok_and(|m| m.is_dir()) {
        return false;
    }
    let info = git.join("info");
    if std::fs::create_dir_all(&info).is_err() {
        return false;
    }
    let file = info.join("exclude");
    if std::fs::symlink_metadata(&file).is_ok_and(|m| !m.is_file()) {
        return false;
    }
    let had = std::fs::read_to_string(&file).unwrap_or_default();
    let mut text = had.clone();
    for l in lines {
        if !had.lines().any(|h| h.trim() == l) {
            if !text.is_empty() && !text.ends_with('\n') {
                text.push('\n');
            }
            text.push_str(l);
            text.push('\n');
        }
    }
    text == had || std::fs::write(&file, text).is_ok()
}

/// Carry `sections` (none: [`DEFAULT_SECTIONS`]) of `source`'s folder `root` into `ws`. Writes nothing when `dry_run`.
/// `data` is the data folder the ledger is kept in.
pub fn run(
    store: &Store,
    data: &Path,
    source: Source,
    root: &Path,
    ws: &Workspace,
    sections: &[String],
    dry_run: bool,
) -> Result<Outcome, String> {
    let meta = std::fs::symlink_metadata(root)
        .map_err(|_| format!("there is no ~/.{} folder to read", source_id(source)))?;
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return Err("the source must be a regular folder".into());
    }
    let sections: Vec<String> = if sections.is_empty() {
        DEFAULT_SECTIONS.iter().map(|s| s.to_string()).collect()
    } else {
        sections.to_vec()
    };
    for s in &sections {
        if !SECTIONS.contains(&s.as_str()) {
            return Err(format!("{s} is not a section; use {}", SECTIONS.join(", ")));
        }
    }
    let want = |s: &str| sections.iter().any(|x| x == s);
    let mut out = Outcome {
        dry_run,
        sections: sections.clone(),
        ..Outcome::default()
    };
    let mut ledger = Ledger {
        id: new_ledger_id(),
        at: crate::store::now(),
        source: source_id(source).into(),
        workspace: ws.id.clone(),
        sections: sections.clone(),
        ..Ledger::default()
    };
    let mut notes = Notes {
        store,
        write: !dry_run,
        created: vec![],
        wrote: vec![],
    };
    let projects = exclusive_projects(store, ws)?;
    let shared = ws.projects.len().saturating_sub(projects.len());
    let why_none = || {
        if shared > 0 && projects.is_empty() {
            "every linked folder is also in another workspace"
        } else {
            "this workspace has no linked folder"
        }
    };
    if want("memory") {
        let (files, left) = memory_files(source, root, &projects);
        let mut c = Counts {
            found: files.len() as u64 + left,
            skipped: left,
            ..Counts::default()
        };
        for f in files {
            let Ok(text) = read_regular(root, &f.path, FILE_MAX) else {
                c.skipped += 1;
                continue;
            };
            if text.trim().is_empty() {
                c.skipped += 1;
                continue;
            }
            let (clean, n) = scrub(text.trim());
            c.redactions += n;
            let body = format!("{}\n\n(Imported from {})", cut(&clean), f.cite);
            let key = format!(
                "import/{}/{}",
                source_id(source),
                f.cite.trim_start_matches("~/")
            );
            notes.put(&mut c, &key, &f.project, &body);
        }
        if left > 0 {
            out.notes.push(if projects.is_empty() {
                format!("Memory notes were not imported: {}.", why_none())
            } else {
                format!("{left} memory notes belong to folders outside this workspace and were left out.")
            });
        }
        out.memory = Some(c);
    }
    if want("instructions") {
        let files = instruction_files(source, root);
        let mut c = Counts {
            found: files.len() as u64,
            ..Counts::default()
        };
        if projects.is_empty() && !files.is_empty() {
            c.skipped = c.found;
            out.notes
                .push(format!("Instructions were not imported: {}.", why_none()));
        }
        for p in files.iter().filter(|_| !projects.is_empty()) {
            let Ok(text) = read_regular(root, p, FILE_MAX) else {
                c.skipped += 1;
                continue;
            };
            let (clean, n) = scrub(text.trim());
            c.redactions += n;
            for (i, part) in crate::brain::split(&clean).iter().enumerate() {
                for project in &projects {
                    let key = format!("rules/{}/{}/{i:03}", source_id(source), name_of(p));
                    let body = format!("{part}\n\n(Imported from {})", cite(root, p, source));
                    notes.put(&mut c, &key, project, &body);
                }
            }
        }
        out.instructions = Some(c);
    }
    // Turns and the Memory page read the layered notes; the store's one move of the flat ones is long done.
    if let Err(e) = store.import_memory_ids(&notes.wrote) {
        out.notes
            .push(format!("The imported notes did not reach memory: {e}"));
    }
    ledger.notes = notes.created;
    let folder = projects.iter().map(PathBuf::from).find(|p| p.is_dir());
    let mut excluded: Vec<String> = vec![];
    if want("skills") {
        let dirs: Vec<PathBuf> = entries(&root.join("skills"))
            .into_iter()
            .filter(|(d, t)| {
                let n = name_of(d);
                t.is_dir()
                    && !n.starts_with('.')
                    && n == crate::skills::skill_slug(&n)
                    && std::fs::symlink_metadata(d.join("SKILL.md")).is_ok_and(|m| m.is_file())
            })
            .map(|(d, _)| d)
            .collect();
        let mut c = Counts {
            found: dirs.len() as u64,
            ..Counts::default()
        };
        let dest = folder
            .as_deref()
            .ok_or_else(|| format!("Skills were not copied: {}.", why_none()))
            .and_then(|f| safe_dest(f, "skills", root).map(|d| (f, d)));
        match dest {
            Err(why) if !dirs.is_empty() => {
                c.skipped = c.found;
                out.notes.push(why);
            }
            Err(_) => {}
            Ok((f, base)) => {
                let canon = std::fs::canonicalize(f).map_err(|e| e.to_string())?;
                for d in dirs {
                    let name = name_of(&d);
                    let to = base.join(&name);
                    if std::fs::symlink_metadata(&to).is_ok() {
                        c.unchanged += 1;
                        continue;
                    }
                    let mut files = vec![];
                    let mut left = vec![];
                    let mut bytes = 0;
                    skill_plan(
                        root,
                        &d,
                        Path::new(""),
                        0,
                        &mut files,
                        &mut left,
                        &mut bytes,
                    );
                    out.copied.push(format!("skill {name}"));
                    if let Some(t) = files
                        .iter()
                        .find(|(r, _)| r == Path::new("SKILL.md"))
                        .and_then(|(_, t)| asked_tools(t))
                    {
                        out.notes.push(format!("Skill {name} asks for tools: {t}."));
                    }
                    if !left.is_empty() {
                        out.notes
                            .push(format!("Skill {name}: left out {}.", left.join(", ")));
                    }
                    if dry_run {
                        c.added += 1;
                        continue;
                    }
                    let mut wrote = || -> Result<u64, String> {
                        let mut redactions = 0;
                        for (rel, text) in &files {
                            let path = to.join(rel);
                            make_dirs(&canon, path.parent().unwrap_or(&to), &mut ledger.dirs)?;
                            let (clean, n) = scrub(text);
                            redactions += n;
                            write_new(&path, clean.as_bytes(), &mut ledger)?;
                        }
                        Ok(redactions)
                    };
                    match wrote() {
                        Ok(n) => {
                            c.added += 1;
                            c.redactions += n;
                            excluded.push(format!("/.claude/skills/{name}/"));
                        }
                        Err(why) => {
                            c.skipped += 1;
                            out.notes.push(format!("Skill {name}: {why}"));
                        }
                    }
                }
            }
        }
        out.skills = Some(c);
    }
    if want("agents") {
        let files: Vec<PathBuf> = if source == Source::Claude {
            md_files(&root.join("agents"))
                .into_iter()
                .filter(|p| {
                    p.file_stem().is_some_and(|n| {
                        let n = n.to_string_lossy();
                        n == crate::skills::skill_slug(&n)
                    })
                })
                .collect()
        } else {
            vec![]
        };
        let mut c = Counts {
            found: files.len() as u64,
            ..Counts::default()
        };
        let dest = folder
            .as_deref()
            .ok_or_else(|| format!("Agent profiles were not copied: {}.", why_none()))
            .and_then(|f| safe_dest(f, "agents", root).map(|d| (f, d)));
        match dest {
            Err(why) if !files.is_empty() => {
                c.skipped = c.found;
                out.notes.push(why);
            }
            Err(_) => {}
            Ok((f, base)) => {
                let canon = std::fs::canonicalize(f).map_err(|e| e.to_string())?;
                for p in files {
                    let name = name_of(&p);
                    let to = base.join(&name);
                    if std::fs::symlink_metadata(&to).is_ok() {
                        c.unchanged += 1;
                        continue;
                    }
                    let text = match read_regular(root, &p, 64 * 1024) {
                        Ok(t) => t,
                        Err(why) => {
                            c.skipped += 1;
                            out.notes.push(format!("Agent profile {name}: {why}."));
                            continue;
                        }
                    };
                    out.copied.push(format!("agent {name}"));
                    if let Some(t) = asked_tools(&text) {
                        out.notes
                            .push(format!("Agent profile {name} asks for tools: {t}."));
                    }
                    if dry_run {
                        c.added += 1;
                        continue;
                    }
                    let (clean, n) = scrub(&text);
                    let wrote = make_dirs(&canon, &base, &mut ledger.dirs)
                        .and_then(|_| write_new(&to, clean.as_bytes(), &mut ledger));
                    match wrote {
                        Ok(()) => {
                            c.added += 1;
                            c.redactions += n;
                            excluded.push(format!("/.claude/agents/{name}"));
                        }
                        Err(why) => {
                            c.skipped += 1;
                            out.notes.push(format!("Agent profile {name}: {why}"));
                        }
                    }
                }
            }
        }
        out.agents = Some(c);
    }
    if let (false, Some(f)) = (excluded.is_empty(), folder.as_deref()) {
        if !exclude(f, &excluded) {
            out.notes.push(format!(
                "Add {} to the folder's .gitignore before you commit: they were not excluded from git.",
                excluded.join(", ")
            ));
        }
    }
    let did = [&out.memory, &out.instructions, &out.skills, &out.agents]
        .iter()
        .filter_map(|c| c.as_ref())
        .any(|c| c.added > 0 || c.updated > 0);
    if !dry_run && did {
        save_ledger(data, &ledger)?;
        out.ledger = Some(ledger.id);
    }
    Ok(out)
}

/// Whether `path` is a file or folder an import may take back: plain components inside a linked folder's
/// `.claude/skills` or `.claude/agents`, with no link on the way.
fn undoable(path: &Path, projects: &[String]) -> bool {
    if path
        .components()
        .any(|c| matches!(c, Component::ParentDir | Component::CurDir))
    {
        return false;
    }
    projects.iter().any(|p| {
        let Ok(base) = std::fs::canonicalize(p) else {
            return false;
        };
        ["skills", "agents"].iter().any(|kind| {
            let top = base.join(".claude").join(kind);
            let Ok(rel) = path.strip_prefix(&top) else {
                return false;
            };
            if rel.as_os_str().is_empty() {
                return false;
            }
            let mut at = base.clone();
            for part in [Path::new(".claude"), Path::new(kind)]
                .into_iter()
                .chain(rel.components().map(|c| Path::new(c.as_os_str())))
            {
                at = at.join(part);
                if std::fs::symlink_metadata(&at).is_ok_and(|m| m.file_type().is_symlink()) {
                    return false;
                }
            }
            true
        })
    })
}

/// Take back what import `id` added: notes still as written and still the import's, files still byte for byte as
/// written and inside a linked folder's `.claude/skills` or `.claude/agents`, and the folders it made once empty.
/// Anything changed since is kept and counted.
pub fn undo(store: &Store, data: &Path, id: &str) -> Result<Undone, String> {
    if !valid_ledger_id(id) {
        return Err(format!("{id} is not an import id"));
    }
    let mut l = load_ledger(&ledger_dir(data).join(format!("{id}.json")))
        .ok_or_else(|| format!("no import called {id}"))?;
    if l.undone {
        return Err(format!("{id} was already taken back"));
    }
    let projects = store
        .workspace(&l.workspace)
        .map_err(|e| format!("{e:?}"))?
        .map(|w| w.projects)
        .unwrap_or_default();
    let mut done = Undone {
        id: id.into(),
        ..Undone::default()
    };
    for n in &l.notes {
        use rusqlite::OptionalExtension;
        let row: Option<(String, String)> = store
            .conn
            .query_row(
                "SELECT body, source_agent FROM memory WHERE id=?1",
                [n.id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        match row {
            Some((body, by)) if by == AUTHOR && sha(body.as_bytes()) == n.sha256 => {
                if store.forget_note(n.id).map_err(|e| e.to_string())? {
                    store.forget_imported(n.id)?;
                    done.notes += 1;
                }
            }
            _ => done.kept += 1,
        }
    }
    for f in &l.files {
        let p = Path::new(&f.path);
        let same = undoable(p, &projects)
            && std::fs::symlink_metadata(p).is_ok_and(|m| m.is_file())
            && matches!(read_capped(p, SKILL_BYTES_MAX), Capped::Bytes(b) if sha(&b) == f.sha256);
        if same && std::fs::remove_file(p).is_ok() {
            done.files += 1;
        } else {
            done.kept += 1;
        }
    }
    for d in l.dirs.iter().rev() {
        let p = Path::new(d);
        if undoable(p, &projects) {
            // Only an empty folder goes: `remove_dir` refuses one that holds anything.
            let _ = std::fs::remove_dir(p);
        }
    }
    l.undone = true;
    save_ledger(data, &l)?;
    Ok(done)
}

#[cfg(test)]
#[path = "apply_tests.rs"]
mod tests;
