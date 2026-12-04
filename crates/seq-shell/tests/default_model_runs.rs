//! A run nobody passed a model to runs the model its thread's label names (the default-model order): the thread's own
//! pick, then Settings' default for its agent, then its first listed. End to end through the public `Api`, reading the
//! argv each fake-claude process was started with. Fake binaries only; no network, no real account.
#![cfg(unix)]
use crate::context_handoff::{boot, scratch, send, spawns, thread};
use serde_json::json;

/// The `--model` the newest fake-claude process was started with.
fn last_model(dir: &std::path::Path) -> Option<String> {
    let argv = spawns(dir, "claude").last()?["argv"].clone();
    let argv: Vec<String> = serde_json::from_value(argv).ok()?;
    let at = argv.iter().position(|a| a == "--model")?;
    argv.get(at + 1).cloned()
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
