//! `seqd accounts add-endpoint --key-stdin` refuses a key it cannot keep whole, or one that holds a line break, and
//! stores nothing: no account and no key (#959). Every seqd here runs under a debug profile
//! (`SEQUENCE_DEBUG_PROFILE`), so a key it keeps goes to the profile's test-only store, never to this machine's
//! credential store. Every key here is made up.
use serde_json::Value;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

fn seqd(root: &Path, args: &[&str], stdin: &str) -> (bool, String) {
    let mut c = Command::new(env!("CARGO_BIN_EXE_seqd"));
    sequence_core::process::hide_console(&mut c);
    c.env("HOME", root.join("home"))
        .env("USERPROFILE", root.join("home"))
        .env("SEQUENCE_DATA", root.join("data"))
        .env("SEQUENCE_DEBUG_PROFILE", root.join("profile"))
        .args(["accounts"])
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = c.spawn().unwrap();
    // seqd reads at most one byte past its cap and may exit before the rest is written.
    let _ = child.stdin.take().unwrap().write_all(stdin.as_bytes());
    let o = child.wait_with_output().unwrap();
    (
        o.status.success(),
        String::from_utf8_lossy(&o.stdout).to_string(),
    )
}

#[test]
fn a_key_on_stdin_that_is_too_long_or_holds_a_line_break_is_refused_and_nothing_is_stored() {
    let root = std::env::temp_dir().join(format!("seqd-key959-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("home")).unwrap();
    let vault = seq_vault::ProfileStore::new(root.join("profile").join(seq_vault::PROFILE_DIR));
    let stored = || seq_vault::connector_load_from(&vault, "endpoint-1", "PROXY_KEY");
    let add = [
        "add-endpoint",
        "claude",
        "My proxy",
        "http://127.0.0.1:9/v1",
        "--key-stdin",
    ];
    let long = "k".repeat(4097);
    for (key, why) in [
        (long.as_str(), "longer than 4096 bytes"),
        (
            "sk-test-FAKE-959\noutput = \"FAKE-OUT\"\n",
            "control character",
        ),
    ] {
        let (ok, out) = seqd(&root, &add, key);
        assert!(!ok, "refused ({why}), not stored cut or whole: {out}");
        assert!(out.contains(why), "{out}");
        assert!(
            !out.contains("kkkk") && !out.contains("FAKE"),
            "the refusal holds no part of the key: {out}"
        );
        let (ok, list) = seqd(&root, &["list"], "");
        assert!(ok && !list.contains("My proxy"), "no account: {list}");
        assert_eq!(stored(), Ok(None), "no key");
    }
    // Control: the same command with a key it can keep adds the endpoint; the one line end is not stored.
    let (ok, out) = seqd(&root, &add, "sk-test-FAKE-959\n");
    assert!(ok && !out.contains("FAKE"), "{out}");
    let e: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(e["kind"], "endpoint");
    assert_eq!(e["has_key"], true);
    assert_eq!(stored(), Ok(Some("sk-test-FAKE-959".to_string())));
    let _ = std::fs::remove_dir_all(&root);
}
