use seq_shell::{e, Api, R};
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

/// What a thread another computer runs is told when asked for its folder here.
pub const NOT_LOCAL: &str = "That thread runs on another computer: its folder is there, not here.";

/// What a guest's copy of a live coding thread is told when asked for its folder here: its files are the host's.
pub const SHARED_GUEST: &str =
    "This thread runs on the host's computer: its files open from there, not here.";

/// Refuses thread `p.thread` when it is a guest's copy of a live coding thread, or when it is a copy of another computer's thread: nothing of this computer's folder at its
/// path is listed, compared, run or written for it.
pub fn here(api: &Api, p: &Value) -> R<()> {
    let Some(id) = p["thread"].as_str() else {
        return Ok(());
    };
    let id = id.parse::<i64>().map_err(e)?;
    let s = api.store.lock().map_err(e)?;
    if s.thread_owner(id).map_err(e)?.is_some() {
        return Err(NOT_LOCAL.into());
    }
    let guest = s
        .thread(id)
        .map_err(e)?
        .is_some_and(|t| t.agent == "shared")
        && (s.shared_session_for(id).map_err(e)?).is_some_and(|c| c.starts_with("r:s"));
    if guest {
        return Err(SHARED_GUEST.into());
    }
    Ok(())
}

/// The folder a thread this computer runs works in, else the chosen project; never one for a copy ([`here`]).
pub fn folder(api: &Api, p: &Value) -> R<PathBuf> {
    folder_and_project(api, p).map(|(folder, _)| folder)
}

/// [`folder`] and the project it belongs to: a thread's worktree belongs to the project it was made from.
pub fn folder_and_project(api: &Api, p: &Value) -> R<(PathBuf, String)> {
    here(api, p)?;
    let found = if let Some(id) = p["thread"].as_str() {
        let id = id.parse::<i64>().map_err(e)?;
        let s = api.store.lock().map_err(e)?;
        let thread = s.thread(id).map_err(e)?.ok_or("Unknown thread")?;
        let project = seq_shell::live::thread_project(&s, id).unwrap_or_default();
        thread
            .worktree
            .map(|t| t.path)
            .or(thread.project)
            .map(|folder| (folder, project))
    } else {
        api.projects_list()?
            .into_iter()
            .find(|r| Some(&*r.path) == p["project"].as_str())
            .map(|r| (r.path.clone(), r.path))
    };
    found
        .map(|(folder, project)| (PathBuf::from(folder), project))
        .ok_or("Select a project first".into())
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

fn git(root: &Path, args: &[&str]) -> R<String> {
    let mut c = Command::new("git");
    sequence_core::process::hide_console(&mut c);
    c.current_dir(root).args(args);
    let out =
        sequence_core::process::run_bounded(c, std::time::Duration::from_secs(15), 8 * 1024 * 1024)
            .map_err(e)?;
    if !out.success() {
        if out.truncated || out.timed_out {
            return Err("Git output or time limit exceeded".into());
        }
        return Err(String::from_utf8_lossy(&out.stderr).into_owned());
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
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

/// The folders listed last, each kept until a file under it is created, removed or renamed: an `@` mention and a
/// search ask on every keystroke, and each `git ls-files` costs a process start (~40 ms on Windows, more in a big
/// repository).
struct Listings(sequence_core::sync::Mutex<Vec<(PathBuf, Listing)>>);

struct Listing {
    names: Arc<Vec<String>>,
    at: Instant,
    /// Set by the folder's watcher when a file appears, goes or is renamed, or when the watcher fails.
    stale: Arc<AtomicBool>,
    watch: Option<notify::RecommendedWatcher>,
}

/// Folders kept at once, each with its watcher.
const KEEP: usize = 4;
/// What no file event shows (`git add -f`, `git rm --cached`) is seen within this.
const WATCHED_FOR: Duration = Duration::from_secs(30);
/// A folder the watcher cannot watch is listed again after this.
const UNWATCHED_FOR: Duration = Duration::from_secs(2);

impl Listings {
    const fn new() -> Self {
        Listings(sequence_core::sync::Mutex::new(Vec::new()))
    }

    /// `root`'s names: the kept list while it is fresh, else `list(root)`'s, kept. Git's own folder never makes a
    /// list stale: git rewrites its index on a plain `status`.
    fn get(&self, root: &Path, list: impl FnOnce(&Path) -> R<Vec<String>>) -> R<Arc<Vec<String>>> {
        // Kept by the folder's real path; git and the watcher get the path as given (Windows' `\\?\` form is no cwd).
        let key = root.canonicalize().map_err(e)?;
        let kept = {
            let mut slots = self.0.lock().map_err(e)?;
            let at = slots.iter().position(|(p, _)| *p == key);
            let slot = at.map(|i| slots.remove(i));
            if let Some((_, l)) = slot.as_ref().filter(|(_, l)| l.fresh()) {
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
                let watch = watch(root, &key, stale.clone());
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
            },
        ));
        Ok(names)
    }
}

impl Listing {
    fn fresh(&self) -> bool {
        let keep = if self.watch.is_some() {
            WATCHED_FOR
        } else {
            UNWATCHED_FOR
        };
        !self.stale.load(Ordering::SeqCst) && self.at.elapsed() < keep
    }
}

/// Watches `root` (whose real path is `real`) and below; `stale` is set by any event that can change its list of files.
fn watch(root: &Path, real: &Path, stale: Arc<AtomicBool>) -> Option<notify::RecommendedWatcher> {
    use notify::{event::ModifyKind, EventKind, RecursiveMode, Watcher};
    // A write to a file it lists (`Modify(Data)`, Windows' `Modify(Any)`) changes no name: only these do.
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
                matches!(
                    ev.kind,
                    EventKind::Any
                        | EventKind::Other
                        | EventKind::Create(_)
                        | EventKind::Remove(_)
                        | EventKind::Modify(ModifyKind::Name(_))
                ) && !ev.paths.iter().all(|p| in_git(p))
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
    use sequence_core::envapi::thread as at;
    let path = p["path"].as_str().ok_or("Missing path")?;
    let (_, own) = sequence_core::runfolder::own_folders()?;
    let (real, meta, probe) =
        at::thread_path(&folder(api, p)?, path, &own).map_err(|e| e.message)?;
    let opens = probe.is_some();
    let modified = (meta.modified().ok())
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as u64);
    Ok(
        json!({"path": real.to_string_lossy(), "size": meta.len(), "opens": opens, "modified": modified, "probe": probe}),
    )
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

pub fn branch(root: &Path) -> Value {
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
        let path = Path::new(target);
        let name = root
            .and_then(|dir| path.strip_prefix(dir).ok())
            .unwrap_or(path)
            .to_string_lossy()
            .replace('\\', "/");
        let key = (
            turn,
            name,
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
        if let Some(Value::Array(rows)) = root.and_then(|dir| changes(dir).ok()) {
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
mod tests {
    use super::*;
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
