//! A run nobody passed a model to runs the model its thread's label names (the default-model order): the thread's own
//! pick, then Settings' default for its agent, then its first listed. End to end through the public `Api`, reading the
//! argv each fake-claude process was started with. Fake binaries only; no network, no real account.
#![cfg(unix)]
use crate::context_handoff::{boot, scratch, send, spawns, thread, wait_for};
use serde_json::json;

/// The `--model` the newest fake-claude run was started with. A spawned thread is also named in the background on the
/// cheap model (`naming::namer_run`), a process of its own that can start before or after the run: it is not the run.
fn last_model(dir: &std::path::Path) -> Option<String> {
    let (_, namer) = seq_shell::naming::namer_run("claude", None, &["claude".to_string()])?;
    let argv = spawns(dir, "claude")
        .into_iter()
        .filter_map(|sp| serde_json::from_value::<Vec<String>>(sp["argv"].clone()).ok())
        .rfind(|argv| !argv.ends_with(&namer))?;
    let at = argv.iter().position(|a| a == "--model")?;
    argv.get(at + 1).cloned()
}

/// The order CI's macOS run saw: the run's process, then the namer's on the cheap model. The run's model is read.
#[test]
fn the_namers_process_is_not_the_run() {
    let dir = scratch("seq-default-model-namer");
    let (_, namer) = seq_shell::naming::namer_run("claude", None, &["claude".to_string()]).unwrap();
    let run = json!({ "argv": ["-p", "--model", "sonnet"] });
    let named =
        json!({ "argv": std::iter::once("-p".to_string()).chain(namer).collect::<Vec<_>>() });
    std::fs::write(dir.join("claude-spawns.jsonl"), format!("{run}\n{named}\n")).unwrap();
    assert_eq!(last_model(&dir).as_deref(), Some("sonnet"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A turn started with no model (as an automation, PR watch, Leave or a resume start one) runs Settings' default for
/// its agent, and on a thread picked to "Agent default" the agent's first listed model, never Settings'.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_turn_nobody_passed_a_model_to_runs_the_model_its_label_names() {
    let dir = scratch("seq-default-model-turn");
    let (_live, api) = boot(&dir);
    let v = json!({ "default_model": { "provider": "claude", "model": "sonnet" } });
    api.store
        .lock()
        .unwrap()
        .app_settings_set(None, &v)
        .unwrap();
    let t = thread(&api, &dir);
    send(&api, &dir, t, "claude", None, "fix the failing alpha test")
        .await
        .unwrap();
    assert_eq!(
        last_model(&dir).as_deref(),
        Some("sonnet"),
        "Settings' default"
    );
    let picked = thread(&api, &dir);
    api.store
        .lock()
        .unwrap()
        .turn_clear_model(picked, "claude")
        .unwrap();
    send(
        &api,
        &dir,
        picked,
        "claude",
        None,
        "explain the bravo settings",
    )
    .await
    .unwrap();
    let first = sequence_core::providers::registry()
        .provider("claude")
        .unwrap()
        .models[0]
        .id
        .clone();
    assert_eq!(
        last_model(&dir),
        Some(first),
        "Agent default: the first listed"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// A session the person starts off a lead with no model (a spawned session, as a Pilot's ask, a routine and a member an
/// agent spawns are) starts on Settings' default for its agent, the model its row names.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_session_off_a_lead_starts_on_settings_default() {
    use sequence_core::approval::Mode;
    use sequence_core::threadstatus::ThreadStatus;
    let dir = scratch("seq-default-model-session");
    let (_live, api) = boot(&dir);
    let v = json!({ "default_model": { "provider": "claude", "model": "sonnet" } });
    api.store
        .lock()
        .unwrap()
        .app_settings_set(None, &v)
        .unwrap();
    let lead = thread(&api, &dir);
    let started = api
        .session_start(
            lead,
            "claude",
            "fix the failing alpha test",
            None,
            Mode::Auto,
        )
        .unwrap();
    let side = started["thread_id"].as_i64().unwrap();
    wait_for("the session's agent to start", || {
        !spawns(&dir, "claude").is_empty()
    })
    .await;
    wait_for("the session's turn to end", || {
        !api.store
            .lock()
            .unwrap()
            .thread(side)
            .unwrap()
            .is_some_and(|t| ThreadStatus::parse(&t.status).is_some_and(ThreadStatus::is_working))
    })
    .await;
    assert_eq!(last_model(&dir).as_deref(), Some("sonnet"));
    let _ = std::fs::remove_dir_all(&dir);
}
