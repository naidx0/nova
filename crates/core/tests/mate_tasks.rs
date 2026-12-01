//! G: a control-plane task assigned to `mate:<id>` runs as a normal agent turn (the fake agent stands in).
use sequence_core::control::ControlItem;
use sequence_core::mate_tasks::{run_mate_task, MateTaskError};
use sequence_core::members::{Loopback, Role};
use sequence_core::{AgentSpec, Store};
use serde_json::json;
use std::path::PathBuf;

fn fake() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/fake-agent")
        .with_extension(if cfg!(windows) { "cmd" } else { "" })
}

fn item(kind: &str, name: &str) -> ControlItem {
    serde_json::from_value(
        json!({"kind": kind, "name": name, "data": {"prompt": "Summarise open PRs"}}),
    )
    .unwrap()
}

#[tokio::test]
async fn an_assigned_automation_runs_as_the_teammates_turn() {
    let d = std::env::temp_dir().join(format!("seq-mt-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let s = Store::open(d.join("sequence.db")).unwrap();
    let net = Loopback::default();
    s.ensure_owner("proj", "max", "Max").unwrap();
    let inv = s.invite(&net, "proj", "max", "kim", Role::Member).unwrap();
    let ada =
        serde_json::from_value(json!({"id": "ada", "name": "Ada", "agent": "claude"})).unwrap();
    s.accept_invite(&net, &inv.code, "kim", "Kim", &[ada])
        .unwrap();

    let auto = s
        .control_put("proj", &item("automation", "Nightly triage"))
        .unwrap();
    let cap = s
        .control_put("proj", &item("cap", "No force push"))
        .unwrap();
    assert!(matches!(
        s.control_assign_mate("proj", &cap.id, "max", "mate:ada"),
        Err(MateTaskError::NotRunnable(_))
    ));
    assert!(matches!(
        s.control_assign_mate("proj", &auto.id, "max", "mate:ghost"),
        Err(MateTaskError::Access(_))
    ));
    assert!(matches!(
        s.control_assign_mate("proj", &auto.id, "eve", "mate:ada"),
        Err(MateTaskError::Access(_))
    ));
    // `-p <prompt>`, as production builds the run (`AgentSpec::for_cli`): a bare multi-line argument cannot be
    // passed to the fake's `.cmd` launcher on Windows.
    let spec = |_: &_, p: &str| AgentSpec::new(fake()).arg("-p").arg(p);
    assert!(matches!(
        run_mate_task(&s, "proj", &auto.id, "max", spec).await,
        Err(MateTaskError::NotAssigned(_))
    ));

    assert_eq!(
        s.control_assign_mate("proj", &auto.id, "max", "mate:ada")
            .unwrap()
            .agent,
        "mate:ada"
    );
    let (thread, reply) = run_mate_task(&s, "proj", &auto.id, "max", spec)
        .await
        .unwrap();
    assert_eq!(
        (reply.member_id.as_str(), reply.name.as_str()),
        ("mate:ada", "Ada")
    );
    assert!(!reply.body.trim().is_empty());
    assert!(reply.prompt.contains("Summarise open PRs"));
    assert_eq!(s.thread_project(thread).as_deref(), Some("proj"));
    let tr = s.transcript(thread, 10).unwrap();
    assert_eq!(tr.len(), 2);
    assert_eq!(tr[0].author.as_deref(), Some("max"));
    assert!(tr[0].body.starts_with("Task (automation): Nightly triage"));
    assert_eq!(tr[1].author.as_deref(), Some("mate:ada"));
    assert_eq!(
        s.control_item("proj", &auto.id).unwrap().data["last_run"]["thread_id"],
        thread
    );
}

#[tokio::test]
async fn a_task_whose_agent_cannot_start_records_the_failure() {
    let d = std::env::temp_dir().join(format!("seq-mt-fail-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let s = Store::open(d.join("sequence.db")).unwrap();
    let net = Loopback::default();
    s.ensure_owner("proj", "max", "Max").unwrap();
    let inv = s.invite(&net, "proj", "max", "kim", Role::Member).unwrap();
    let ada =
        serde_json::from_value(json!({"id": "ada", "name": "Ada", "agent": "claude"})).unwrap();
    s.accept_invite(&net, &inv.code, "kim", "Kim", &[ada])
        .unwrap();
    let auto = s.control_put("proj", &item("research", "Scan")).unwrap();
    s.control_assign_mate("proj", &auto.id, "max", "mate:ada")
        .unwrap();
    let missing = |_: &_, _: &str| AgentSpec::new(d.join("no-such-agent"));
    assert!(matches!(
        run_mate_task(&s, "proj", &auto.id, "max", missing).await,
        Err(MateTaskError::Spawn(_))
    ));
    let last = &s.control_item("proj", &auto.id).unwrap().data["last_run"];
    assert!(last["thread_id"].as_i64().unwrap() > 0);
    assert!(!last["error"].as_str().unwrap().is_empty());
}
