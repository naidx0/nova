use seq_shell::{e, Api, R};
use sequence_core::worktree::{git_dir, git_head, git_text};
use serde_json::{json, Value};
use std::{
    io::Read,
    path::{Component, Path, PathBuf},
    process::Command,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};

/// Refuses thread `p.thread` when it is a guest's copy of a live coding thread, or when it is a copy of another computer's thread: nothing of this computer's folder at its
/// path is listed, compared, run or written for it.
pub fn here(api: &Api, p: &Value) -> R<()> {
    let Some(id) = p["thread"].as_str() else {
        return Ok(());
    };
    let id = id.parse::<i64>().map_err(e)?;
    let s = api.store.lock().map_err(e)?;
    remote::local_folder(&s, id)?;
    Ok(())
}

/// The folder a thread this computer runs works in, else the chosen project; never one for a copy ([`here`]).
pub fn folder(api: &Api, p: &Value) -> R<PathBuf> {
    if let Some(id) = p["thread"].as_str() {
        let s = api.store.lock().map_err(e)?;
        return remote::local_folder(&s, id.parse().map_err(e)?)?
            .map(PathBuf::from)
            .ok_or("Select a project first".into());
    }
    project(api, p).map(PathBuf::from)
}

fn project(api: &Api, p: &Value) -> R<String> {
    api.projects_list()?
        .into_iter()
        .find(|r| Some(&*r.path) == p["project"].as_str())
        .map(|r| r.path)
        .ok_or("Select a project first".into())
}

/// Resolve execution separately from file access. A thread always wins over a fallback project.
pub fn command_scope(api: &Api, p: &Value) -> R<(PathBuf, String)> {
    if !p["thread"].is_null() {
        let id = p["thread"]
            .as_str()
            .ok_or("Invalid thread")?
            .parse()
            .map_err(e)?;
        return remote::command_folder(api, id);
    }
    let path = project(api, p)?;
    Ok((PathBuf::from(&path), path))
}

// Only an existing, listed skill can be edited. Resolve its location here, never
// accept a path to a file from the renderer, and refuse stale or partial edits.
pub fn skill(api: &Api, p: &Value, save: bool) -> R<Value> {
    use sequence_core::{history_import, skills};
    use std::io::Write;
    static EDIT: sequence_core::sync::Mutex<()> = sequence_core::sync::Mutex::new(());
    let _guard = EDIT.lock().map_err(e)?;
    let root = match p["scope"].as_str() {
        Some("user") => skills::home_dir().ok_or("No home folder")?,
        Some("project") if p["thread"].is_null() => folder(api, p)?,
        _ => return Err("Choose a personal or project skill".into()),
    };
    let existing = skills::list_all(Some(&root), None)
        .into_iter()
        .find(|a| p["dir"] == a.dir)
        .ok_or("Unknown skill")?;
    let base = root.canonicalize().map_err(e)?.join(".claude");
    let path = base
        .join(if existing.enabled {
            "skills"
        } else {
            "skills-off"
        })
        .join(existing.dir)
        .join("SKILL.md");
    if path.canonicalize().map_err(e)? != path {
        return Err("Linked skills cannot be edited".into());
    }
    let original = String::from_utf8(history_import::read_whole(&base, &path, skills::MAX_READ)?)
        .map_err(e)?;
    if !save {
        return Ok(json!(original));
    }
    if p["previous"] != original {
        return Err("Skill changed. Reopen it before saving.".into());
    }
    let text = p["text"]
        .as_str()
        .filter(|s| !s.trim().is_empty() && !s.contains('\0') && s.len() as u64 <= skills::MAX_READ)
        .ok_or("Enter instructions up to 64 KiB")?;
    let temp = path.with_file_name(format!(".nova-{}.tmp", std::process::id()));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        options.mode(path.metadata().map_err(e)?.permissions().mode() & 0o755);
    }
    let mut file = options.open(&temp).map_err(e)?;
    let result = file.write_all(text.as_bytes());
    drop(file);
    if let Err(err) = result.and_then(|_| std::fs::rename(&temp, &path)) {
        let _ = std::fs::remove_file(temp);
        return Err(e(err));
    }
    Ok(Value::Null)
}

#[cfg(not(test))]
use run_git as git;

fn run_git(root: &Path, args: &[&str]) -> R<String> {
    match git_prefix(root, args)? {
        (text, false) => Ok(text),
        _ => Err("Git output or time limit exceeded".into()),
    }
}

/// What git printed, and whether its end is missing: output stops at 8 MiB.
fn git_prefix(root: &Path, args: &[&str]) -> R<(String, bool)> {
    let mut c = Command::new("git");
    sequence_core::process::hide_console(&mut c);
    c.current_dir(root).args(args);
    let out =
        sequence_core::process::run_bounded(c, std::time::Duration::from_secs(15), 8 * 1024 * 1024)
            .map_err(e)?;
    if out.timed_out {
        return Err("Git output or time limit exceeded".into());
    }
    if !out.truncated && !out.success() {
        return Err(String::from_utf8_lossy(&out.stderr).into_owned());
    }
    Ok((
        String::from_utf8_lossy(&out.stdout).into_owned(),
        out.truncated,
    ))
}
fn file(root: &Path, name: &str) -> R<String> {
    let path = root.join(name).canonicalize().map_err(e)?;
    if !path.starts_with(root.canonicalize().map_err(e)?) || !path.is_file() {
        return Err("Outside the project".into());
    }
    let mut s = String::new();
    std::fs::File::open(path)
        .map_err(e)?
        .take(1_048_577)
        .read_to_string(&mut s)
        .map_err(e)?;
    if s.len() > 1_048_576 || s.contains('\0') {
        return Err("Binary file or larger than 1 MiB".into());
    }
    Ok(s)
}
/// The project's files, tracked and untracked but not ignored, at most 50,000.
pub fn list(root: &Path) -> R<Value> {
    Ok(json!(*names(root)?))
}

/// [`list`]'s names, kept per folder ([`Listings`]).
pub fn names(root: &Path) -> R<Arc<Vec<String>>> {
    static LISTINGS: Listings = Listings::new();
    LISTINGS.get(root, |root| {
        let files = match git(
            root,
            &[
                "ls-files",
                "-z",
                "--cached",
                "--others",
                "--exclude-standard",
                "--",
                ".",
            ],
        ) {
            Err(why) if outside_git(&why) => return Ok(walk(root, 50000)),
            files => files?,
        };
        Ok(files
            .split_terminator('\0')
            .take(50000)
            .map(String::from)
            .collect())
    })
}

/// Git's answer for a folder that is in no repository.
fn outside_git(why: &str) -> bool {
    why.contains("not a git repository")
}

/// The files under a folder that is in no repository, at most `max`, sorted: no hidden folder and no dependency or
/// build folder, as git would leave them out by the usual ignore rules.
fn walk(root: &Path, max: usize) -> Vec<String> {
    const SKIP: [&str; 6] = [
        "node_modules",
        "target",
        "dist",
        "build",
        "__pycache__",
        "venv",
    ];
    let mut out = Vec::new();
    let mut dirs = vec![PathBuf::new()];
    while let Some(rel) = dirs.pop() {
        let Ok(entries) = std::fs::read_dir(root.join(&rel)) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            let path = rel.join(&name);
            if kind.is_dir() {
                if !name.starts_with('.') && !SKIP.contains(&name.as_str()) {
                    dirs.push(path);
                }
            } else if kind.is_file() {
                out.push(path.to_string_lossy().replace('\\', "/"));
                if out.len() >= max {
                    dirs.clear();
                    break;
                }
            }
        }
    }
    out.sort();
    out
}

/// Answers kept per folder for the folders asked about last, each until something under the folder changes it: its
/// files (an `@` mention and a search ask on every keystroke) and its changes (a live run's window asks on each
/// refresh, several a second). Each answer costs git process starts (~40 ms each on Windows, more in a big repository).
struct Listings<T = Vec<String>>(sequence_core::sync::Mutex<Vec<(PathBuf, Listing<T>)>>, Keep);

struct Listing<T> {
    names: Arc<T>,
    at: Instant,
    /// Set by the folder's watcher on an event that changes the answer ([`Keep::writes`]), or when the watcher fails.
    stale: Arc<AtomicBool>,
    watch: Option<notify::RecommendedWatcher>,
    /// [`git_state`] as the answer was read, when [`Keep::git`].
    git: Vec<Option<String>>,
}

/// What makes a kept answer stale, and how long it is kept at most.
struct Keep {
    /// A write to a file changes the answer, not only a file created, removed or renamed.
    writes: bool,
    /// The answer is git's: HEAD, the branch and the index are looked at on each ask ([`git_state`]).
    git: bool,
    watched: Duration,
    unwatched: Duration,
}

/// Folders kept at once, each with its watcher.
const KEEP: usize = 4;
/// What no file event shows (`git add -f`, `git rm --cached`) is seen within this.
const WATCHED_FOR: Duration = Duration::from_secs(30);
/// A folder the watcher cannot watch is listed again after this.
const UNWATCHED_FOR: Duration = Duration::from_secs(2);
/// A folder's files: changed by a file created, removed or renamed.
const NAMES: Keep = Keep {
    writes: false,
    git: false,
    watched: WATCHED_FOR,
    unwatched: UNWATCHED_FOR,
};
/// What no file event or git file shows (an ignore rule outside the folder) is seen within this.
const CHANGES_FOR: Duration = Duration::from_secs(2);
/// A folder's changes: by any write under it too, and by git's state. Never kept without a watcher.
const EDITS: Keep = Keep {
    writes: true,
    git: true,
    watched: CHANGES_FOR,
    unwatched: Duration::ZERO,
};

impl Listings {
    const fn new() -> Self {
        Listings::with(NAMES)
    }
}

impl<T> Listings<T> {
    const fn with(keep: Keep) -> Self {
        Listings(sequence_core::sync::Mutex::new(Vec::new()), keep)
    }

    /// `root`'s answer: the kept one while it is fresh, else `list(root)`'s, kept. Git's own folder never makes an
    /// answer stale: git rewrites its index on a plain `status`.
    fn get(&self, root: &Path, list: impl FnOnce(&Path) -> R<T>) -> R<Arc<T>> {
        // Kept by the folder's real path; git and the watcher get the path as given (Windows' `\\?\` form is no cwd).
        let key = root.canonicalize().map_err(e)?;
        // Read before the answer, so git moving while it is read shows at the next ask.
        let git = if self.1.git {
            let Ok(state) = git_state(root) else {
                // Invalid metadata cannot tell us whether even a previous good answer is still fresh.
                self.0.lock().map_err(e)?.retain(|(p, _)| *p != key);
                return list(root).map(Arc::new);
            };
            state
        } else {
            vec![]
        };
        let kept = {
            let mut slots = self.0.lock().map_err(e)?;
            let at = slots.iter().position(|(p, _)| *p == key);
            let slot = at.map(|i| slots.remove(i));
            if let Some((_, l)) = slot
                .as_ref()
                .filter(|(_, l)| l.fresh(&self.1) && l.git == git)
            {
                let names = l.names.clone();
                slots.extend(slot);
                return Ok(names);
            }
            slot
        };
        // Missed: the watcher goes on (or starts) before the listing, so a change during it marks the new list stale.
        let (stale, watch) = match kept {
            Some((_, l)) if l.watch.is_some() => (l.stale, l.watch),
            _ => {
                let stale = Arc::new(AtomicBool::new(false));
                let watch = watch(root, &key, stale.clone(), self.1.writes);
                (stale, watch)
            }
        };
        stale.store(false, Ordering::SeqCst);
        let names = Arc::new(list(root)?);
        let mut slots = self.0.lock().map_err(e)?;
        slots.retain(|(p, _)| *p != key);
        if slots.len() >= KEEP {
            slots.remove(0);
        }
        slots.push((
            key,
            Listing {
                names: names.clone(),
                at: Instant::now(),
                stale,
                watch,
                git,
            },
        ));
        Ok(names)
    }
}

impl<T> Listing<T> {
    fn fresh(&self, keep: &Keep) -> bool {
        let keep = if self.watch.is_some() {
            keep.watched
        } else {
            keep.unwatched
        };
        !self.stale.load(Ordering::SeqCst) && self.at.elapsed() < keep
    }
}

/// What git reads besides the files under a folder, as of now: HEAD and the branch it names, by their text; a reftable's
/// list, the packed refs, the index and the exclude file, by size and time. A commit, checkout, reset or `git add`
/// changes it at once, in a linked worktree too (whose git folder is elsewhere), whatever a watcher has said yet. Empty
/// in no checkout. On an error, ask git without keeping the answer.
fn git_state(root: &Path) -> std::io::Result<Vec<Option<String>>> {
    use std::io::ErrorKind::InvalidData;
    let Some(own) = git_dir(root)? else {
        return Ok(vec![]);
    };
    let common = match git_text(&own, "commondir")? {
        None => own.as_path(),
        // A linked worktree lives at <common>/worktrees/<id>. Leave other layouts to git.
        Some(dir) if dir.trim() == "../.." => own
            .parent()
            .filter(|p| p.ends_with("worktrees"))
            .and_then(Path::parent)
            .ok_or(InvalidData)?,
        Some(_) => return Err(InvalidData.into()),
    };
    let stat = |p: PathBuf| {
        let m = p.symlink_metadata().ok()?;
        Some(format!("{} {:?}", m.len(), m.modified().ok()))
    };
    let head = git_head(&own)?;
    let branch = match head.trim().strip_prefix("ref: ") {
        Some(name) => git_text(common, name)?,
        None => None,
    };
    Ok(vec![
        Some(head),
        branch,
        git_text(common, "reftable/tables.list")?,
        stat(common.join("packed-refs")),
        stat(own.join("index")),
        stat(common.join("info").join("exclude")),
    ])
}

/// Watches `root` (whose real path is `real`) and below; `stale` is set by any event that can change its list of files,
/// and with `writes` by a write to one.
fn watch(
    root: &Path,
    real: &Path,
    stale: Arc<AtomicBool>,
    writes: bool,
) -> Option<notify::RecommendedWatcher> {
    use notify::{
        event::{AccessKind, AccessMode, ModifyKind},
        EventKind, RecursiveMode, Watcher,
    };
    let bases = [root.to_path_buf(), real.to_path_buf()];
    let in_git = move |p: &Path| {
        bases.iter().any(|b| {
            p.strip_prefix(b).is_ok_and(|rel| {
                rel.components().next() == Some(Component::Normal(".git".as_ref()))
            })
        })
    };
    let mut w = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
        let lists = match res {
            Err(_) => true,
            Ok(ev) if ev.need_rescan() || ev.paths.is_empty() => true,
            Ok(ev) => {
                let counts = match ev.kind {
                    EventKind::Any
                    | EventKind::Other
                    | EventKind::Create(_)
                    | EventKind::Remove(_)
                    | EventKind::Modify(ModifyKind::Name(_)) => true,
                    // A write (`Modify(Data)`, Windows' `Modify(Any)`) changes a file, never a name. A read (git's,
                    // as it answers) changes nothing.
                    EventKind::Modify(_)
                    | EventKind::Access(AccessKind::Close(AccessMode::Write)) => writes,
                    EventKind::Access(_) => false,
                };
                counts && !ev.paths.iter().all(|p| in_git(p))
            }
        };
        if lists {
            stale.store(true, Ordering::SeqCst);
        }
    })
    .ok()?;
    w.watch(root, RecursiveMode::Recursive).ok()?;
    Some(w)
}
pub fn changes(root: &Path) -> R<Value> {
    if !root.is_dir() {
        return Err("Folder not found".into());
    }
    let mut rows = vec![];
    // Both gits at once: each costs a process start, the most of this call's time.
    let others = {
        let root = root.to_path_buf();
        std::thread::spawn(move || {
            git(
                &root,
                &[
                    "ls-files",
                    "-z",
                    "--others",
                    "--exclude-standard",
                    "--",
                    ".",
                ],
            )
        })
    };
    let diff = |base| {
        git(
            root,
            &[
                "diff",
                "--relative",
                "--no-renames",
                "--no-ext-diff",
                "--no-textconv",
                "--numstat",
                "-z",
                base,
                "--",
                ".",
            ],
        )
    };
    // A repository with no commit yet has no HEAD: its changes are against the empty tree.
    let diff = diff("HEAD").or_else(|_| diff("4b825dc642cb6eb9a060e54bf8d69288fbee4904"));
    let others = others.join().map_err(|_| "Listing new files failed")?;
    // A folder in no repository has nothing to compare against.
    if others.as_ref().is_err_and(|why| outside_git(why)) {
        return Ok(json!([]));
    }
    let diff = diff?;
    for row in diff.split_terminator('\0') {
        let mut f = row.splitn(3, '\t');
        let mut n = || f.next().and_then(|s| s.parse::<usize>().ok());
        let (add, del) = (n(), n());
        if let Some(name) = f.next() {
            rows.push(json!({"name":name,"add":add,"del":del}))
        }
    }
    for name in others?.split_terminator('\0').take(1000) {
        let add = file(root, name).ok().map(|s| s.lines().count());
        rows.push(json!({"name":name,"add":add,"del":0}));
    }
    Ok(json!(rows))
}

/// [`changes`], kept per folder until a file under it is written, created or removed, or git's HEAD, branch or index
/// moves, and for [`CHANGES_FOR`] at most: a live run's window asks on each of its refreshes.
pub fn changes_kept(root: &Path) -> R<Value> {
    static KEPT: Listings<Value> = Listings::with(EDITS);
    if !root.is_dir() {
        return Err("Folder not found".into());
    }
    Ok((*KEPT.get(root, changes)?).clone())
}
/// One changed file as a patch with three lines of context, for a window too narrow or too far away for both whole
/// files. Only a file [`changes`] lists has one, so a name never reaches the rest of the folder. `cut`: the end is missing.
pub fn patch(root: &Path, name: &str) -> R<Value> {
    const MOST: usize = 256 * 1024;
    // Resolved once: what git checks and what is read stay in one folder, even if a link to it is moved meanwhile.
    let root = &sequence_core::checkpoint::plain(&root.canonicalize().map_err(e)?);
    let listed = changes_kept(root)?;
    let row = listed
        .as_array()
        .and_then(|rows| rows.iter().find(|r| r["name"] == name))
        .ok_or("That file has no changes now.")?;
    let literal = format!(":(literal){name}");
    // A repository with no commit yet has no HEAD: its changes are against the empty tree.
    let base = match git(root, &["rev-parse", "--verify", "--quiet", "HEAD"]) {
        Ok(_) => "HEAD",
        Err(_) => "4b825dc642cb6eb9a060e54bf8d69288fbee4904",
    };
    let (mut text, ended) = git_prefix(
        root,
        &[
            "diff",
            "--relative",
            "--no-renames",
            "--no-ext-diff",
            "--no-textconv",
            "--no-color",
            "-U3",
            base,
            "--",
            &literal,
        ],
    )?;
    if text.is_empty() {
        // Git has no patch for a file it does not track yet: every line of it is new. The kept list may be older than
        // the folder, so git says so again; and it is opened without following a link to a file git leaves out.
        let still = ["ls-files", "--others", "--exclude-standard", "--", &literal];
        if git(root, &still)?.is_empty() {
            return Err("That file has no changes now.".into());
        }
        let new = sequence_core::history_import::read_selected(&root.join(name), 1024 * 1024)
            .map_err(|why| format!("That file cannot be shown: {why}."))?;
        let new = (String::from_utf8(new).ok())
            .filter(|s| !s.contains('\0'))
            .ok_or("Binary file")?;
        text = format!("@@ -0,0 +1,{} @@\n", new.lines().count());
        for line in new.lines() {
            text.push('+');
            text.push_str(line);
            text.push('\n');
        }
    }
    let cut = ended || text.len() > MOST;
    if cut {
        text.truncate(text.floor_char_boundary(MOST.min(text.len())));
        text.truncate(text.rfind('\n').map_or(0, |i| i + 1));
    }
    // The hunks alone: the header repeats the name.
    let from = text.find("@@ ").unwrap_or(text.len());
    Ok(json!({"add": row["add"], "del": row["del"], "text": &text[from..], "cut": cut}))
}
pub fn read(root: &Path, name: &str) -> R<Value> {
    if !Path::new(name)
        .components()
        .all(|c| matches!(c, std::path::Component::Normal(_)))
    {
        return Err("Invalid file name".into());
    }
    let after = if root.join(name).exists() {
        file(root, name)?
    } else {
        String::new()
    };
    let object = format!("HEAD:./{name}");
    let size = git(root, &["cat-file", "-s", &object]);
    let before = if let Ok(n) = size {
        if n.trim().parse::<usize>().map_err(e)? > 1_048_576 {
            return Err("Original larger than 1 MiB".into());
        }
        git(root, &["cat-file", "blob", &object])?
    } else {
        String::new()
    };
    Ok(json!({"before":before,"after":after}))
}

use seq_shell::peers::thread_files::{self as remote, Host};

/// The computer that runs thread `p.thread` when it is another one's: what the window shows of it comes from there,
/// never from a folder on this computer.
pub fn host(api: &Api, p: &Value) -> R<Option<Host>> {
    match p["thread"].as_str() {
        Some(t) => remote::host_of(api, t.parse().map_err(e)?),
        None => Ok(None),
    }
}

/// A thread's picture, page or text file (`p.path`, in its folder): from the computer that runs it.
pub fn thread_file(api: &Api, p: &Value) -> R<Value> {
    let path = p["path"].as_str().ok_or("Missing path")?;
    let (mime, bytes) = match host(api, p)? {
        Some(h) => remote::thread_file(api, &h, path)?,
        None => remote::local_file(&folder(api, p)?, path)?,
    };
    Ok(remote::encoded(&mime, &bytes))
}

/// A file of thread `p.thread`, one this computer runs (or of the chosen project), for the system to open or show in
/// its folder: its real path here, size and last change, whatever its bytes, and whether the system's own app may open
/// it. Never for a copy of another computer's thread ([`here`]): its file is there.
pub fn locate(api: &Api, p: &Value) -> R<Value> {
    let path = p["path"].as_str().ok_or("Missing path")?;
    located(&folder(api, p)?, path)
}

/// Card actions take an identity, never a renderer-supplied path or project.
pub fn output(api: &Api, p: &Value) -> R<Value> {
    let tid = p["thread"]
        .as_str()
        .ok_or("Missing thread")?
        .parse::<i64>()
        .map_err(e)?;
    let missing = "No such output in this thread";
    if p.as_object().is_none_or(|o| o.len() != 2) {
        return Err(missing.into());
    }
    let folder = {
        let db = api.store.lock().map_err(e)?;
        remote::local_folder(&db, tid)?
    };
    let (path, artifact) = if let Some(id) = p["artifact_id"].as_i64() {
        let a = api
            .reads(move |db| db.artifact(id).map_err(e))?
            .filter(|a| a.thread_id == tid)
            .ok_or(missing)?;
        if a.path.is_empty() {
            return stored_output(api, &a);
        }
        (a.path.clone(), Some(a))
    } else {
        let id = p["message_id"].as_i64().ok_or(missing)?;
        let rows = api.reads(move |db| {
            db.messages_between(tid, id, id.saturating_add(1))
                .map_err(e)
        })?;
        let row = rows
            .first()
            .filter(|m| m.kind == "widget" && m.role != "user")
            .ok_or(missing)?;
        let event: Value = serde_json::from_str(&row.body).map_err(e)?;
        if event["type"] != "widget" || event["kind"] != "file" {
            return Err(missing.into());
        }
        (
            event["data"]["path"].as_str().ok_or(missing)?.to_owned(),
            None,
        )
    };
    // Windows can authenticate to a remote share during canonicalization, before containment is checked.
    // Published files can carry Rust's canonical drive prefix. Do not unwrap UNC or device paths.
    #[cfg(windows)]
    let path = match path.strip_prefix(r"\\?\") {
        Some(local)
            if matches!(
                local.as_bytes(),
                [b'a'..=b'z' | b'A'..=b'Z', b':', b'\\', ..]
            ) =>
        {
            local.to_owned()
        }
        _ => path,
    };
    let drive = cfg!(windows)
        && matches!(
            path.as_bytes(),
            [b'a'..=b'z' | b'A'..=b'Z', b':', b'/' | b'\\', ..]
        );
    let tail = if drive { &path[2..] } else { &path };
    if path.trim() != path
        || tail.contains(':')
        || (cfg!(windows) && path.starts_with('/'))
        || path.starts_with('\\')
        || path.starts_with("//")
        || path.starts_with("/\\")
        || path.split(['/', '\\']).any(|part| part == "..")
    {
        return Err(missing.into());
    }
    let folder = PathBuf::from(folder.ok_or(missing)?);
    #[cfg(windows)]
    if !matches!(folder.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), std::path::Prefix::Disk(_) | std::path::Prefix::VerbatimDisk(_)))
    {
        return Err(missing.into());
    }
    let root = sequence_core::envapi::real(&folder).ok_or(missing)?;
    let named = root.join(&path);
    let (_, own) = sequence_core::runfolder::own_folders()?;
    if sequence_core::envapi::thread::output_missing(&root, &named, &own).map_err(|e| e.message)? {
        let a = artifact.ok_or("File not found")?;
        let ext = named
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        if !matches!(
            (ext.as_str(), a.language.as_str()),
            ("html" | "htm", "html")
                | ("md" | "markdown", "md" | "markdown")
                | ("txt", "text")
                | ("json", "json")
                | ("csv", "csv")
                | ("tsv", "tsv")
                | ("svg", "svg")
        ) {
            return Err("File not found".into());
        }
        return stored_output(api, &a);
    }
    // Finder treats an application bundle as a single item. Only a real bundle directory may be revealed.
    #[cfg(target_os = "macos")]
    if path.to_ascii_lowercase().ends_with(".app") {
        let real = named.canonicalize().map_err(e)?;
        let meta = real.symlink_metadata().map_err(e)?;
        if real != named {
            return Err(missing.into());
        }
        if meta.is_dir() {
            return Ok(
                json!({"root":root, "path":real, "size":meta.len(), "opens":false, "probe":null, "modified":null}),
            );
        }
    }
    let mut found = located(&root, &path)?;
    found["root"] = json!(root);
    Ok(found)
}

/// A published document may exist only in the store. Never overwrite a changed copy or follow a planted link.
fn stored_output(api: &Api, a: &sequence_core::artifacts::Artifact) -> R<Value> {
    use std::fs;
    use std::io::Write;
    let changed = "Stored output is unavailable";
    let digest = sequence_core::proof::sha256_hex(a.content.as_bytes());
    // Only pathless legacy publications predate full-content fingerprints.
    let legacy = a.path.is_empty() && a.sha256.is_empty() && a.size == 0;
    if a.truncated
        || a.content.is_empty()
        || (!legacy && (a.size != a.content.len() as i64 || digest != a.sha256))
    {
        return Err("Stored output is incomplete".into());
    }
    let store = api
        .trace_db_path
        .as_deref()
        .and_then(Path::parent)
        .and_then(sequence_core::envapi::real)
        .ok_or(changed)?;
    let ext = match a.language.as_str() {
        "markdown" | "md" => "md",
        "html" | "svg" | "json" | "csv" | "tsv" => &a.language,
        _ => "txt",
    };
    let title: String = a
        .title
        .chars()
        .filter(|c| c.is_alphanumeric() || " -_.".contains(*c))
        .take(48)
        .collect();
    let stem = title
        .trim()
        .trim_end_matches(&format!(".{ext}"))
        .trim_matches('.');
    let name = format!("{}.{ext}", if stem.is_empty() { "Document" } else { stem });
    let base = format!("output-{}-{}", a.id, digest);
    let mut index = 0u64;
    loop {
        let root = store.join(if index == 0 {
            base.clone()
        } else {
            format!("{base}-{index}")
        });
        match fs::create_dir(&root) {
            Ok(()) => (),
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => (),
            Err(err) => return Err(e(err)),
        }
        if sequence_core::envapi::real(&root).as_ref() != Some(&root) {
            return Err(changed.into());
        }
        let path = root.join(&name);
        let mut options = fs::OpenOptions::new();
        options.create_new(true).write(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o400);
        match options.open(&path) {
            Ok(mut file) => {
                file.write_all(a.content.as_bytes()).map_err(e)?;
                #[cfg(windows)]
                {
                    let mut permissions = file.metadata().map_err(e)?.permissions();
                    permissions.set_readonly(true);
                    file.set_permissions(permissions).map_err(e)?;
                }
            }
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => (),
            Err(err) => return Err(e(err)),
        }
        if sequence_core::envapi::real(&path).as_ref() != Some(&path) || !path.is_file() {
            return Err(changed.into());
        }
        if let Some((meta, probe)) =
            sequence_core::envapi::thread::verified_export(&path, a.content.as_bytes())
                .map_err(e)?
        {
            let mut found = file_info(&path, meta, probe);
            found["root"] = json!(path.parent().ok_or(changed)?);
            found["stored"] = json!(true);
            return Ok(found);
        }
        index += 1;
    }
}

fn located(root: &Path, path: &str) -> R<Value> {
    use sequence_core::envapi::thread as at;
    let (_, own) = sequence_core::runfolder::own_folders()?;
    let (real, meta, probe) = at::thread_path(root, path, &own).map_err(|e| e.message)?;
    Ok(file_info(&real, meta, probe))
}

fn file_info(real: &Path, meta: std::fs::Metadata, probe: Option<String>) -> Value {
    let opens = probe.is_some();
    let modified = (meta.modified().ok())
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as u64);
    json!({"path": real.to_string_lossy(), "size": meta.len(), "opens": opens, "modified": modified, "probe": probe})
}

/// A picture pasted into thread `p.thread` (`p.path`, as its prompt names it): from the computer that runs it, read
/// from its attachments folder (`dir` here).
pub fn pasted_picture(api: &Api, p: &Value, dir: Option<&Path>) -> R<Value> {
    let path = p["path"].as_str().ok_or("Missing path")?;
    let (mime, bytes) = match host(api, p)? {
        Some(h) => remote::pasted_picture(api, &h, path)?,
        None => {
            let id = p["thread"].as_str().ok_or("Missing thread")?;
            remote::local_pasted(api, id.parse().map_err(e)?, dir, path)?
        }
    };
    Ok(remote::encoded(&mime, &bytes))
}

/// [`read`] for a thread another computer runs: its file as it is there. That computer's git is not asked, so there
/// is no `before` to compare with.
pub fn read_remote(api: &Api, h: &Host, name: &str) -> R<Value> {
    let (mime, bytes) = remote::thread_file(api, h, name)?;
    if mime.starts_with("image/") {
        return Err("That file is a picture, not text".into());
    }
    let after = String::from_utf8(bytes).map_err(|_| "That file is not text")?;
    Ok(json!({"before":null,"after":after}))
}

/// Where a thread runs, for the window: null for this computer, else the thread and whether that computer is linked
/// now.
pub fn host_state(api: &Api, p: &Value) -> Value {
    let online = match host(api, p) {
        Ok(None) => return Value::Null,
        Ok(Some(h)) => remote::online(api, &h),
        Err(_) => false,
    };
    json!({"thread": p["thread"], "online": online})
}

/// The branch checked out at `root`, from git's HEAD file: a live run's window asks on every refresh, and a git process
/// costs ~40 ms to start on Windows. Null when HEAD is detached or `root` is in no checkout; git answers only for a HEAD
/// the file cannot name (a reftable repository's, a bare one).
pub fn branch(root: &Path) -> Value {
    if !root.is_dir() {
        return Value::Null;
    }
    match git_dir(root) {
        Ok(None) if !root.join("HEAD").is_file() => return Value::Null,
        Ok(Some(dir)) => {
            if let Ok(head) = git_head(&dir) {
                let head = head.trim();
                match head.strip_prefix("ref: refs/heads/") {
                    Some(name) if name != ".invalid" => return json!(name),
                    None if !head.starts_with("ref: ") => return Value::Null,
                    _ => {}
                }
            }
        }
        _ => {}
    }
    json!(git(root, &["symbolic-ref", "--quiet", "--short", "HEAD"])
        .ok()
        .map(|s| s.trim().to_owned()))
}

// Only edit steps own files. A dirty worktree alone cannot attribute a file to a turn.
pub fn turn_changes(root: Option<&Path>, rows: &[sequence_core::store::Message]) -> Value {
    use std::collections::{BTreeMap, HashMap};
    let mut runs = HashMap::new();
    let mut current = None;
    let mut edits = BTreeMap::new();
    for row in rows {
        if row.role == "user" {
            current = Some(row.id);
            if let Some(run) = row.run_id.as_ref() {
                runs.insert(run, row.id);
            }
            continue;
        }
        let Some(turn) = row
            .run_id
            .as_ref()
            .and_then(|r| runs.get(r).copied())
            .or(current)
        else {
            continue;
        };
        if row.kind != "step" {
            continue;
        }
        let Ok(step) = serde_json::from_str::<Value>(&row.body) else {
            continue;
        };
        if step["kind"] != "edit" {
            continue;
        }
        let Some(target) = step["target"].as_str().filter(|s| !s.is_empty()) else {
            continue;
        };
        // Keep deleted files too: check the reported name without opening the target.
        let path = Path::new(target);
        let relative = root
            .and_then(|dir| path.strip_prefix(dir).ok())
            .unwrap_or(path);
        let name = relative.to_string_lossy().replace('\\', "/");
        let name = name.trim_start_matches("./");
        if name.is_empty()
            || name.as_bytes().get(1) == Some(&b':')
            || !Path::new(name)
                .components()
                .all(|c| matches!(c, Component::Normal(_)))
        {
            continue;
        }
        let key = (
            turn,
            name.to_owned(),
            step["id"]
                .as_str()
                .map(str::to_owned)
                .unwrap_or_else(|| format!("row:{}", row.id)),
        );
        if step["status"] == "failed" {
            edits.remove(&key);
            continue;
        }
        let counts = edits.entry(key).or_insert((None, None));
        counts.0 = step["added"].as_u64().or(counts.0);
        counts.1 = step["removed"].as_u64().or(counts.1);
    }
    let mut totals = BTreeMap::new();
    for ((turn, name, _), (add, del)) in edits {
        let counts = totals
            .entry((turn, name))
            .or_insert((Some(0u64), Some(0u64)));
        counts.0 = counts.0.zip(add).map(|(a, b)| a.saturating_add(b));
        counts.1 = counts.1.zip(del).map(|(a, b)| a.saturating_add(b));
    }
    let mut git_rows = HashMap::new();
    if totals
        .iter()
        .any(|((id, _), (a, d))| Some(*id) == current && (a.is_none() || d.is_none()))
    {
        if let Some(Value::Array(rows)) = root.and_then(|dir| changes_kept(dir).ok()) {
            for row in rows {
                if let Some(name) = row["name"].as_str() {
                    git_rows.insert(name.to_owned(), row);
                }
            }
        }
    }
    let mut turns = BTreeMap::new();
    for ((id, name), (add, del)) in totals {
        let fallback = git_rows
            .get(&name)
            .filter(|_| Some(id) == current && (add.is_none() || del.is_none()));
        turns.entry(id).or_insert_with(Vec::new).push(json!({
            "name":name,"add":add.or_else(||fallback?["add"].as_u64()),"del":del.or_else(||fallback?["del"].as_u64()),
            "source":if fallback.is_some() {"worktree"} else {"step"}
        }));
    }
    json!(turns
        .into_iter()
        .map(|(id, files)| json!({"id":id,"files":files}))
        .collect::<Vec<_>>())
}

#[cfg(test)]
use tests::git;

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use remote::NOT_LOCAL;

    thread_local!(static GITS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) });

    pub(super) fn git(root: &Path, args: &[&str]) -> R<String> {
        GITS.with(|n| n.set(n.get() + 1));
        run_git(root, args)
    }

    #[test]
    fn a_patch_is_only_of_a_changed_file() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let run = |args: &[&str]| run_git(root, args).unwrap();
        run(&["init", "-q"]);
        std::fs::write(root.join("a.txt"), "one\ntwo\nthree\n").unwrap();
        std::fs::write(root.join("same.txt"), "quiet\n").unwrap();
        run(&["add", "."]);
        run(&[
            "-c",
            "user.name=T",
            "-c",
            "user.email=t@example.invalid",
            "commit",
            "-qm",
            "start",
        ]);
        std::fs::write(root.join("a.txt"), "one\n2\nthree\n").unwrap();
        std::fs::write(root.join("[new].txt"), "hello\n").unwrap();
        let edited = patch(root, "a.txt").unwrap();
        assert_eq!(edited["add"], 1);
        let text = edited["text"].as_str().unwrap();
        assert!(
            text.starts_with("@@ ") && text.contains("\n-two\n+2\n"),
            "{text}"
        );
        assert_eq!(
            patch(root, "[new].txt").unwrap()["text"],
            "@@ -0,0 +1,1 @@\n+hello\n"
        );
        for name in ["same.txt", "../a.txt", ".git/config", "none.txt"] {
            assert!(patch(root, name).is_err(), "{name}");
        }
    }

    /// Hiding a file from git hides it from a phone: neither a link to it nor a list read before it was ignored helps.
    #[test]
    fn a_patch_never_shows_a_file_git_leaves_out() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        run_git(root, &["init", "-q"]).unwrap();
        std::fs::write(root.join(".gitignore"), "secret.env\n").unwrap();
        std::fs::write(root.join("secret.env"), "hidden\n").unwrap();
        // In place before the first list: a new file reaches a kept one only once the watcher tells.
        std::fs::write(root.join("late.env"), "hidden\n").unwrap();
        #[cfg(unix)]
        let linked = std::os::unix::fs::symlink("secret.env", root.join("link.txt"));
        #[cfg(windows)]
        let linked = std::os::windows::fs::symlink_file("secret.env", root.join("link.txt"));
        if linked.is_ok() {
            let shown = patch(root, "link.txt");
            assert!(shown.is_err(), "{shown:?}");
        }
        assert!(
            patch(root, "late.env").is_ok(),
            "control: new and not ignored"
        );
        std::fs::write(root.join(".gitignore"), "*.env\n").unwrap();
        assert!(patch(root, "late.env").is_err());
    }

    /// A change too long to read whole is cut, never compared with nothing.
    #[test]
    fn a_huge_change_is_cut_and_still_against_the_last_commit() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        run_git(root, &["init", "-q"]).unwrap();
        std::fs::write(root.join("big.txt"), "0123456789abcdef\n".repeat(550_000)).unwrap();
        run_git(root, &["add", "."]).unwrap();
        let commit = [
            "-c",
            "user.name=T",
            "-c",
            "user.email=t@example.invalid",
            "commit",
            "-qm",
            "start",
        ];
        run_git(root, &commit).unwrap();
        std::fs::write(root.join("big.txt"), "small\n").unwrap();
        let shown = patch(root, "big.txt").unwrap();
        assert_eq!(shown["cut"], true);
        assert!(shown["text"]
            .as_str()
            .unwrap()
            .contains("\n-0123456789abcdef\n"));
    }

    /// A folder is listed once while nothing under it changes (git's own folder included); a file created or removed
    /// under it is in the next list, and only the folders listed last are kept.
    #[test]
    fn a_folders_list_is_kept_until_a_file_comes_or_goes() {
        use std::sync::atomic::AtomicUsize;
        let dir = std::env::temp_dir().join(format!("seq-bridge-listings-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".git")).unwrap();
        std::fs::write(dir.join("a.txt"), "a").unwrap();
        let runs = AtomicUsize::new(0);
        let list = |root: &Path| {
            runs.fetch_add(1, Ordering::SeqCst);
            let mut v: Vec<String> = std::fs::read_dir(root)
                .unwrap()
                .map(|f| f.unwrap().file_name().to_string_lossy().into_owned())
                .filter(|n| n != ".git")
                .collect();
            v.sort();
            Ok(v)
        };
        let kept = Listings::new();
        assert_eq!(*kept.get(&dir, list).unwrap(), ["a.txt"]);
        // macOS FSEvents can replay the setup writes from lines above after `watch` starts;
        // let the fresh watcher settle, then verify `.git/index` writes trigger zero re-lists.
        #[cfg(target_os = "macos")]
        {
            // wait: macOS FSEvents can replay the setup writes above right after `watch` starts.
            std::thread::sleep(Duration::from_millis(300));
            assert_eq!(*kept.get(&dir, list).unwrap(), ["a.txt"]);
        }
        let baseline = runs.load(Ordering::SeqCst);
        std::fs::write(dir.join(".git").join("index"), "rewritten by git status").unwrap();
        // wait: a real file watcher delivers the .git write (or nothing) in its own time; no event says "none came".
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(*kept.get(&dir, list).unwrap(), ["a.txt"]);
        assert_eq!(
            runs.load(Ordering::SeqCst),
            baseline,
            "listed again with no file changed"
        );
        let until = |want: &[&str]| {
            let end = Instant::now() + Duration::from_secs(10);
            loop {
                let got = kept.get(&dir, list).unwrap();
                if *got == want || Instant::now() > end {
                    return got;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
        };
        std::fs::write(dir.join("b.txt"), "b").unwrap();
        assert_eq!(*until(&["a.txt", "b.txt"]), ["a.txt", "b.txt"]);
        std::fs::remove_file(dir.join("a.txt")).unwrap();
        assert_eq!(*until(&["b.txt"]), ["b.txt"]);
        // Beside the folder, not in it: a folder made inside it would make its list stale.
        let others: Vec<PathBuf> = (0..KEEP)
            .map(|i| dir.with_extension(format!("other{i}")))
            .collect();
        for d in &others {
            std::fs::create_dir_all(d).unwrap();
            kept.get(d, |_| Ok(vec![])).unwrap();
        }
        assert_eq!(kept.0.lock().unwrap().len(), KEEP, "at most KEEP folders");
        let before = runs.load(Ordering::SeqCst);
        kept.get(&dir, list).unwrap();
        assert_eq!(
            runs.load(Ordering::SeqCst),
            before + 1,
            "the oldest folder was let go"
        );
        let _ = std::fs::remove_dir_all(&dir);
        for d in &others {
            let _ = std::fs::remove_dir_all(d);
        }
    }
    #[test]
    fn changes_are_edits_against_head_and_new_files_even_before_the_first_commit() {
        let dir = std::env::temp_dir().join(format!("seq-bridge-changes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let run = |args: &[&str]| {
            let who = ["-c", "user.name=t", "-c", "user.email=t@example.invalid"];
            git(&dir, &[&who[..], args].concat()).unwrap();
        };
        run(&["init", "-q"]);
        std::fs::write(dir.join("a.txt"), "one\ntwo\n").unwrap();
        let new_a = json!([{"name":"a.txt","add":2,"del":0}]);
        assert_eq!(changes(&dir).unwrap(), new_a, "untracked, no commit");
        run(&["add", "a.txt"]);
        assert_eq!(changes(&dir).unwrap(), new_a, "staged, no commit");
        run(&["commit", "-qm", "first"]);
        assert_eq!(changes(&dir).unwrap(), json!([]));
        std::fs::write(dir.join("a.txt"), "one\nthree\n").unwrap();
        std::fs::write(dir.join("b.txt"), "new\n").unwrap();
        assert_eq!(
            changes(&dir).unwrap(),
            json!([{"name":"a.txt","add":1,"del":1},{"name":"b.txt","add":1,"del":0}])
        );
        assert!(changes(&dir.join("missing")).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
    /// A throwaway repository on branch `trunk` with `a.txt` ("one\ntwo\n") committed.
    fn repo(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("seq-bridge-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        in_git(&dir, &["init", "-q"]);
        in_git(&dir, &["symbolic-ref", "HEAD", "refs/heads/trunk"]);
        std::fs::write(dir.join("a.txt"), "one\ntwo\n").unwrap();
        in_git(&dir, &["add", "a.txt"]);
        in_git(&dir, &["commit", "-qm", "first"]);
        dir
    }
    fn in_git(dir: &Path, args: &[&str]) {
        let who = [
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@example.invalid",
            "-c",
            "commit.gpgsign=false",
        ];
        git(dir, &[&who[..], args].concat()).unwrap();
    }
    /// The git processes this thread started so far.
    fn gits() -> usize {
        GITS.with(|n| n.get())
    }
    /// The branch comes from git's own files with no git process (a live run's window asks on every refresh): a branch,
    /// one just checked out, a folder inside the checkout, a linked worktree; null when detached or in no checkout.
    /// Only a HEAD file that names no branch the files can say (a reftable repository's) asks git.
    #[test]
    fn the_branch_is_read_without_starting_git() {
        let dir = repo("branch");
        let read = |root: &Path| {
            let before = gits();
            let name = branch(root);
            (name, gits() - before)
        };
        assert_eq!(read(&dir), (json!("trunk"), 0));
        std::fs::create_dir_all(dir.join("src/deep")).unwrap();
        assert_eq!(read(&dir.join("src/deep")), (json!("trunk"), 0));
        in_git(&dir, &["checkout", "-q", "-b", "feature/x"]);
        assert_eq!(read(&dir), (json!("feature/x"), 0), "just checked out");
        let wt = dir.with_extension("wt");
        let _ = std::fs::remove_dir_all(&wt);
        in_git(
            &dir,
            &["worktree", "add", "-q", "-b", "side", wt.to_str().unwrap()],
        );
        assert_eq!(read(&wt), (json!("side"), 0), "a linked worktree");
        in_git(&dir, &["checkout", "-q", "--detach"]);
        assert_eq!(read(&dir), (Value::Null, 0), "detached");
        let plain = dir.with_extension("plain");
        std::fs::create_dir_all(&plain).unwrap();
        assert_eq!(read(&plain), (Value::Null, 0), "in no checkout");
        assert_eq!(read(&dir.join("missing")), (Value::Null, 0), "no folder");
        let table = dir.with_extension("reftable");
        std::fs::create_dir_all(table.join(".git")).unwrap();
        std::fs::write(table.join(".git/HEAD"), "ref: refs/heads/.invalid\n").unwrap();
        assert_eq!(read(&table).1, 1, "git says which branch");
        for d in [&dir, &wt, &plain, &table] {
            let _ = std::fs::remove_dir_all(d);
        }
    }
    fn no_git_cache(root: &Path) {
        let kept = Listings::with(EDITS);
        for n in 1..=2 {
            let answer = kept.get(root, |_| Ok(n)).unwrap();
            assert_eq!(*answer, n, "invalid metadata must force a fresh Git lookup");
        }
        assert!(kept.0.lock().unwrap().is_empty());
    }

    #[test]
    fn git_metadata_rejects_unsafe_head_paths_before_joining_them() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path().join("work");
        std::fs::create_dir_all(root.join(".git/refs/heads")).unwrap();
        let outside = t.path().join("outside");
        std::fs::write(&outside, "outside the repository").unwrap();
        for target in [
            "../../outside",
            "refs/heads/../../../../outside",
            outside.to_str().unwrap(),
            "refs/heads/topic..x",
            "refs/heads/x\\y",
            "refs/heads/x\0y",
            "refs/heads//x",
            "refs/heads/C:/x",
        ] {
            std::fs::write(root.join(".git/HEAD"), format!("ref: {target}\n")).unwrap();
            assert_eq!(
                sequence_core::worktree::branch_at(&root),
                None,
                "{target:?}"
            );
            let before = gits();
            branch(&root);
            assert_eq!(gits() - before, 1, "ask Git for {target:?}");
            no_git_cache(&root);
        }
    }

    #[test]
    fn git_metadata_falls_back_for_oversized_and_non_regular_files() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path();
        let dot = root.join(".git");
        let large = " ".repeat(64 * 1024 + 1);
        std::fs::write(&dot, &large).unwrap();
        let before = gits();
        branch(root);
        assert_eq!(gits() - before, 1, "oversized .git");
        no_git_cache(root);
        std::fs::remove_file(&dot).unwrap();
        std::fs::create_dir_all(dot.join("refs/heads")).unwrap();
        std::fs::create_dir(dot.join("reftable")).unwrap();
        let head = dot.join("HEAD");
        std::fs::write(&head, format!("ref: refs/heads/main{large}")).unwrap();
        let before = gits();
        branch(root);
        assert_eq!(gits() - before, 1, "oversized HEAD");
        no_git_cache(root);
        std::fs::write(&head, "ref: refs/heads/main\n").unwrap();
        std::fs::write(dot.join("commondir"), "../..\n").unwrap();
        no_git_cache(root);
        std::fs::remove_file(dot.join("commondir")).unwrap();
        for name in [
            "commondir",
            "refs/heads/main",
            "reftable/tables.list",
            "HEAD",
        ] {
            let path = dot.join(name);
            std::fs::write(&path, &large).unwrap();
            no_git_cache(root);
            std::fs::remove_file(&path).unwrap();
            std::fs::create_dir(&path).unwrap();
            no_git_cache(root);
            std::fs::remove_dir(path).unwrap();
        }
    }

    pub(crate) fn redirect_folder(link: &Path, outside: &Path) {
        #[cfg(unix)]
        std::os::unix::fs::symlink(outside, link).unwrap();
        #[cfg(windows)]
        {
            let mut cmd = Command::new("cmd");
            sequence_core::process::hide_console(&mut cmd);
            cmd.args(["/C", "mklink", "/J"]).arg(link).arg(outside);
            let result =
                sequence_core::process::run_bounded(cmd, Duration::from_secs(5), 4096).unwrap();
            assert!(
                result.success(),
                "{}",
                String::from_utf8_lossy(&result.stderr)
            );
        }
    }

    #[test]
    fn git_metadata_does_not_follow_a_redirected_refs_folder() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path().join("work");
        let outside = t.path().join("outside");
        std::fs::create_dir_all(root.join(".git")).unwrap();
        std::fs::create_dir_all(outside.join("heads")).unwrap();
        std::fs::write(outside.join("heads/main"), "outside").unwrap();
        std::fs::write(root.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
        redirect_folder(&root.join(".git").join("refs"), &outside);
        no_git_cache(&root);
    }

    #[test]
    fn git_metadata_leaves_a_redirected_gitdir_parent_to_git() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path().join("work");
        let outside = t.path().join("outside");
        std::fs::create_dir(&root).unwrap();
        std::fs::create_dir(&outside).unwrap();
        in_git(&outside, &["init", "-q", "--bare", "private"]);
        in_git(
            &outside.join("private"),
            &["symbolic-ref", "HEAD", "refs/heads/topic"],
        );
        let dot = root.join(".git");
        std::fs::write(&dot, "gitdir: ../outside/private\n").unwrap();
        let before = gits();
        assert_eq!(branch(&root), json!("topic"));
        assert_eq!(gits(), before, "a direct pointer needs no Git process");
        assert!(git_state(&root).is_ok());

        let link = root.join("redirect");
        redirect_folder(&link, &outside);
        for pointer in [PathBuf::from("redirect/private"), link.join("private")] {
            std::fs::write(&dot, format!("gitdir: {}\n", pointer.display())).unwrap();
            let before = gits();
            assert_eq!(branch(&root), json!("topic"));
            assert_eq!(gits() - before, 1, "ask Git for {}", pointer.display());
            assert!(sequence_core::worktree::git_dir(&root).is_err());
            assert_eq!(sequence_core::worktree::branch_at(&root), None);
            no_git_cache(&root);
        }
    }

    /// A folder's changes are read once while nothing changes. A commit, a reset or another branch checked out is in the
    /// next answer at once, also in a linked worktree, whose git folder no watcher of the folder sees; so is a new
    /// repository.
    #[test]
    fn kept_changes_follow_commits_and_checkouts_at_once() {
        use std::sync::atomic::AtomicUsize;
        let dir = repo("kept");
        std::fs::write(dir.join("a.txt"), "one\nthree\n").unwrap();
        let edited = json!([{"name":"a.txt","add":1,"del":1}]);
        let runs = AtomicUsize::new(0);
        let read = |root: &Path| {
            runs.fetch_add(1, Ordering::SeqCst);
            changes(root)
        };
        let kept = Listings::with(EDITS);
        assert_eq!(*kept.get(&dir, read).unwrap(), edited);
        #[cfg(target_os = "macos")]
        {
            // wait: macOS FSEvents can replay the setup writes above right after `watch` starts.
            std::thread::sleep(Duration::from_millis(300));
        }
        // Git may refresh its index once as it reads, which is a change to read again for.
        kept.get(&dir, read).unwrap();
        let baseline = runs.load(Ordering::SeqCst);
        for _ in 0..5 {
            assert_eq!(*kept.get(&dir, read).unwrap(), edited);
        }
        // Git writes in its own folder as it works: only HEAD, a branch and the index count.
        std::fs::write(dir.join(".git").join("FETCH_HEAD"), "").unwrap();
        // wait: a real file watcher delivers the .git write (or nothing) in its own time; no event says "none came".
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(*kept.get(&dir, read).unwrap(), edited);
        assert_eq!(
            runs.load(Ordering::SeqCst),
            baseline,
            "read again with nothing changed"
        );
        in_git(&dir, &["commit", "-qam", "second"]);
        assert_eq!(*kept.get(&dir, read).unwrap(), json!([]), "a commit");
        in_git(&dir, &["reset", "-q", "--soft", "HEAD~1"]);
        assert_eq!(*kept.get(&dir, read).unwrap(), edited, "a reset");
        in_git(&dir, &["commit", "-qam", "second"]);
        in_git(&dir, &["branch", "-q", "old", "HEAD~1"]);
        in_git(&dir, &["symbolic-ref", "HEAD", "refs/heads/old"]);
        assert_eq!(*kept.get(&dir, read).unwrap(), edited, "another branch");
        let wt = dir.with_extension("kept-wt");
        let _ = std::fs::remove_dir_all(&wt);
        in_git(
            &dir,
            &[
                "worktree",
                "add",
                "-q",
                "-b",
                "side",
                wt.to_str().unwrap(),
                "trunk",
            ],
        );
        std::fs::write(wt.join("b.txt"), "new\n").unwrap();
        in_git(&wt, &["add", "b.txt"]);
        assert_eq!(
            *kept.get(&wt, read).unwrap(),
            json!([{"name":"b.txt","add":1,"del":0}])
        );
        let key = wt.canonicalize().unwrap();
        assert!(
            kept.0.lock().unwrap().iter().any(|(p, _)| *p == key),
            "the linked worktree stays cacheable"
        );
        in_git(&wt, &["commit", "-qm", "b"]);
        assert_eq!(
            *kept.get(&wt, read).unwrap(),
            json!([]),
            "a worktree's commit"
        );
        let plain = dir.with_extension("kept-plain");
        let _ = std::fs::remove_dir_all(&plain);
        std::fs::create_dir_all(&plain).unwrap();
        std::fs::write(plain.join("c.txt"), "c\n").unwrap();
        assert_eq!(*kept.get(&plain, read).unwrap(), json!([]));
        in_git(&plain, &["init", "-q"]);
        assert_eq!(
            *kept.get(&plain, read).unwrap(),
            json!([{"name":"c.txt","add":1,"del":0}]),
            "a new repository"
        );
        // Kept no longer than CHANGES_FOR, whatever the watcher says.
        let before = runs.load(Ordering::SeqCst);
        for (_, l) in kept.0.lock().unwrap().iter_mut() {
            l.at = Instant::now().checked_sub(CHANGES_FOR).unwrap();
        }
        kept.get(&plain, read).unwrap();
        assert_eq!(runs.load(Ordering::SeqCst), before + 1, "read again");
        for d in [&dir, &wt, &plain] {
            let _ = std::fs::remove_dir_all(d);
        }
    }
    /// A file written (in place, at the same size too), created or removed under the folder is in a later answer: the
    /// watcher says so in its own time.
    #[test]
    fn kept_changes_follow_edits() {
        let dir = repo("edits");
        let kept = Listings::with(EDITS);
        assert_eq!(*kept.get(&dir, changes).unwrap(), json!([]));
        let until = |want: Value| {
            let end = Instant::now() + Duration::from_secs(10);
            loop {
                // Never older than CHANGES_FOR: only the watcher can make the answer stale here.
                for (_, l) in kept.0.lock().unwrap().iter_mut() {
                    l.at = Instant::now();
                }
                let got = (*kept.get(&dir, changes).unwrap()).clone();
                if got == want || Instant::now() > end {
                    return got;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
        };
        std::fs::write(dir.join("a.txt"), "one\nsix\n").unwrap();
        let edited = json!([{"name":"a.txt","add":1,"del":1}]);
        assert_eq!(until(edited.clone()), edited);
        std::fs::write(dir.join("a.txt"), "one\ntwo\n").unwrap();
        assert_eq!(until(json!([])), json!([]), "written back");
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(dir.join("src/b.txt"), "b\n").unwrap();
        let new_b = json!([{"name":"src/b.txt","add":1,"del":0}]);
        assert_eq!(until(new_b.clone()), new_b);
        std::fs::remove_file(dir.join("src/b.txt")).unwrap();
        assert_eq!(until(json!([])), json!([]), "removed");
        let _ = std::fs::remove_dir_all(&dir);
    }
    /// A folder that is no git repository lists its own files (not dependency or hidden folders) and has no changes,
    /// never git's "not a git repository".
    #[test]
    fn a_folder_outside_git_lists_its_files_and_has_no_changes() {
        let dir = std::env::temp_dir().join(format!("seq-bridge-plain-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for sub in ["src", "node_modules/pkg", ".cache"] {
            std::fs::create_dir_all(dir.join(sub)).unwrap();
        }
        for f in ["b.txt", "src/a.rs", "node_modules/pkg/i.js", ".cache/x"] {
            std::fs::write(dir.join(f), "x").unwrap();
        }
        assert_eq!(list(&dir).unwrap(), json!(["b.txt", "src/a.rs"]));
        assert_eq!(changes(&dir).unwrap(), json!([]));
        let _ = std::fs::remove_dir_all(&dir);
    }
    fn api_in(dir: &Path) -> Api {
        let (hub, _) =
            sequence_core::approval::ApprovalHub::new(sequence_core::approval::Mode::Ask);
        Api {
            store: Arc::new(sequence_core::sync::Mutex::new(
                sequence_core::store::Store::open(dir.join("sequence.db")).unwrap(),
            )),
            trace_db_path: None,
            hub,
            socket: Default::default(),
            runs: Default::default(),
            events: Arc::new(seq_shell::NoEvents),
            live: Default::default(),
        }
    }

    /// Thread "Mine" this computer runs and a copy of "Theirs", another computer's thread, both in `folder`: their ids
    /// here.
    fn mine_and_theirs(here: &Api, folder: &str) -> (i64, i64) {
        let app_path = folder.to_owned();
        let mut s = here.store.lock().unwrap();
        s.set_auto_thread_backfill(true);
        let own = s
            .create_thread_as("Mine", "claude", None, "chat", Some(&app_path))
            .unwrap();
        // The other computer's thread, with its folder at the very same path as this computer's.
        let there_dir = tempfile::tempdir().unwrap();
        let mut there =
            sequence_core::store::Store::open(there_dir.path().join("sequence.db")).unwrap();
        there.set_auto_thread_backfill(true);
        let t = there
            .create_thread_as("Theirs", "claude", None, "chat", Some(&app_path))
            .unwrap();
        there.add_message(t, "user", "text", "Take a shot").unwrap();
        let device = there.mem_device().unwrap();
        s.mem_apply(&there.mem_ops_since(&device, 0).unwrap())
            .unwrap();
        // A valid computer key (the Ed25519 base point), so the copy names its computer.
        let key = format!("58{}", "66".repeat(31));
        s.key_thread_owners(|d| (d == device).then(|| key.clone()))
            .unwrap();
        let copy = (s.threads().unwrap().into_iter())
            .find(|t| t.title == "Theirs")
            .unwrap()
            .id;
        (own, copy)
    }

    // The Windows shell starts with /d, so the test runs no user startup commands.
    #[cfg(windows)]
    #[test]
    fn an_open_terminal_refuses_new_input_after_a_remote_pin() {
        let dir = tempfile::tempdir().unwrap();
        let api = Arc::new(api_in(dir.path()));
        let (own, _) = mine_and_theirs(&api, &dir.path().to_string_lossy());
        let (tx, mut rx) = tokio::sync::mpsc::channel(64);
        let terminals = crate::terminal::Terminals::start(api.clone(), tx.clone()).unwrap();
        let mut call = |method: &str, args| {
            terminals
                .submit(1, method.into(), args, tx.clone(), None)
                .unwrap();
            loop {
                let msg = rx.blocking_recv().unwrap();
                if msg["id"] == 1 {
                    return msg["error"]["message"].clone();
                }
            }
        };
        let open = json!({"id":"t","thread":own.to_string(),"rows":25,"cols":80});
        assert_eq!(call("terminal.open", open), Value::Null);
        let input = json!({"id":"t","data":"\u{1b}[1;1R"});
        assert_eq!(call("terminal.write", input.clone()), Value::Null);
        api.store
            .lock()
            .unwrap()
            .set_kv(&format!("run_on:{own}"), "linked")
            .unwrap();
        assert_eq!(call("terminal.write", input), NOT_LOCAL);
        assert_eq!(call("terminal.close", json!({"id":"t"})), Value::Null);
    }

    #[test]
    fn remote_placement_cannot_start_local_project_commands() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("app");
        std::fs::create_dir_all(app.join(".nova")).unwrap();
        std::fs::write(
            app.join(".nova/actions.json"),
            r#"{"actions":[{"name":"Seed","command":"echo seeded","kind":"other"}]}"#,
        )
        .unwrap();
        let api = Arc::new(api_in(dir.path()));
        let path = app.to_string_lossy();
        let (own, copy) = mine_and_theirs(&api, &path);
        let hosted = {
            let s = api.store.lock().unwrap();
            let id = s
                .create_thread_as("Hosted", "claude", None, "chat", Some(&path))
                .unwrap();
            s.resolve_or_create_room(
                id,
                None,
                sequence_core::ids::RoomKind::CodeThread,
                Some("another-host"),
                None,
            )
            .unwrap();
            id
        };
        let side = {
            let s = api.store.lock().unwrap();
            let id = s
                .create_thread_as("Side", "claude", Some(own), "chat", Some(&path))
                .unwrap();
            sequence_core::sessions::set_runs_on(&s, id, "Laptop").unwrap();
            id
        };
        let pin = |key: &str| {
            api.store
                .lock()
                .unwrap()
                .set_kv(&format!("run_on:{own}"), key)
                .unwrap()
        };
        let scope = |id: i64| json!({"thread": id.to_string(), "project": path, "name": "Seed", "id": "test"});
        let ask = || crate::actions::dispatch(&api, "actions.run", &scope(own)).unwrap();
        assert_eq!(ask()["approve"]["command"], "echo seeded");
        pin("linked");
        let (tx, mut rx) = tokio::sync::mpsc::channel(1);
        let terminals = crate::terminal::Terminals::start(api.clone(), tx.clone()).unwrap();
        for id in [hosted, own, side, copy] {
            let p = scope(id);
            for method in [
                "actions.list",
                "actions.run",
                "preview.detect",
                "preview.run",
            ] {
                let result = crate::rpc::dispatch(
                    &api,
                    Default::default(),
                    Default::default(),
                    None,
                    method,
                    p.clone(),
                );
                assert_eq!(result.unwrap_err(), NOT_LOCAL, "{method} on {id}");
            }
            // Omit dimensions so even a regression cannot start a real shell.
            terminals
                .submit(1, "terminal.open".into(), p, tx.clone(), None)
                .unwrap();
            assert_eq!(rx.blocking_recv().unwrap()["error"]["message"], NOT_LOCAL);
        }
        pin("");
        assert_eq!(ask()["approve"]["command"], "echo seeded");
    }

    /// A thread this computer runs shows its own picture through the same reader another computer is answered with;
    /// a copy of another computer's thread never reads this computer's disk, even where the same file sits here, and
    /// with no link to its computer it reads as that computer being offline.
    #[test]
    fn a_copied_thread_never_reads_this_computers_disk() {
        const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("app");
        std::fs::create_dir_all(app.join("shots")).unwrap();
        std::fs::write(app.join("shots").join("home.png"), PNG).unwrap();
        std::fs::write(dir.path().join("beside.png"), PNG).unwrap();
        let here = api_in(dir.path());
        let (own, copy) = mine_and_theirs(&here, &app.to_string_lossy());
        let ask = |thread: i64, path: &str| json!({"thread": thread.to_string(), "path": path});
        let shot = thread_file(&here, &ask(own, "shots/home.png")).unwrap();
        assert_eq!(shot["mime"], "image/png");
        let out = thread_file(&here, &ask(own, "../beside.png")).unwrap_err();
        assert_eq!(out, sequence_core::envapi::thread::NOT_IN_THREAD);
        assert_eq!(
            host_state(&here, &json!({"thread": own.to_string()})),
            Value::Null
        );

        let offline = seq_shell::peers::thread_files::HOST_OFFLINE;
        assert_eq!(
            thread_file(&here, &ask(copy, "shots/home.png")).unwrap_err(),
            offline
        );
        let h = host(&here, &json!({"thread": copy.to_string()}))
            .unwrap()
            .unwrap();
        assert_eq!(
            read_remote(&here, &h, "shots/home.png").unwrap_err(),
            offline
        );
        assert_eq!(
            host_state(&here, &json!({"thread": copy.to_string()})),
            json!({"thread": copy.to_string(), "online": false})
        );
    }
    /// A file of a thread this computer runs is found for the system to open or show, whatever its bytes, by the rules
    /// its reads keep: never outside the thread's folder, never a secret, and a program only ever shown in its folder.
    /// A copy of another computer's thread finds nothing here, even where the same file sits at the same path.
    #[test]
    fn only_a_file_of_a_thread_this_computer_runs_is_found_for_the_system() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("app");
        std::fs::create_dir_all(&app).unwrap();
        std::fs::write(app.join("bundle.zip"), b"PK\x03\x04\0\0").unwrap();
        std::fs::write(app.join("setup.exe"), b"MZ\0\0").unwrap();
        std::fs::write(app.join(".env"), "TOKEN=planted-not-real\n").unwrap();
        std::fs::write(dir.path().join("beside.zip"), b"PK\x03\x04").unwrap();
        let here = api_in(dir.path());
        let (own, copy) = mine_and_theirs(&here, &app.to_string_lossy());
        let ask = |thread: i64, path: &str| json!({"thread": thread.to_string(), "path": path});
        let zip = locate(&here, &ask(own, "bundle.zip")).unwrap();
        assert_eq!((&zip["size"], &zip["opens"]), (&json!(6), &json!(true)));
        // When it last changed, in milliseconds: a preview reads the file again only after it changes.
        let changed = std::fs::metadata(app.join("bundle.zip"))
            .unwrap()
            .modified()
            .unwrap();
        let ms = changed
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis() as u64;
        assert_eq!(zip["modified"], json!(ms));
        let found = std::path::PathBuf::from(zip["path"].as_str().unwrap());
        assert_eq!(
            found.canonicalize().unwrap(),
            app.join("bundle.zip").canonicalize().unwrap()
        );
        assert_eq!(
            locate(&here, &ask(own, "setup.exe")).unwrap()["opens"],
            false
        );
        use sequence_core::envapi::{thread::NOT_IN_THREAD, SECRET};
        assert_eq!(
            locate(&here, &ask(own, "../beside.zip")).unwrap_err(),
            NOT_IN_THREAD
        );
        assert_eq!(locate(&here, &ask(own, ".env")).unwrap_err(), SECRET);
        assert_eq!(
            locate(&here, &ask(copy, "bundle.zip")).unwrap_err(),
            NOT_LOCAL
        );
    }
    /// A picture pasted into a thread this computer runs is read from this computer's attachments folder, only for the
    /// thread whose prompt pasted it; a copy of another computer's thread never reads it here, even where the same
    /// file sits at the same path, and with no link to its computer it reads as that computer being offline.
    #[test]
    fn a_pasted_picture_of_a_copied_thread_never_reads_this_computers_disk() {
        const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";
        let dir = tempfile::tempdir().unwrap();
        let pasted = dir.path().join("attachments");
        std::fs::create_dir_all(&pasted).unwrap();
        let shot = pasted.join("1734300000000-0123456789abcdef01234567.png");
        std::fs::write(&shot, PNG).unwrap();
        let shot = shot.to_string_lossy().into_owned();
        let here = api_in(dir.path());
        let (own, copy) = mine_and_theirs(&here, &dir.path().join("app").to_string_lossy());
        let other = {
            let s = here.store.lock().unwrap();
            for t in [own, copy] {
                s.add_message(t, "user", "text", &format!("Look\n@{shot}"))
                    .unwrap();
            }
            s.create_thread("Other", "claude", None).unwrap()
        };
        let ask = |thread: i64| json!({"thread": thread.to_string(), "path": shot});
        let got = pasted_picture(&here, &ask(own), Some(&pasted)).unwrap();
        assert_eq!(got["mime"], "image/png");
        assert_eq!(
            pasted_picture(&here, &ask(other), Some(&pasted)).unwrap_err(),
            sequence_core::envapi::thread::NOT_PASTED
        );
        assert_eq!(
            pasted_picture(&here, &ask(copy), Some(&pasted)).unwrap_err(),
            seq_shell::peers::thread_files::HOST_OFFLINE
        );
    }
    /// A copy of another computer's thread lists, compares and saves nothing of this computer's folder at the same
    /// path: its files, changes and branches are refused as not here, and its rules file is never written here, by the
    /// editor's save or by a saved rule. The thread this computer runs still lists and saves its own.
    #[test]
    fn a_copied_thread_never_lists_or_writes_this_computers_folder() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("app");
        std::fs::create_dir_all(&app).unwrap();
        std::fs::write(app.join("AGENTS.md"), "# Rules here\n").unwrap();
        let here = Arc::new(api_in(dir.path()));
        let app_path = app.to_string_lossy().into_owned();
        let (own, copy) = mine_and_theirs(&here, &app_path);
        let call = |method: &str, p: Value| {
            crate::rpc::dispatch(
                &here,
                Default::default(),
                Default::default(),
                None,
                method,
                p,
            )
        };
        let of = |thread: i64| json!({"thread": thread.to_string(), "project": app_path});
        let save = |thread: i64, text: &str| {
            let mut p = of(thread);
            p["path"] = json!("AGENTS.md");
            p["text"] = json!(text);
            p
        };

        for method in ["files", "changes", "branches", "branch"] {
            assert_eq!(call(method, of(copy)).unwrap_err(), NOT_LOCAL, "{method}");
        }
        assert_eq!(
            call("rules_save", save(copy, "# Theirs\n")).unwrap_err(),
            NOT_LOCAL
        );
        let mut rule = save(copy, "Always test.");
        rule["append"] = json!(true);
        rule["project"] = Value::Null;
        assert_eq!(call("rules_save", rule).unwrap_err(), NOT_LOCAL);
        assert_eq!(
            std::fs::read_to_string(app.join("AGENTS.md")).unwrap(),
            "# Rules here\n",
            "this computer's file is untouched"
        );

        assert_eq!(call("files", of(own)).unwrap(), json!(["AGENTS.md"]));
        call("rules_save", save(own, "# Mine\n")).unwrap();
        assert_eq!(
            std::fs::read_to_string(app.join("AGENTS.md")).unwrap(),
            "# Mine\n"
        );
    }
    #[test]
    fn edits_stay_on_their_turn_and_repeated_tool_updates_count_once() {
        let row = |id, role: &str, run: &str, body: Value| sequence_core::store::Message {
            id,
            role: role.into(),
            thread_id: 1,
            kind: "step".into(),
            run_id: Some(run.into()),
            created_at: 1,
            body: body.to_string(),
        };
        let step = json!({"id":"a","kind":"edit","target":"src/lib.rs","added":7,"removed":2});
        let rows = vec![
            row(1, "user", "one", step.clone()),
            row(2, "agent", "one", step.clone()),
            row(3, "user", "two", Value::Null),
            row(4, "agent", "one", step),
            row(5, "agent", "two", json!({"kind":"read","target":"readme"})),
            row(
                6,
                "agent",
                "two",
                json!({"kind":"edit","target":"failed","status":"failed"}),
            ),
            row(7, "agent", "two", json!({"kind":"edit","target":"other"})),
        ];
        let turns = turn_changes(None, &rows);
        assert_eq!(
            turns,
            json!([
                {"id":1,"files":[{"name":"src/lib.rs","add":7,"del":2,"source":"step"}]},
                {"id":3,"files":[{"name":"other","add":null,"del":null,"source":"step"}]}
            ])
        );
    }
}
