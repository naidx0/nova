//! A run nobody passed a model to runs the model its thread's label names (the default-model order): the thread's own
//! pick, then Settings' default for its agent, then its first listed. End to end through the public `Api`, reading the
//! argv each fake-claude process was started with. Fake binaries only; no network, no real account.
#![cfg(unix)]
use crate::context_handoff::{boot, scratch, send, spawns, thread, wait_for};
use serde_json::json;

/// The `--model` the newest fake-claude run was started with. A spawned thread is also named in the background on the
/// cheap model (`naming::namer_run`), a process of its own that can start before or after the run: it is not the run.
fn last_model(dir: &std::path::Path) -> Option<String> {
    let argv = last_run(dir)?;
    let at = argv.iter().position(|a| a == "--model")?;
    argv.get(at + 1).cloned()
}

/// The argv of the newest fake-claude run that is not the namer's.
fn last_run(dir: &std::path::Path) -> Option<Vec<String>> {
    let (_, namer) = seq_shell::naming::namer_run("claude", None, &["claude".to_string()])?;
    spawns(dir, "claude")
        .into_iter()
        .filter_map(|sp| serde_json::from_value::<Vec<String>>(sp["argv"].clone()).ok())
        .rfind(|argv| !argv.ends_with(&namer))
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

/// The newest run's `fastMode` in its `--settings`, `None` when it asked for no speed; and whether a `seq-speed=` ask
/// ever reached the CLI as an argument.
fn last_fast(dir: &std::path::Path) -> (Option<serde_json::Value>, bool) {
    let argv = last_run(dir).expect("a run");
    let fast = (argv.windows(2))
        .find(|w| w[0] == "--settings")
        .and_then(|w| serde_json::from_str::<serde_json::Value>(&w[1]).ok())
        .and_then(|v| v.get("fastMode").cloned());
    (
        fast,
        argv.iter()
            .any(|a| a.starts_with(seq_providers::SPEED_MARK)),
    )
}

/// The CLI's model list as discovered: Opus advertises fast mode when `fast`, Sonnet never does.
fn discovered(dir: &std::path::Path, fast: bool) {
    let base = sequence_core::providers::registry()
        .provider("claude")
        .unwrap();
    let mut models: Vec<_> = (base.models.iter())
        .filter(|m| m.id == "opus" || m.id == "sonnet")
        .cloned()
        .collect();
    for m in &mut models {
        m.speeds = (fast && m.id == "opus")
            .then(|| sequence_core::providers::Speed {
                id: "fast".into(),
                name: "Fast".into(),
                desc: String::new(),
            })
            .into_iter()
            .collect();
    }
    let mut cache = seq_providers::models::Cache::default();
    cache.providers.insert(
        "claude".into(),
        seq_providers::models::CacheEntry {
            at_ms: 1,
            version: None,
            models,
        },
    );
    cache
        .save(&seq_providers::models::cache_path(&dir.join("data")))
        .unwrap();
}

/// Fast picked for Opus on this computer runs Opus's turns in Claude Code's fast mode (`fastMode` in its one
/// `--settings`), never as an argument. Sonnet's turns, which nothing was picked for, run at the CLI's default. Once
/// the CLI stops advertising fast for Opus the pick is gone: its turns run at the default and the picker shows none.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_picked_speed_runs_that_models_turns_and_no_other() {
    let dir = scratch("seq-speed-turns");
    discovered(&dir, true);
    let (_live, api) = boot(&dir);
    assert!(
        (api.v2_set_model_speed("claude".into(), "sonnet".into(), "fast".into(), None)).is_err(),
        "Sonnet advertises no fast mode"
    );
    api.v2_set_model_speed("claude".into(), "opus".into(), "fast".into(), None)
        .unwrap();
    let t = thread(&api, &dir);
    send(&api, &dir, t, "claude", Some("opus"), "fix the alpha test")
        .await
        .unwrap();
    assert_eq!(
        last_fast(&dir),
        (Some(json!(true)), false),
        "Opus, picked fast"
    );
    let t = thread(&api, &dir);
    send(
        &api,
        &dir,
        t,
        "claude",
        Some("sonnet"),
        "fix the bravo test",
    )
    .await
    .unwrap();
    assert_eq!(
        last_fast(&dir),
        (None, false),
        "control: Sonnet, nothing picked"
    );

    discovered(&dir, false);
    let t = thread(&api, &dir);
    send(
        &api,
        &dir,
        t,
        "claude",
        Some("opus"),
        "fix the charlie test",
    )
    .await
    .unwrap();
    assert_eq!(last_fast(&dir), (None, false), "no longer advertised");
    assert!(api.v2_model_defaults().unwrap().speeds.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

async fn wait_for_end(api: &seq_shell::Api, t: i64) {
    wait_for("the turn to end", || {
        (api.store.lock().unwrap().thread(t).unwrap()).is_some_and(|t| {
            !sequence_core::threadstatus::ThreadStatus::parse(&t.status)
                .is_some_and(sequence_core::threadstatus::ThreadStatus::is_working)
        })
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn background_turns_never_inherit_a_local_speed() {
    use seq_usage::RunClass;
    let dir = scratch("seq-speed-background");
    discovered(&dir, true);
    let (_live, api) = boot(&dir);
    api.v2_set_model_speed("claude".into(), "opus".into(), "fast".into(), None)
        .unwrap();
    for (class, peer, device) in [
        (RunClass::Automation, false, false),
        (RunClass::ChatTurn, false, false),
        (RunClass::ChatTurn, true, true),
        (RunClass::ChatTurn, true, false),
    ] {
        let t = thread(&api, &dir);
        let turn = seq_shell::Turn {
            thread_id: t,
            prompt: "check the alpha test".into(),
            agent: "claude".into(),
            mode: sequence_core::approval::Mode::Skip,
            model: Some("opus".into()),
            effort: None,
            project: Some(crate::context_handoff::project(&dir)),
            unattended: class == RunClass::Automation,
            role: None,
            peer,
            device,
            teammate: None,
            class,
        };
        let before = spawns(&dir, "claude").len();
        seq_shell::start_turn(&api, turn, std::sync::Arc::new(|_| false), None)
            .await
            .unwrap();
        wait_for_end(&api, t).await;
        assert!(spawns(&dir, "claude").len() > before);
        assert_eq!(last_model(&dir).as_deref(), Some("opus"));
        assert_eq!(
            last_fast(&dir),
            (None, false),
            "{class:?} peer={peer} device={device}"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Pilot caps use Standard pricing. Even an explicit Fast pick for the same model belongs only to local chat.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn pilots_never_inherit_the_composers_paid_speed() {
    let dir = scratch("seq-speed-pilot");
    discovered(&dir, true);
    let (_live, api) = boot(&dir);
    api.v2_set_model_speed("claude".into(), "opus".into(), "fast".into(), None)
        .unwrap();
    let local = thread(&api, &dir);
    send(
        &api,
        &dir,
        local,
        "claude",
        Some("opus"),
        "check the local test",
    )
    .await
    .unwrap();
    assert_eq!(last_fast(&dir), (Some(json!(true)), false));
    for (id, model) in [("ada", "opus"), ("bo", "sonnet")] {
        let t = {
            let s = api.store.lock().unwrap();
            let mate: sequence_core::teammates::Teammate = serde_json::from_value(
                json!({ "id": id, "name": id, "agent": "claude", "model": model }),
            )
            .unwrap();
            s.put_teammate(&mate).unwrap();
            let folder = crate::context_handoff::project(&dir);
            s.create_thread_as(id, "claude", None, "chat", Some(&folder))
                .unwrap()
        };
        let turn = seq_shell::Turn {
            thread_id: t,
            prompt: "fix the alpha test".into(),
            agent: "claude".into(),
            mode: sequence_core::approval::Mode::Skip,
            model: None,
            effort: None,
            project: Some(crate::context_handoff::project(&dir)),
            unattended: false,
            role: None,
            peer: false,
            device: false,
            teammate: Some(id.into()),
            class: seq_usage::RunClass::ChatTurn,
        };
        seq_shell::start_turn(&api, turn, std::sync::Arc::new(|_| false), None)
            .await
            .unwrap();
        wait_for_end(&api, t).await;
        assert_eq!(
            last_model(&dir).as_deref(),
            Some(model),
            "{id} runs its own model"
        );
        assert_eq!(last_fast(&dir), (None, false), "{id} on {model}");
    }
    // A composer send can name the model directly while only the stored DM identifies the Pilot.
    let dm = api
        .teammate_dm("ada".into(), Some(crate::context_handoff::project(&dir)))
        .unwrap();
    let t = dm["thread_id"].as_i64().unwrap();
    send(&api, &dir, t, "claude", Some("opus"), "check the DM")
        .await
        .unwrap();
    assert_eq!(last_model(&dir).as_deref(), Some("opus"));
    assert_eq!(last_fast(&dir), (None, false));
    let _ = std::fs::remove_dir_all(&dir);
}
