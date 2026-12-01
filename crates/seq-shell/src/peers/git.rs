//! Keeping a shared project's branch honest (owner decision 8): the app reads its own checkout's status and runs the
//! read-only fetch timer, and nothing else. Every git call goes through [`Git::run`], which refuses anything
//! `seq_peer::workspace::is_read_only_git` does not allow (so a pull, push, merge, reset or switch can never start
//! from here), with no console window and no prompt for credentials.
use seq_peer::workspace::{is_read_only_git, parse_porcelain_v2, sanitize_remote, GitState};
use std::path::Path;

/// How the app runs git. Tests give it a fake that records every call.
pub trait Git: Send + Sync {
    /// `git -C <dir> <args>`: `(exit code 0, stdout)`.
    fn exec(&self, dir: &Path, args: &[&str]) -> Result<(bool, String), String>;

    /// The same, after the read-only check: anything else is refused before a process starts.
    fn run(&self, dir: &Path, args: &[&str]) -> Result<(bool, String), String> {
        if !is_read_only_git(args) {
            return Err(format!("not a read-only git call: {}", args.join(" ")));
        }
        self.exec(dir, args)
    }
}

/// The system `git`.
pub struct SystemGit;

impl Git for SystemGit {
    fn exec(&self, dir: &Path, args: &[&str]) -> Result<(bool, String), String> {
        exec_program("git", dir, args, GIT_TIMEOUT)
    }
}

/// Longest one git call may take; a fetch over a slow link is the longest thing it runs.
const GIT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);

/// Run `program` as git is run here, stopped (with its children) at `timeout`.
fn exec_program(
    program: &str,
    dir: &Path,
    args: &[&str],
    timeout: std::time::Duration,
) -> Result<(bool, String), String> {
    {
        let mut c = std::process::Command::new(program);
        sequence_core::process::hide_console(&mut c);
        c.arg("-C")
            .arg(dir)
            .args(args)
            // Never ask for a password or a passphrase: a fetch that needs one fails instead.
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_ASKPASS", "")
            .env("SSH_ASKPASS", "")
            .env("GCM_INTERACTIVE", "never")
            .stdin(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        // Status output is small; anything larger is cut (the call is stopped), not read whole.
        let out = sequence_core::process::run_bounded(c, timeout, 256 * 1024)
            .map_err(|e| format!("git did not start: {e}"))?;
        if out.timed_out {
            return Err("git took too long".into());
        }
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        Ok((out.code == Some(0), text))
    }
}

/// The checkout's state and its origin remote, sanitized (no user name, password, token, query or local path).
pub fn read_status(git: &dyn Git, dir: &Path) -> Result<(GitState, String), String> {
    let (ok, out) = git.run(dir, &["status", "--porcelain=v2", "--branch"])?;
    if !ok {
        return Err("not a git checkout".into());
    }
    let remote = match git.run(dir, &["remote", "get-url", "origin"]) {
        Ok((true, url)) => sanitize_remote(url.lines().next().unwrap_or_default()),
        _ => String::new(),
    };
    Ok((parse_porcelain_v2(&out), remote))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    /// A git that never answers is stopped at the timeout and read as an error, not waited for.
    #[cfg(unix)]
    #[test]
    fn a_git_that_hangs_is_an_error_at_its_timeout() {
        use std::os::unix::fs::PermissionsExt;
        let d = std::env::temp_dir().join(format!("seq-git-hang-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let fake = d.join("git");
        std::fs::write(&fake, "#!/bin/sh\nsleep 300\n").unwrap();
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
        let t = std::time::Instant::now();
        let r = exec_program(
            fake.to_str().unwrap(),
            &d,
            &["status"],
            std::time::Duration::from_millis(300),
        );
        assert!(r.is_err());
        assert!(t.elapsed() < std::time::Duration::from_secs(2));
    }

    #[derive(Default)]
    struct Fake(Mutex<Vec<Vec<String>>>);
    impl Git for Fake {
        fn exec(&self, _dir: &Path, args: &[&str]) -> Result<(bool, String), String> {
            self.0
                .lock()
                .unwrap()
                .push(args.iter().map(|s| s.to_string()).collect());
            Ok(match args {
                ["status", ..] => (
                    true,
                    "# branch.oid 0123456789abcdef\n# branch.head main\n# branch.upstream origin/main\n\
                     # branch.ab +2 -1\n1 .M N... 100644 100644 100644 a b src/x.rs\n"
                        .into(),
                ),
                ["remote", ..] => (true, "https://alex:ghp_secret@github.com/acme/editor.git\n".into()),
                _ => (true, String::new()),
            })
        }
    }

    #[test]
    fn only_read_only_calls_start_and_the_remote_loses_its_credentials() {
        let g = Fake::default();
        let (st, remote) = read_status(&g, Path::new(".")).unwrap();
        assert_eq!(
            (st.branch.as_str(), st.ahead, st.behind, st.dirty),
            ("main", 2, 1, 1)
        );
        assert_eq!(remote, "https://github.com/acme/editor.git");
        assert!(g
            .run(Path::new("."), &seq_peer::workspace::FETCH_ARGS)
            .is_ok());
        for bad in [
            &["pull"][..],
            &["push", "--force"],
            &["reset", "--hard"],
            &["checkout", "main"],
            &["remote", "set-url", "origin", "x"],
        ] {
            assert!(g.run(Path::new("."), bad).is_err(), "{bad:?}");
        }
        let calls = g.0.lock().unwrap().clone();
        assert_eq!(
            calls,
            vec![
                vec!["status", "--porcelain=v2", "--branch"],
                vec!["remote", "get-url", "origin"],
                vec!["fetch", "--prune", "--quiet"],
            ]
        );
    }
}
