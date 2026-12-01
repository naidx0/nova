//! A status command that hangs is stopped at its cap and reaped, not left as a zombie (perf review W1).
#![cfg(unix)]
use seq_accounts::Accounts;
use std::os::unix::fs::PermissionsExt;

#[test]
fn a_hung_status_command_is_killed_and_reaped() {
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
    let _ = accounts.status(&a.id, Some(&script));
    let pid = std::fs::read_to_string(&pidfile)
        .unwrap()
        .trim()
        .to_string();
    // Killed but never waited for, a child stays in /proc as a zombie until its parent ends.
    assert!(
        !std::path::Path::new(&format!("/proc/{pid}")).exists(),
        "the timed-out status command was left as a zombie"
    );
}
