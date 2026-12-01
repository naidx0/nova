//! Walk round 2, D1 finding 7: after four finished turns the Usage page read Spend $0, Sessions 0, Tokens 0, Finished 0%.
//! A new thread in a workspace is a group chat, and its member turns (`group_chat_turn`, the Session engine) only
//! streamed their events to the window: the thread never read as done and the turn's usage was never stored. A finished
//! member turn ends its thread `done` and keeps the usage its provider reported, in the store (what Metrics windows
//! on) and in usage.db (Spend, Sessions, Tokens), as a one-to-one turn does. Fake CLIs only.
#![cfg(unix)]
use sequence_core::approval::{ApprovalHub, Mode};
use sequence_core::detect::DetectedCli;
use sequence_core::teammates::Teammate;
use sequence_core::Store;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

fn fake_claude(dir: &Path) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let script = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/fake-bins/fake-claude");
    let path = dir.join("fake-claude");
    let body = format!("#!/bin/sh\nexec python3 '{}' \"$@\"\n", script.display());
    std::fs::write(&path, body).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

#[tokio::test]
async fn a_finished_group_turn_ends_its_thread_done_and_keeps_its_usage() {
    let dir = std::env::temp_dir().join(format!("seq-group-records-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let dir = std::fs::canonicalize(&dir).unwrap();
    let (hub, _questions) = ApprovalHub::new(Mode::Skip);
    let detected = DetectedCli {
        kind: "claude".into(),
        name: "claude".into(),
        path: fake_claude(&dir),
    };
    let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
    let runs = Arc::new(sequence_core::runs::RunRegistry::default());
    let live = seq_shell::live::Live::new_in(
        store.clone(),
        hub.clone(),
        runs.clone(),
        dir.join("approvals.sock"),
        dir.join("seqd-not-built"),
        Arc::new(seq_shell::NoEvents),
        dir.join("data"),
        dir.join("home"),
        Box::new(move || vec![detected.clone()]),
    );
    let api = Arc::new(seq_shell::Api {
        store,
        trace_db_path: None,
        hub: live.hub.clone(),
        socket: dir.join("approvals.sock"),
        runs,
        events: Arc::new(seq_shell::NoEvents),
        live: Default::default(),
    });
    api.live.set(live.clone()).ok();
    live.api.set(Arc::downgrade(&api)).ok();
    let work = dir.join("work");
    std::fs::create_dir_all(&work).unwrap();
    let thread = {
        let s = api.store.lock().unwrap();
        let ada: Teammate = serde_json::from_value(
            serde_json::json!({ "id": "ada", "name": "Ada", "agent": "claude" }),
        )
        .unwrap();
        s.put_teammate(&ada).unwrap();
        let t = s.create_thread("group", "claude", None).unwrap();
        s.add_thread_person(t, "max", "Max").unwrap();
        s.add_thread_teammate(t, "ada", "max").unwrap();
        t
    };
    let emit: seq_shell::team::MemberEmit = Arc::new(|_, _| {});
    let chat = sequence_core::groupchat::chat_id_of(thread);
    let folder = work.to_string_lossy().into_owned();
    let replies = api
        .group_chat_turn(
            chat,
            thread,
            "max".into(),
            "@Ada hello".into(),
            vec![],
            emit,
            move || Some(folder.clone()),
        )
        .await
        .unwrap();
    assert_eq!(replies.len(), 1, "{replies:?}");
    assert!(
        replies[0].body.contains("got:"),
        "Ada answered: {}",
        replies[0].body
    );

    let (status, spent) = {
        let s = api.store.lock().unwrap();
        let status = s.thread(thread).unwrap().unwrap().status;
        let u = s.usage("claude").unwrap();
        let spent = u.input_tokens + u.output_tokens;
        (status, spent)
    };
    assert_eq!(
        status, "done",
        "Finished counts a thread whose status is done"
    );
    assert!(spent > 0, "the turn's tokens are kept in the store's usage");

    let usage = seq_usage::Usage::open(dir.join("data/usage.db"), jiff::tz::TimeZone::UTC).unwrap();
    let rows = usage.events(0, None).unwrap();
    assert_eq!(rows.len(), 1, "one usage row for the one reply: {rows:?}");
    assert_eq!(rows[0].provider, "claude");
    assert!(
        !rows[0].session_id.is_empty(),
        "Sessions counts the reply's session"
    );
    assert!(
        rows[0].input + rows[0].output > 0,
        "Tokens counts what the provider reported"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}
