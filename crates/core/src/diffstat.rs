//! What a ticket's branch changed, for the factory page's detail: `git diff --numstat <base>...<branch>` in the ticket's
//! repository, read-only, with a 5 second limit and a cap on what git may print. A branch that is not there is an answer
//! (`found: false`), not an error, because tickets outlive their branches.
use crate::worktree::git_with;
use serde::Serialize;
use std::path::Path;
use std::time::Duration;

/// How long git may run before it is stopped.
pub const TIMEOUT: Duration = Duration::from_secs(5);
/// The files the detail lists, most changed first.
pub const TOP: usize = 6;
/// What git may print before the answer is "too large" (numstat is one short line per file).
const OUT_MAX: usize = 1024 * 1024;

pub const BRANCH_MISSING: &str = "Branch not found";
pub const BASE_MISSING: &str = "Base branch not found";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FileStat {
    pub path: String,
    /// `None` for a binary file, which git counts no lines for.
    pub added: Option<u64>,
    pub removed: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Diffstat {
    pub branch: String,
    pub base: String,
    pub found: bool,
    /// Why nothing is shown when `found` is false.
    pub message: Option<String>,
    pub files: u32,
    pub added: u64,
    pub removed: u64,
    pub top: Vec<FileStat>,
}

impl Diffstat {
    /// The answer for a branch that cannot be read, with the sentence the detail says.
    pub fn missing(branch: &str, base: &str, message: &str) -> Diffstat {
        Diffstat {
            branch: branch.into(),
            base: base.into(),
            found: false,
            message: Some(message.into()),
            files: 0,
            added: 0,
            removed: 0,
            top: vec![],
        }
    }
}

/// `git diff --numstat` of `branch` against `base` (the default branch, `main` else `master`, when `None`).
pub fn diffstat(repo: &Path, base: Option<&str>, branch: &str) -> Result<Diffstat, String> {
    diffstat_with(repo, base, branch, TIMEOUT, OUT_MAX)
}

/// Whether `name` is a commit in `repo`. A name that git would read as an option is never passed to it.
fn has_commit(repo: &Path, name: &str, timeout: Duration) -> Result<bool, String> {
    if name.is_empty() || name.starts_with('-') {
        return Ok(false);
    }
    let spec = format!("{name}^{{commit}}");
    let out = git_with(
        repo,
        &["rev-parse", "--verify", "--quiet", &spec],
        timeout,
        &[],
        4096,
    )?;
    Ok(out.success())
}

fn diffstat_with(
    repo: &Path,
    base: Option<&str>,
    branch: &str,
    timeout: Duration,
    max_out: usize,
) -> Result<Diffstat, String> {
    // The branch as the repository has it: local, else the remote's copy of it.
    let remote = format!("origin/{branch}");
    let head = if has_commit(repo, branch, timeout)? {
        branch
    } else if has_commit(repo, &remote, timeout)? {
        remote.as_str()
    } else {
        return Ok(Diffstat::missing(
            branch,
            base.unwrap_or(""),
            BRANCH_MISSING,
        ));
    };
    let mut base_name = String::new();
    for c in base
        .map(|b| vec![b])
        .unwrap_or_else(|| vec!["main", "master"])
    {
        if has_commit(repo, c, timeout)? {
            base_name = c.to_string();
            break;
        }
    }
    if base_name.is_empty() {
        return Ok(Diffstat::missing(branch, base.unwrap_or(""), BASE_MISSING));
    }
    let range = format!("{base_name}...{head}");
    let out = git_with(
        repo,
        &["diff", "--numstat", "-z", "-M", &range],
        timeout,
        &[],
        max_out,
    )?;
    if out.truncated {
        return Err("The change is too large to list.".into());
    }
    if !out.success() {
        let said: String = String::from_utf8_lossy(&out.stderr)
            .trim()
            .chars()
            .take(300)
            .collect();
        return Err(format!("git diff failed: {said}"));
    }
    // "added\tremoved\tpath\0", or for a rename "added\tremoved\t\0old\0new\0"; a binary file is "-\t-\t".
    let mut files = vec![];
    let mut fields = out
        .stdout
        .split(|b| *b == 0)
        .filter(|f| !f.is_empty())
        .map(|f| String::from_utf8_lossy(f).into_owned());
    while let Some(f) = fields.next() {
        let mut parts = f.splitn(3, '\t');
        let added = parts.next().and_then(|n| n.parse().ok());
        let removed = parts.next().and_then(|n| n.parse().ok());
        let mut path = parts.next().unwrap_or_default().to_string();
        if path.is_empty() {
            fields.next();
            path = fields.next().unwrap_or_default();
        }
        if !path.is_empty() {
            files.push(FileStat {
                path,
                added,
                removed,
            });
        }
    }
    let lines = |f: &FileStat| f.added.unwrap_or(0) + f.removed.unwrap_or(0);
    let mut d = Diffstat::missing(branch, &base_name, "");
    d.found = true;
    d.message = None;
    d.files = u32::try_from(files.len()).unwrap_or(u32::MAX);
    d.added = files.iter().filter_map(|f| f.added).sum();
    d.removed = files.iter().filter_map(|f| f.removed).sum();
    crate::sort::by(&mut files, &|a, b| {
        lines(b).cmp(&lines(a)).then_with(|| a.path.cmp(&b.path))
    });
    files.truncate(TOP);
    d.top = files;
    Ok(d)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::process::Command;

    /// The time, then a count that makes the name this test's own: the clock ticks in microseconds on macOS, so two tests
    /// starting in one tick were given the same folder and the first to finish removed it under the other (ticket 985).
    fn uniq() -> u128 {
        static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        (now << 32) | u128::from(n)
    }

    /// A repository in a temp folder, removed when the test ends.
    struct Repo(PathBuf);
    impl Repo {
        fn new(tag: &str) -> Repo {
            let dir = std::env::temp_dir().join(format!(
                "seq-diffstat-{tag}-{}-{}",
                std::process::id(),
                uniq()
            ));
            std::fs::create_dir_all(&dir).unwrap();
            let r = Repo(dir);
            r.git(&["init", "-q", "-b", "main"]);
            r.git(&["config", "user.email", "t@example.com"]);
            r.git(&["config", "user.name", "T"]);
            r.git(&["config", "commit.gpgsign", "false"]);
            r
        }
        fn git(&self, args: &[&str]) {
            let mut c = Command::new("git");
            crate::process::hide_console(&mut c);
            let out = c.arg("-C").arg(&self.0).args(args).output().unwrap();
            assert!(
                out.status.success(),
                "git {args:?}: {}",
                String::from_utf8_lossy(&out.stderr)
            );
        }
        fn write(&self, name: &str, text: &str) {
            let p = self.0.join(name);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        }
        fn commit(&self, msg: &str) {
            self.git(&["add", "-A"]);
            self.git(&["commit", "-q", "-m", msg]);
        }
    }
    impl Drop for Repo {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// main holds a.txt (3 lines); feat changes a.txt (one line replaced) and adds src/b.txt (4 lines).
    fn with_branch(tag: &str) -> Repo {
        let r = Repo::new(tag);
        r.write("a.txt", "one\ntwo\nthree\n");
        r.commit("base");
        r.git(&["checkout", "-q", "-b", "feat/x"]);
        r.write("a.txt", "one\n2\nthree\n");
        r.write("src/b.txt", "1\n2\n3\n4\n");
        r.commit("work");
        r.git(&["checkout", "-q", "main"]);
        r
    }

    #[test]
    fn a_branch_of_two_files_reads_as_two_files_with_their_lines() {
        let r = with_branch("two");
        let d = diffstat(&r.0, None, "feat/x").unwrap();
        assert!(d.found, "{d:?}");
        assert_eq!((d.files, d.added, d.removed), (2, 5, 1));
        assert_eq!(d.base, "main");
        assert_eq!(d.message, None);
        // Most changed first.
        assert_eq!(
            d.top,
            vec![
                FileStat {
                    path: "src/b.txt".into(),
                    added: Some(4),
                    removed: Some(0)
                },
                FileStat {
                    path: "a.txt".into(),
                    added: Some(1),
                    removed: Some(1)
                },
            ]
        );
    }

    #[test]
    fn the_base_is_the_branch_point_not_the_base_s_newer_work() {
        let r = with_branch("three-dot");
        r.write("later.txt", "main moved on\n");
        r.commit("main moves");
        let d = diffstat(&r.0, Some("main"), "feat/x").unwrap();
        assert_eq!(
            d.files, 2,
            "main's own commit after the branch is not the branch's change: {d:?}"
        );
    }

    #[test]
    fn only_the_six_most_changed_files_are_listed_but_all_are_counted() {
        let r = Repo::new("many");
        r.write("keep.txt", "k\n");
        r.commit("base");
        r.git(&["checkout", "-q", "-b", "feat/many"]);
        for i in 0..8 {
            r.write(&format!("f{i}.txt"), &"x\n".repeat(i + 1));
        }
        r.commit("work");
        let d = diffstat(&r.0, Some("main"), "feat/many").unwrap();
        assert_eq!((d.files, d.added), (8, 36));
        assert_eq!(d.top.len(), TOP);
        assert_eq!(d.top[0].path, "f7.txt");
        assert_eq!(d.top[5].path, "f2.txt");
    }

    #[test]
    fn a_branch_that_is_not_there_is_branch_not_found_not_an_error() {
        let r = with_branch("missing");
        let d = diffstat(&r.0, None, "feat/gone").unwrap();
        assert!(!d.found);
        assert_eq!(d.message.as_deref(), Some(BRANCH_MISSING));
        assert_eq!((d.files, d.added, d.removed, d.top.len()), (0, 0, 0, 0));
        // A name git would read as an option is never passed to it.
        let d = diffstat(&r.0, None, "--output=x").unwrap();
        assert_eq!(d.message.as_deref(), Some(BRANCH_MISSING));
        // Nor is a folder that is no repository an error.
        let none = std::env::temp_dir().join("seq-diffstat-no-such-folder");
        let d = diffstat(&none, None, "feat/x").unwrap();
        assert_eq!(d.message.as_deref(), Some(BRANCH_MISSING));
    }

    #[test]
    fn a_missing_base_is_said_as_the_base() {
        let r = with_branch("nobase");
        let d = diffstat(&r.0, Some("release"), "feat/x").unwrap();
        assert!(!d.found);
        assert_eq!(d.message.as_deref(), Some(BASE_MISSING));
    }

    #[test]
    fn a_branch_with_no_change_is_found_with_no_files() {
        let r = with_branch("same");
        r.git(&["branch", "same"]);
        let d = diffstat(&r.0, None, "same").unwrap();
        assert!(d.found);
        assert_eq!((d.files, d.added, d.removed), (0, 0, 0));
    }

    #[test]
    fn a_binary_file_counts_no_lines() {
        let r = Repo::new("bin");
        r.write("a.txt", "a\n");
        r.commit("base");
        r.git(&["checkout", "-q", "-b", "feat/bin"]);
        std::fs::write(r.0.join("img.bin"), [0u8, 1, 2, 0, 255]).unwrap();
        r.commit("work");
        let d = diffstat(&r.0, Some("main"), "feat/bin").unwrap();
        assert_eq!(d.files, 1);
        assert_eq!((d.top[0].added, d.top[0].removed), (None, None));
        assert_eq!((d.added, d.removed), (0, 0));
    }

    #[test]
    fn git_is_stopped_at_the_limit_and_output_past_the_cap_is_too_large() {
        let r = with_branch("limits");
        let e = diffstat_with(&r.0, None, "feat/x", Duration::ZERO, OUT_MAX).unwrap_err();
        assert!(e.contains("took longer"), "{e}");
        let e = diffstat_with(&r.0, None, "feat/x", TIMEOUT, 4).unwrap_err();
        assert!(e.contains("too large"), "{e}");
        assert_eq!(TIMEOUT, Duration::from_secs(5));
    }
}
