//! Worktrees for writing agents (docs/POLISH-PLAN.md 3.1), against the real git in temporary
//! repositories. The "agents" here are the test writing files into each worktree; no vendor CLI is involved.
use sequence_core::control::Gate;
use sequence_core::process::hide_console;
use sequence_core::worktree::{self, Worktree};
use sequence_core::Store;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};

struct Tmp(PathBuf);
impl Tmp {
    fn new(tag: &str) -> Tmp {
        static N: AtomicU32 = AtomicU32::new(0);
        let p = std::env::temp_dir().join(format!(
            "seqwt-{tag}-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        Tmp(p)
    }
}
impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The test's own git calls: never the machine's global or system config. The repository's local config (made in
/// [`repo`]) is what `sequence_core::worktree` sees, so a commit there has an author on any machine.
fn git(dir: &Path, args: &[&str]) -> (bool, String) {
    let mut c = Command::new("git");
    hide_console(&mut c);
    let o = c
        .arg("-C")
        .arg(dir)
        .env(
            "GIT_CONFIG_GLOBAL",
            if cfg!(windows) { "NUL" } else { "/dev/null" },
        )
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .args(args)
        .output()
        .expect("git must be installed to run these tests");
    (
        o.status.success(),
        format!(
            "{}{}",
            String::from_utf8_lossy(&o.stdout),
            String::from_utf8_lossy(&o.stderr)
        ),
    )
}

fn out(dir: &Path, args: &[&str]) -> String {
    let (ok, text) = git(dir, args);
    assert!(ok, "git {args:?}: {text}");
    text.trim().to_string()
}

/// A repository on branch main with one commit (README.md), configured locally for commits.
fn repo(t: &Tmp) -> PathBuf {
    let work = t.0.join("work");
    std::fs::create_dir_all(&work).unwrap();
    out(&work, &["init", "-q", "-b", "main"]);
    for (k, v) in [
        ("user.name", "Test Person"),
        ("user.email", "t@example.com"),
        ("commit.gpgsign", "false"),
        ("core.autocrlf", "false"),
    ] {
        out(&work, &["config", k, v]);
    }
    std::fs::write(work.join("README.md"), "hello\nworld\n").unwrap();
    out(&work, &["add", "README.md"]);
    out(&work, &["commit", "-q", "-m", "init"]);
    work
}

fn data(t: &Tmp) -> PathBuf {
    let d = t.0.join("data");
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn main_clean(work: &Path) {
    assert_eq!(out(work, &["status", "--porcelain"]), "", "main checkout");
}

fn gate(name: &str, branch: &str, command: &str, blocking: bool) -> Gate {
    Gate {
        id: name.to_lowercase(),
        name: name.into(),
        event: "push".into(),
        branch: branch.into(),
        command: command.into(),
        timeout_secs: 60,
        blocking,
        enabled: true,
        run_on_settle: false,
    }
}

fn commit_file(wt: &Worktree, file: &str, body: &str) -> String {
    std::fs::write(wt.path.join(file), body).unwrap();
    worktree::commit(wt, &format!("Write {file}"))
        .unwrap()
        .expect("a commit")
}

/// Acceptance (slice 1): the worktree is outside the repository, under the data folder, on `seq/<thread>`; the agent's
/// file lands there and the main checkout stays clean; the diff lists it; commit, then the merge fast-forwards main;
/// the clean, merged worktree is removed with its branch.
#[test]
fn a_worktree_lives_in_the_data_folder_and_its_merge_fast_forwards_main() {
    let t = Tmp::new("ff");
    let work = repo(&t);
    let data = data(&t);
    let before = out(&work, &["rev-parse", "main"]);
    let wt = worktree::create(&data, &work, "7", None).unwrap();
    assert_eq!(wt.branch, "seq/7");
    assert!(wt.path.is_dir(), "{}", wt.path.display());
    // <data>/worktrees/<repo name>-<hash>/<thread>: short, whatever the repository path.
    let real_data = std::fs::canonicalize(&data).unwrap();
    let rel = wt
        .path
        .strip_prefix(dunce(&real_data))
        .unwrap_or_else(|_| panic!("{} is not under {}", wt.path.display(), data.display()));
    let parts: Vec<String> = rel
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    assert_eq!(parts.len(), 3, "{parts:?}");
    assert_eq!(parts[0], "worktrees");
    assert!(parts[1].starts_with("work-"), "{parts:?}");
    assert_eq!(parts[1].len(), "work-".len() + 10, "{parts:?}");
    assert_eq!(parts[2], "7");
    assert!(!wt.path.starts_with(&work));
    assert_eq!(
        out(
            &work,
            &["branch", "--list", "--format=%(refname:short)", "seq/7"]
        ),
        "seq/7"
    );
    // Nothing big is copied: only tracked files are checked out.
    std::fs::create_dir_all(work.join("node_modules/x")).unwrap();
    std::fs::write(work.join("node_modules/x/index.js"), "1").unwrap();
    std::fs::write(work.join(".gitignore"), "node_modules/\n").unwrap();
    out(&work, &["add", ".gitignore"]);
    out(&work, &["commit", "-q", "-m", "ignore"]);
    let wt2 = worktree::create(&data, &work, "8", None).unwrap();
    assert!(!wt2.path.join("node_modules").exists());
    worktree::discard(&wt2, false).unwrap();
    let base = out(&work, &["rev-parse", "main"]);
    assert_ne!(base, before);

    std::fs::write(wt.path.join("notes.md"), "# Notes\n").unwrap();
    main_clean(&work);
    assert!(!work.join("notes.md").exists());
    let d = worktree::diff(&wt, 64 * 1024).unwrap();
    assert_eq!(d.branch, "seq/7");
    assert_eq!(d.into, "main");
    assert_eq!(d.commits, 0);
    let names: Vec<&str> = d.files.iter().map(|f| f.path.as_str()).collect();
    assert!(names.contains(&"notes.md"), "{names:?}");
    let notes = d.files.iter().find(|f| f.path == "notes.md").unwrap();
    assert_eq!(notes.status, "added");
    assert_eq!(notes.added, Some(1));
    assert!(notes.uncommitted);
    assert!(d.stat.contains("uncommitted"), "{}", d.stat);
    assert!(d.patch.contains("+# Notes"), "{}", d.patch);
    // The diff is against the merge base: the commit main made after the worktree branched is not in it.
    assert!(!names.contains(&".gitignore"), "{names:?}");

    let sha = worktree::commit(&wt, "Add notes")
        .unwrap()
        .expect("a commit");
    assert_eq!(worktree::commit(&wt, "Nothing").unwrap(), None);
    // The author is the repository's own config.
    assert_eq!(
        out(&wt.path, &["log", "-1", "--format=%an <%ae>"]),
        "Test Person <t@example.com>"
    );
    let d = worktree::diff(&wt, 0).unwrap();
    assert_eq!(d.commits, 1);
    assert!(d.files.iter().all(|f| !f.uncommitted), "{:?}", d.files);
    assert_eq!(d.stat, "1 file changed, +1 -0");
    assert!(d.patch.is_empty() && !d.patch_truncated);

    let listed = worktree::list(&data, &work).unwrap();
    assert_eq!(listed.len(), 1, "{listed:?}");
    assert_eq!(listed[0].thread_id, "7");
    assert_eq!(listed[0].branch, "seq/7");
    assert!(!listed[0].missing);
    assert_eq!(
        worktree::open(&data, &work, "7").unwrap().path,
        wt.path,
        "open finds the same worktree"
    );

    // main moved after the branch was cut, so this one is a merge commit; a fresh branch fast-forwards.
    let m = worktree::merge(&wt, None, &[]).unwrap();
    assert_eq!(m.outcome, "merge_commit", "{m:?}");
    assert!(m.merged());
    assert!(work.join("notes.md").is_file());
    main_clean(&work);
    worktree::remove(&wt).unwrap();
    let ff = worktree::create(&data, &work, "9", None).unwrap();
    let tip = commit_file(&ff, "more.md", "more\n");
    let m = worktree::merge(&ff, None, &[]).unwrap();
    assert_eq!(m.outcome, "fast_forward", "{m:?}");
    assert_eq!(m.into, "main");
    assert_eq!(m.sha.as_deref(), Some(tip.as_str()));
    assert_eq!(out(&work, &["rev-parse", "main"]), tip);
    assert!(work.join("more.md").is_file());
    main_clean(&work);
    // Merged again: nothing to do.
    assert_eq!(
        worktree::merge(&ff, None, &[]).unwrap().outcome,
        "up_to_date"
    );
    worktree::remove(&ff).unwrap();
    assert!(!ff.path.exists());
    assert_eq!(out(&work, &["branch", "--list", "seq/*"]), "");
    assert!(worktree::list(&data, &work).unwrap().is_empty());
    let _ = sha;
}

/// `\\?\C:\x` as git and the rest of Windows print it: `C:\x`.
fn dunce(p: &Path) -> PathBuf {
    let s = p.to_string_lossy();
    match s.strip_prefix(r"\\?\") {
        Some(rest) if !rest.starts_with("UNC") => PathBuf::from(rest),
        _ => p.to_path_buf(),
    }
}

/// Two children editing different files: the first fast-forwards main, the second becomes a merge commit, and its gates
/// ran on the merged result (a gate that needs both files passes).
#[test]
fn two_worktrees_editing_different_files_both_merge() {
    let t = Tmp::new("two");
    let work = repo(&t);
    let data = data(&t);
    let a = worktree::create(&data, &work, "11", None).unwrap();
    let b = worktree::create(&data, &work, "12", None).unwrap();
    commit_file(&a, "a.txt", "a\n");
    commit_file(&b, "b.txt", "b\n");
    assert_eq!(
        worktree::merge(&a, None, &[]).unwrap().outcome,
        "fast_forward"
    );
    let both = gate("Both", "main", "test -f a.txt && test -f b.txt", true);
    let m = worktree::merge(&b, None, &[both]).unwrap();
    assert_eq!(m.outcome, "merge_commit", "{m:?}");
    assert_eq!(m.gates.len(), 1);
    assert_eq!(m.gates[0].outcome, "pass", "{m:?}");
    assert_eq!(m.runs.len(), 1);
    assert!(work.join("a.txt").is_file() && work.join("b.txt").is_file());
    let parents = out(&work, &["rev-list", "--parents", "-n", "1", "main"]);
    assert_eq!(parents.split_whitespace().count(), 3, "{parents}");
    assert_eq!(
        out(&work, &["log", "-1", "--format=%s", "main"]),
        "Merge branch 'seq/12' into main"
    );
    main_clean(&work);
    // The worktree is back on its branch, clean, and merged: it can go.
    assert_eq!(out(&b.path, &["symbolic-ref", "--short", "HEAD"]), "seq/12");
    worktree::remove(&a).unwrap();
    worktree::remove(&b).unwrap();
    assert!(worktree::list(&data, &work).unwrap().is_empty());
}

/// Two children editing the same lines: the second merge reports the conflict and leaves main as it was, clean, with no
/// merge in progress; the worktree keeps its own commit.
#[test]
fn two_worktrees_editing_the_same_lines_conflict_and_main_stays_clean() {
    let t = Tmp::new("conflict");
    let work = repo(&t);
    let data = data(&t);
    let a = worktree::create(&data, &work, "21", None).unwrap();
    let b = worktree::create(&data, &work, "22", None).unwrap();
    commit_file(&a, "README.md", "hello from a\nworld\n");
    let b_tip = commit_file(&b, "README.md", "hello from b\nworld\n");
    worktree::merge(&a, None, &[]).unwrap();
    let main_before = out(&work, &["rev-parse", "main"]);
    let m = worktree::merge(&b, None, &[]).unwrap();
    assert_eq!(m.outcome, "conflict", "{m:?}");
    assert!(!m.merged());
    assert_eq!(m.conflicts, ["README.md"]);
    assert_eq!(out(&work, &["rev-parse", "main"]), main_before);
    main_clean(&work);
    assert!(!work.join(".git/MERGE_HEAD").exists());
    assert_eq!(
        std::fs::read_to_string(work.join("README.md")).unwrap(),
        "hello from a\nworld\n"
    );
    // The worktree is back on its branch with its own commit, clean.
    assert_eq!(out(&b.path, &["symbolic-ref", "--short", "HEAD"]), "seq/22");
    assert_eq!(out(&b.path, &["rev-parse", "HEAD"]), b_tip);
    assert_eq!(out(&b.path, &["status", "--porcelain"]), "");
    // Not merged: remove refuses and names what is left; discard (clean) drops it.
    let e = worktree::remove(&b).unwrap_err();
    assert!(
        e.contains("not merged") && e.contains("Write README.md"),
        "{e}"
    );
    worktree::discard(&b, false).unwrap();
    assert!(!b.path.exists());
    assert_eq!(out(&work, &["branch", "--list", "seq/22"]), "");
}

/// A failing blocking gate refuses the merge and main does not move. Controls: a non-blocking failure only reports, a
/// gate for another branch does not run, a passing gate merges.
#[test]
fn a_failing_blocking_gate_refuses_the_merge() {
    let t = Tmp::new("gate");
    let work = repo(&t);
    let data = data(&t);
    let wt = worktree::create(&data, &work, "31", None).unwrap();
    commit_file(&wt, "x.txt", "x\n");
    let main_before = out(&work, &["rev-parse", "main"]);
    let m = worktree::merge(&wt, None, &[gate("Fails", "main", "exit 3", true)]).unwrap();
    assert_eq!(m.outcome, "gate_failed", "{m:?}");
    assert!(!m.merged());
    assert_eq!(m.gates[0].outcome, "fail");
    assert!(m.gates[0].blocking);
    assert_eq!(m.runs.len(), 1);
    assert!(m.runs[0].blocked);
    assert_eq!(out(&work, &["rev-parse", "main"]), main_before);
    main_clean(&work);
    // A disabled gate and one for another branch do not run; a non-blocking failure is reported and the merge goes on.
    let mut off = gate("Off", "main", "exit 1", true);
    off.enabled = false;
    let m = worktree::merge(
        &wt,
        None,
        &[
            off,
            gate("Release", "release/*", "exit 1", true),
            gate("Advisory", "ma*", "exit 1", false),
            gate("Passes", "main", "test -f x.txt", true),
        ],
    )
    .unwrap();
    assert_eq!(m.outcome, "fast_forward", "{m:?}");
    let ran: Vec<(&str, &str)> = m
        .gates
        .iter()
        .map(|g| (g.name.as_str(), g.outcome.as_str()))
        .collect();
    assert_eq!(ran, [("Advisory", "fail"), ("Passes", "pass")]);
    assert!(work.join("x.txt").is_file());
    worktree::remove(&wt).unwrap();
}

/// A gate that hangs is stopped at its timeout and counts as a failure.
#[test]
fn a_gate_that_hangs_is_stopped_and_refuses_the_merge() {
    let t = Tmp::new("hang");
    let work = repo(&t);
    let data = data(&t);
    let wt = worktree::create(&data, &work, "32", None).unwrap();
    commit_file(&wt, "y.txt", "y\n");
    let mut slow = gate("Slow", "main", "sleep 30", true);
    slow.timeout_secs = 1;
    let started = std::time::Instant::now();
    let m = worktree::merge(&wt, None, &[slow]).unwrap();
    assert!(started.elapsed() < std::time::Duration::from_secs(20));
    assert_eq!(m.outcome, "gate_failed", "{m:?}");
    assert_eq!(m.gates[0].outcome, "timeout");
    worktree::discard(&wt, false).unwrap();
}

/// Remove refuses a dirty worktree and names what is left; the model's discard refuses it too; only a forced discard
/// (the person's) drops uncommitted work.
#[test]
fn remove_refuses_a_dirty_worktree() {
    let t = Tmp::new("dirty");
    let work = repo(&t);
    let data = data(&t);
    let wt = worktree::create(&data, &work, "41", None).unwrap();
    std::fs::write(wt.path.join("draft.md"), "draft\n").unwrap();
    std::fs::write(wt.path.join("README.md"), "changed\n").unwrap();
    let e = worktree::remove(&wt).unwrap_err();
    assert!(e.contains("draft.md") && e.contains("README.md"), "{e}");
    assert!(e.contains("uncommitted"), "{e}");
    let e = worktree::discard(&wt, false).unwrap_err();
    assert!(e.contains("draft.md"), "{e}");
    assert!(wt.path.join("draft.md").is_file(), "nothing was deleted");
    let e = worktree::merge(&wt, None, &[]).unwrap_err();
    assert!(e.contains("uncommitted"), "{e}");
    // Committed but not merged: remove refuses, naming the commit.
    worktree::commit(&wt, "Draft").unwrap();
    let e = worktree::remove(&wt).unwrap_err();
    assert!(e.contains("not merged") && e.contains("Draft"), "{e}");
    // The person's forced discard.
    std::fs::write(wt.path.join("again.md"), "x\n").unwrap();
    worktree::discard(&wt, true).unwrap();
    assert!(!wt.path.exists());
    assert_eq!(out(&work, &["branch", "--list", "seq/41"]), "");
    main_clean(&work);
}

/// The merge refuses when the person's checkout has uncommitted changes to tracked files, and leaves them as they were.
#[test]
fn merge_refuses_a_dirty_main_checkout() {
    let t = Tmp::new("dirty-main");
    let work = repo(&t);
    let data = data(&t);
    let wt = worktree::create(&data, &work, "51", None).unwrap();
    commit_file(&wt, "z.txt", "z\n");
    std::fs::write(work.join("README.md"), "the person's edit\n").unwrap();
    let e = worktree::merge(&wt, None, &[]).unwrap_err();
    assert!(e.contains("main") && e.contains("README.md"), "{e}");
    assert_eq!(
        std::fs::read_to_string(work.join("README.md")).unwrap(),
        "the person's edit\n"
    );
    assert!(!work.join("z.txt").exists());
    // A branch that is checked out nowhere cannot be merged into.
    out(&work, &["checkout", "-q", "--", "README.md"]);
    out(&work, &["branch", "side"]);
    let e = worktree::merge(&wt, Some("side"), &[]).unwrap_err();
    assert!(e.contains("side") && e.contains("not checked out"), "{e}");
    let e = worktree::merge(&wt, Some("seq/51"), &[]).unwrap_err();
    assert!(e.contains("itself"), "{e}");
    assert_eq!(
        worktree::merge(&wt, Some("main"), &[]).unwrap().outcome,
        "fast_forward"
    );
}

/// Creating twice for one thread gives the same worktree; a thread id that is not a short plain token, a folder that is
/// not a repository and a repository with no commit are refused.
#[test]
fn create_is_idempotent_and_refuses_bad_input() {
    let t = Tmp::new("input");
    let work = repo(&t);
    let data = data(&t);
    let a = worktree::create(&data, &work, "61", None).unwrap();
    let again = worktree::create(&data, &work, "61", None).unwrap();
    assert_eq!(a, again);
    for bad in [
        "",
        "..",
        "../x",
        "a/b",
        "a\\b",
        "-x",
        "x y",
        &"9".repeat(41),
    ] {
        assert!(
            worktree::create(&data, &work, bad, None).is_err(),
            "{bad:?} was accepted"
        );
    }
    assert!(worktree::is_repo(&work));
    let plain = t.0.join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    assert!(!worktree::is_repo(&plain));
    assert!(worktree::create(&data, &plain, "62", None).is_err());
    let empty = t.0.join("empty");
    std::fs::create_dir_all(&empty).unwrap();
    out(&empty, &["init", "-q", "-b", "main"]);
    assert!(
        !worktree::is_repo(&empty),
        "no commit yet: nothing to branch from"
    );
    assert!(worktree::create(&data, &empty, "63", None).is_err());
    // A base that is not a commit is refused; a named base is used.
    assert!(worktree::create(&data, &work, "64", Some("no-such-ref")).is_err());
    let first = out(&work, &["rev-parse", "HEAD"]);
    commit_file(&a, "later.md", "later\n");
    worktree::merge(&a, None, &[]).unwrap();
    let based = worktree::create(&data, &work, "65", Some(&first)).unwrap();
    assert_eq!(out(&based.path, &["rev-parse", "HEAD"]), first);
    // A project folder inside a repository maps to the same folder inside its worktree.
    std::fs::create_dir_all(work.join("app/src")).unwrap();
    assert_eq!(
        worktree::subdir(&work.join("app/src")).unwrap(),
        PathBuf::from("app/src")
    );
    assert_eq!(worktree::subdir(&work).unwrap(), PathBuf::new());
    // A long repository name still gives a short folder.
    let long =
        t.0.join("a-repository-with-a-very-long-name-that-goes-on-and-on");
    std::fs::create_dir_all(&long).unwrap();
    out(&long, &["init", "-q", "-b", "main"]);
    out(&long, &["config", "user.name", "T"]);
    out(&long, &["config", "user.email", "t@t"]);
    out(&long, &["commit", "-q", "--allow-empty", "-m", "x"]);
    let w = worktree::create(&data, &long, "66", None).unwrap();
    let key = w
        .path
        .parent()
        .unwrap()
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    assert!(key.len() <= 35, "{key}");
}

#[test]
fn git_metadata_limits_apply_to_the_worktree_pointer_and_head() {
    let t = Tmp::new("git-metadata");
    let dot = t.0.join(".git");
    let head = t.0.join("private/HEAD");
    std::fs::create_dir(t.0.join("private")).unwrap();
    let write = |path: &Path, text: &str, size: usize| {
        let mut bytes = text.as_bytes().to_vec();
        bytes.resize(size, b' ');
        std::fs::write(path, bytes).unwrap();
    };
    let limit = 64 * 1024;
    write(&dot, "gitdir: private", limit);
    write(&head, "ref: refs/heads/topic/x", limit);
    assert_eq!(worktree::branch_at(&t.0).as_deref(), Some("topic/x"));
    write(&dot, "gitdir: private", limit + 1);
    assert_eq!(worktree::branch_at(&t.0), None, "oversized .git");
    write(&dot, "gitdir: private", limit);
    write(&head, "ref: refs/heads/topic/x", limit + 1);
    assert_eq!(worktree::branch_at(&t.0), None, "oversized HEAD");
}

#[cfg(unix)]
#[test]
fn git_metadata_never_follows_a_head_link_or_waits_for_a_fifo() {
    use std::os::unix::ffi::OsStrExt;
    let t = Tmp::new("git-special");
    std::fs::create_dir(t.0.join(".git")).unwrap();
    let head = t.0.join(".git/HEAD");
    std::fs::write(t.0.join("outside"), "ref: refs/heads/outside\n").unwrap();
    std::os::unix::fs::symlink("../outside", &head).unwrap();
    assert_eq!(worktree::branch_at(&t.0), None);
    std::fs::remove_file(&head).unwrap();
    let name = std::ffi::CString::new(head.as_os_str().as_bytes()).unwrap();
    assert_eq!(unsafe { libc::mkfifo(name.as_ptr(), 0o600) }, 0);
    let (tx, rx) = std::sync::mpsc::channel();
    let root = t.0.clone();
    std::thread::spawn(move || tx.send(worktree::branch_at(&root)).unwrap());
    assert_eq!(
        rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap(),
        None
    );
}

/// Windows: a junction inside the data folder (no administrator right needed to make one) is refused before git makes
/// anything, and nothing is written where it points.
#[cfg(windows)]
#[test]
fn a_junction_inside_the_data_folder_is_refused() {
    let t = Tmp::new("junction");
    let work = repo(&t);
    let data = data(&t);
    let outside = t.0.join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    let mut mklink = Command::new("cmd");
    hide_console(&mut mklink);
    let made = mklink
        .args(["/C", "mklink", "/J"])
        .arg(data.join("worktrees"))
        .arg(&outside)
        .output()
        .unwrap();
    assert!(made.status.success(), "{made:?}");
    let e = worktree::create(&data, &work, "71", None).unwrap_err();
    assert!(e.contains("link or junction"), "{e}");
    assert_eq!(std::fs::read_dir(&outside).unwrap().count(), 0);
    assert_eq!(
        out(&work, &["worktree", "list", "--porcelain"])
            .matches("worktree ")
            .count(),
        1
    );
    // One level down too: the repository's folder.
    std::fs::remove_dir(data.join("worktrees")).unwrap();
    let real = worktree::create(&data, &work, "72", None).unwrap();
    worktree::discard(&real, false).unwrap();
    let key = real.path.parent().unwrap().to_path_buf();
    if key.exists() {
        std::fs::remove_dir_all(&key).unwrap();
    }
    let mut mklink = Command::new("cmd");
    hide_console(&mut mklink);
    assert!(mklink
        .args(["/C", "mklink", "/J"])
        .arg(&key)
        .arg(&outside)
        .output()
        .unwrap()
        .status
        .success());
    let e = worktree::create(&data, &work, "73", None).unwrap_err();
    assert!(e.contains("link or junction"), "{e}");
    assert_eq!(std::fs::read_dir(&outside).unwrap().count(), 0);
}

/// Unix: the same for a symbolic link.
#[cfg(unix)]
#[test]
fn a_symlink_inside_the_data_folder_is_refused() {
    let t = Tmp::new("symlink");
    let work = repo(&t);
    let data = data(&t);
    let outside = t.0.join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    std::os::unix::fs::symlink(&outside, data.join("worktrees")).unwrap();
    let e = worktree::create(&data, &work, "71", None).unwrap_err();
    assert!(e.contains("link or junction"), "{e}");
    assert_eq!(std::fs::read_dir(&outside).unwrap().count(), 0);
}

/// The thread records its worktree (schema 23): set, read back, cleared; an older database gains the columns.
#[test]
fn a_thread_records_its_worktree() {
    let t = Tmp::new("store");
    let path = t.0.join("sequence.db");
    let s = Store::open(&path).unwrap();
    let id = s.create_thread("t", "codex", None).unwrap();
    assert_eq!(s.thread_worktree(id).unwrap(), None);
    assert!(s
        .set_thread_worktree(id, Some(("C:/data/wt/1", "C:/repo")))
        .unwrap());
    assert_eq!(
        s.thread_worktree(id).unwrap(),
        Some(("C:/data/wt/1".to_string(), "C:/repo".to_string()))
    );
    // The thread's row carries it (`list_threads`), so the branch survives a restart.
    let row = s.thread(id).unwrap().unwrap();
    assert_eq!(
        row.worktree,
        Some(sequence_core::store::ThreadWorktree {
            branch: format!("seq/{id}"),
            path: "C:/data/wt/1".into(),
        })
    );
    let listed = s.threads().unwrap();
    assert_eq!(listed[0].worktree, row.worktree);
    let json = serde_json::to_value(&row).unwrap();
    assert_eq!(json["worktree"]["branch"], format!("seq/{id}"));
    // A merge or discard ends the folder; where it was made from stays, for the next turn's fresh worktree.
    assert!(s.end_thread_worktree(id).unwrap());
    assert_eq!(
        s.thread_worktree(id).unwrap(),
        Some((String::new(), "C:/repo".to_string()))
    );
    let row = s.thread(id).unwrap().unwrap();
    assert_eq!(row.worktree, None);
    assert!(
        serde_json::to_value(&row)
            .unwrap()
            .get("worktree")
            .is_none(),
        "no worktree: no key"
    );
    assert!(s.set_thread_worktree(id, None).unwrap());
    assert_eq!(s.thread_worktree(id).unwrap(), None);
    let other = s.create_thread("plain", "codex", None).unwrap();
    assert_eq!(s.thread(other).unwrap().unwrap().worktree, None);
    s.set_thread_worktree(id, Some(("w", "r"))).unwrap();
    drop(s);
    // A version 22 database (no worktree columns) migrates; its threads have none.
    let c = rusqlite::Connection::open(&path).unwrap();
    c.execute_batch("PRAGMA user_version=22;").unwrap();
    crate::common::drop_columns(&c, "threads", &["worktree", "worktree_repo"]);
    drop(c);
    let s = Store::open(&path).unwrap();
    assert_eq!(s.thread_worktree(id).unwrap(), None);
    let v: i64 = rusqlite::Connection::open(&path)
        .unwrap()
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap();
    assert_eq!(v, crate::common::current_schema_version());
}

/// `git worktree list --porcelain` as the lines `worktree <path>`, so a test can ask whether git still knows a folder.
fn registered(work: &Path) -> String {
    out(work, &["worktree", "list", "--porcelain"])
}

/// A worktree is removed, with its `seq/<id>` branch, right after its work is merged or its
/// thread finished, when it is clean and its branch is merged. Merged and clean: gone from disk, from `git worktree list`
/// and from the branch list. Nothing ever written (a thread that only read): gone too, there is nothing to merge.
#[test]
fn finish_removes_a_clean_merged_worktree_from_disk_and_git() {
    let t = Tmp::new("fin-merged");
    let work = repo(&t);
    let data = data(&t);
    let wt = worktree::create(&data, &work, "61", None).unwrap();
    commit_file(&wt, "notes.md", "# Notes\n");
    let m = worktree::merge(&wt, None, &[]).unwrap();
    assert!(m.merged(), "{m:?}");
    assert!(wt.path.is_dir(), "merge alone leaves the folder");
    let done = worktree::finish(&wt);
    assert_eq!(
        done,
        worktree::Finished {
            removed: true,
            left: None
        }
    );
    assert!(!wt.path.exists(), "{}", wt.path.display());
    assert!(
        !registered(&work).contains("seq/61"),
        "{}",
        registered(&work)
    );
    assert_eq!(out(&work, &["branch", "--list", "seq/*"]), "");
    assert!(worktree::list(&data, &work).unwrap().is_empty());
    assert!(
        work.join("notes.md").is_file(),
        "the merged work stays in main"
    );
    main_clean(&work);

    let idle = worktree::create(&data, &work, "62", None).unwrap();
    assert!(
        worktree::finish(&idle).removed,
        "nothing written, nothing to merge"
    );
    assert!(!idle.path.exists());
    assert_eq!(out(&work, &["branch", "--list", "seq/*"]), "");
}

/// A worktree that is not clean and merged stays, and the answer says why: uncommitted changes (merged branch or not),
/// and commits main does not have yet. Nothing is deleted and git still lists it.
#[test]
fn finish_leaves_a_dirty_or_unmerged_worktree_and_says_why() {
    let t = Tmp::new("fin-left");
    let work = repo(&t);
    let data = data(&t);

    // Merged, then a new uncommitted file: dirty.
    let dirty = worktree::create(&data, &work, "63", None).unwrap();
    commit_file(&dirty, "a.md", "a\n");
    assert!(worktree::merge(&dirty, None, &[]).unwrap().merged());
    std::fs::write(dirty.path.join("draft.md"), "draft\n").unwrap();
    let done = worktree::finish(&dirty);
    assert!(!done.removed);
    let why = done.left.expect("a reason");
    assert!(
        why.contains("draft.md") && why.contains("uncommitted"),
        "{why}"
    );
    assert!(dirty.path.join("draft.md").is_file(), "nothing was deleted");
    assert!(registered(&work).contains("seq/63"));
    assert_eq!(
        out(
            &work,
            &["branch", "--list", "--format=%(refname:short)", "seq/63"]
        ),
        "seq/63"
    );

    // Never merged, uncommitted changes only.
    let fresh = worktree::create(&data, &work, "64", None).unwrap();
    std::fs::write(fresh.path.join("wip.md"), "wip\n").unwrap();
    let done = worktree::finish(&fresh);
    assert!(!done.removed && done.left.unwrap().contains("wip.md"));
    assert!(fresh.path.join("wip.md").is_file());

    // Clean but ahead of main: the lead still has to merge it.
    let ahead = worktree::create(&data, &work, "65", None).unwrap();
    commit_file(&ahead, "b.md", "b\n");
    let done = worktree::finish(&ahead);
    assert!(!done.removed);
    let why = done.left.expect("a reason");
    assert!(
        why.contains("not merged") && why.contains("Write b.md"),
        "{why}"
    );
    assert!(ahead.path.is_dir());
    assert!(registered(&work).contains("seq/65"));
    main_clean(&work);
}

/// P10: an approved bot proposal's run gets a worktree named for the bot and the proposal. It lives in the data folder,
/// never in the live folder's working tree, and Discard takes the folder, the registration and the branch with it.
#[test]
fn a_bots_worktree_is_named_for_it_lives_outside_the_live_folder_and_discard_cleans_it() {
    let t = Tmp::new("botkey");
    let work = repo(&t);
    let data = data(&t);
    let before: Vec<String> = std::fs::read_dir(&work)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();

    let key = worktree::bot_key("CI Watcher!", 7);
    assert_eq!(key, "bot-ci-watcher-7");
    // A long bot id is cut, and the proposal id still ends the name, so two proposals never share a worktree.
    let long = worktree::bot_key(&"a".repeat(64), 123_456);
    assert!(long.len() <= 40 && long.ends_with("-123456"), "{long}");
    assert_ne!(
        worktree::bot_key(&"a".repeat(64), 1),
        worktree::bot_key(&"a".repeat(64), 2)
    );
    assert_eq!(worktree::bot_key("!!!", 3), "bot-x-3");

    let wt = worktree::create(&data, &work, &key, None).unwrap();
    assert_eq!(wt.branch, "seq/bot-ci-watcher-7");
    assert_eq!(wt.thread_id, key);
    let canon = |p: &Path| dunce(&std::fs::canonicalize(p).unwrap());
    let (wp, lp) = (canon(&wt.path), canon(&work));
    assert!(wp.starts_with(canon(&data)), "{wp:?}");
    assert!(
        !wp.starts_with(&lp),
        "{wp:?} is inside the live folder {lp:?}"
    );
    commit_file(&wt, "fix.md", "fixed\n");
    assert!(
        !work.join("fix.md").exists(),
        "the live folder is untouched"
    );
    main_clean(&work);

    worktree::discard(&wt, false).unwrap();
    assert!(!wt.path.exists(), "the folder is gone");
    assert!(!registered(&work).contains("bot-ci-watcher-7"));
    assert_eq!(out(&work, &["branch", "--list", "seq/bot-*"]), "");
    let after: Vec<String> = std::fs::read_dir(&work)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(before, after, "the live folder holds what it held");
    main_clean(&work);
}

/// #1237: a bare repository in the test's folder as the work repository's `origin`.
fn bare_origin(t: &Tmp, work: &Path) -> PathBuf {
    let bare = t.0.join("origin.git");
    std::fs::create_dir_all(&bare).unwrap();
    out(&bare, &["init", "-q", "--bare"]);
    out(work, &["remote", "add", "origin", &bare.to_string_lossy()]);
    bare
}

/// A fake `gh` in its own folder: it appends its arguments to `argv.log` beside it, answers `auth status` with
/// `auth_exit` and `pr create` with a pull request's URL. It records only its arguments, never its environment.
#[cfg(unix)]
fn fake_gh(t: &Tmp, auth_exit: i32) -> (PathBuf, PathBuf) {
    fake_gh_pr(t, auth_exit, None)
}

/// The head commit the fake gh's request is at: `gh pr merge --match-head-commit` with any other is refused.
#[cfg(unix)]
const HEAD_NOW: &str = "0123456789abcdef0123456789abcdef01234567";

/// [`fake_gh`] that also answers `pr view` with `pr_json`, or fails like a branch with no pull request, and refuses a
/// merge of any head but [`HEAD_NOW`] as GitHub does.
#[cfg(unix)]
fn fake_gh_pr(t: &Tmp, auth_exit: i32, pr_json: Option<&str>) -> (PathBuf, PathBuf) {
    use std::os::unix::fs::PermissionsExt;
    let bin = t.0.join("fakebin");
    std::fs::create_dir_all(&bin).unwrap();
    let log = bin.join("argv.log");
    let view = match pr_json {
        Some(j) => format!("printf '%s' '{j}'"),
        None => "echo 'no pull requests found for branch' >&2; exit 8".into(),
    };
    let script = format!(
        "#!/bin/sh\necho \"$*\" >> '{}'\ncase \"$1 $2\" in\n  'auth status') exit {auth_exit} ;;\n  'pr create') echo 'Creating pull request'; echo 'https://example.test/o/r/pull/7' ;;\n  'pr view') {view} ;;\n  'pr merge') case \"$*\" in *'--match-head-commit {HEAD_NOW}'*) ;; *) echo 'GraphQL: Head branch was modified. Review and try the merge again. (mergePullRequest)' >&2; exit 1 ;; esac ;;\nesac\nexit 0\n",
        log.display()
    );
    let gh = bin.join("gh");
    std::fs::write(&gh, script).unwrap();
    std::fs::set_permissions(&gh, std::fs::Permissions::from_mode(0o755)).unwrap();
    (bin, log)
}

/// `dir` ahead of this process's PATH, so the fake is the `gh` found and git is still found.
#[cfg(unix)]
fn path_with(dir: &Path) -> std::ffi::OsString {
    let rest = std::env::var_os("PATH").unwrap_or_default();
    std::env::join_paths(std::iter::once(dir.to_path_buf()).chain(std::env::split_paths(&rest)))
        .unwrap()
}

fn on_origin(bare: &Path, branch: &str) -> String {
    out(bare, &["rev-parse", &format!("refs/heads/{branch}")])
}

/// #1237: Ship commits what the thread left uncommitted, pushes its own branch to the bare origin (main is not
/// pushed), and returns the URL the fake `gh pr create --fill` printed.
#[cfg(unix)]
#[test]
fn ship_commits_pushes_the_threads_branch_and_returns_the_pr_url() {
    let t = Tmp::new("ship");
    let work = repo(&t);
    let bare = bare_origin(&t, &work);
    let wt = worktree::create(&data(&t), &work, "71", None).unwrap();
    std::fs::write(wt.path.join("notes.md"), "shipped\n").unwrap();
    let (bin, log) = fake_gh(&t, 0);

    let s = worktree::ship(&wt, "Ship the notes", &path_with(&bin), &[], None).unwrap();
    assert_eq!(s.branch, "seq/71");
    let sha = s.sha.clone().expect("the uncommitted file was committed");
    assert_eq!(
        on_origin(&bare, "seq/71"),
        sha,
        "the branch is on origin at the new commit"
    );
    assert_eq!(
        out(&bare, &["branch", "--list", "main"]),
        "",
        "only the thread's branch is pushed"
    );
    assert_eq!(
        s.pr.as_deref(),
        Some("https://example.test/o/r/pull/7"),
        "{s:?}"
    );
    let argv = std::fs::read_to_string(&log).unwrap();
    assert!(argv.lines().any(|l| l == "auth status"), "{argv}");
    assert!(
        argv.lines().any(|l| l == "pr create --fill --head seq/71"),
        "{argv}"
    );
    assert!(out(&wt.path, &["status", "--porcelain"]).is_empty());
    main_clean(&work);
}

/// #1237: gh signed out (the fake fails `auth status`): the branch is pushed, no `pr create` runs, and the result
/// says so in plain words.
#[cfg(unix)]
#[test]
fn ship_with_gh_signed_out_pushes_and_opens_no_pr() {
    let t = Tmp::new("ship-out");
    let work = repo(&t);
    let bare = bare_origin(&t, &work);
    let wt = worktree::create(&data(&t), &work, "72", None).unwrap();
    let sha = commit_file(&wt, "a.md", "a\n");
    let (bin, log) = fake_gh(&t, 1);

    let s = worktree::ship(&wt, "unused: all committed", &path_with(&bin), &[], None).unwrap();
    assert_eq!(s.sha, None, "nothing was left to commit");
    assert_eq!(on_origin(&bare, "seq/72"), sha);
    assert_eq!(s.pr, None);
    assert!(
        s.message.contains("Pushed seq/72") && s.message.contains("not signed in"),
        "{}",
        s.message
    );
    let argv = std::fs::read_to_string(&log).unwrap();
    assert!(!argv.contains("pr create"), "{argv}");
}

/// Settings, Source control, "Commits & pull requests" (any mode but Off): Ship uses the written subject and
/// body for the commit and for `gh pr create --title/--body` (never `--fill`); without them it commits with the caller's
/// message and fills from the commits as it always did. The writer's context is the uncommitted diff, else the commits.
#[cfg(unix)]
#[test]
fn ship_uses_the_written_text_for_the_commit_and_the_pull_request() {
    use sequence_core::writing::Written;
    let t = Tmp::new("ship-written");
    let work = repo(&t);
    let _bare = bare_origin(&t, &work);
    let wt = worktree::create(&data(&t), &work, "75", None).unwrap();
    std::fs::write(wt.path.join("README.md"), "changed\n").unwrap();
    std::fs::write(wt.path.join("fresh.md"), "new\n").unwrap();
    let ctx = worktree::writing_context(&wt).unwrap();
    assert!(
        ctx.contains("README.md") && ctx.contains("+changed"),
        "the diff: {ctx}"
    );
    assert!(
        ctx.contains("New files:\nfresh.md"),
        "untracked files named: {ctx}"
    );
    assert!(
        ctx.contains("Recent commit subjects in this repository:\n"),
        "what Repository conventions follows: {ctx}"
    );
    let (bin, log) = fake_gh(&t, 0);

    let w = Written {
        subject: "Rewrite the README".into(),
        body: "It said too little.".into(),
    };
    let s = worktree::ship(&wt, "thread title", &path_with(&bin), &[], Some(&w)).unwrap();
    assert_eq!(
        out(&wt.path, &["log", "-1", "--format=%B"]).trim(),
        "Rewrite the README\n\nIt said too little.",
        "the commit carries the written message"
    );
    let argv = std::fs::read_to_string(&log).unwrap();
    assert!(
        argv.lines().any(|l| l
            == "pr create --title Rewrite the README --body It said too little. --head seq/75"),
        "{argv}"
    );
    assert!(
        !argv.contains("--fill"),
        "written text replaces --fill: {argv}"
    );
    assert!(s.pr.is_some());
    // Clean tree: the writer reads the branch's commits instead.
    let ctx = worktree::writing_context(&wt).unwrap();
    assert!(
        ctx.starts_with("Commits on the branch") && ctx.contains("Rewrite the README"),
        "{ctx}"
    );

    // Control: no written text keeps the caller's message and --fill.
    let wt2 = worktree::create(&data(&t), &work, "76", None).unwrap();
    std::fs::write(wt2.path.join("b.md"), "b\n").unwrap();
    worktree::ship(&wt2, "thread title", &path_with(&bin), &[], None).unwrap();
    assert_eq!(
        out(&wt2.path, &["log", "-1", "--format=%s"]),
        "thread title"
    );
    let argv = std::fs::read_to_string(&log).unwrap();
    assert!(
        argv.lines().any(|l| l == "pr create --fill --head seq/76"),
        "{argv}"
    );
}

/// Settings, Source control: a host switched off means Nova runs no gh for a repo whose `origin` is on it. The branch
/// is still pushed, the fake gh is never called, and the message names the host. Control: with only another host off,
/// the same repo opens its pull request.
#[cfg(unix)]
#[test]
fn ship_runs_no_gh_for_a_host_switched_off() {
    let t = Tmp::new("ship-off");
    let work = repo(&t);
    let bare = bare_origin(&t, &work);
    // origin names a real-looking host; git rewrites it to the bare repo, the raw setting keeps the host.
    let remote = "https://GHE.Example.test/o/r.git";
    out(&work, &["remote", "set-url", "origin", remote]);
    out(
        &work,
        &[
            "config",
            &format!("url.{}.insteadOf", bare.display()),
            remote,
        ],
    );
    assert_eq!(
        worktree::origin_host(&work).as_deref(),
        Some("ghe.example.test")
    );
    let wt = worktree::create(&data(&t), &work, "74", None).unwrap();
    let sha = commit_file(&wt, "c.md", "c\n");
    let (bin, log) = fake_gh(&t, 0);

    let off = vec!["ghe.example.test".to_string()];
    let s = worktree::ship(&wt, "unused", &path_with(&bin), &off, None).unwrap();
    assert_eq!(
        on_origin(&bare, "seq/74"),
        sha,
        "the branch is still pushed"
    );
    assert_eq!(s.pr, None);
    assert_eq!(
        s.message,
        "Pushed seq/74, no PR (GitHub is off for ghe.example.test in Settings, Source control)."
    );
    assert!(
        std::fs::read_to_string(&log).unwrap_or_default().is_empty(),
        "gh is never run for a host that is off"
    );
    let e = worktree::pr_status(&wt.path, None, &path_with(&bin), &off).unwrap_err();
    assert!(e.contains("GitHub is off for ghe.example.test"), "{e}");
    let e = worktree::pr_ready(
        &wt.path,
        "https://ghe.example.test/o/r/pull/1",
        &path_with(&bin),
        &off,
    )
    .unwrap_err();
    assert!(e.contains("GitHub is off"), "{e}");
    assert!(std::fs::read_to_string(&log).unwrap_or_default().is_empty());

    let other = vec!["github.com".to_string()];
    let s = worktree::ship(&wt, "unused", &path_with(&bin), &other, None).unwrap();
    assert_eq!(
        s.pr.as_deref(),
        Some("https://example.test/o/r/pull/7"),
        "{s:?}"
    );
}

/// The host a remote URL names, for the per-host switch: every URL form git takes, and none for a local path.
#[test]
fn url_host_reads_every_remote_form() {
    for (url, want) in [
        ("https://github.com/o/r.git", Some("github.com")),
        ("https://user:pw@GitHub.com:443/o/r", Some("github.com")),
        ("ssh://git@ghe.corp.test:22/o/r.git", Some("ghe.corp.test")),
        ("git@github.com:o/r.git", Some("github.com")),
        ("github.com:o/r", Some("github.com")),
        ("/srv/git/r.git", None),
        ("../r.git", None),
        ("file:///srv/git/r.git", None),
        ("C:\\repos\\r.git", None),
    ] {
        assert_eq!(worktree::url_host(url).as_deref(), want, "{url}");
    }
}

/// #1237: no gh on PATH at all: pushed, no PR, a plain message.
#[test]
fn ship_without_gh_pushes_and_opens_no_pr() {
    let t = Tmp::new("ship-nogh");
    let work = repo(&t);
    let bare = bare_origin(&t, &work);
    let wt = worktree::create(&data(&t), &work, "73", None).unwrap();
    std::fs::write(wt.path.join("b.md"), "b\n").unwrap();
    let empty = t.0.join("empty-bin");
    std::fs::create_dir_all(&empty).unwrap();

    let s = worktree::ship(&wt, "Ship b", empty.as_os_str(), &[], None).unwrap();
    let sha = s.sha.clone().expect("committed");
    assert_eq!(on_origin(&bare, "seq/73"), sha);
    assert_eq!(s.pr, None);
    assert!(
        s.message.contains("Pushed seq/73") && s.message.contains("gh is not installed"),
        "{}",
        s.message
    );
}

/// #1237: a push never forces: a remote branch that moved on is refused, and the remote keeps its commit.
#[test]
fn ship_never_forces_over_a_branch_that_moved_on_the_remote() {
    let t = Tmp::new("ship-noforce");
    let work = repo(&t);
    let bare = bare_origin(&t, &work);
    let wt = worktree::create(&data(&t), &work, "74", None).unwrap();
    commit_file(&wt, "c.md", "c\n");
    let empty = t.0.join("empty-bin");
    std::fs::create_dir_all(&empty).unwrap();
    worktree::ship(&wt, "first", empty.as_os_str(), &[], None).unwrap();
    // Someone else's commit on the remote branch, then the thread rewrites its own.
    let theirs = out(
        &work,
        &[
            "commit-tree",
            "-p",
            &on_origin(&bare, "seq/74"),
            "-m",
            "theirs",
            "HEAD^{tree}",
        ],
    );
    out(
        &work,
        &[
            "push",
            "-q",
            "origin",
            &format!("{theirs}:refs/heads/seq/74"),
        ],
    );
    out(&wt.path, &["commit", "-q", "--amend", "-m", "rewritten"]);
    let e = worktree::ship(&wt, "again", empty.as_os_str(), &[], None).unwrap_err();
    assert!(e.contains("git push failed"), "{e}");
    assert_eq!(
        on_origin(&bare, "seq/74"),
        theirs,
        "the remote kept its commit"
    );
}

/// W4: `.sequence/WORKSPACE.md`, the where-you-are file a session worktree carries — the whereami
/// card, the repo's commands and the map pointer — and the marked section in its AGENTS.md that
/// points at it. Both stay out of `git status` (`.git/info/exclude`, the checkout's own
/// `core.excludesFile` for a made one); a tracked AGENTS.md is never touched, so a worktree Sequence
/// only oriented is still clean for `finish`, `merge` and `remove`.
mod worktree_md {
    use super::*;
    use sequence_core::whereami::{where_you_are, Context};
    use sequence_core::workspace_md;

    fn workspace_md(path: &Path) -> String {
        std::fs::read_to_string(path.join(".sequence").join("WORKSPACE.md"))
            .expect(".sequence/WORKSPACE.md")
    }

    fn markers(path: &Path) -> usize {
        std::fs::read_to_string(path.join("AGENTS.md"))
            .unwrap_or_default()
            .matches("<!-- sequence:begin -->")
            .count()
    }

    /// The file exists when `create` returns: the where-you-are card, the repo commands and the map
    /// pointer, and one marked section in the worktree's AGENTS.md pointing at it.
    #[test]
    fn written_once_on_worktree_create() {
        let t = Tmp::new("w4-create");
        let work = repo(&t);
        let data = data(&t);
        // The repo tool's commands source lands in the checkout, so the worktree has it too.
        std::fs::create_dir_all(work.join("docs")).unwrap();
        std::fs::write(
            work.join("docs/commands.json"),
            "{\"test\": \"cargo test\"}",
        )
        .unwrap();
        out(&work, &["add", "docs/commands.json"]);
        out(&work, &["commit", "-q", "-m", "commands"]);
        let wt = worktree::create(&data, &work, "80", None).unwrap();

        let text = workspace_md(&wt.path);
        assert!(text.contains("Where you are:"), "{text}");
        assert!(text.contains("cargo test"), "{text}");
        assert!(text.contains(".sequence/map.md"), "{text}");
        let agents = std::fs::read_to_string(wt.path.join("AGENTS.md")).unwrap();
        assert!(agents.contains(".sequence/WORKSPACE.md"), "{agents}");
        assert_eq!(markers(&wt.path), 1, "{agents}");
        // Creating again returns the same worktree, still one marked section.
        let again = worktree::create(&data, &work, "80", None).unwrap();
        assert_eq!(again, wt);
        assert_eq!(markers(&wt.path), 1);
        worktree::discard(&wt, true).unwrap();
    }

    /// The card drives the file: a `where_you_are` for a thread that has a worktree refreshes it
    /// when the card's bytes changed, and leaves the file untouched when they did not.
    #[test]
    fn refreshed_when_the_card_changes_and_not_otherwise() {
        let t = Tmp::new("w4-refresh");
        let work = repo(&t);
        let data = data(&t);
        let s = Store::memory_db().unwrap();
        let tid = s.create_thread("side", "claude", None).unwrap();
        let wt = worktree::create(&data, &work, &tid.to_string(), None).unwrap();
        let dir = wt.path.to_string_lossy().into_owned();
        let from = work.to_string_lossy().into_owned();
        s.set_thread_worktree(tid, Some((&dir, &from))).unwrap();
        let ctx = || Context {
            me: "Iris",
            mode: Some("asks before acting"),
            runs_on: Some("this computer"),
        };
        let file = wt.path.join(".sequence/WORKSPACE.md");

        assert!(where_you_are(&s, tid, &ctx(), true).is_some());
        let first = workspace_md(&wt.path);
        assert!(first.contains("asks before acting"), "{first}");
        let mtime = std::fs::metadata(&file).unwrap().modified().unwrap();
        // Same card: nothing is rewritten (mtime and bytes unchanged).
        assert!(where_you_are(&s, tid, &ctx(), true).is_some());
        assert_eq!(workspace_md(&wt.path), first);
        assert_eq!(
            std::fs::metadata(&file).unwrap().modified().unwrap(),
            mtime,
            "an unchanged card must not touch the file"
        );
        // A changed input refreshes it.
        let other = Context {
            mode: Some("full autonomy"),
            ..ctx()
        };
        assert!(where_you_are(&s, tid, &other, true).is_some());
        let second = workspace_md(&wt.path);
        assert!(second.contains("full autonomy"), "{second}");
        assert_ne!(first, second);
        worktree::discard(&wt, true).unwrap();
    }

    /// A session start asks for the sibling-free card (its bytes must stay stable for the provider's
    /// prompt cache), but the worktree's `.sequence/WORKSPACE.md` still gets the full card: the agent
    /// reads the file first — the generated AGENTS.md says so — and the seed card has no mode and no
    /// sibling line.
    #[test]
    fn a_session_start_still_writes_the_full_card_to_the_worktree_file() {
        let t = Tmp::new("w4-start");
        let work = repo(&t);
        let data = data(&t);
        let s = Store::memory_db().unwrap();
        let lead = s.create_thread("site-launch", "claude", None).unwrap();
        let tid = s
            .create_thread("signup-form", "claude", Some(lead))
            .unwrap();
        let wt = worktree::create(&data, &work, &tid.to_string(), None).unwrap();
        let dir = wt.path.to_string_lossy().into_owned();
        let from = work.to_string_lossy().into_owned();
        s.set_thread_worktree(tid, Some((&dir, &from))).unwrap();
        let ctx = || Context {
            me: "Iris",
            mode: Some("asks before acting"),
            runs_on: Some("this computer"),
        };

        let returned = where_you_are(&s, tid, &ctx(), false).unwrap();
        assert!(
            !returned.contains("- other sessions here:"),
            "the provider's copy stays sibling-free: {returned}"
        );
        let on_disk = workspace_md(&wt.path);
        assert!(on_disk.contains("asks before acting"), "{on_disk}");
        assert!(
            on_disk.contains("- other sessions here:") && on_disk.contains("site-launch"),
            "the file carries the full card: {on_disk}"
        );
        worktree::discard(&wt, true).unwrap();
    }

    /// Text outside the markers — anything the person or the agent wrote — is kept byte for byte;
    /// only the marked section is (re)written.
    #[test]
    fn user_text_outside_markers_is_untouched() {
        let t = Tmp::new("w4-markers");
        let work = repo(&t);
        let data = data(&t);
        let wt = worktree::create(&data, &work, "81", None).unwrap();
        let path = wt.path.join("AGENTS.md");

        std::fs::write(&path, "# Mine\n\nkeep this\ntail\n").unwrap();
        workspace_md::sync(&wt.path, "card").unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.starts_with("# Mine\n\nkeep this\ntail\n"), "{text}");
        assert_eq!(markers(&wt.path), 1, "{text}");

        // A stale section is replaced inside the markers; what surrounds them survives.
        std::fs::write(
            &path,
            "before\n<!-- sequence:begin -->\nstale\n<!-- sequence:end -->\nafter\n",
        )
        .unwrap();
        workspace_md::sync(&wt.path, "card").unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.starts_with("before\n"), "{text}");
        assert!(text.ends_with("after\n"), "{text}");
        assert!(!text.contains("stale"), "{text}");
        worktree::discard(&wt, true).unwrap();
    }

    /// The marked section lands once: a second run replaces it between the markers, never appends
    /// another.
    #[test]
    fn markers_not_duplicated_on_second_run() {
        let t = Tmp::new("w4-dup");
        let work = repo(&t);
        let data = data(&t);
        let wt = worktree::create(&data, &work, "82", None).unwrap();
        assert_eq!(markers(&wt.path), 1);
        workspace_md::sync(&wt.path, "card one").unwrap();
        workspace_md::sync(&wt.path, "card two").unwrap();
        assert_eq!(markers(&wt.path), 1);
        worktree::discard(&wt, true).unwrap();
    }

    /// Everything the file machinery writes goes with the worktree: `finish` on the clean tree
    /// removes the folder, the file and the AGENTS.md section with it.
    #[test]
    fn removed_with_the_worktree() {
        let t = Tmp::new("w4-removed");
        let work = repo(&t);
        let data = data(&t);
        let wt = worktree::create(&data, &work, "83", None).unwrap();
        let file = wt.path.join(".sequence/WORKSPACE.md");
        assert!(file.is_file());
        assert!(wt.path.join("AGENTS.md").is_file());
        let done = worktree::finish(&wt);
        assert!(done.removed, "{done:?}");
        assert!(!file.exists());
        assert!(!wt.path.exists());
    }

    /// `.sequence/WORKSPACE.md` is excluded through the repository's `info/exclude`, and a tracked
    /// AGENTS.md is left alone, so a fresh worktree is clean — in a repo whose AGENTS.md is tracked,
    /// the harder case.
    #[test]
    fn workspace_md_is_ignored_by_git_status() {
        let t = Tmp::new("w4-ignored");
        let work = repo(&t);
        let data = data(&t);
        std::fs::write(work.join("AGENTS.md"), "# Rules\n").unwrap();
        out(&work, &["add", "AGENTS.md"]);
        out(&work, &["commit", "-q", "-m", "agents"]);
        let wt = worktree::create(&data, &work, "84", None).unwrap();

        let (ignored, text) = git(&wt.path, &["check-ignore", ".sequence/WORKSPACE.md"]);
        assert!(ignored, "check-ignore: {text}");
        assert_eq!(
            out(
                &wt.path,
                &["status", "--porcelain", "--untracked-files=all"]
            ),
            "",
            "the worktree stays clean"
        );
        worktree::discard(&wt, true).unwrap();
    }

    /// A tracked AGENTS.md is never edited and never marked in the index, so the
    /// person's later edit shows in `git status` and the worktree finishes and merges normally.
    #[test]
    fn a_tracked_agents_md_is_left_alone_and_the_persons_edits_stay_visible() {
        let t = Tmp::new("w4-tracked");
        let work = repo(&t);
        let data = data(&t);
        std::fs::write(work.join("AGENTS.md"), "# Rules\n").unwrap();
        out(&work, &["add", "AGENTS.md"]);
        out(&work, &["commit", "-q", "-m", "agents"]);
        let wt = worktree::create(&data, &work, "85", None).unwrap();
        assert_eq!(markers(&wt.path), 0, "no section in a tracked file");
        assert_eq!(
            std::fs::read_to_string(wt.path.join("AGENTS.md")).unwrap(),
            "# Rules\n"
        );
        let flags = out(&wt.path, &["ls-files", "-v", "AGENTS.md"]);
        assert!(flags.starts_with("H "), "no skip-worktree bit: {flags}");
        // The person edits text outside any marker: git sees it, and it can be committed.
        std::fs::write(wt.path.join("AGENTS.md"), "# Rules\nmine\n").unwrap();
        workspace_md::sync(&wt.path, "card").unwrap();
        assert!(out(&wt.path, &["status", "--porcelain"]).contains("AGENTS.md"));
        out(&wt.path, &["commit", "-q", "-am", "mine"]);
        assert_eq!(out(&wt.path, &["status", "--porcelain"]), "");
        worktree::discard(&wt, true).unwrap();
    }

    /// A card over `CARD_MAX` never lands in the file whole.
    #[test]
    fn a_card_over_the_cap_never_lands() {
        let t = Tmp::new("w4-cap");
        let work = repo(&t);
        let data = data(&t);
        let wt = worktree::create(&data, &work, "86", None).unwrap();
        let long = "é".repeat(1000);
        workspace_md::sync(&wt.path, &long).unwrap();
        let text = workspace_md(&wt.path);
        let run = text.matches('é').count() * 2;
        assert!(run <= sequence_core::whereami::CARD_MAX, "{run}");
        assert!(run > 0);
        worktree::discard(&wt, true).unwrap();
    }
}

/// #1237 review: once the branch is pushed, a gh that fails `pr create` is "pushed, no PR (why)", never a failed ship;
/// and the person's `push.followTags` pushes no tag with it.
#[cfg(unix)]
#[test]
fn ship_reports_pushed_no_pr_when_gh_fails_and_pushes_no_tags() {
    use std::os::unix::fs::PermissionsExt;
    let t = Tmp::new("ship-ghfail");
    let work = repo(&t);
    let bare = bare_origin(&t, &work);
    out(&work, &["config", "push.followTags", "true"]);
    let wt = worktree::create(&data(&t), &work, "75", None).unwrap();
    commit_file(&wt, "d.md", "d\n");
    out(&wt.path, &["tag", "-a", "-m", "mine", "v9"]);
    let bin = t.0.join("failbin");
    std::fs::create_dir_all(&bin).unwrap();
    let gh = bin.join("gh");
    std::fs::write(
        &gh,
        "#!/bin/sh\n[ \"$1\" = auth ] && exit 0\necho 'no default remote' >&2\nexit 1\n",
    )
    .unwrap();
    std::fs::set_permissions(&gh, std::fs::Permissions::from_mode(0o755)).unwrap();

    let s = worktree::ship(&wt, "unused", &path_with(&bin), &[], None).unwrap();
    assert_eq!(s.pr, None);
    assert!(
        s.message.starts_with("Pushed seq/75, no PR (") && s.message.contains("no default remote"),
        "{}",
        s.message
    );
    assert_eq!(out(&bare, &["tag", "--list"]), "", "no tag is pushed");
    assert!(!on_origin(&bare, "seq/75").is_empty());
}

/// `pr_status` reads back the pull request `gh pr view --json` reports: state, number, branches, the checks rollup
/// counted (all, failed, pending), the review word and when it opened.
#[cfg(unix)]
#[test]
fn pr_status_reads_the_pr_gh_reports() {
    let t = Tmp::new("pr-status");
    let work = repo(&t);
    let wt = worktree::create(&data(&t), &work, "81", None).unwrap();
    let json = r#"{"number":9,"title":"Add the form","url":"https://example.test/o/r/pull/9","state":"OPEN","isDraft":false,"mergeable":"MERGEABLE","createdAt":"2026-11-17T10:00:00Z","headRefOid":"0123456789abcdef0123456789abcdef01234567","headRefName":"seq/81","baseRefName":"main","reviewDecision":"APPROVED","body":"Does the thing.","latestReviews":[{"author":{"login":"priya"},"state":"CHANGES_REQUESTED","body":"Check the empty email."},{"author":{"login":"sam"},"state":"APPROVED","body":""}],"statusCheckRollup":[{"__typename":"CheckRun","name":"build","status":"COMPLETED","conclusion":"SUCCESS","detailsUrl":"https://example.test/runs/1"},{"__typename":"CheckRun","name":"lint","status":"COMPLETED","conclusion":"FAILURE"},{"__typename":"CheckRun","name":"test","status":"IN_PROGRESS","conclusion":null},{"__typename":"StatusContext","context":"ci/circle","state":"SUCCESS","targetUrl":"https://example.test/circle/2"},{"__typename":"StatusContext","context":"cla","state":"PENDING"}]}"#;
    let (bin, log) = fake_gh_pr(&t, 0, Some(json));

    let st = worktree::pr_status(
        &wt.path,
        Some("https://example.test/o/r/pull/9"),
        &path_with(&bin),
        &[],
    )
    .unwrap();
    assert_eq!(st.state, "open");
    assert_eq!(st.number, 9);
    assert_eq!(st.title, "Add the form");
    assert_eq!(
        serde_json::to_value(&st).unwrap()["head_sha"],
        "0123456789abcdef0123456789abcdef01234567"
    );
    assert_eq!((st.base.as_str(), st.head.as_str()), ("main", "seq/81"));
    assert_eq!(
        st.checks,
        (5, 1, 2),
        "one failed, two pending, five all told"
    );
    assert_eq!(
        st.check_rows,
        vec![
            worktree::PrCheck {
                name: "build".into(),
                state: "pass".into(),
                url: "https://example.test/runs/1".into(),
            },
            worktree::PrCheck {
                name: "lint".into(),
                state: "fail".into(),
                url: "".into(),
            },
            worktree::PrCheck {
                name: "test".into(),
                state: "pending".into(),
                url: "".into(),
            },
            worktree::PrCheck {
                name: "ci/circle".into(),
                state: "pass".into(),
                url: "https://example.test/circle/2".into(),
            },
            worktree::PrCheck {
                name: "cla".into(),
                state: "pending".into(),
                url: "".into(),
            },
        ],
        "check runs name themselves, status contexts their context; each carries its own page when gh names one"
    );
    assert_eq!(
        st.reviews,
        vec![
            worktree::PrReview {
                author: "priya".into(),
                state: "CHANGES_REQUESTED".into(),
                body: "Check the empty email.".into(),
            },
            worktree::PrReview {
                author: "sam".into(),
                state: "APPROVED".into(),
                body: "".into(),
            },
        ],
        "each reviewer's latest review, in gh's order"
    );
    assert_eq!(
        (st.mergeable.as_str(), st.review.as_str()),
        ("MERGEABLE", "APPROVED")
    );
    assert_eq!(
        (st.created_at.as_str(), st.body.as_str()),
        ("2026-11-17T10:00:00Z", "Does the thing.")
    );
    let argv = std::fs::read_to_string(&log).unwrap();
    assert!(argv.lines().any(|l| l == "auth status"), "{argv}");
    assert!(
        argv.lines()
            .any(|l| l.starts_with("pr view https://example.test/o/r/pull/9 --json")),
        "{argv}"
    );
    worktree::discard(&wt, true).unwrap();
}

/// `pr_ready` runs `gh pr ready <url>` once gh is signed in, and says so in plain words when gh is signed out.
#[cfg(unix)]
#[test]
fn pr_ready_marks_the_draft_through_gh() {
    let t = Tmp::new("pr-ready");
    let work = repo(&t);
    let (bin, log) = fake_gh_pr(&t, 0, None);
    worktree::pr_ready(
        &work,
        "https://example.test/o/r/pull/9",
        &path_with(&bin),
        &[],
    )
    .unwrap();
    let argv = std::fs::read_to_string(&log).unwrap();
    assert!(
        argv.lines()
            .any(|l| l == "pr ready https://example.test/o/r/pull/9"),
        "{argv}"
    );
    let t2 = Tmp::new("pr-ready-out");
    let work2 = repo(&t2);
    let (bin2, log2) = fake_gh_pr(&t2, 1, None);
    let err = worktree::pr_ready(
        &work2,
        "https://example.test/o/r/pull/9",
        &path_with(&bin2),
        &[],
    )
    .unwrap_err();
    assert_eq!(err, "gh is not signed in");
    let argv2 = std::fs::read_to_string(&log2).unwrap();
    assert!(
        !argv2.contains("pr ready"),
        "a signed-out gh is never asked: {argv2}"
    );
}

/// A check's log: the job is read from the check's page, the failed steps are asked for first and the whole log when
/// none failed, the columns `gh` adds are dropped, and a check that is not an Actions job says where its log is.
#[cfg(unix)]
#[test]
fn a_checks_log_is_read_through_gh_and_trimmed_to_its_message() {
    use std::os::unix::fs::PermissionsExt;
    assert_eq!(
        worktree::check_job("https://github.com/o/r/actions/runs/12/job/345?pr=9"),
        Some("345")
    );
    assert_eq!(
        worktree::check_job("https://github.com/o/r/actions/runs/12/job/345/"),
        Some("345")
    );
    assert_eq!(
        worktree::check_job("https://github.com/o/r/actions/runs/12"),
        None,
        "a run is not a job"
    );
    assert_eq!(worktree::check_job("https://ci.example.test/build/7"), None);
    assert_eq!(
        worktree::check_job("https://github.com/o/r/actions/runs/1/job/--log"),
        None,
        "an id is digits only"
    );
    let raw = "test\tRun tests\t2026-11-19T10:00:01.1234567Z running 2 tests\ntest\tRun tests\t2026-11-19T10:00:02.1234567Z FAILED a::b\ntest\tPost\t2026-11-19T10:00:03.1234567Z done\nplain line\n";
    assert_eq!(
        worktree::check_log_text(raw),
        "== Run tests\nrunning 2 tests\nFAILED a::b\n== Post\ndone\nplain line"
    );
    let long: String = (0..9000)
        .map(|i| format!("j\ts\t2026-11-19T10:00:01.1234567Z line {i}\n"))
        .collect();
    let kept = worktree::check_log_text(&long);
    assert!(
        kept.len() <= worktree::CHECK_LOG_MAX
            && kept.ends_with("line 8999")
            && kept.starts_with("line "),
        "the end is kept, cut on a line"
    );

    let t = Tmp::new("check-log");
    let work = repo(&t);
    let bin = t.0.join("fakebin");
    std::fs::create_dir_all(&bin).unwrap();
    let log = bin.join("argv.log");
    // Job 1 failed; job 2 passed, so --log-failed prints nothing and --log has it; job 3 is refused.
    let script = format!(
        "#!/bin/sh\necho \"$*\" >> '{}'\ncase \"$1 $2\" in\n  'auth status') exit 0 ;;\n  'run view')\n    case \"$4 $5\" in\n      '1 --log-failed') printf 'test\\tRun\\t2026-11-19T10:00:01.1234567Z boom\\n' ;;\n      '2 --log-failed') ;;\n      '2 --log') printf 'test\\tRun\\t2026-11-19T10:00:01.1234567Z all good\\n' ;;\n      *) echo 'HTTP 404: Not Found' >&2; exit 1 ;;\n    esac ;;\nesac\nexit 0\n",
        log.display()
    );
    let gh = bin.join("gh");
    std::fs::write(&gh, script).unwrap();
    std::fs::set_permissions(&gh, std::fs::Permissions::from_mode(0o755)).unwrap();
    let path = path_with(&bin);
    let url = |job: u32| format!("https://github.com/o/r/actions/runs/9/job/{job}");
    assert_eq!(
        worktree::pr_check_log(&work, &url(1), &path, &[]).unwrap(),
        "== Run\nboom"
    );
    assert_eq!(
        worktree::pr_check_log(&work, &url(2), &path, &[]).unwrap(),
        "== Run\nall good"
    );
    let err = worktree::pr_check_log(&work, &url(3), &path, &[]).unwrap_err();
    assert!(
        err.starts_with("gh could not read the log:") && err.contains("404"),
        "{err}"
    );
    let argv = std::fs::read_to_string(&log).unwrap();
    assert!(
        argv.lines().any(|l| l == "run view --job 2 --log-failed")
            && argv.lines().any(|l| l == "run view --job 2 --log"),
        "{argv}"
    );
    let before = argv.lines().count();
    let other =
        worktree::pr_check_log(&work, "https://ci.example.test/build/7", &path, &[]).unwrap_err();
    assert!(other.contains("does not run on GitHub Actions"), "{other}");
    assert_eq!(
        std::fs::read_to_string(&log).unwrap().lines().count(),
        before,
        "gh is not asked about a check it cannot read"
    );
}

/// `pr_status` maps the other states: MERGED reads "merged", an open draft reads "draft".
#[cfg(unix)]
#[test]
fn pr_status_maps_merged_and_draft() {
    let t = Tmp::new("pr-states");
    let work = repo(&t);
    let wt = worktree::create(&data(&t), &work, "82", None).unwrap();
    for (state, draft, want) in [
        ("MERGED", "false", "merged"),
        ("OPEN", "true", "draft"),
        ("CLOSED", "false", "closed"),
    ] {
        let json = format!(
            r#"{{"number":9,"title":"t","url":"u","state":"{state}","isDraft":{draft},"mergeable":"UNKNOWN","createdAt":"","headRefName":"","baseRefName":"","reviewDecision":"","body":"","statusCheckRollup":[]}}"#
        );
        let (bin, _) = fake_gh_pr(&t, 0, Some(&json));
        let st = worktree::pr_status(&wt.path, None, &path_with(&bin), &[]).unwrap();
        assert_eq!(st.state, want, "{state} draft={draft}");
        std::fs::remove_dir_all(&bin).unwrap();
    }
    worktree::discard(&wt, true).unwrap();
}

/// `pr_status` errs in plain words: no `gh`, a signed-out `gh`, and a branch with no pull request each read as what
/// they are — the pane shows them, it never dies on them.
#[cfg(unix)]
#[test]
fn pr_status_errors_in_plain_words() {
    let t = Tmp::new("pr-err");
    let work = repo(&t);
    let wt = worktree::create(&data(&t), &work, "83", None).unwrap();
    let e = worktree::pr_status(&wt.path, None, "nope".as_ref(), &[]).unwrap_err();
    assert_eq!(e, "gh is not installed", "{e}");

    let (bin, _) = fake_gh(&t, 1);
    let e = worktree::pr_status(&wt.path, None, &path_with(&bin), &[]).unwrap_err();
    assert_eq!(e, "gh is not signed in", "{e}");

    let (bin, _) = fake_gh(&t, 0);
    let e = worktree::pr_status(&wt.path, None, &path_with(&bin), &[]).unwrap_err();
    assert_eq!(e, "no pull request", "{e}");
    worktree::discard(&wt, true).unwrap();
}

/// Settings, Source control, "Nova GitHub App": once signed in, Nova's own gh runs for a github.com repository get the
/// app's token as GH_TOKEN; a repository on another host, or no sign-in, gets none. The fake gh writes only whether a
/// token reached it and the test token's own text, never a real one.
#[cfg(unix)]
#[test]
fn gh_runs_for_github_dot_com_get_the_app_token() {
    use std::os::unix::fs::PermissionsExt;
    if ["GH_TOKEN", "GITHUB_TOKEN"]
        .iter()
        .any(|k| std::env::var_os(k).is_some())
    {
        return; // the person's own token comes first; nothing to see here
    }
    let t = Tmp::new("gh-app-token");
    let work = repo(&t);
    let bin = t.0.join("fakebin");
    std::fs::create_dir_all(&bin).unwrap();
    let log = bin.join("env.log");
    let script = format!(
        "#!/bin/sh\necho \"$1 $2 token=${{GH_TOKEN:-none}}\" >> '{}'\nexit 0\n",
        log.display()
    );
    std::fs::write(bin.join("gh"), script).unwrap();
    std::fs::set_permissions(bin.join("gh"), std::fs::Permissions::from_mode(0o755)).unwrap();
    out(
        &work,
        &["remote", "add", "origin", "https://github.com/o/r.git"],
    );

    let _ = worktree::pr_status(&work, None, &path_with(&bin), &[]);
    worktree::set_app_token_source(Some(std::sync::Arc::new(|| {
        Some("test-app-token".to_string())
    })));
    let _ = worktree::pr_status(&work, None, &path_with(&bin), &[]);
    out(
        &work,
        &[
            "remote",
            "set-url",
            "origin",
            "https://ghe.example.com/o/r.git",
        ],
    );
    let _ = worktree::pr_status(&work, None, &path_with(&bin), &[]);
    worktree::set_app_token_source(None);

    let lines = std::fs::read_to_string(&log).unwrap();
    let auth: Vec<&str> = lines
        .lines()
        .filter(|l| l.starts_with("auth status"))
        .collect();
    assert_eq!(
        auth,
        [
            "auth status token=none",
            "auth status token=test-app-token",
            "auth status token=none"
        ],
        "{lines}"
    );
}

/// Settings, Source control, "New worktrees start from origin": with it on, a new worktree's branch starts from
/// origin's copy of the base, fetched first, so a commit only on origin is in it; off, it starts from the local base as
/// before; with origin unreachable, from the local base too.
#[test]
fn a_new_worktree_starts_from_origin_when_asked() {
    let t = Tmp::new("from-origin");
    let work = repo(&t);
    let bare = bare_origin(&t, &work);
    out(&work, &["push", "-q", "origin", "main"]);
    // Someone else pushes a commit: origin has it, the local main does not.
    let other = t.0.join("other");
    out(
        &t.0,
        &[
            "clone",
            "-q",
            "-b",
            "main",
            &bare.to_string_lossy(),
            &other.to_string_lossy(),
        ],
    );
    for (k, v) in [
        ("user.name", "Other"),
        ("user.email", "o@example.com"),
        ("commit.gpgsign", "false"),
    ] {
        out(&other, &["config", k, v]);
    }
    std::fs::write(other.join("theirs.md"), "theirs\n").unwrap();
    out(&other, &["add", "theirs.md"]);
    out(&other, &["commit", "-q", "-m", "theirs"]);
    out(&other, &["push", "-q", "origin", "main"]);

    let off = worktree::create_from(&data(&t), &work, "81", None, false, "seq/").unwrap();
    assert!(!off.path.join("theirs.md").exists(), "off: the local base");
    let on = worktree::create_from(&data(&t), &work, "82", None, true, "seq/").unwrap();
    assert!(
        on.path.join("theirs.md").exists(),
        "on: origin's main, fetched"
    );
    assert!(
        !work.join("theirs.md").exists(),
        "the person's checkout is not touched"
    );

    out(
        &work,
        &[
            "remote",
            "set-url",
            "origin",
            &t.0.join("gone.git").to_string_lossy(),
        ],
    );
    let offline = worktree::create_from(&data(&t), &work, "83", None, true, "seq/").unwrap();
    assert!(
        offline.path.join("README.md").exists() && !offline.path.join("theirs.md").exists(),
        "unreachable: the local base"
    );
}

/// T3 Code's order: a base branch that tracks a remote branch of another name starts from that one.
#[test]
fn a_new_worktree_starts_from_the_tracked_branch_even_with_another_name() {
    let t = Tmp::new("from-upstream");
    let work = repo(&t);
    let bare = bare_origin(&t, &work);
    out(&work, &["push", "-q", "origin", "main:trunk"]);
    out(&work, &["fetch", "-q", "origin"]);
    out(
        &work,
        &["branch", "-q", "--set-upstream-to=origin/trunk", "main"],
    );
    let other = t.0.join("other");
    out(
        &t.0,
        &[
            "clone",
            "-q",
            "-b",
            "trunk",
            &bare.to_string_lossy(),
            &other.to_string_lossy(),
        ],
    );
    for (k, v) in [
        ("user.name", "Other"),
        ("user.email", "o@example.com"),
        ("commit.gpgsign", "false"),
    ] {
        out(&other, &["config", k, v]);
    }
    std::fs::write(other.join("trunk.md"), "t\n").unwrap();
    out(&other, &["add", "trunk.md"]);
    out(&other, &["commit", "-q", "-m", "trunk"]);
    out(&other, &["push", "-q", "origin", "trunk"]);
    let wt = worktree::create_from(&data(&t), &work, "84", None, true, "seq/").unwrap();
    assert!(
        wt.path.join("trunk.md").exists(),
        "main tracks origin/trunk: the worktree starts there"
    );
}

/// Settings, Source control, "Branch prefix": a new worktree's branch takes the prefix; one made under `seq/` before
/// keeps its branch, is still listed, opened and reused, and git's files name each branch without a process.
#[test]
fn a_new_worktree_takes_the_branch_prefix_and_older_seq_ones_still_work() {
    let t = Tmp::new("prefix");
    let work = repo(&t);
    let data = data(&t);
    let old = worktree::create(&data, &work, "61", None).unwrap();
    assert_eq!(old.branch, "seq/61");
    let new = worktree::create_from(&data, &work, "62", None, false, "max").unwrap();
    assert_eq!(new.branch, "max/62", "the prefix with its / added");
    assert_eq!(out(&new.path, &["branch", "--show-current"]), "max/62");
    assert_eq!(worktree::branch_at(&new.path).as_deref(), Some("max/62"));
    std::fs::create_dir_all(new.path.join("app/src")).unwrap();
    assert_eq!(
        worktree::branch_at(&new.path.join("app/src")).as_deref(),
        Some("max/62"),
        "a folder under the worktree"
    );
    // The older one is listed and opened on its own branch, and making it again under the new prefix reuses it.
    let listed: Vec<(String, String)> = worktree::list(&data, &work)
        .unwrap()
        .into_iter()
        .map(|l| (l.thread_id, l.branch))
        .collect();
    assert_eq!(
        listed,
        vec![
            ("61".to_string(), "seq/61".to_string()),
            ("62".to_string(), "max/62".to_string())
        ]
    );
    assert_eq!(worktree::open(&data, &work, "61").unwrap().branch, "seq/61");
    assert_eq!(worktree::open(&data, &work, "62").unwrap().branch, "max/62");
    let again = worktree::create_from(&data, &work, "61", None, false, "max/").unwrap();
    assert_eq!(
        again.branch, "seq/61",
        "an existing worktree keeps its branch"
    );
    // A New worktree's base list leaves out every branch a worktree has checked out.
    let bases = worktree::branches(&work).unwrap();
    assert!(
        !bases.iter().any(|b| b == "max/62" || b == "seq/61"),
        "{bases:?}"
    );
    assert_eq!(bases.first().map(String::as_str), Some("main"));
    // A prefix git cannot take is refused before anything is made.
    assert!(worktree::create_from(&data, &work, "63", None, false, "a..b").is_err());
    assert!(worktree::open(&data, &work, "63").is_err());
    // Removing one by its open handle takes its own branch with it.
    worktree::discard(&worktree::open(&data, &work, "62").unwrap(), false).unwrap();
    assert_eq!(out(&work, &["branch", "--list", "max/*"]), "");
}

/// Windows CI (Dec 1): on a computer where git has no name and email (a fresh Windows install, a CI runner), a walk-away
/// run's commit failed, so its card offered Merge and the merge refused "uncommitted changes". With no identity of the
/// person's, the run's commit and its merge commit are made as the app; with one, it stays theirs (control).
#[test]
fn a_run_commits_and_merges_on_a_computer_with_no_git_identity() {
    // The product's git reads the process's global config: none here, and no guessing one from the host name.
    std::env::set_var(
        "GIT_CONFIG_GLOBAL",
        if cfg!(windows) { "NUL" } else { "/dev/null" },
    );
    std::env::set_var("GIT_CONFIG_NOSYSTEM", "1");
    let t = Tmp::new("noid");
    let work = repo(&t);
    let data = data(&t);
    let wt = worktree::create(&data, &work, "9", None).unwrap();
    // Main moves on, so the merge needs a merge commit of its own.
    std::fs::write(work.join("main.md"), "main\n").unwrap();
    out(&work, &["add", "main.md"]);
    out(&work, &["commit", "-q", "-m", "main moves"]);
    out(&work, &["config", "--unset", "user.name"]);
    out(&work, &["config", "--unset", "user.email"]);
    out(&work, &["config", "user.useConfigOnly", "true"]);
    let sha = commit_file(&wt, "notes.md", "# Notes\n");
    assert_eq!(
        out(&work, &["log", "-1", "--format=%an", &sha]),
        "Nova",
        "committed as the app"
    );
    let report = worktree::merge(&wt, None, &[]).unwrap();
    assert!(report.merged(), "{report:?}");
    assert!(work.join("notes.md").exists(), "the run's file is on main");
    // Control: a person with a name of their own keeps it.
    out(&work, &["config", "user.name", "Test Person"]);
    out(&work, &["config", "user.email", "t@example.com"]);
    let wt2 = worktree::create(&data, &work, "10", None).unwrap();
    let sha = commit_file(&wt2, "more.md", "more\n");
    assert_eq!(
        out(&work, &["log", "-1", "--format=%an", &sha]),
        "Test Person"
    );
}

#[test]
fn brain_v2_head_is_provenance_and_bytes_decide_freshness() {
    use sequence_core::memlayers::{CodeAnchor, Layer, MemOpts, Origin, Place, Who};
    let tmp = Tmp::new("evidence");
    let work = repo(&tmp);
    let folder = work.to_str().unwrap();
    let anchor = CodeAnchor::capture(folder, "README.md", None).unwrap();
    assert_eq!(anchor.commit, out(&work, &["rev-parse", "HEAD"]));
    let s = Store::memory_db().unwrap();
    let opts = MemOpts {
        origin: Origin {
            anchor: Some(anchor),
            ..Default::default()
        },
        ..Default::default()
    };
    let place = Place {
        project: Some(folder.into()),
        ..Default::default()
    };
    let e = s
        .mem_remember(
            &Who::Person("me".into()),
            &place,
            Layer::Project,
            "Build instructions",
            &opts,
        )
        .unwrap();
    out(&work, &["commit", "--allow-empty", "-qm", "unrelated"]);
    assert!(!e.needs_recheck());
    std::fs::write(work.join("README.md"), "changed").unwrap();
    assert!(e.needs_recheck());
}

#[test]
fn warm_seed_is_bound_to_revision_and_bytes_and_never_overwrites() {
    let t = Tmp::new("warm");
    let work = repo(&t);
    let data = data(&t);
    std::fs::write(work.join(".gitignore"), "/.nova-cache/\n").unwrap();
    out(&work, &["add", ".gitignore"]);
    out(&work, &["commit", "-qm", "ignore cache"]);
    let src = t.0.join("libfixture.rlib");
    std::fs::write(&src, "original").unwrap();
    let rev = out(&work, &["rev-parse", "HEAD"]);
    let seed = worktree::WarmSeed::capture(&src, &rev).unwrap();
    let (wt, hit) = worktree::create_warm(&data, &work, "first", &rev, &seed).unwrap();
    let dest = wt.path.join(".nova-cache/libfixture.rlib");
    if hit {
        std::fs::write(&dest, "changed").unwrap();
        assert_eq!(std::fs::read_to_string(&src).unwrap(), "original");
        assert!(
            !worktree::create_warm(&data, &work, "first", &rev, &seed)
                .unwrap()
                .1
        );
        assert_eq!(std::fs::read_to_string(dest).unwrap(), "changed");
    }
    out(&work, &["commit", "--allow-empty", "-qm", "next"]);
    assert!(
        !worktree::create_warm(&data, &work, "other", "HEAD", &seed)
            .unwrap()
            .1
    );
    std::fs::write(&src, "tampered").unwrap();
    let (cold, hit) = worktree::create_warm(&data, &work, "cold", &rev, &seed).unwrap();
    assert!(!hit && !cold.path.join(".nova-cache").exists());
    main_clean(&work);
}

#[test]
fn remote_preparation_only_checks_out_the_requested_commit() {
    let t = Tmp::new("remote");
    let work = repo(&t);
    let data = data(&t);
    let rev = out(&work, &["rev-parse", "HEAD"]);
    let wt = worktree::prepare_remote(&data, &work, "remote", &rev).unwrap();
    assert!(!wt.path.join(".sequence").exists());
    assert!(worktree::verify_revision(&wt, &rev));
    assert!(!worktree::verify_revision(&wt, &"0".repeat(40)));
    std::fs::write(wt.path.join("README.md"), "edits").unwrap();
    assert!(!worktree::verify_revision(&wt, &rev));
    main_clean(&work);
}

#[cfg(unix)]
#[test]
fn a_failed_patch_cannot_be_reviewed_as_a_partial_diff() {
    use std::os::unix::fs::PermissionsExt;

    if let Some(work) = std::env::var_os("SEQ_PATCH_TEST_DIR") {
        let dir = Path::new(&work);
        let stats = worktree::folder_diff(dir, 0).unwrap();
        assert_eq!(stats.files[0].path, "README.md");
        for limit in [4096, 40] {
            let why = worktree::folder_diff(dir, limit).unwrap_err();
            assert!(why.contains("patch refused"), "{why}");
        }
        return;
    }

    // Only this child process sees the fake git. All commands except the patch still use git.
    let t = Tmp::new("bad-patch");
    let work = repo(&t);
    std::fs::write(work.join("README.md"), "changed").unwrap();
    let fake = t.0.join("git");
    std::fs::write(
        &fake,
        r#"#!/bin/sh
case " $* " in
  *" diff -M "*)
    echo "partial patch"
    echo "more output after the display limit"
    sleep 0.2
    echo "patch refused" >&2
    exit 17 ;;
esac
PATH="$SEQ_REAL_PATH" exec git "$@"
"#,
    )
    .unwrap();
    std::fs::set_permissions(fake, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut command = Command::new(std::env::current_exe().unwrap());
    hide_console(&mut command);
    let child = command
        .arg("a_failed_patch_cannot_be_reviewed_as_a_partial_diff")
        .env("SEQ_PATCH_TEST_DIR", work)
        .env("SEQ_REAL_PATH", std::env::var_os("PATH").unwrap())
        .env("PATH", path_with(&t.0))
        .output()
        .unwrap();
    let log = String::from_utf8_lossy(&child.stdout);
    assert!(
        child.status.success() && log.contains("1 passed"),
        "{log} {}",
        String::from_utf8_lossy(&child.stderr)
    );
}

/// A thread that works in its project folder, with no worktree: what it changed against `HEAD`, the edited file and a
/// new one alike, and the patch cut at the size asked for. The folder's index and files are left as they were.
#[test]
fn a_folder_diff_is_its_uncommitted_and_new_files_against_head() {
    let t = Tmp::new("folder-diff");
    let work = repo(&t);
    std::fs::write(work.join("README.md"), "hello\nthere\n").unwrap();
    std::fs::write(work.join("notes.txt"), "new\n").unwrap();
    let d = worktree::folder_diff(&work, 64 * 1024).unwrap();
    let mut files: Vec<(&str, &str, bool)> = d
        .files
        .iter()
        .map(|f| (f.path.as_str(), f.status.as_str(), f.uncommitted))
        .collect();
    files.sort();
    assert_eq!(
        files,
        [
            ("README.md", "modified", true),
            ("notes.txt", "added", true)
        ]
    );
    assert_eq!((d.branch.as_str(), d.commits), ("main", 0));
    assert_eq!(d.base, out(&work, &["rev-parse", "HEAD"]));
    assert!(
        d.patch.contains("+there") && d.patch.contains("+new"),
        "{}",
        d.patch
    );
    assert!(!d.patch_truncated);
    assert_eq!(d.stat, "2 files changed, +2 -1, 2 uncommitted");
    assert_eq!(
        out(&work, &["status", "--porcelain"]),
        "M README.md\n?? notes.txt",
        "nothing was staged"
    );
    let cut = worktree::folder_diff(&work, 40).unwrap();
    assert!(
        cut.patch_truncated && cut.patch.len() <= 40,
        "{}",
        cut.patch
    );
    std::fs::write(work.join("README.md"), "hello\nworld\n").unwrap();
    std::fs::remove_file(work.join("notes.txt")).unwrap();
    assert!(worktree::folder_diff(&work, 1024).unwrap().files.is_empty());
}

#[test]
fn a_nested_folder_diff_counts_only_its_files_with_repository_paths() {
    let t = Tmp::new("nested-diff");
    let work = repo(&t);
    let dir = work.join("pkg");
    out(&work, &["config", "diff.relative", "true"]);
    std::fs::create_dir(&dir).unwrap();
    std::fs::write(dir.join("inside.rs"), "inside\n").unwrap();
    std::fs::write(work.join("README.md"), "outside\n").unwrap();
    std::fs::write(work.join(".env"), "outside\n").unwrap();
    let d = worktree::folder_diff(&dir, 64 * 1024).unwrap();
    assert_eq!(d.stat, "1 file changed, +1 -0, 1 uncommitted");
    assert_eq!(d.files[0].path, "pkg/inside.rs");
    assert!(d.files[0].uncommitted);
    assert!(d.patch.contains("+inside") && !d.patch.contains("outside"));
}

/// A pull request with `state`, `mergeable`, checks as (all, failed, pending), its review decision and merge state.
fn pr_in(
    state: &str,
    mergeable: &str,
    checks: (usize, usize, usize),
    review: &str,
    merge_state: &str,
) -> worktree::PrStatus {
    worktree::PrStatus {
        state: state.into(),
        number: 9,
        title: "Add the form".into(),
        url: "https://example.test/o/r/pull/9".into(),
        head: "seq/4".into(),
        head_sha: "a".repeat(40),
        base: "main".into(),
        additions: Some(3),
        deletions: Some(1),
        checks,
        check_rows: vec![],
        mergeable: mergeable.into(),
        merge_state: merge_state.into(),
        review: review.into(),
        reviews: vec![],
        created_at: String::new(),
        body: String::new(),
        author: "ana".into(),
        updated_at: String::new(),
        cross_repo: false,
        head_repo: String::new(),
    }
}

/// The panel's one word for whether a request can merge: the first that holds, in the order the panel says them.
#[test]
fn a_pull_requests_mergeability_is_the_first_reason_that_holds() {
    use worktree::Mergeability::*;
    let cases = [
        (pr_in("merged", "UNKNOWN", (2, 1, 0), "", ""), Merged),
        (pr_in("closed", "MERGEABLE", (0, 0, 0), "", ""), Closed),
        (pr_in("draft", "CONFLICTING", (2, 1, 0), "", ""), Draft),
        (
            pr_in("open", "CONFLICTING", (2, 1, 1), "", "DIRTY"),
            Conflicts,
        ),
        (
            pr_in("open", "MERGEABLE", (3, 1, 1), "", "UNSTABLE"),
            ChecksFailing,
        ),
        (
            pr_in("open", "MERGEABLE", (3, 0, 1), "APPROVED", "BLOCKED"),
            Waiting,
        ),
        (pr_in("open", "UNKNOWN", (3, 0, 0), "", ""), Waiting),
        (
            pr_in("open", "MERGEABLE", (3, 0, 0), "REVIEW_REQUIRED", "BLOCKED"),
            Blocked,
        ),
        (
            pr_in("open", "MERGEABLE", (3, 0, 0), "CHANGES_REQUESTED", "CLEAN"),
            Blocked,
        ),
        (
            pr_in("open", "MERGEABLE", (3, 0, 0), "APPROVED", "BEHIND"),
            Blocked,
        ),
        (
            pr_in("open", "MERGEABLE", (3, 0, 0), "APPROVED", "CLEAN"),
            Ready,
        ),
        (pr_in("open", "MERGEABLE", (0, 0, 0), "", "CLEAN"), Ready),
    ];
    for (pr, want) in cases {
        assert_eq!(pr.mergeability(), want, "{pr:?}");
    }
    let wire = serde_json::json!(Ready);
    assert_eq!(wire, "ready");
    assert_eq!(serde_json::json!(ChecksFailing), "checks_failing");
}

/// A request's page names its host, owner, repository and number; anything else is not a request gh can read.
#[test]
fn a_pull_requests_url_names_its_repository() {
    assert_eq!(
        worktree::pr_url_parts("https://github.com/acme/web-app/pull/12"),
        Some(("github.com", "acme", "web-app", 12))
    );
    assert_eq!(
        worktree::pr_url_parts("https://git.example.test/o/r/pull/9#discussion"),
        Some(("git.example.test", "o", "r", 9))
    );
    for bad in [
        "http://github.com/acme/web/pull/1",
        "https://github.com/acme/web/issues/1",
        "https://github.com/acme/web/pull/x",
        "https://github.com/acme/web",
        "https://github.com/ac me/web/pull/1",
    ] {
        assert_eq!(worktree::pr_url_parts(bad), None, "{bad}");
    }
}

/// gh's GraphQL answer reads as the unresolved threads (where each points, outdated ones without a line), reviews
/// that said something, the people who took part, and how the repository merges: its default method among those it
/// allows, whether it deletes merged branches, and whether the request already waits in a merge queue.
#[test]
fn a_pull_requests_detail_keeps_what_is_still_open() {
    // The wire id is the GraphQL node id even when the database id is null.
    let v = serde_json::json!({"data": {"repository": {
        "mergeCommitAllowed": false, "squashMergeAllowed": true, "rebaseMergeAllowed": true,
        "deleteBranchOnMerge": true, "viewerDefaultMergeMethod": "REBASE",
        "pullRequest": {
            "isMergeQueueEnabled": true,
            "mergeQueueEntry": {"id": "MQE_1"},
            "participants": {"nodes": [{"login": "ana"}, {"login": "rui"}]},
            "reviews": {"nodes": [
                {"id": "PRR_7", "databaseId": null, "state": "CHANGES_REQUESTED", "body": "Rename the helper.", "url": "u7", "author": {"login": "rui"}},
                {"id": "PRR_8", "databaseId": null, "state": "COMMENTED", "body": "  ", "url": "u8", "author": {"login": "rui"}}
            ]},
            "reviewThreads": {"nodes": [
                {"isResolved": false, "isOutdated": false, "path": "src/form.ts", "line": 12,
                 "comments": {"nodes": [
                    {"id": "PRRC_101", "databaseId": null, "body": "Off by one here.", "url": "u101", "authorAssociation": "MEMBER", "author": {"login": "rui"}},
                    {"id": "PRRC_102", "databaseId": null, "body": "Agreed.", "url": "u102", "author": {"login": "ana"}}
                 ]}},
                {"isResolved": true, "isOutdated": false, "path": "src/done.ts", "line": 3,
                 "comments": {"nodes": [{"id": "PRRC_103", "databaseId": null, "body": "Fixed.", "url": "u103", "author": {"login": "rui"}}]}},
                {"isResolved": false, "isOutdated": true, "path": "src/old.ts", "line": null,
                 "comments": {"nodes": [{"id": "PRRC_104", "databaseId": null, "body": "Stale?", "url": "u104", "author": {"login": "rui"}}]}}
            ]}
        }
    }}});
    let d = worktree::pr_detail_of_json(&v);
    assert_eq!(d.threads.len(), 2, "the resolved thread is left out");
    assert_eq!(
        (
            d.threads[0].path.as_str(),
            d.threads[0].line,
            d.threads[0].outdated
        ),
        ("src/form.ts", Some(12), false)
    );
    assert_eq!(
        d.threads[0]
            .comments
            .iter()
            .map(|c| (c.id.as_str(), c.author.as_str()))
            .collect::<Vec<_>>(),
        [("PRRC_101", "rui"), ("PRRC_102", "ana")]
    );
    // Contract change: a watch no longer trusts `authorAssociation` (it proves no write access); it trusts GitHub's
    // permission for an author whose words are their own: a person's, edited by nobody else.
    assert!(d.threads[0].comments.iter().all(|c| c.own_words()));
    let odd = worktree::pr_detail_of_json(
        &serde_json::json!({"data": {"repository": {"pullRequest": {
            "reviewThreads": {"nodes": [{"isResolved": false, "isOutdated": false, "path": "a.ts", "line": 1,
                "comments": {"nodes": [
                    {"id": "PRRC_1", "databaseId": null, "body": "b", "author": {"__typename": "Bot", "login": "helper"}},
                    {"id": "PRRC_2", "databaseId": null, "body": "g", "author": null},
                    {"id": "PRRC_3", "databaseId": null, "body": "e", "author": {"__typename": "User", "login": "rui"}, "editor": {"login": "mal"}},
                    {"id": "PRRC_4", "databaseId": null, "body": "s", "author": {"__typename": "User", "login": "rui"}, "editor": {"login": "rui"}}
                ]}}]}
        }}}}),
    );
    // No merge settings came back: no method is known and none is offered, never a guessed merge commit.
    assert_eq!((odd.method, odd.methods.len()), (None, 0));
    assert_eq!(serde_json::json!(odd)["method"], serde_json::Value::Null);
    let c = &odd.threads[0].comments;
    assert_eq!(
        c.iter()
            .map(|c| (c.bot, c.edited_by.as_str(), c.own_words()))
            .collect::<Vec<_>>(),
        [
            (true, "", false),
            (false, "", false),
            (false, "mal", false),
            (false, "", true)
        ],
        "an app, a deleted account and someone else's edit are not the author's own words; their own edit is"
    );
    assert_eq!((d.threads[1].line, d.threads[1].outdated), (None, true));
    assert_eq!(d.reviews.len(), 1, "a review without words is left out");
    assert_eq!(
        (d.reviews[0].id.as_str(), d.reviews[0].state.as_str()),
        ("PRR_7", "CHANGES_REQUESTED")
    );
    assert_eq!(d.participants, ["ana", "rui"]);
    use worktree::MergeMethod::{Rebase, Squash};
    assert_eq!(
        (d.method, d.methods.as_slice()),
        (Some(Rebase), &[Squash, Rebase][..])
    );
    assert!(d.delete_branch && d.queued && d.merge_queue);
    let wire = serde_json::json!(d);
    assert_eq!(wire["threads"][1]["line"], serde_json::Value::Null);
    assert_eq!(wire["method"], "rebase");
    assert_eq!(wire["methods"], serde_json::json!(["squash", "rebase"]));
    // A default the repository no longer allows falls to the first it does; nothing queued reads as not queued.
    let mut v = v;
    v["data"]["repository"]["viewerDefaultMergeMethod"] = "MERGE".into();
    v["data"]["repository"]["pullRequest"]["mergeQueueEntry"] = serde_json::Value::Null;
    let d = worktree::pr_detail_of_json(&v);
    assert_eq!(d.method, Some(Squash));
    assert!(!d.queued);
    // A squash-only repository offers only squash, whatever the person's default.
    let mut only = v.clone();
    only["data"]["repository"]["rebaseMergeAllowed"] = false.into();
    let d = worktree::pr_detail_of_json(&only);
    assert_eq!(
        (d.method, d.methods.as_slice()),
        (Some(Squash), &[Squash][..])
    );
    v["data"]["repository"]["pullRequest"]["isMergeQueueEnabled"] = false.into();
    assert!(!worktree::pr_detail_of_json(&v).merge_queue);
    v["data"]["repository"]["pullRequest"]["autoMergeRequest"] =
        serde_json::json!({"enabledAt": "2026-12-18T10:00:00Z"});
    assert!(
        worktree::pr_detail_of_json(&v).queued,
        "auto-merge waits on GitHub as a queue does"
    );
}

/// A hosted merge names the reviewed head, so GitHub refuses a head that moved; it deletes the branch on GitHub only
/// (`--repo` keeps gh away from the local checkout), and refuses a malformed head or link without running gh.
#[cfg(unix)]
#[test]
fn hosted_merge_names_the_reviewed_head_and_leaves_local_git_alone() {
    let t = Tmp::new("hosted-merge");
    let work = repo(&t);
    let before = out(&work, &["rev-parse", "HEAD"]);
    let url = "https://github.com/acme/shop/pull/9";
    let sha = HEAD_NOW;
    let (bin, log) = fake_gh_pr(&t, 0, None);
    let path = path_with(&bin);
    use worktree::MergeMethod::*;
    for (target, head) in [(url, "abc"), ("http://github.com/acme/shop/pull/9", sha)] {
        assert!(worktree::pr_merge(&work, target, head, Squash, false, &path, &[]).is_err());
    }
    worktree::pr_merge(&work, url, sha, Squash, false, &path, &[]).unwrap();
    worktree::pr_merge(&work, url, sha, Rebase, true, &path, &[]).unwrap();
    // A head that moved since the read: GitHub refuses, and its words come back.
    let stale = "fedcba9876543210fedcba9876543210fedcba98";
    let refused = worktree::pr_merge(&work, url, stale, Squash, false, &path, &[]).unwrap_err();
    assert!(refused.contains("Head branch was modified"), "{refused}");
    let argv = std::fs::read_to_string(log).unwrap();
    let merges: Vec<_> = argv.lines().filter(|l| l.starts_with("pr merge")).collect();
    assert_eq!(
        merges,
        [
            format!("pr merge {url} --squash --match-head-commit {sha}"),
            format!("pr merge {url} --rebase --match-head-commit {sha} --delete-branch --repo github.com/acme/shop"),
            format!("pr merge {url} --squash --match-head-commit {stale}"),
        ]
    );
    assert_eq!(out(&work, &["rev-parse", "HEAD"]), before);
}
