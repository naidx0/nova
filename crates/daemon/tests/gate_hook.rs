//! The generated v2 Git hook reaches the bundled daemon, which runs a configured fake check through the bounded core
//! process helper and writes an ingestible result. No agent CLI, account or network is used.

use sequence_core::control::Gate;
use sequence_core::gatehook;
use sequence_core::process::hide_console;
use sequence_core::Store;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};

struct Tmp(PathBuf);
impl Tmp {
    fn new() -> Self {
        static N: AtomicU32 = AtomicU32::new(0);
        let path = std::env::temp_dir().join(format!(
            "seq-gate-helper-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}
impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn git(dir: &Path, args: &[&str]) -> (bool, String) {
    let mut cmd = Command::new("git");
    hide_console(&mut cmd);
    let out = cmd
        .current_dir(dir)
        .env(
            "GIT_CONFIG_GLOBAL",
            if cfg!(windows) { "NUL" } else { "/dev/null" },
        )
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "-c",
            "commit.gpgsign=false",
            "-c",
            "core.autocrlf=false",
        ])
        .args(args)
        .output()
        .expect("git is required for this local fixture");
    (
        out.status.success(),
        format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        ),
    )
}

fn gate(command: &str) -> Gate {
    Gate {
        id: "fake-check".into(),
        name: "Fake check".into(),
        event: "push".into(),
        branch: "main".into(),
        command: command.into(),
        // wait: the fake checks exit at once; the timeout only bounds a hung run, so it must outlast seqd's start
        // and a sh spawn on a machine running several cargo builds (2 s was hit under load, ticket 857).
        timeout_secs: 60,
        blocking: true,
        enabled: true,
        run_on_settle: false,
    }
}

fn executable(path: &Path, text: &str) {
    std::fs::write(path, text).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700)).unwrap();
    }
}

/// The check as a gate command: gates run under POSIX sh (Git's own on Windows), which takes `/` in drive paths.
fn sh_path(path: &Path) -> String {
    let text = path.to_string_lossy().into_owned();
    if cfg!(windows) {
        text.replace('\\', "/")
    } else {
        text
    }
}

#[test]
fn v2_hook_runs_the_sibling_seqd_and_ingests_pass_and_failure_records() {
    let tmp = Tmp::new();
    let work = tmp.0.join("work");
    let remote = tmp.0.join("remote.git");
    std::fs::create_dir_all(&work).unwrap();
    assert!(
        git(
            &tmp.0,
            &["init", "--bare", "-b", "main", remote.to_str().unwrap()]
        )
        .0
    );
    assert!(git(&work, &["init", "-b", "main"]).0);
    std::fs::write(work.join("tracked.txt"), "fixture\n").unwrap();
    assert!(git(&work, &["add", "tracked.txt"]).0);
    assert!(git(&work, &["commit", "-m", "fixture"]).0);
    assert!(
        git(
            &work,
            &["remote", "add", "origin", remote.to_str().unwrap()]
        )
        .0
    );

    let check = tmp.0.join("fake-check");
    executable(
        &check,
        "#!/bin/sh\nprintf 'fake check failed\\n' >&2\nexit 9\n",
    );
    let store = Store::memory_db().unwrap();
    let saved = store
        .gate_put("fixture-project", &gate(&sh_path(&check)))
        .unwrap();
    let daemon = Path::new(env!("CARGO_BIN_EXE_seqd"));
    assert!(daemon.is_file(), "the tested sidecar exists");
    gatehook::hook_install_bounded(
        &work,
        &store.gates("fixture-project").unwrap(),
        true,
        daemon,
    )
    .unwrap();

    let (pushed, output) = git(&work, &["push", "origin", "main"]);
    assert!(
        !pushed,
        "the bounded fake check refuses a blocking push: {output}"
    );
    assert!(output.contains("fake check failed"), "{output}");
    assert_eq!(
        gatehook::ingest(&store, "fixture-project", &work).unwrap(),
        1
    );
    let failed = store.gate_runs("fixture-project", 1).unwrap().remove(0);
    assert_eq!(
        (
            failed.gate_id.as_str(),
            failed.outcome.as_str(),
            failed.exit_code,
            failed.blocked,
            failed.source.as_str()
        ),
        (saved.id.as_str(), "fail", Some(9), true, "hook")
    );
    assert!(failed.output.contains("fake check failed"));

    executable(&check, "#!/bin/sh\nprintf 'fake check passed\\n'\nexit 0\n");
    let mut passing = saved;
    passing.command = sh_path(&check);
    store.gate_put("fixture-project", &passing).unwrap();
    gatehook::sync_config(&work, &store.gates("fixture-project").unwrap()).unwrap();
    std::fs::write(work.join("tracked.txt"), "second fixture commit\n").unwrap();
    assert!(git(&work, &["add", "tracked.txt"]).0);
    assert!(git(&work, &["commit", "-m", "second fixture"]).0);
    let (pushed, output) = git(&work, &["push", "origin", "main"]);
    assert!(
        pushed,
        "the bounded fake check permits a passing push: {output}"
    );
    assert_eq!(
        gatehook::ingest(&store, "fixture-project", &work).unwrap(),
        1
    );
    let passed = store.gate_runs("fixture-project", 1).unwrap().remove(0);
    assert_eq!(
        (passed.outcome.as_str(), passed.exit_code, passed.blocked),
        ("pass", Some(0), false)
    );
    let log_files = std::fs::read_dir(work.join(".git/sequence-gates/runs"))
        .unwrap()
        .filter_map(Result::ok)
        .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "log"))
        .count();
    assert_eq!(log_files, 0, "v2 hooks never create unbounded log files");
}
