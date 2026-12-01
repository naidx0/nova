//! Review of PR 1174, MEDIUM: a group thread has no project folder, so its reply ran in the process's working folder,
//! which is `/` for an app opened from Finder or the Dock, and issue 1169 refuses `/`. The app's group turn
//! (`group_chat_turn` with the default folder) works in the default folder instead, as a one-to-one chat does.
//! Its own test binary: it moves this process's working folder to `/`.
#![cfg(unix)]
use sequence_core::approval::{ApprovalHub, Mode};
use sequence_core::detect::DetectedCli;
use sequence_core::teammates::Teammate;
use sequence_core::Store;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// A launcher for the fake Claude with `env` exported.
fn fake_with_env(dir: &Path, env: &[(&str, String)]) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let script = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/fake-bins/fake-claude");
    let path = dir.join("fake-claude");
    let mut body = String::from("#!/bin/sh\n");
    for (k, v) in env {
        body.push_str(&format!("export {k}='{v}'\n"));
    }
    body.push_str(&format!("exec python3 '{}' \"$@\"\n", script.display()));
    std::fs::write(&path, body).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

/// Every line the fake Claude logged under its config folder (one per model call, with the folder it ran in).
fn logged(cfg: &Path) -> String {
    let mut out = String::new();
    let mut dirs = vec![cfg.to_path_buf()];
    while let Some(d) = dirs.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                dirs.push(p);
            } else {
                out.push_str(&std::fs::read_to_string(&p).unwrap_or_default());
            }
        }
    }
    out
}

#[tokio::test]
async fn a_group_reply_with_no_project_runs_in_the_default_folder_never_in_root() {
    let dir = std::env::temp_dir().join(format!("seq-1174-group-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let dir = std::fs::canonicalize(&dir).unwrap();
    let cfg = dir.join("claude-config");
    let claude = fake_with_env(
        &dir,
        &[("CLAUDE_CONFIG_DIR", cfg.to_string_lossy().into_owned())],
    );
    let (hub, _questions) = ApprovalHub::new(Mode::Skip);
    let detected = DetectedCli {
        kind: "claude".into(),
        name: "claude".into(),
        path: claude,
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
    assert_eq!(
        api.store
            .lock()
            .unwrap()
            .thread(thread)
            .unwrap()
            .unwrap()
            .project,
        None,
        "a group has no folder"
    );
    // An app opened from Finder or the Dock.
    std::env::set_current_dir("/").unwrap();
    let default = dir.join("home/Documents/Sequence Nova");
    let made = default.clone();
    let emit: seq_shell::team::MemberEmit = Arc::new(|_, _| {});
    let chat = sequence_core::groupchat::chat_id_of(thread);
    let replies = api
        .group_chat_turn(
            chat,
            thread,
            "max".into(),
            "@Ada hello".into(),
            vec![],
            emit,
            move || {
                std::fs::create_dir_all(&made).ok()?;
                Some(made.to_string_lossy().into_owned())
            },
        )
        .await
        .unwrap();
    assert_eq!(replies.len(), 1, "{replies:?}");
    let body = &replies[0].body;
    assert!(
        !body.contains(sequence_core::runfolder::REFUSED),
        "refused: {body}"
    );
    assert!(body.contains("got:"), "Ada answered: {body}");
    let project = api
        .store
        .lock()
        .unwrap()
        .thread(thread)
        .unwrap()
        .unwrap()
        .project;
    assert_eq!(
        project.as_deref(),
        Some(default.to_string_lossy().as_ref()),
        "the thread keeps the default folder"
    );
    let log = logged(&cfg);
    assert!(
        log.contains(&format!("\"cwd\": \"{}\"", default.display())),
        "Ada ran in the default folder: {log}"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}
