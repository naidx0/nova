//! A status command that hangs is stopped at its cap and reaped, not left as a zombie (perf review W1).
#![cfg(unix)]
use seq_accounts::{Accounts, STATUS_CAP};
use std::os::unix::fs::PermissionsExt;
use std::time::{Duration, Instant};

/// The hung command's cap here: the app's kill path, without waiting out its [`STATUS_CAP`]. Long enough for the
/// script to write its pid first.
const CAP: Duration = Duration::from_secs(1);

#[test]
fn a_hung_status_command_is_killed_and_reaped() {
    assert_eq!(
        STATUS_CAP,
        Duration::from_secs(15),
        "a cold CLI start gets 15 s before the login-file fallback"
    );
    let d = std::env::temp_dir().join(format!("seq-acc-hang-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let pidfile = d.join("pid");
    let script = d.join("hang");
    std::fs::write(
        &script,
        format!(
            "#!/bin/sh\necho $$ > \"{}\"\nexec sleep 30\n",
            pidfile.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    let accounts = Accounts::open(d.join("data"), d.join("home")).unwrap();
    let a = accounts.add("claude", "Work", None, false).unwrap();
    let t = Instant::now();
    let _ = accounts.status_with(&a.id, Some(&script), CAP);
    let elapsed = t.elapsed();
    assert!(
        elapsed >= CAP && elapsed < STATUS_CAP,
        "stopped at the cap, not at sleep's 30 s: {elapsed:?}"
    );
    let pid = std::fs::read_to_string(&pidfile)
        .unwrap()
        .trim()
        .to_string();
    // Killed but never waited for, a child stays a zombie until its parent ends, and `kill -0` still finds it. On macOS
    // there is no /proc, so this asks the process table itself, on every unix.
    // Control: a child that has exited and that nobody waited for is a zombie (`ps` says Z), and `alive` finds it.
    let mut control = cmd("true").spawn().unwrap();
    let planted = control.id().to_string();
    let zombie = (0..200).any(|_| {
        let stat = cmd("ps")
            .args(["-o", "stat=", "-p", &planted])
            .output()
            .unwrap();
        let z = String::from_utf8_lossy(&stat.stdout)
            .trim()
            .starts_with('Z');
        if !z {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        z
    });
    assert!(zombie, "control: the exited child became a zombie");
    assert!(alive(&planted), "control: a zombie is found");
    control.wait().unwrap();
    assert!(
        !alive(&pid),
        "the timed-out status command was left as a zombie"
    );
}

/// Whether `pid` is still in the process table, a zombie included.
fn alive(pid: &str) -> bool {
    cmd("kill")
        .args(["-0", pid])
        .stderr(std::process::Stdio::null())
        .status()
        .unwrap()
        .success()
}

/// A command that opens no console window (the repository's rule for every spawn; a no-op off Windows).
fn cmd(program: &str) -> std::process::Command {
    let mut c = std::process::Command::new(program);
    sequence_core::process::hide_console(&mut c);
    c
}
