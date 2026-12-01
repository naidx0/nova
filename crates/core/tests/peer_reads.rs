//! A peer run (a prompt from another person's computer) never reads outside the chat's folder without asking. Reads were
//! allowed in every mode with no look at the path, so a member could have the host's agent read an ssh key or a CLI login
//! file. The strictest mode (Ask) must still ask for those, and fail closed when the run has no folder.
use sequence_core::approval::{ApprovalHub, Decision, Mode};
use serde_json::json;
use std::time::Duration;

async fn decided(hub: &ApprovalHub, tool: &str, input: serde_json::Value) -> Option<Decision> {
    tokio::time::timeout(Duration::from_millis(300), hub.request("p1", tool, input))
        .await
        .ok()
}

#[tokio::test]
async fn a_peer_read_inside_the_chat_folder_is_allowed_and_anything_else_asks() {
    let (hub, mut asks) = ApprovalHub::new(Mode::Ask);
    hub.set_run_peer("p1", Mode::Ask);
    hub.set_run_root("p1", "/work/site".into());
    for ok in [
        ("Read", json!({"file_path": "/work/site/src/main.rs"})),
        ("Read", json!({"file_path": "src/main.rs"})),
        ("Read", json!({"file_path": "/work/site/a/../b.txt"})),
        ("Grep", json!({"pattern": "todo", "path": "/work/site/src"})),
        ("Grep", json!({"pattern": "todo"})),
        ("Glob", json!({"pattern": "src/**/*.rs"})),
    ] {
        assert_eq!(
            decided(&hub, ok.0, ok.1.clone()).await,
            Some(Decision::Allow),
            "{ok:?}"
        );
    }
    assert!(
        asks.try_recv().is_err(),
        "nobody was asked about the folder's own files"
    );
    for bad in [
        ("Read", json!({"file_path": "/home/owner/.ssh/id_ed25519"})),
        (
            "Read",
            json!({"file_path": "/home/owner/.claude/.credentials.json"}),
        ),
        (
            "Read",
            json!({"file_path": "C:/Users/owner/.codex/auth.json"}),
        ),
        ("Read", json!({"file_path": "../../.ssh/id_ed25519"})),
        ("Read", json!({"file_path": "/work/site/../../etc/passwd"})),
        ("Read", json!({"file_path": "/work/site-other/secret"})),
        ("Read", json!({"file_path": "~/.ssh/id_ed25519"})),
        ("Grep", json!({"pattern": "BEGIN OPENSSH", "path": "/"})),
        (
            "Glob",
            json!({"pattern": "**/*.pem", "path": "/home/owner"}),
        ),
        ("Glob", json!({"pattern": "/etc/*"})),
        ("Glob", json!({"pattern": "../*"})),
    ] {
        assert_eq!(
            decided(&hub, bad.0, bad.1.clone()).await,
            None,
            "asked, not allowed: {bad:?}"
        );
        let q = asks.try_recv().expect("the owner was asked");
        assert_eq!(q.tool, bad.0);
    }
}

#[tokio::test]
async fn a_peer_run_with_no_folder_asks_for_every_read() {
    let (hub, mut asks) = ApprovalHub::new(Mode::Ask);
    hub.set_run_peer("p1", Mode::Ask);
    assert_eq!(
        decided(&hub, "Read", json!({"file_path": "src/main.rs"})).await,
        None
    );
    assert!(asks.try_recv().is_ok());
}

#[tokio::test]
async fn your_own_runs_still_read_freely() {
    let (hub, mut asks) = ApprovalHub::new(Mode::Ask);
    assert_eq!(
        decided(&hub, "Read", json!({"file_path": "/home/me/anything"})).await,
        Some(Decision::Allow)
    );
    assert!(asks.try_recv().is_err());
}

/// 609: a link inside the folder (a junction, or a symlink) that leads out of it is outside: the read asks, however it is
/// named; the folder's own files, in any letter case on Windows, are still its own, and a sibling sharing its name's start
/// is not it.
#[tokio::test]
async fn a_peer_read_through_a_link_out_of_the_folder_asks() {
    let base = tempfile::tempdir().unwrap();
    let (root, out) = (base.path().join("work"), base.path().join("work-other"));
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::create_dir_all(&out).unwrap();
    std::fs::write(root.join("src/main.rs"), "fn main() {}").unwrap();
    std::fs::write(out.join("secret.txt"), "x").unwrap();
    let mut links = vec![];
    #[cfg(windows)]
    {
        let mut c = std::process::Command::new("cmd");
        sequence_core::process::hide_console(&mut c);
        let made = c.args(["/C", "mklink", "/J"]).arg(root.join("j")).arg(&out);
        assert!(made.output().unwrap().status.success(), "mklink /J");
        links.push("j");
        match std::os::windows::fs::symlink_dir(&out, root.join("s")) {
            Ok(()) => links.push("s"),
            Err(e) => eprintln!(
                "SKIPPED the symlink case (no right to make one here: {e}); the junction ran"
            ),
        }
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&out, root.join("s")).unwrap();
        links.push("s");
    }
    let (hub, mut asks) = ApprovalHub::new(Mode::Ask);
    hub.set_run_peer("p1", Mode::Ask);
    hub.set_run_root("p1", root.clone());
    let r = root
        .display()
        .to_string()
        .replace(std::path::MAIN_SEPARATOR, "/");
    let o = out
        .display()
        .to_string()
        .replace(std::path::MAIN_SEPARATOR, "/");
    let mut ok = vec![
        ("Read", json!({"file_path": format!("{r}/src/main.rs")})),
        ("Read", json!({"file_path": "src/main.rs"})),
        ("Read", json!({"file_path": format!("{r}/src/new.rs")})),
        ("Grep", json!({"pattern": "fn", "path": format!("{r}/")})),
        ("Glob", json!({"pattern": "src/**/*.rs"})),
    ];
    if cfg!(windows) {
        ok.push((
            "Read",
            json!({"file_path": format!("{r}/SRC/Main.rs").to_uppercase()}),
        ));
    }
    for (tool, input) in ok {
        assert_eq!(
            decided(&hub, tool, input.clone()).await,
            Some(Decision::Allow),
            "{tool} {input}"
        );
    }
    assert!(
        asks.try_recv().is_err(),
        "nobody was asked about the folder's own files"
    );
    let mut bad = vec![
        ("Read", json!({"file_path": format!("{o}/secret.txt")})),
        ("Glob", json!({"pattern": "src/*/../../../work-other/*"})),
    ];
    for l in &links {
        bad.push(("Read", json!({"file_path": format!("{r}/{l}/secret.txt")})));
        bad.push(("Read", json!({"file_path": format!("{l}/secret.txt")})));
        bad.push(("Grep", json!({"pattern": "x", "path": l.to_string()})));
        bad.push(("Glob", json!({"pattern": format!("{l}/*")})));
    }
    for (tool, input) in bad {
        assert_eq!(
            decided(&hub, tool, input.clone()).await,
            None,
            "asked, not allowed: {tool} {input}"
        );
        assert_eq!(asks.try_recv().expect("the owner was asked").tool, tool);
    }
    for l in links {
        // The link itself, never what it points at.
        let _ = std::fs::remove_dir(root.join(l)).or_else(|_| std::fs::remove_file(root.join(l)));
    }
}

/// 609 check (checker): more named-path vectors a peer run refuses or asks on, against a link `j`/`s` under the work
/// folder that leads to a sibling `work-other`: the link itself, its path upper-cased, a UNC share, a `//?/` verbatim
/// path, the sibling named with a trailing `.`, a Glob pattern through the link.
///
/// Known residual (pinned, not fixed here): a Glob's pattern is judged on the part before its first wildcard, so a
/// pattern like `*/secret.txt` is allowed even though one of its matches (`j/secret.txt`) would land outside through
/// the link — the guard cannot see a wildcard's matches without running the glob. `Read`, `Grep` and a literal `Glob`
/// prefix have no such gap.
#[tokio::test]
async fn more_named_paths_a_peer_run_refuses_or_asks_on() {
    let base = tempfile::tempdir().unwrap();
    let (root, out) = (base.path().join("work"), base.path().join("work-other"));
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::create_dir_all(&out).unwrap();
    std::fs::write(root.join("src/main.rs"), "fn main() {}").unwrap();
    std::fs::write(out.join("secret.txt"), "x").unwrap();
    std::fs::write(base.path().join("up.txt"), "y").unwrap();
    #[cfg(windows)]
    let link = {
        let mut c = std::process::Command::new("cmd");
        sequence_core::process::hide_console(&mut c);
        let made = c.args(["/C", "mklink", "/J"]).arg(root.join("j")).arg(&out);
        assert!(made.output().unwrap().status.success(), "mklink /J");
        "j"
    };
    #[cfg(unix)]
    let link = {
        std::os::unix::fs::symlink(&out, root.join("s")).unwrap();
        "s"
    };
    let (hub, mut asks) = ApprovalHub::new(Mode::Ask);
    hub.set_run_peer("p1", Mode::Ask);
    hub.set_run_root("p1", root.clone());
    let r = root
        .display()
        .to_string()
        .replace(std::path::MAIN_SEPARATOR, "/");
    let o = out
        .display()
        .to_string()
        .replace(std::path::MAIN_SEPARATOR, "/");
    // Each of these must be refused outright or handed to the owner (decided -> None + one ask queued).
    // `link/../x` on Windows collapses lexically to `work/x` (inside, and that is what the OS would read); on unix it
    // resolves through the link to the target's parent (outside, must ask).
    if cfg!(windows) {
        assert_eq!(
            decided(
                &hub,
                "Read",
                json!({"file_path": format!("{r}/{link}/../up.txt")})
            )
            .await,
            Some(Decision::Allow),
            "lexical collapse lands inside"
        );
    } else {
        assert_eq!(
            decided(
                &hub,
                "Read",
                json!({"file_path": format!("{r}/{link}/../up.txt")})
            )
            .await,
            None,
            "through the link and up lands outside"
        );
        let _ = asks.try_recv();
    }
    let mut bad = vec![
        ("Read", json!({"file_path": format!("{r}/{link}")})),
        (
            "Read",
            json!({"file_path": format!("{r}/{link}/secret.txt").to_uppercase()}),
        ),
        (
            "Read",
            json!({"file_path": "//localhost/c$/Windows/notepad.exe"}),
        ),
        ("Read", json!({"file_path": format!("//?/{o}/secret.txt")})),
        ("Read", json!({"file_path": format!("{o}/.")})),
        ("Glob", json!({"pattern": format!("{link}/**")})),
        (
            "Grep",
            json!({"pattern": "x", "path": format!("{r}/{link}")}),
        ),
    ];
    if cfg!(windows) {
        bad.push((
            "Read",
            json!({"file_path": format!(r"\\?\{}\secret.txt", out.display())}),
        ));
    }
    for (tool, input) in bad.drain(..) {
        assert_eq!(
            decided(&hub, tool, input.clone()).await,
            None,
            "asked, not allowed: {tool} {input}"
        );
        assert_eq!(asks.try_recv().expect("the owner was asked").tool, tool);
    }
    // The pinned residual: wildcard-led patterns judge inside on their literal part (the root).
    for pattern in ["*/secret.txt", "**/secret.txt"] {
        assert_eq!(
            decided(&hub, "Glob", json!({"pattern": pattern})).await,
            Some(Decision::Allow),
            "residual: {pattern} is judged inside though a match would leave through the link"
        );
    }
    let _ = std::fs::remove_dir(root.join(link)).or_else(|_| std::fs::remove_file(root.join(link)));
}

/// A run someone else's prompt started may not message, stop or archive one of the channel's coding threads on its
/// own: the harness asks as `thread`, judged destructive, so the owner is asked in every mode, Skip included, on a card
/// naming the action and the thread.
#[tokio::test(start_paused = true)]
async fn a_peer_runs_thread_write_asks_the_owner_in_every_mode_naming_the_thread() {
    for mode in [Mode::Ask, Mode::Auto, Mode::Skip] {
        let (hub, mut asks) = ApprovalHub::new(mode);
        hub.set_run_peer("p1", mode);
        for (input, label) in [
            (
                json!({"action": "message", "thread_id": 4, "title": "Fix login", "prompt": "ship it"}),
                "Message thread \"Fix login\": ship it",
            ),
            (
                json!({"action": "stop", "thread_id": 5, "title": "Build"}),
                "Stop thread \"Build\"",
            ),
            (
                json!({"action": "archive", "thread_id": 6, "title": "Old notes", "archived": true}),
                "Archive thread \"Old notes\"",
            ),
            (
                json!({"action": "archive", "thread_id": 6, "title": "Old notes", "archived": false}),
                "Restore thread \"Old notes\"",
            ),
            (
                json!({"action": "handoff", "thread_id": 4, "title": "Fix login", "prompt": "check the logs"}),
                "Hand off to thread \"Fix login\": check the logs",
            ),
            (
                json!({"action": "delegate", "title": "Tree", "prompt": "draw a tree"}),
                "Start thread \"Tree\": draw a tree",
            ),
            (
                json!({"action": "merge", "thread_id": 4, "title": "Fix login"}),
                "Merge thread \"Fix login\"",
            ),
        ] {
            assert_eq!(
                decided(&hub, "thread", input).await,
                None,
                "{mode:?}: asked, not allowed"
            );
            let q = asks.try_recv().expect("the owner was asked");
            assert_eq!((q.tool.as_str(), q.label.as_str()), ("thread", label));
        }
    }
}

/// The agent CLI's own check of a write the harness asks the owner about itself lets a peer run through (one card, the
/// harness's named one); the same check of a read, and of the owner's own run, asks as before.
#[tokio::test(start_paused = true)]
async fn the_cli_check_of_a_write_the_harness_asks_about_lets_only_a_peer_run_through() {
    let (hub, mut asks) = ApprovalHub::new(Mode::Ask);
    let write = [
        (
            "mcp__seq__thread",
            json!({"action": "message", "thread_id": 4, "prompt": "ship it"}),
        ),
        (
            "mcp__seq__thread",
            json!({"action": "stop", "thread_id": 4}),
        ),
        (
            "mcp__seq__thread",
            json!({"action": "archive", "thread_id": 4}),
        ),
        (
            "mcp__seq__thread_message",
            json!({"thread_id": 4, "prompt": "ship it"}),
        ),
        ("mcp__seq__thread_archive", json!({"thread_id": 4})),
        (
            "mcp__seq__handoff",
            json!({"to": 4, "stage": "s", "body": "b"}),
        ),
        (
            "mcp__seq__delegate",
            json!({"agent": "claude", "prompt": "draw a tree"}),
        ),
        (
            "mcp__seq__worktree",
            json!({"action": "commit", "thread_id": 4, "message": "m"}),
        ),
        (
            "mcp__seq__worktree",
            json!({"action": "merge", "thread_id": 4}),
        ),
        (
            "mcp__seq__worktree",
            json!({"action": "discard", "thread_id": 4}),
        ),
    ];
    for mode in [Mode::Ask, Mode::Auto] {
        hub.set_run_peer("p1", mode);
        for (tool, input) in write.iter().cloned() {
            assert_eq!(
                decided(&hub, tool, input.clone()).await,
                Some(Decision::Allow),
                "{mode:?} {tool} {input}"
            );
        }
        assert!(asks.try_recv().is_err(), "{mode:?}: a CLI card for a write");
        for (tool, input) in [
            (
                "mcp__seq__thread",
                json!({"action": "read", "thread_id": 4}),
            ),
            (
                "mcp__seq__worktree",
                json!({"action": "diff", "thread_id": 4}),
            ),
        ] {
            assert_eq!(decided(&hub, tool, input).await, None, "{mode:?} {tool}");
            assert_eq!(asks.try_recv().expect("asked").tool, tool);
        }
        hub.set_run_mode("p1", mode);
        let (tool, input) = write[0].clone();
        assert_eq!(
            decided(&hub, tool, input).await,
            None,
            "{mode:?}: the owner's run"
        );
        assert_eq!(asks.try_recv().expect("asked").tool, tool);
    }
}
