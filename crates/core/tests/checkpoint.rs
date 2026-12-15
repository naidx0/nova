//! Checkpoints against the real git in temporary repositories: what a turn would change, taken back.
use sequence_core::checkpoint::{self, BEFORE_RESTORE, KEEP};
use sequence_core::process::hide_console;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};

struct Tmp(PathBuf);
impl Tmp {
    fn new(tag: &str) -> Tmp {
        static N: AtomicU32 = AtomicU32::new(0);
        let p = std::env::temp_dir().join(format!(
            "seqcp-{tag}-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        Tmp(std::fs::canonicalize(&p).unwrap())
    }
}
impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn git(dir: &Path, args: &[&str]) -> String {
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
    assert!(
        o.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&o.stderr)
    );
    String::from_utf8_lossy(&o.stdout).trim().to_string()
}

/// Checkpoints `turn 0` to `turn n-1` of `key`, shaped as `take` writes them on a clean checkout (HEAD's tree, HEAD
/// as parent, the label as subject, under `refs/sequence/checkpoints/<key>/<13-digit ms>`), in one `git fast-import`.
/// Their ids are in 2001, so a real `take` after them is newer.
fn plant_checkpoints(dir: &Path, key: &str, n: usize) {
    use std::io::Write;
    let head = git(dir, &["rev-parse", "HEAD"]);
    let mut script = String::new();
    for i in 0..n {
        let msg = format!("turn {i}");
        script.push_str(&format!(
            "commit refs/sequence/checkpoints/{key}/{:013}\n\
             committer Sequence <checkpoint@sequence.invalid> 1000000000 +0000\n\
             data {}\n{msg}\nfrom {head}\n\n",
            1_000_000_000_000u64 + i as u64,
            msg.len()
        ));
    }
    let mut c = Command::new("git");
    hide_console(&mut c);
    let mut child = c
        .arg("-C")
        .arg(dir)
        .env(
            "GIT_CONFIG_GLOBAL",
            if cfg!(windows) { "NUL" } else { "/dev/null" },
        )
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .args(["fast-import", "--quiet"])
        .stdin(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("git must be installed to run these tests");
    child
        .stdin
        .take()
        .unwrap()
        .write_all(script.as_bytes())
        .unwrap();
    let o = child.wait_with_output().unwrap();
    assert!(
        o.status.success(),
        "git fast-import: {}",
        String::from_utf8_lossy(&o.stderr)
    );
}

fn write(dir: &Path, rel: &str, text: &str) {
    let p = dir.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, text).unwrap();
}

fn read(dir: &Path, rel: &str) -> Option<String> {
    std::fs::read_to_string(dir.join(rel)).ok()
}

/// A repository with one commit: `a.txt` and `src/lib.rs`, and `.gitignore` leaving `build/` out.
fn repo(tag: &str) -> Tmp {
    let t = Tmp::new(tag);
    git(&t.0, &["init", "-q", "-b", "main"]);
    git(&t.0, &["config", "user.name", "Test"]);
    git(&t.0, &["config", "user.email", "test@example.invalid"]);
    write(&t.0, "a.txt", "one\n");
    write(&t.0, "src/lib.rs", "fn a() {}\n");
    write(&t.0, ".gitignore", "build/\n");
    git(&t.0, &["add", "-A"]);
    git(&t.0, &["commit", "-q", "-m", "first"]);
    t
}

/// What a person could lose: the state git itself reports.
fn state(dir: &Path) -> (String, String, String, String) {
    (
        git(dir, &["rev-parse", "HEAD"]),
        git(dir, &["symbolic-ref", "HEAD"]),
        git(dir, &["diff", "--cached", "--name-only"]),
        git(dir, &["stash", "list"]),
    )
}

#[test]
fn a_restore_puts_edited_deleted_and_new_files_back_and_can_be_undone() {
    let t = repo("round");
    let d = &t.0;
    // The person has work of their own in flight: an unstaged edit, a staged file, an untracked file.
    write(d, "a.txt", "one\nmine\n");
    write(d, "staged.txt", "staged\n");
    git(d, &["add", "staged.txt"]);
    write(d, "notes/todo.md", "untracked\n");
    write(d, "build/out.bin", "ignored\n");
    let before = state(d);
    let cp = checkpoint::take(d, "7", "  Keep the name\n optional  ")
        .unwrap()
        .expect("a repository has checkpoints");
    assert_eq!(cp.label, "Keep the name optional", "the label is one line");
    assert_eq!(
        state(d),
        before,
        "taking one leaves HEAD, the branch, the index and the stash alone"
    );
    assert_eq!(
        git(d, &["branch", "--list"]).lines().count(),
        1,
        "and makes no branch"
    );

    // The turn: edits, deletes, adds (one in a new folder), and writes into the ignored folder.
    write(d, "a.txt", "rewritten\n");
    std::fs::remove_file(d.join("src/lib.rs")).unwrap();
    std::fs::remove_file(d.join("notes/todo.md")).unwrap();
    write(d, "new/deep/made.rs", "fn made() {}\n");
    write(d, "build/out.bin", "rebuilt\n");

    let done = checkpoint::restore(d, "7", &cp.id).unwrap();
    assert_eq!(
        done.files, 4,
        "a.txt, src/lib.rs, notes/todo.md and new/deep/made.rs"
    );
    assert_eq!(
        read(d, "a.txt").as_deref(),
        Some("one\nmine\n"),
        "the person's unstaged edit is back, not HEAD's text"
    );
    assert_eq!(
        read(d, "src/lib.rs").as_deref(),
        Some("fn a() {}\n"),
        "a deleted file is back"
    );
    assert_eq!(
        read(d, "notes/todo.md").as_deref(),
        Some("untracked\n"),
        "an untracked file is back"
    );
    assert_eq!(read(d, "staged.txt").as_deref(), Some("staged\n"));
    assert!(
        !d.join("new").exists(),
        "a file made since is gone, with the folders it left empty"
    );
    assert_eq!(
        read(d, "build/out.bin").as_deref(),
        Some("rebuilt\n"),
        "an ignored file is left alone"
    );
    assert_eq!(
        state(d),
        before,
        "the restore leaves HEAD, the branch, the index and the stash alone"
    );

    // The restore is itself a checkpoint, newest first, and restoring it brings the turn's work back.
    let all = checkpoint::list(d, "7").unwrap();
    assert_eq!(
        all.iter().map(|c| c.label.as_str()).collect::<Vec<_>>(),
        vec![BEFORE_RESTORE, "Keep the name optional"]
    );
    assert_eq!(all[0], done.undo);
    checkpoint::restore(d, "7", &done.undo.id).unwrap();
    assert_eq!(read(d, "a.txt").as_deref(), Some("rewritten\n"));
    assert!(!d.join("src/lib.rs").exists() && !d.join("notes/todo.md").exists());
    assert_eq!(
        read(d, "new/deep/made.rs").as_deref(),
        Some("fn made() {}\n")
    );
}

#[test]
fn a_restore_with_nothing_changed_changes_nothing() {
    let t = repo("same");
    let cp = checkpoint::take(&t.0, "1", "x").unwrap().unwrap();
    assert_eq!(checkpoint::restore(&t.0, "1", &cp.id).unwrap().files, 0);
    assert_eq!(read(&t.0, "a.txt").as_deref(), Some("one\n"));
}

#[test]
fn threads_keep_their_own_checkpoints_and_only_the_newest() {
    let t = repo("keys");
    let d = &t.0;
    // The first KEEP are planted in one git process (`take` spawns about 12 each); the real `take`s that follow
    // each go past KEEP and prune.
    plant_checkpoints(d, "1", KEEP);
    assert_eq!(checkpoint::list(d, "1").unwrap().len(), KEEP);
    for i in KEEP..KEEP + 3 {
        checkpoint::take(d, "1", &format!("turn {i}"))
            .unwrap()
            .unwrap();
    }
    checkpoint::take(d, "2", "other").unwrap().unwrap();
    let one = checkpoint::list(d, "1").unwrap();
    assert_eq!(one.len(), KEEP, "the oldest are dropped");
    assert_eq!(one[0].label, format!("turn {}", KEEP + 2), "newest first");
    assert!(
        one.windows(2).all(|w| w[0].at > w[1].at),
        "each has its own place in the order"
    );
    assert_eq!(
        checkpoint::list(d, "2").unwrap().len(),
        1,
        "another thread's are its own"
    );
    assert!(
        checkpoint::restore(d, "2", &one[0].id).is_err(),
        "one thread cannot restore another's"
    );
}

#[test]
fn a_folder_inside_the_repository_restores_only_itself() {
    let t = repo("sub");
    let d = &t.0;
    let cp = checkpoint::take(&d.join("src"), "3", "sub")
        .unwrap()
        .unwrap();
    write(d, "src/lib.rs", "fn changed() {}\n");
    write(d, "src/more.rs", "fn more() {}\n");
    write(d, "a.txt", "outside\n");
    let done = checkpoint::restore(&d.join("src"), "3", &cp.id).unwrap();
    assert_eq!(done.files, 2);
    assert_eq!(read(d, "src/lib.rs").as_deref(), Some("fn a() {}\n"));
    assert!(!d.join("src/more.rs").exists());
    assert_eq!(
        read(d, "a.txt").as_deref(),
        Some("outside\n"),
        "a file outside the folder is not the thread's to put back"
    );
}

#[test]
fn a_repository_with_no_commit_and_a_plain_folder() {
    let t = Tmp::new("fresh");
    assert_eq!(
        checkpoint::take(&t.0, "1", "x").unwrap(),
        None,
        "a plain folder has none"
    );
    assert!(checkpoint::list(&t.0, "1").unwrap().is_empty());
    git(&t.0, &["init", "-q", "-b", "main"]);
    write(&t.0, "a.txt", "first\n");
    let cp = checkpoint::take(&t.0, "1", "before the first commit")
        .unwrap()
        .unwrap();
    write(&t.0, "a.txt", "second\n");
    write(&t.0, "b.txt", "new\n");
    checkpoint::restore(&t.0, "1", &cp.id).unwrap();
    assert_eq!(read(&t.0, "a.txt").as_deref(), Some("first\n"));
    assert!(!t.0.join("b.txt").exists());
}

#[test]
fn a_key_or_an_id_that_could_name_another_ref_is_refused() {
    let t = repo("bad");
    for key in ["", "../heads/main", "a/b", "1 2"] {
        assert!(checkpoint::take(&t.0, key, "x").is_err(), "{key:?}");
        assert!(checkpoint::list(&t.0, key).is_err(), "{key:?}");
    }
    for id in ["", "HEAD", "../../heads/main", "12a"] {
        assert!(checkpoint::restore(&t.0, "1", id).is_err(), "{id:?}");
    }
    assert!(
        checkpoint::restore(&t.0, "1", "0000000000001").is_err(),
        "a checkpoint that is not there"
    );
}

/// A checkpoint starts from the checkout's own index (its stat cache), so a turn's snapshot hashes only the files that
/// changed: an unchanged file is never opened (here it cannot be: it is unreadable), a changed one is in the tree, and
/// a checkout with no index of its own (HEAD's tree is the start) gives the same tree.
#[cfg(unix)]
#[test]
fn a_checkpoint_hashes_only_what_changed_and_keeps_the_working_tree() {
    use std::os::unix::fs::PermissionsExt;
    let t = repo("seeded");
    write(&t.0, "secret.txt", "kept\n");
    git(&t.0, &["add", "secret.txt"]);
    git(&t.0, &["commit", "-q", "-m", "secret"]);
    // Old enough that git trusts its stat entry (not racily clean), then unreadable.
    std::fs::File::options()
        .write(true)
        .open(t.0.join("secret.txt"))
        .unwrap()
        .set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(978_307_200))
        .unwrap();
    git(&t.0, &["update-index", "--refresh"]);
    let secret = t.0.join("secret.txt");
    std::fs::set_permissions(&secret, std::fs::Permissions::from_mode(0o000)).unwrap();
    // The race the PC runner hit, made certain: `a.txt` is rewritten at the same size, and with the same mtime as its
    // index entry, which is as new as the index ("racily clean"). Only that rule makes git hash it again, so a seed
    // index stamped with a newer time loses the edit. ctime is not trusted here, as when the rewrite lands in the
    // entry's own timestamp tick.
    git(&t.0, &["config", "core.trustctime", "false"]);
    let tick = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
    let stamp = |name: &str| {
        std::fs::File::options()
            .write(true)
            .open(t.0.join(name))
            .unwrap()
            .set_modified(tick)
            .unwrap()
    };
    stamp("a.txt");
    git(&t.0, &["update-index", "--refresh"]);
    stamp(".git/index");
    write(&t.0, "a.txt", "two\n");
    stamp("a.txt");
    let cp = checkpoint::take(&t.0, "7", "seeded");
    std::fs::set_permissions(&secret, std::fs::Permissions::from_mode(0o644)).unwrap();
    let cp = cp
        .expect("an unchanged file is never read")
        .expect("a checkpoint");
    let tree = git(&t.0, &["rev-parse", &format!("{}^{{tree}}", cp.commit)]);
    assert_eq!(
        git(&t.0, &["show", &format!("{}:a.txt", cp.commit)]),
        "two",
        "the changed file is in the tree"
    );
    assert_eq!(
        git(&t.0, &["show", &format!("{}:secret.txt", cp.commit)]),
        "kept"
    );
    // No index of its own: HEAD's tree is the start, and the working tree comes out the same.
    std::fs::remove_file(t.0.join(".git/index")).unwrap();
    let again = checkpoint::take(&t.0, "7", "no index").unwrap().unwrap();
    assert_eq!(
        git(&t.0, &["rev-parse", &format!("{}^{{tree}}", again.commit)]),
        tree,
        "the same tree both ways"
    );
}

/// How many git processes ran with `dir` in their arguments, read from git's own trace2 event log (one `start` event
/// per process). Every git `take` runs names the folder with `-C`, so other tests' git in this process are not counted.
fn spawns_in(log: &Path, dir: &Path) -> usize {
    let needle = dir.file_name().unwrap().to_string_lossy().to_string();
    std::fs::read_to_string(log)
        .unwrap_or_default()
        .lines()
        .filter(|l| l.contains(r#""event":"start""#) && l.contains(&needle))
        .count()
}

/// The batch that writes the new ref also drops the oldest, so a failure aborts it whole (here a stale lock on the
/// ref being dropped, as a crashed git leaves behind); the new ref is still written on its own.
#[test]
fn a_failed_ref_batch_still_writes_the_new_checkpoint() {
    let t = repo("fallback");
    let d = &t.0;
    plant_checkpoints(d, "1", KEEP);
    let oldest = checkpoint::list(d, "1").unwrap().last().unwrap().id.clone();
    let lock = d.join(format!(".git/refs/sequence/checkpoints/1/{oldest}.lock"));
    std::fs::write(&lock, "").unwrap();
    let cp = checkpoint::take(d, "1", "turn").unwrap().unwrap();
    let _ = std::fs::remove_file(&lock);
    assert_eq!(
        git(
            d,
            &[
                "rev-parse",
                &format!("refs/sequence/checkpoints/1/{}", cp.id)
            ],
        ),
        cp.commit,
        "the new checkpoint ref points at its commit"
    );
    let all = checkpoint::list(d, "1").unwrap();
    assert_eq!(all[0], cp, "the new checkpoint is listed");
    assert_eq!(all.len(), KEEP + 1, "the batch failed before its drop ran");
}

#[test]
fn a_checkpoint_runs_six_git_processes_even_when_it_drops_the_oldest() {
    let t = repo("spawns");
    let d = &t.0;
    plant_checkpoints(d, "1", KEEP);
    write(d, "a.txt", "two\n");
    // Beside the repository in the temp folder as Windows names it: `Tmp` canonicalizes to a `\\?\` path there, and Git for
    // Windows writes no trace to a target named that way, so the count read zero.
    let log = std::env::temp_dir()
        .join(d.file_name().unwrap())
        .with_extension("trace2.json");
    let _ = std::fs::remove_file(&log);
    // Each test runs in its own process under nextest; under `cargo test` the folder filter keeps others out.
    std::env::set_var("GIT_TRACE2_EVENT", &log);
    let cp = checkpoint::take(d, "1", "turn").unwrap().unwrap();
    std::env::remove_var("GIT_TRACE2_EVENT");
    let n = spawns_in(&log, d);
    let _ = std::fs::remove_file(&log);
    assert!(n > 0, "the trace saw take's git");
    assert!(n <= 6, "take ran {n} git processes");
    let all = checkpoint::list(d, "1").unwrap();
    assert_eq!(all.len(), KEEP, "the oldest is dropped");
    assert_eq!(all[0], cp, "the new one is first");
    assert_eq!(git(d, &["show", &format!("{}:a.txt", cp.commit)]), "two");
}
