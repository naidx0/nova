//! `run_bounded`: a timeout and an output cap, and the whole process tree ends with the command. The commands are
//! Python so the same tests run on Windows (job object) and Unix (process group).
use sequence_core::process::{run_bounded, run_bounded_input, run_bounded_until};
use std::process::Command;
use std::time::{Duration, Instant};

fn py(src: &str) -> Command {
    let mut c = Command::new(if cfg!(windows) { "python" } else { "python3" });
    sequence_core::process::hide_console(&mut c);
    c.arg("-c").arg(src);
    c
}

/// True while `pid` names a live process (a Windows pid is read and its handle released first).
fn alive(pid: &str) -> bool {
    let pid: u32 = pid.trim().parse().unwrap();
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::{CloseHandle, STILL_ACTIVE};
        use windows_sys::Win32::System::Threading::{
            GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
        };
        // SAFETY: plain Win32 calls; the handle is closed before returning.
        unsafe {
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if h.is_null() {
                return false;
            }
            let mut code = 0u32;
            let ok = GetExitCodeProcess(h, &mut code);
            CloseHandle(h);
            ok != 0 && code == STILL_ACTIVE as u32
        }
    }
    // `ps`, not /proc: macOS has no /proc, where a /proc read called every process dead and the test proved nothing.
    #[cfg(unix)]
    {
        let mut ps = Command::new("ps");
        sequence_core::process::hide_console(&mut ps);
        ps.args(["-o", "stat=", "-p", &pid.to_string()])
            .output()
            .is_ok_and(|o| {
                let stat = String::from_utf8_lossy(&o.stdout);
                o.status.success() && !stat.trim().is_empty() && !stat.trim_start().starts_with('Z')
            })
    }
}

const SLEEPER: &str = "import subprocess, sys; \
    s = lambda: subprocess.Popen([sys.executable, '-c', 'import time; time.sleep(300)'], stdout=sys.stdout)";

#[test]
fn a_command_that_hangs_is_killed_at_its_timeout_with_its_children() {
    let c = py(&format!(
        "{SLEEPER}; a, b = s(), s(); print(a.pid, b.pid, flush=True); a.wait()"
    ));
    let t = Instant::now();
    let out = run_bounded(c, Duration::from_secs(2), 1 << 20).unwrap();
    assert!(out.timed_out);
    assert!(t.elapsed() < Duration::from_secs(4));
    assert!(
        alive(&std::process::id().to_string()),
        "the check sees a live process"
    );
    std::thread::sleep(Duration::from_millis(200));
    let pids = String::from_utf8(out.stdout).unwrap();
    assert_eq!(pids.split_whitespace().count(), 2, "{pids:?}");
    for pid in pids.split_whitespace() {
        assert!(!alive(pid), "child {pid} survived its parent's timeout");
    }
}

/// A command told to stop ends at once with everything it started, as at its deadline: a read whose asker is gone
/// leaves nothing running (on Windows a running command's folder cannot be deleted).
#[test]
fn a_command_told_to_stop_ends_at_once_with_its_children() {
    // The command says when its children run; it is told to stop only then.
    let dir = tempfile::tempdir().unwrap();
    let up = dir.path().join("stop-up");
    let c = py(&format!(
        "{SLEEPER}; a, b = s(), s(); print(a.pid, b.pid, flush=True); open(r'{}', 'w').close(); a.wait()",
        up.display()
    ));
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let told = stop.clone();
    let seen = up.clone();
    std::thread::spawn(move || {
        let t = Instant::now();
        while !seen.exists() && t.elapsed() < Duration::from_secs(30) {
            std::thread::sleep(Duration::from_millis(10));
        }
        told.store(true, std::sync::atomic::Ordering::SeqCst);
    });
    let t = Instant::now();
    let out = run_bounded_until(c, Duration::from_secs(60), 1 << 20, &stop).unwrap();
    assert!(
        t.elapsed() < Duration::from_secs(10),
        "stopped, not run to its deadline: {:?}",
        t.elapsed()
    );
    assert!(!out.success(), "a stopped command is not a success");
    std::thread::sleep(Duration::from_millis(200));
    let pids = String::from_utf8(out.stdout).unwrap();
    assert_eq!(pids.split_whitespace().count(), 2, "{pids:?}");
    for pid in pids.split_whitespace() {
        assert!(!alive(pid), "child {pid} survived the stop");
    }
    let _ = std::fs::remove_file(&up);
}

#[test]
fn stdout_is_cut_while_reading() {
    let c = py("import sys\nwhile True: sys.stdout.write('x' * 65536)");
    let t = Instant::now();
    let out = run_bounded(c, Duration::from_secs(10), 1 << 20).unwrap();
    assert!(out.truncated);
    assert!(!out.timed_out);
    assert!(out.stdout.len() <= 1 << 20);
    assert!(t.elapsed() < Duration::from_secs(5));
}

#[test]
fn a_command_that_finishes_returns_its_output_and_status() {
    let c = py(
        "import sys; sys.stdout.buffer.write(b'hi\\n'); sys.stderr.buffer.write(b'oops\\n'); sys.exit(3)",
    );
    let out = run_bounded(c, Duration::from_secs(5), 1 << 20).unwrap();
    assert_eq!(out.stdout, b"hi\n");
    assert_eq!(out.stderr, b"oops\n");
    assert_eq!(out.code, Some(3));
    assert!(!out.timed_out && !out.truncated);
}

#[test]
fn an_exited_parent_with_a_child_holding_the_pipe_still_obeys_the_deadline() {
    let c = py(&format!("{SLEEPER}; print(s().pid, flush=True)"));
    let t = Instant::now();
    let out = run_bounded(c, Duration::from_secs(2), 1 << 20).unwrap();
    assert!(out.timed_out, "the remaining pipe must still be bounded");
    assert!(t.elapsed() < Duration::from_secs(4));
    let pid = std::str::from_utf8(&out.stdout).unwrap().trim().to_string();
    assert!(!pid.is_empty());
    std::thread::sleep(Duration::from_millis(200));
    assert!(
        !alive(&pid),
        "child {pid} survived after holding the pipe open"
    );
}

/// Nov 21: `gh auth status` read as failed under load (the GitHub row stayed Available) because the wait for its pipes
/// to close also waited on a process outside the command: on macOS a process another thread starts at that moment can
/// pick up the pipe before it is close-on-exec. Here a process leaves the command's group and keeps the pipes for 30 s;
/// the command and its group are gone, so the result is the command's own, at once and not a timeout.
#[cfg(unix)]
#[test]
fn a_pipe_held_from_outside_the_finished_group_does_not_hold_the_result() {
    let mut c = Command::new("sh");
    sequence_core::process::hide_console(&mut c);
    c.arg("-c")
        .arg("perl -e 'setpgrp(0, 0); sleep 30' & echo $! >&2; echo ok; exit 0");
    let t = Instant::now();
    let out = run_bounded(c, Duration::from_secs(10), 1 << 20).unwrap();
    assert!(
        t.elapsed() < Duration::from_secs(5),
        "ended on the group's exit: {:?}",
        t.elapsed()
    );
    assert!(out.success(), "the command's own result: {out:?}");
    assert_eq!(out.stdout, b"ok\n");
    // The escaped holder is the test's own to end.
    let pid = String::from_utf8_lossy(&out.stderr).trim().to_string();
    let mut kill = Command::new("kill");
    sequence_core::process::hide_console(&mut kill);
    let _ = kill.arg(&pid).status();
}

/// A command that is done at once returns at once: the result waits on the exit, not on a 10 ms poll. Unix only,
/// where `true` starts in about a millisecond; the fastest of several runs keeps a busy machine from failing it.
#[cfg(unix)]
#[test]
fn a_command_that_exits_at_once_returns_in_well_under_ten_ms() {
    let fastest = (0..20)
        .map(|_| {
            let mut c = Command::new("true");
            sequence_core::process::hide_console(&mut c);
            let t = Instant::now();
            let out = run_bounded(c, Duration::from_secs(5), 1 << 20).unwrap();
            assert!(out.success(), "{out:?}");
            t.elapsed()
        })
        .min()
        .unwrap();
    assert!(
        fastest < Duration::from_millis(5),
        "fastest run took {fastest:?}"
    );
}

#[test]
fn a_command_that_closes_its_pipes_and_hangs_is_still_killed_at_its_timeout() {
    let c = py("import os, time; os.close(1); os.close(2); time.sleep(300)");
    let t = Instant::now();
    let out = run_bounded(c, Duration::from_millis(500), 1 << 20).unwrap();
    assert!(out.timed_out, "{out:?}");
    assert!(t.elapsed() < Duration::from_secs(3), "{:?}", t.elapsed());
}

/// The deadline holds while a large input is still being written: a command that never reads stdin would block the
/// write, so it runs on its own thread and the command is still killed at its timeout.
#[test]
fn a_command_that_never_reads_its_stdin_is_still_killed_at_its_timeout() {
    let c = py("import os, time; print(os.getpid(), flush=True); time.sleep(300)");
    let input = vec![b'x'; 8 << 20];
    let t = Instant::now();
    let out = run_bounded_input(c, Some(&input), Duration::from_secs(2), 1 << 20).unwrap();
    assert!(out.timed_out, "{out:?}");
    assert!(
        t.elapsed() < Duration::from_secs(6),
        "the deadline, not the write, decides when this returns: {:?}",
        t.elapsed()
    );
    std::thread::sleep(Duration::from_millis(200));
    let pid = String::from_utf8(out.stdout).unwrap();
    assert!(!alive(pid.trim()), "the command survived its timeout");
}

#[test]
fn a_command_that_closes_its_pipes_before_it_exits_returns_its_status() {
    let c = py(
        // The bytes go straight to the pipe: Windows' text-mode stdout would write the line break as CRLF.
        "import os, sys, time; os.write(1, b'hi\\n'); \
         os.close(1); os.close(2); time.sleep(0.05); sys.exit(7)",
    );
    let out = run_bounded(c, Duration::from_secs(5), 1 << 20).unwrap();
    assert_eq!(out.stdout, b"hi\n");
    assert_eq!(out.code, Some(7));
    assert!(!out.timed_out && !out.truncated);
}
