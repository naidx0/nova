//! `seqd accounts login` for the row of an installed CLI that has no account yet, and the reason when it cannot start.
//! Not unix-gated: it runs on the owner's Windows machine. Nothing is launched (no `--launch`).
use serde_json::Value;
use std::path::PathBuf;
use std::process::Command;

fn seqd(home: &PathBuf, data: &PathBuf) -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_seqd"));
    sequence_core::process::hide_console(&mut c);
    c.env("HOME", home)
        .env("USERPROFILE", home)
        .env("SEQUENCE_DATA", data);
    c
}

fn tmp(tag: &str) -> (PathBuf, PathBuf) {
    let d = std::env::temp_dir().join(format!("seqd-det-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("home")).unwrap();
    (d.join("home"), d.join("data"))
}

#[test]
fn a_detected_row_signs_in_and_an_unknown_one_says_why() {
    let (home, data) = tmp("a");
    let o = seqd(&home, &data)
        .args(["accounts", "login", "claude-detected"])
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stdout));
    let flow: Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(flow["argv"][1], "auth");
    let list: Value = serde_json::from_slice(
        &seqd(&home, &data)
            .args(["accounts", "list"])
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap();
    assert_eq!(list[0]["id"], "acc_claude_default");
    // Negative control: a name that is no account says so on stdout, with stderr empty (what the app now reads).
    let o = seqd(&home, &data)
        .args(["accounts", "login", "nothing-detected"])
        .output()
        .unwrap();
    assert!(!o.status.success());
    assert!(o.stderr.is_empty());
    let v: Value = serde_json::from_slice(&o.stdout).unwrap();
    assert!(v["error"].as_str().unwrap().contains("unknown account"));
}

/// An ACP account's sign-in is the method the agent advertised at `initialize` (its own `terminal`
/// argv and env), not the provider's default login. A fake `opencode` on PATH speaks ACP;
/// `accounts login` (no `--launch`) prints the flow it would run. When it advertises nothing the
/// provider default stands, and an agent that cannot answer `initialize` fails plainly.
#[test]
fn an_acp_accounts_sign_in_is_the_method_the_agent_advertised() {
    let (home, data) = tmp("acp");
    let bin = home.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let fake =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/fake-bins/fake-acp");
    #[cfg(unix)]
    {
        std::fs::write(
            bin.join("opencode"),
            format!("#!/bin/sh\nexec \"{}\" \"$@\"\n", fake.display()),
        )
        .unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(bin.join("opencode"), std::fs::Permissions::from_mode(0o755))
            .unwrap();
    }
    #[cfg(windows)]
    std::fs::write(
        bin.join("opencode.cmd"),
        format!("@echo off\r\npython \"{}\" %*\r\n", fake.display()),
    )
    .unwrap();
    let sep = if cfg!(windows) { ";" } else { ":" };
    let path = format!(
        "{bin}{sep}{path}",
        bin = bin.display(),
        path = std::env::var("PATH").unwrap_or_default()
    );
    let add = seqd(&home, &data)
        .args(["accounts", "add", "opencode", "W"])
        .output()
        .unwrap();
    assert!(
        add.status.success(),
        "{}",
        String::from_utf8_lossy(&add.stdout)
    );
    let id = serde_json::from_slice::<Value>(&add.stdout).unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let login = |envs: &[(&str, &str)]| {
        let mut c = seqd(&home, &data);
        c.env("PATH", &path).args(["accounts", "login", &id]);
        for (k, v) in envs {
            c.env(k, v);
        }
        c.output().unwrap()
    };
    // The advertised `terminal` method's argv and env are the flow.
    let o = login(&[("FAKE_ACP_AUTH_REQUIRED", "1")]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stdout));
    let flow: Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(flow["argv"], serde_json::json!(["opencode", "--login"]));
    assert!(
        flow["env"]
            .as_array()
            .unwrap()
            .contains(&serde_json::json!(["FAKE_ACP_TERM", "1"])),
        "{flow}"
    );
    // Nothing advertised: the provider's default login command stands.
    let o = login(&[]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stdout));
    let flow: Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(
        flow["argv"],
        serde_json::json!(["opencode", "auth", "login"])
    );
    // An agent that cannot answer `initialize` fails the request instead of marking `signing_in`.
    let o = login(&[("FAKE_ACP_INIT_ERROR", "1")]);
    assert!(!o.status.success());
    let v: Value = serde_json::from_slice(&o.stdout).unwrap();
    assert!(
        v["error"]
            .as_str()
            .unwrap_or("")
            .contains("initialize failed"),
        "{v}"
    );
}

/// The owner's first run: "accounts_login timed out after 15 seconds". `seqd accounts login --launch` opens the CLI's own
/// sign-in window and must answer at once; the app reads its stdout to the end. The window used to inherit seqd's stdout,
/// so the app's read waited until the person finished signing in (or closed the window), past the UI's 15 s deadline.
/// Here the fake CLI's sign-in takes 8 s; seqd must answer well before it ends. (A real, short-lived console window opens.)
#[cfg(windows)]
#[test]
fn a_launched_sign_in_does_not_hold_seqds_answer() {
    let (home, data) = tmp("launch");
    let bin = home.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let fake = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/fake-bins/fake-claude");
    std::fs::write(
        bin.join("claude.cmd"),
        format!("@echo off\r\npython \"{}\" %*\r\n", fake.display()),
    )
    .unwrap();
    let path = format!(
        "{};{}",
        bin.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let add = seqd(&home, &data)
        .args(["accounts", "add", "claude", "Second"])
        .output()
        .unwrap();
    assert!(
        add.status.success(),
        "{}",
        String::from_utf8_lossy(&add.stdout)
    );
    let id = serde_json::from_slice::<Value>(&add.stdout).unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let t0 = std::time::Instant::now();
    let o = seqd(&home, &data)
        .env("PATH", &path)
        .env("FAKE_LOGIN_HOLD", "8")
        .args(["accounts", "login", &id, "--launch"])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .output()
        .unwrap();
    let took = t0.elapsed();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stdout));
    assert!(
        took < std::time::Duration::from_secs(5),
        "seqd answered after {took:?}: the sign-in window held its stdout"
    );
    // The sign-in itself still runs to the end in its own window: the fake writes its marker, status turns signed in.
    let status = |home: &PathBuf, data: &PathBuf| {
        let o = seqd(home, data)
            .env("PATH", &path)
            .args(["accounts", "status", &id])
            .output()
            .unwrap();
        serde_json::from_slice::<Value>(&o.stdout).unwrap()[0]["state"]
            .as_str()
            .unwrap_or("")
            .to_string()
    };
    assert_eq!(status(&home, &data), "signing_in");
    let until = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while status(&home, &data) != "signed_in" {
        assert!(
            std::time::Instant::now() < until,
            "the launched sign-in never finished"
        );
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
}
