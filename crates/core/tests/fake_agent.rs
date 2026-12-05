use sequence_core::context::pack;
use sequence_core::detect::detect_in;
use sequence_core::{AgentEvent, AgentRun, AgentSpec, StepKind, Store};
use std::path::PathBuf;

fn fake() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/fake-agent")
        .with_extension(if cfg!(windows) { "cmd" } else { "" })
}

async fn collect(spec: AgentSpec) -> Vec<AgentEvent> {
    let mut h = AgentRun::spawn(&spec).unwrap();
    let mut v = vec![];
    while let Some(e) = h.events.recv().await {
        v.push(e);
    }
    v
}

#[tokio::test]
async fn streams_typed_events_in_order() {
    let ev = collect(
        AgentSpec::new(fake())
            .arg("-p")
            .arg("fix onboarding")
            .env("FAKE_AGENT_DELAY", "0"),
    )
    .await;
    assert!(matches!(ev[0], AgentEvent::Session { .. }));
    assert!(ev.iter().any(|e| matches!(
        e,
        AgentEvent::Step {
            kind: StepKind::Edit,
            added: Some(31),
            ..
        }
    )));
    assert!(ev.iter().any(|e| matches!(e, AgentEvent::Raw { .. })));
    let text: String = ev
        .iter()
        .filter_map(|e| {
            if let AgentEvent::Text { delta } = e {
                Some(delta.as_str())
            } else {
                None
            }
        })
        .collect();
    assert_eq!(
        text,
        "I will split this into three threads and keep the picker myself."
    );
    assert!(
        matches!(&ev[ev.len() - 2], AgentEvent::Done { summary } if summary.contains("fix onboarding"))
    );
    assert!(matches!(
        ev.last(),
        Some(AgentEvent::Exit { code: Some(0), .. })
    ));
}

#[tokio::test]
async fn failure_reports_exit_code_and_stderr() {
    let ev = collect(
        AgentSpec::new(fake())
            .arg("--fail")
            .env("FAKE_AGENT_DELAY", "0"),
    )
    .await;
    match ev.last() {
        Some(AgentEvent::Exit {
            code, stderr_tail, ..
        }) => {
            assert_eq!(*code, Some(3));
            assert!(stderr_tail.contains("simulated"));
        }
        e => panic!("{e:?}"),
    }
}

#[tokio::test]
async fn kill_stops_child() {
    let mut h = AgentRun::spawn(&AgentSpec::new(fake()).env("FAKE_AGENT_DELAY", "2")).unwrap();
    let first = h.events.recv().await.unwrap();
    assert!(matches!(first, AgentEvent::Session { .. }));
    let t = std::time::Instant::now();
    h.kill();
    let mut last = None;
    while let Some(e) = h.events.recv().await {
        last = Some(e);
    }
    assert!(matches!(last, Some(AgentEvent::Exit { .. })));
    assert!(t.elapsed().as_secs() < 2);
}

#[tokio::test]
async fn run_persists_to_store_and_memory_is_shared() {
    let store = Store::memory_db().unwrap();
    // Changed contract (ticket 1556): a "workspace"-scoped memory event needs a workspace to write into;
    // the thread's project is linked to one.
    let ws = store.create_workspace("W", "me").unwrap();
    store
        .workspace_link(
            &ws.id,
            "me",
            sequence_core::workspaces::LinkKind::Project,
            "/p/ws",
        )
        .unwrap();
    let th = store
        .create_thread_as(
            "Fix first-run onboarding",
            "fake",
            None,
            "chat",
            Some("/p/ws"),
        )
        .unwrap();
    let mut h = AgentRun::spawn(&AgentSpec::new(fake()).env("FAKE_AGENT_DELAY", "0")).unwrap();
    while let Some(e) = h.events.recv().await {
        store.record_event(th, "fake", "2026-10-21", &e).unwrap();
    }
    assert_eq!(store.thread(th).unwrap().unwrap().status, "done");
    let msgs = store.messages(th, 0, 100).unwrap();
    assert!(msgs.len() >= 6);
    assert_eq!(
        store.messages(th, msgs[2].id, 100).unwrap().len(),
        msgs.len() - 3
    );
    let u = store.usage("fake").unwrap();
    assert_eq!((u.runs, u.input_tokens), (1, 38211));
    // Memory written by one agent is visible to another's context: the event lands at the workspace
    // layer of `mem_entries` (the flat table stays as the rollback path only).
    let (who, place) = store.mem_brain_seat(th);
    let mem = store.mem_search(&who, &place, "pnpm").unwrap();
    assert_eq!(mem[0].0.source, "run:fake");
    assert!(mem[0].0.text.contains("pnpm test onboarding"));
}

#[test]
fn context_pack_drops_oldest_first() {
    let store = Store::memory_db().unwrap();
    let th = store.create_thread("t", "a", None).unwrap();
    for i in 0..50 {
        store
            .add_message(
                th,
                "user",
                "text",
                &format!("message number {i} {}", "x".repeat(200)),
            )
            .unwrap();
    }
    let h = store.messages(th, 0, 1000).unwrap();
    let p = pack(&[], &h, "now", 500);
    assert!(p.tokens <= 520, "{}", p.tokens);
    assert!(
        p.dropped > 0
            && p.prompt.contains("message number 49")
            && !p.prompt.contains("message number 0 ")
    );
}

#[test]
fn memory_upsert_and_forget() {
    let s = Store::memory_db().unwrap();
    s.remember("personal", "tone", "short", "claude").unwrap();
    s.remember("personal", "tone", "shorter", "codex").unwrap();
    let m = s.recall("", 10).unwrap();
    assert_eq!((m.len(), m[0].body.as_str()), (1, "shorter"));
    assert!(s.forget("personal", "tone").unwrap());
}

#[test]
fn detects_clis_on_custom_path() {
    let dir = std::env::temp_dir().join(format!("seqdetect{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for b in ["claude", "codex"] {
        let p = dir.join(format!("{b}{}", if cfg!(windows) { ".cmd" } else { "" }));
        std::fs::write(&p, "#!/bin/sh\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
    }
    // Only these two providers: a provider whose bin is an absolute path (Devin's Devin.app bundle) is
    // detected wherever the machine has it installed, PATH or not.
    let all = sequence_core::providers::registry();
    let reg = sequence_core::providers::Registry {
        effort_labels: all.effort_labels.clone(),
        providers: ["claude", "codex"]
            .iter()
            .map(|id| all.provider(id).unwrap().clone())
            .collect(),
    };
    let found = detect_in(&reg, dir.to_str().unwrap());
    let kinds: Vec<_> = found.iter().map(|d| d.kind.as_str()).collect();
    assert_eq!(kinds, ["claude", "codex"]);
}

#[test]
fn artifacts_version_with_diffs() {
    let s = Store::memory_db().unwrap();
    let th = s.create_thread("t", "a", None).unwrap();
    let a1 = s
        .add_artifact(
            th,
            "Pricing",
            "Pricing",
            "",
            "html",
            "html",
            "<h1>A</h1>\n<p>x</p>",
        )
        .unwrap();
    let a2 = s
        .add_artifact(
            th,
            "Pricing",
            "Pricing",
            "",
            "html",
            "html",
            "<h1>A</h1>\n<p>y</p>\n<p>z</p>",
        )
        .unwrap();
    assert_eq!((a1.version, a1.added, a1.removed), (1, 2, 0));
    assert_eq!((a2.version, a2.added, a2.removed), (2, 2, 1));
    assert_eq!(s.artifacts(th).unwrap().len(), 2);
}

#[test]
fn the_same_content_again_is_the_newest_version_not_a_new_one() {
    // The harness `artifact` tool stores a page, then the chat's copy of the same event is recorded by the pump.
    let s = Store::memory_db().unwrap();
    let th = s.create_thread("t", "a", None).unwrap();
    let add = |c: &str| {
        s.add_artifact(th, "page", "Page", "", "html", "html", c)
            .unwrap()
    };
    let v1 = add("<p>a</p>");
    let again = add("<p>a</p>");
    assert_eq!((again.id, again.version), (v1.id, 1));
    assert_eq!(s.artifacts(th).unwrap().len(), 1);
    // Positive control: new content is a new version, and an older content again is a newer version too.
    assert_eq!(add("<p>b</p>").version, 2);
    assert_eq!(add("<p>a</p>").version, 3);
    assert_eq!(s.artifacts(th).unwrap().len(), 3);
}

#[test]
fn approval_rules_persist_across_hubs() {
    use sequence_core::approval::{ApprovalHub, Mode};
    use sequence_core::sync::Mutex;
    use std::sync::Arc;
    let dir = std::env::temp_dir().join(format!("seqrules{}.db", std::process::id()));
    let _ = std::fs::remove_file(&dir);
    {
        let store = Arc::new(Mutex::new(Store::open(&dir).unwrap()));
        let (hub, _rx) = ApprovalHub::new(Mode::Auto);
        let s2 = store.clone();
        hub.load_rules(vec![], move |r| s2.lock().unwrap().add_rule(r).unwrap());
        hub.add_always("Bash:git fetch".into());
    }
    let store = Store::open(&dir).unwrap();
    assert_eq!(store.rules().unwrap(), ["Bash:git fetch"]);
    let (hub, _rx) = ApprovalHub::new(Mode::Ask);
    hub.load_rules(store.rules().unwrap(), |_| {});
    assert_eq!(hub.always_rules(), ["Bash:git fetch"]);
}

#[tokio::test]
async fn fake_agent_artifacts_flow_into_store() {
    let store = Store::memory_db().unwrap();
    let th = store.create_thread("t", "fake", None).unwrap();
    let mut h = AgentRun::spawn(
        &AgentSpec::new(fake())
            .arg("--artifact")
            .env("FAKE_AGENT_DELAY", "0"),
    )
    .unwrap();
    while let Some(e) = h.events.recv().await {
        store.record_event(th, "fake", "d", &e).unwrap();
    }
    let a = store.artifacts(th).unwrap();
    assert_eq!(a.len(), 2, "{a:?}");
    assert_eq!((a[0].kind.as_str(), a[1].version), ("html", 2));
    assert!(a[1].added > 0 && a[1].content.contains("Team"));
}

#[test]
fn claude_write_yields_step_and_artifact() {
    let l = r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Write","input":{"file_path":"src/Pricing.tsx","content":"export const A = 1;"}}]}}"#;
    let ev = AgentEvent::parse_lines(l);
    assert_eq!(ev.len(), 2);
    assert!(
        matches!(&ev[1], AgentEvent::Artifact { language, content, .. } if language == "tsx" && content.contains("A = 1"))
    );
}

#[tokio::test]
async fn widgets_stream_and_persist() {
    let store = Store::memory_db().unwrap();
    let th = store.create_thread("t", "fake", None).unwrap();
    let mut h = AgentRun::spawn(
        &AgentSpec::new(fake())
            .arg("--widgets")
            .env("FAKE_AGENT_DELAY", "0"),
    )
    .unwrap();
    let mut kinds = vec![];
    while let Some(e) = h.events.recv().await {
        if let AgentEvent::Widget { kind, data } = &e {
            assert!(data.is_object());
            kinds.push(kind.clone());
        }
        store.record_event(th, "fake", "d", &e).unwrap();
    }
    assert_eq!(kinds, ["stats", "table"]);
    let n: i64 = store
        .messages(th, 0, 100)
        .unwrap()
        .iter()
        .filter(|m| m.kind == "widget")
        .count() as i64;
    assert_eq!(n, 2);
}

/// A coding thread's answer must not end in a raw " wrote README.md": the fake coder edits
/// the way real Claude Code does. Its WRITE block is an Edit tool call with its result, never a raw tool line in the
/// answer; the answer is its REPLY alone. (Its result's context fill is read by seq-providers, the app's parser: the
/// scenes' coding thread tests.)
#[tokio::test]
async fn the_fake_coder_edits_through_an_edit_call_and_answers_in_plain_words() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("demo");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(
        root.join("README.md"),
        "# Demo\n\nA smal demo of the site.\n",
    )
    .unwrap();
    let script = dir.path().join("script.txt");
    std::fs::write(
        &script,
        "CODER WRITE README.md\nCODER # Demo\nCODER \nCODER A small demo of the site.\nCODER END\nCODER REPLY Fixed \"smal\" to \"small\" in README.md.\n",
    )
    .unwrap();
    let fake_claude = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/fake-bins/fake-claude")
        .with_extension(if cfg!(windows) { "cmd" } else { "" });
    let mut spec = AgentSpec::for_cli("claude", fake_claude, "Fix the typo in README.md.")
        .env("FAKE_SCRIPT_FILE", script.to_string_lossy());
    spec.cwd = Some(root.clone());
    let ev = collect(spec).await;
    let steps: Vec<_> = ev
        .iter()
        .filter_map(|e| match e {
            AgentEvent::Step {
                kind,
                target,
                status,
                id,
                added,
                removed,
                ..
            } => Some((
                format!("{kind:?}"),
                target.ends_with("README.md"),
                format!("{status:?}"),
                id.clone().unwrap_or_default(),
                *added,
                *removed,
            )),
            _ => None,
        })
        .collect();
    // The CLI's tool_result that ends the call is read by seq-providers' Claude parser (the app's path); this
    // crate's own parser reads the call.
    assert!(
        steps.iter().any(|s| s.0 == "Edit"
            && s.1
            && s.3.starts_with("tu_edit_")
            && s.4 == Some(1)
            && s.5 == Some(1)),
        "one Edit call on README.md, +1 -1: {steps:?}"
    );
    let text: String = ev
        .iter()
        .filter_map(|e| match e {
            AgentEvent::Text { delta } => Some(delta.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(
        text.trim(),
        "Fixed \"smal\" to \"small\" in README.md.",
        "the answer is the reply alone, no raw tool line"
    );
    assert_eq!(
        std::fs::read_to_string(root.join("README.md")).unwrap(),
        "# Demo\n\nA small demo of the site.\n"
    );
}
