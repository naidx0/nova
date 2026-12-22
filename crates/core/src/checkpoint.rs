//! Checkpoints of a thread's folder: the files as they stood when a turn began, kept so the person can put them back.
//!
//! A checkpoint is a git commit object that no branch points at, under `refs/sequence/checkpoints/<key>/<when>`. It is
//! built in an index file of its own, so taking one never touches the person's index, HEAD, branch or stash. It holds
//! every file git would track (ignored files are left out, as they are from any commit). Restoring first takes a
//! checkpoint of the files as they are, so a restore can itself be undone, then writes the files back and removes the
//! ones made since. A folder outside a git repository has no checkpoints.
use crate::worktree::git_with_input;
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// How many checkpoints one thread keeps; older ones are dropped as new ones are taken.
pub const KEEP: usize = 50;
/// The label of the checkpoint a restore takes of the files it is about to replace.
pub const BEFORE_RESTORE: &str = "Before restoring";
const REFS: &str = "refs/sequence/checkpoints";
const WAIT: Duration = Duration::from_secs(60);
const OUT: usize = 8 * 1024 * 1024;
const LABEL_MAX: usize = 120;

/// One checkpoint: `id` is its place in the thread's order (the time it was taken, in milliseconds).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Checkpoint {
    pub id: String,
    pub commit: String,
    /// Milliseconds since the Unix epoch.
    pub at: u64,
    pub label: String,
}

/// What a restore did: the checkpoint that undoes it, and how many files it changed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Restored {
    pub undo: Checkpoint,
    pub files: usize,
}

fn key_ok(key: &str) -> Result<(), String> {
    match !key.is_empty()
        && key.len() <= 64
        && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
    {
        true => Ok(()),
        false => Err(format!("not a checkpoint key: {key}")),
    }
}

fn run(dir: &Path, args: &[&str], index: Option<&Path>) -> Result<String, String> {
    run_input(dir, args, index, None)
}

fn run_input(
    dir: &Path,
    args: &[&str],
    index: Option<&Path>,
    input: Option<&[u8]>,
) -> Result<String, String> {
    let env: Vec<(&str, &Path)> = index.map(|i| ("GIT_INDEX_FILE", i)).into_iter().collect();
    let out = git_with_input(dir, args, input, WAIT, &env, OUT)?;
    if !out.success() {
        let said = String::from_utf8_lossy(if out.stderr.is_empty() {
            &out.stdout
        } else {
            &out.stderr
        })
        .trim()
        .to_string();
        let what = args
            .iter()
            .find(|a| !a.starts_with('-') && !a.contains('='))
            .copied()
            .unwrap_or_default();
        return Err(format!("git {what} failed: {said}"));
    }
    Ok(String::from_utf8_lossy(&out.stdout)
        .trim_end_matches(['\n', '\r'])
        .to_string())
}

fn is_repo(dir: &Path) -> bool {
    dir.is_dir()
        && run(dir, &["rev-parse", "--is-inside-work-tree"], None).is_ok_and(|s| s == "true")
}

/// Copies the checkout's index to `to` with the index's own modified time. Git trusts a stat entry only when the file's
/// mtime is older than the index's (an entry as new as the index is "racily clean" and its content is hashed again). A
/// copy stamped now (Linux's `std::fs::copy`; macOS keeps the time) made every racily clean entry trusted, so a file
/// rewritten at the same size in the same timestamp tick as its entry was left out of the checkpoint (the flaky
/// `a_checkpoint_hashes_only_what_changed_and_keeps_the_working_tree` on the PC runner, Nov 24).
fn seed(from: &Path, to: &Path) -> bool {
    let Ok(mtime) = std::fs::metadata(from).and_then(|m| m.modified()) else {
        return false;
    };
    std::fs::copy(from, to).is_ok()
        && std::fs::File::options()
            .write(true)
            .open(to)
            .and_then(|f| f.set_modified(mtime))
            .is_ok()
}

/// Strip Windows' verbatim `\\?\` prefix so Git for Windows accepts the path, in `GIT_INDEX_FILE` or as its folder.
pub fn plain(p: &Path) -> PathBuf {
    #[cfg(windows)]
    if let Some(s) = p.to_str() {
        if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
            return PathBuf::from(format!(r"\\{rest}"));
        }
        if let Some(rest) = s.strip_prefix(r"\\?\") {
            return PathBuf::from(rest);
        }
    }
    p.to_path_buf()
}

/// A path `rev-parse --git-path` printed, against `dir`.
fn git_path(dir: &Path, printed: &str) -> PathBuf {
    let p = Path::new(printed);
    if p.is_absolute() {
        plain(p)
    } else {
        plain(dir).components().chain(p.components()).collect()
    }
}

/// What one `rev-parse` says of a folder in a work tree.
struct Probe {
    /// The index file checkpoints are built in: inside this checkout's own git folder, never the person's index.
    index: PathBuf,
    /// The checkout's own index.
    own_index: PathBuf,
    /// `None` before the first commit.
    head: Option<String>,
}

/// `None` when `dir` is not in a git work tree.
fn probe(dir: &Path) -> Option<Probe> {
    if !dir.is_dir() {
        return None;
    }
    let args = [
        "rev-parse",
        "--is-inside-work-tree",
        "--git-path",
        "sequence-checkpoint.index",
        "--git-path",
        "index",
        "--verify",
        "--quiet",
        "HEAD",
    ];
    let out = git_with_input(dir, &args, None, WAIT, &[], OUT).ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let mut lines = text.lines();
    if lines.next() != Some("true") {
        return None;
    }
    let (index, own_index) = (lines.next()?, lines.next()?);
    // With no commit yet, `--verify` fails after the paths are printed.
    let head = lines.next().filter(|h| out.success() && !h.is_empty());
    Some(Probe {
        index: git_path(dir, index),
        own_index: git_path(dir, own_index),
        head: head.map(str::to_string),
    })
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Take a checkpoint of `dir` for `key` (a thread), labelled with what is about to happen. `None` when `dir` is not in
/// a git repository. The person's index, HEAD and branch are not touched.
pub fn take(dir: &Path, key: &str, label: &str) -> Result<Option<Checkpoint>, String> {
    key_ok(key)?;
    let Some(Probe {
        index,
        own_index,
        head,
    }) = probe(dir)
    else {
        return Ok(None);
    };
    // The checkpoints already kept are listed while the new one is built: one git less on the turn's way to its prompt.
    let listed = {
        let (dir, key) = (dir.to_path_buf(), key.to_string());
        std::thread::spawn(move || refs(&dir, &key))
    };
    let _ = std::fs::remove_file(&index);
    // Seeded from the checkout's own index, git's stat cache says which files changed, so `add -A` hashes only those
    // (290 ms to 50 ms a turn on a 3.9k-file repo); with no index of its own, HEAD's tree is the start. The tree is the
    // working tree either way.
    let seeded = seed(&own_index, &index);
    let built = (|| {
        if let (false, Some(h)) = (seeded, &head) {
            run(dir, &["read-tree", h], Some(&index))?;
        }
        run(
            dir,
            &["-c", "core.autocrlf=false", "add", "-A", "--", "."],
            Some(&index),
        )?;
        run(dir, &["write-tree"], Some(&index))
    })();
    let _ = std::fs::remove_file(&index);
    let tree = built?;
    let label: String = label
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(LABEL_MAX)
        .collect();
    let label = if label.is_empty() {
        "Checkpoint".to_string()
    } else {
        label
    };
    let mut args = vec![
        "-c",
        "user.name=Sequence",
        "-c",
        "user.email=checkpoint@sequence.invalid",
        "commit-tree",
        tree.as_str(),
        "-m",
        label.as_str(),
    ];
    if let Some(h) = &head {
        args.extend(["-p", h.as_str()]);
    }
    let commit = run(dir, &args, None)?;
    let before = listed
        .join()
        .map_err(|_| "listing the checkpoints failed".to_string())??;
    // Two checkpoints in one millisecond keep their order: the later one takes the next id.
    let mut at = now_ms();
    if let Some(last) = before.first() {
        at = at.max(last.at + 1);
    }
    let id = format!("{at:013}");
    let name = format!("{REFS}/{key}/{id}");
    // The new ref and the drop of the oldest in one git; should a drop fail, the new ref is still written.
    let mut batch = format!("update {name} {commit}\n");
    for old in before.iter().skip(KEEP - 1) {
        batch.push_str(&format!("delete {REFS}/{key}/{}\n", old.id));
    }
    if run_input(
        dir,
        &["update-ref", "--stdin"],
        None,
        Some(batch.as_bytes()),
    )
    .is_err()
    {
        run(dir, &["update-ref", &name, &commit], None)?;
    }
    Ok(Some(Checkpoint {
        id,
        commit,
        at,
        label,
    }))
}

/// `key`'s checkpoints in `dir`, newest first. Empty outside a git repository.
pub fn list(dir: &Path, key: &str) -> Result<Vec<Checkpoint>, String> {
    key_ok(key)?;
    if !is_repo(dir) {
        return Ok(Vec::new());
    }
    refs(dir, key)
}

/// `key`'s checkpoints in the repository `dir` is in, newest first.
fn refs(dir: &Path, key: &str) -> Result<Vec<Checkpoint>, String> {
    let text = run(
        dir,
        &[
            "for-each-ref",
            "--format=%(refname)%09%(objectname)%09%(contents:subject)",
            &format!("{REFS}/{key}/"),
        ],
        None,
    )?;
    let mut all: Vec<Checkpoint> = text
        .lines()
        .filter_map(|l| {
            let mut f = l.splitn(3, '\t');
            let (name, commit, label) = (f.next()?, f.next()?, f.next().unwrap_or(""));
            let id = name.rsplit('/').next()?.to_string();
            Some(Checkpoint {
                at: id.parse().ok()?,
                id,
                commit: commit.to_string(),
                label: label.to_string(),
            })
        })
        .collect();
    crate::sort::by_key(&mut all, |c| std::cmp::Reverse(c.at));
    Ok(all)
}

/// Put `dir`'s files back as checkpoint `id` of `key` held them. The files as they are now are checkpointed first
/// ([`BEFORE_RESTORE`]), so restoring that one undoes this. Files made since the checkpoint are removed; ignored files
/// are left alone. The person's commits, branch and index are not touched.
pub fn restore(dir: &Path, key: &str, id: &str) -> Result<Restored, String> {
    key_ok(key)?;
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_digit()) {
        return Err(format!("not a checkpoint: {id}"));
    }
    let target = run(
        dir,
        &[
            "rev-parse",
            "--verify",
            "--quiet",
            &format!("{REFS}/{key}/{id}^{{commit}}"),
        ],
        None,
    )
    .map_err(|_| "that checkpoint is gone".to_string())?;
    let undo = take(dir, key, BEFORE_RESTORE)?
        .ok_or_else(|| "this folder is not in a git repository".to_string())?;
    let names = |filter: &str| -> Result<Vec<String>, String> {
        let out = run(
            dir,
            &[
                "diff",
                "--name-only",
                "--no-renames",
                "--relative",
                filter,
                "-z",
                &target,
                &undo.commit,
                "--",
                ".",
            ],
            None,
        )?;
        Ok(out
            .split('\0')
            .filter(|p| !p.is_empty())
            .map(str::to_string)
            .collect())
    };
    let made_since = names("--diff-filter=A")?;
    let changed = names("--diff-filter=ADMT")?.len();
    if changed == 0 {
        return Ok(Restored { undo, files: 0 });
    }
    // Write back every file the checkpoint holds under this folder. A checkpoint of an empty folder holds none.
    let holds = !run(
        dir,
        &["ls-tree", "-r", "--name-only", &target, "--", "."],
        None,
    )?
    .is_empty();
    if holds {
        // Keep line endings verbatim: Git for Windows' default `core.autocrlf=true` would turn LF into CRLF on restore.
        run(
            dir,
            &[
                "-c",
                "core.autocrlf=false",
                "restore",
                &format!("--source={target}"),
                "--worktree",
                "--",
                ".",
            ],
            None,
        )?;
    }
    for rel in made_since {
        let p = Path::new(&rel);
        if p.is_absolute()
            || p.components()
                .any(|c| matches!(c, std::path::Component::ParentDir))
        {
            continue;
        }
        let full = dir.join(p);
        if std::fs::remove_file(&full).is_ok() {
            // Folders the removed file left empty go too, up to the folder itself.
            let mut up = full.parent();
            while let Some(d) = up.filter(|d| *d != dir && d.starts_with(dir)) {
                if std::fs::remove_dir(d).is_err() {
                    break;
                }
                up = d.parent();
            }
        }
    }
    Ok(Restored {
        undo,
        files: changed,
    })
}
