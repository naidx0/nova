//! Checks (gates) in a project folder that is not a git repository. Such a folder has no hooks to read the gate list,
//! so saving or removing a gate has nothing to refresh: the write succeeds. Before this, `gate_put` stored the gate and
//! then answered "This folder is not a git repository", so the Checks page showed an error for a check it had saved.
//! Fixtures only: an in-memory store and a throwaway folder.
use seq_shell::Api;
use sequence_core::approval::{ApprovalHub, Mode};
use sequence_core::sync::Mutex;
use serde_json::json;
use std::sync::Arc;

fn api() -> Api {
    let (hub, _asks) = ApprovalHub::new(Mode::Ask);
    Api {
        store: Arc::new(Mutex::new(sequence_core::Store::memory_db().unwrap())),
        trace_db_path: None,
        hub,
        socket: std::path::PathBuf::new(),
        runs: Arc::default(),
        events: Arc::new(seq_shell::NoEvents),
        live: Default::default(),
    }
}

#[tokio::test]
async fn a_gate_is_saved_run_and_removed_in_a_folder_that_is_not_a_repository() {
    let dir = std::env::temp_dir().join(format!("seq-gates-plain-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let project = Some(dir.display().to_string());
    let api = api();
    assert!(
        !Api::gate_hook_status(project.clone())
            .await
            .unwrap()
            .is_repo,
        "the specimen is a plain folder"
    );

    let gate =
        json!({ "name": "Echo", "event": "push", "branch": "main", "command": "echo checked" });
    let saved = api
        .gate_put(gate, project.clone())
        .await
        .expect("a plain folder saves its gate without an error");
    assert_eq!(
        api.gates_list(project.clone()).unwrap(),
        vec![saved.clone()],
        "and it is the one stored"
    );

    let run = api
        .gate_run_now(saved.id.clone(), None, project.clone())
        .await
        .expect("it runs from Run now");
    assert_eq!(
        (run.outcome.as_str(), run.source.as_str()),
        ("pass", "manual")
    );

    assert_eq!(
        api.gate_delete(saved.id, project.clone()).await,
        Ok(true),
        "and removing it is not an error either"
    );
    assert!(api.gates_list(project).unwrap().is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}
