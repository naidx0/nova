//! A teammate's prompt on the owner's Pilot, end to end (ticket t6, the "Teammates on your stuff"
//! audit line): through the real sessions on two simulated machines the prompt lands on the owner's
//! machine, and the run it starts there runs only inside the owner's approval mode (an Ask owner
//! sees an ask, a Skip owner does not) capped by the workspace policy ceiling. The run's row and
//! its receipt name the teammate who asked — the signed `CallAttribution` the frame already carries
//! (ticket 367), not a second channel. A refusal when the role or the policy forbids the run is the
//! boundary's usual two parts: what happened, then what to do.
use crate::common::*;
use seq_peer::host::HostEvent;
use seq_peer::prompt::{admit, PeerPrompt};
use seq_peer::roster::{Access, MemberOp};
use seq_peer::wire::{CallAttribution, Frame, SignedEnvelope};
use seq_peer::Policy;
use sequence_core::approval::{ApprovalHub, Decision, Mode};
use sequence_core::members::Role;
use sequence_core::receipt;
use sequence_core::runlog::RunLog;
use sequence_core::workspace_policy::WorkspacePolicy;
use sequence_core::{AgentEvent, Store};
use serde_json::json;
use std::pin::Pin;
use std::task::{Context, Poll, Waker};

fn m(ids: &[&str]) -> Vec<String> {
    ids.iter().map(|s| s.to_string()).collect()
}

/// One poll of a future with the no-op waker: for a peer run the hub's `request` waits only on the
/// person's answer (its sends resolve at once), so a manual poll drives it without a runtime.
fn poll<F: std::future::Future>(f: &mut Pin<Box<F>>) -> Poll<F::Output> {
    let waker = Waker::noop();
    let mut cx = Context::from_waker(waker);
    f.as_mut().poll(&mut cx)
}

/// Alex hosts with his Pilot; Ana is in by invite.
fn world_with_pilot() -> (World, usize) {
    let mut w = World::new(Policy::default());
    w.host_agent("pilot");
    let ana = w.add(2, "ana", "Ana");
    (w, ana)
}

/// Ana's prompt to the owner's pilot, delivered to the owner's sink.
fn anas_prompt(w: &mut World, ana: usize, text: &str) -> PeerPrompt {
    w.peers[ana]
        .s
        .send_text(text, &m(&["pilot"]), w.now)
        .unwrap();
    w.settle();
    w.hsink.0.last().cloned().expect("the prompt was delivered")
}

/// The owner sets the permission mode `person`'s prompts run with.
fn set_mode(w: &mut World, person: &str, mode: Mode) {
    w.host
        .local_op(
            MemberOp::SetAccess {
                member_id: person.into(),
                access: Access {
                    history: true,
                    mode: Some(mode),
                },
            },
            w.now,
        )
        .unwrap();
    w.settle();
}

/// The billing records of every chat frame the host logged after `after`, by writer.
fn logged_records(w: &World, after: u64) -> Vec<(String, Vec<CallAttribution>)> {
    w.host
        .log_after(after)
        .iter()
        .filter_map(|e| {
            // Each log entry is the host's `Frame::Log` around the writer's signed frame.
            let Frame::Log { entry, .. } =
                SignedEnvelope::open(e.entry.as_bytes()).ok()?.payload.frame
            else {
                return None;
            };
            match SignedEnvelope::open(&entry.to_bytes()).ok()?.payload.frame {
                Frame::Chat {
                    env, attribution, ..
                } => Some((env.from, attribution)),
                _ => None,
            }
        })
        .collect()
}

fn log_head(w: &World) -> u64 {
    w.host.log_after(0).last().map_or(0, |e| e.seq)
}

/// A store with a run log: the run row and the log records the receipt is summed from.
fn run_store(dir: &std::path::Path) -> (Store, i64) {
    std::fs::create_dir_all(dir).unwrap();
    let store = Store::memory_db().unwrap().with_runlog(dir.join("runlogs"));
    let proj = dir.join("proj");
    let thread = store
        .create_thread_as("Docs (peer chat)", "claude", None, "member", proj.to_str())
        .unwrap();
    (store, thread)
}

fn ask(id: &str) -> AgentEvent {
    AgentEvent::Approval {
        id: id.into(),
        label: "Bash: make deploy".into(),
        tool: "Bash".into(),
        input: json!({"command": "make deploy"}),
    }
}

/// Replaces `a_teammates_prompt_runs_under_the_owners_approval_mode`, whose Skip owner saw no ask: a friend's run now
/// asks the owner for every call, whatever mode the owner set for them. The mode is still admitted and carried.
#[test]
fn a_teammates_prompt_carries_the_owners_mode_and_every_call_asks_the_owner() {
    // An Ask owner: the prompt lands, is admitted at the owner's mode for Ana, and its first call
    // waits for the owner's own answer — nothing answers for them.
    let (mut w, ana) = world_with_pilot();
    let p = anas_prompt(&mut w, ana, "@pilot deploy the branch");
    assert_eq!(p.from, "ana");
    assert_eq!(
        p.settings.mode,
        Mode::Ask,
        "no mode set: the strict fallback"
    );
    let admitted = admit(&p, "claude", Role::Member, None).unwrap();
    assert_eq!(admitted.mode, Mode::Ask);
    let (hub, mut asks) = ApprovalHub::new(Mode::Skip);
    hub.set_run_peer(&p.root_run, admitted.mode);
    let mut call = Box::pin(hub.request(&p.root_run, "Bash", json!({"command": "make deploy"})));
    assert_eq!(
        poll(&mut call),
        Poll::Pending,
        "the call waits on the owner"
    );
    let q = asks.try_recv().expect("the Ask owner sees the ask");
    assert_eq!(
        (q.run_id.as_str(), q.tool.as_str()),
        (p.root_run.as_str(), "Bash")
    );
    assert!(hub.is_peer(&p.root_run));
    assert!(hub.respond(&q.id, Decision::Allow));
    assert_eq!(poll(&mut call), Poll::Ready(Decision::Allow));

    // A Skip owner: the same prompt is admitted at the mode the owner set for Ana, and its call still asks.
    let (mut w, ana) = world_with_pilot();
    set_mode(&mut w, "ana", Mode::Skip);
    let p = anas_prompt(&mut w, ana, "@pilot deploy the branch");
    assert_eq!(p.settings.mode, Mode::Skip, "the owner's mode for Ana");
    let admitted = admit(&p, "claude", Role::Member, None).unwrap();
    assert_eq!(admitted.mode, Mode::Skip);
    let (hub, mut asks) = ApprovalHub::new(Mode::Ask);
    hub.set_run_peer(&p.root_run, admitted.mode);
    let mut call = Box::pin(hub.request(&p.root_run, "Bash", json!({"command": "make deploy"})));
    assert_eq!(
        poll(&mut call),
        Poll::Pending,
        "a Skip owner is still asked"
    );
    let q = asks.try_recv().expect("the Skip owner sees the ask");
    assert!(hub.respond(&q.id, Decision::Deny));
    assert_eq!(poll(&mut call), Poll::Ready(Decision::Deny));
}

#[test]
fn a_prompt_over_the_workspace_policy_ceiling_is_capped_or_refused() {
    let (mut w, ana) = world_with_pilot();
    set_mode(&mut w, "ana", Mode::Skip);
    let p = anas_prompt(&mut w, ana, "@pilot ship it");
    // The ceiling wins over the owner's Skip: the run is capped at the policy's highest mode.
    let policy = WorkspacePolicy {
        highest_mode: Mode::Ask,
        ..Default::default()
    };
    let admitted = admit(&p, "claude", Role::Member, Some(&policy)).unwrap();
    assert_eq!(
        admitted.mode,
        Mode::Ask,
        "the cap is inside the owner's mode"
    );
    let (hub, mut asks) = ApprovalHub::new(Mode::Skip);
    hub.set_run_peer(&p.root_run, admitted.mode);
    hub.set_run_workspace_policy(&p.root_run, &policy);
    assert_eq!(hub.run_mode(&p.root_run), Mode::Ask);
    let mut call = Box::pin(hub.request(&p.root_run, "Bash", json!({"command": "make deploy"})));
    assert_eq!(poll(&mut call), Poll::Pending, "under the cap the run asks");
    assert!(
        asks.try_recv().is_ok(),
        "the owner sees the ask the cap forced"
    );
    // An agent the policy does not allow is refused in two parts: what happened, then what to do.
    let gate = WorkspacePolicy {
        allowed_agents: Some(vec!["codex".into()]),
        ..Default::default()
    };
    let why = admit(&p, "claude", Role::Member, Some(&gate)).unwrap_err();
    sequence_core::refusal::check(&why).expect("a refusal reads in two parts");
    for word in ["claude", "policy", "admin"] {
        assert!(why.contains(word), "{why:?} names {word}");
    }
    // One it allows is admitted under the same rules.
    let allow = WorkspacePolicy {
        allowed_agents: Some(vec!["claude".into()]),
        ..Default::default()
    };
    assert!(admit(&p, "claude", Role::Member, Some(&allow)).is_ok());
}

#[test]
fn the_run_is_attributed_to_the_teammate_and_receipted() {
    let (mut w, ana) = world_with_pilot();
    let head = log_head(&w);
    let p = anas_prompt(&mut w, ana, "@pilot write the doc");
    let adm = admit(&p, "claude", Role::Member, None).unwrap();
    // The signed billing record the frame carried names the same caller the run records: one
    // channel, no second field.
    let records = logged_records(&w, head);
    let (_, calls) = records
        .iter()
        .find(|(from, _)| from == "ana")
        .expect("Ana's frame is in the log");
    assert_eq!(
        (
            adm.by.as_str(),
            calls[0].caller.as_str(),
            calls[0].owner.as_str()
        ),
        ("ana", "ana", "alex")
    );
    assert_eq!(calls[0].root_run, p.root_run);
    // The run row names the asker, and its log's user record carries them to the receipt.
    let dir = std::env::temp_dir().join(format!("seq-t6-receipt-{}", std::process::id()));
    let (store, thread) = run_store(&dir);
    store
        .add_run_message_by(
            &p.root_run,
            thread,
            "user",
            "text",
            &p.text,
            Some(adm.by.as_str()),
        )
        .unwrap();
    let authors: Vec<String> = store
        .message_authors(thread)
        .unwrap()
        .into_iter()
        .map(|(_, a)| a)
        .collect();
    assert_eq!(authors, ["ana"], "the run's prompt row names who asked");
    store
        .record_run_event_id(&p.root_run, thread, "claude", "d1", &ask("ap1"))
        .unwrap();
    store
        .record_run_event_id(
            &p.root_run,
            thread,
            "claude",
            "d1",
            &AgentEvent::ApprovalResolved {
                id: "ap1".into(),
                decision: Decision::Allow,
            },
        )
        .unwrap();
    let log = RunLog::at(dir.join("runlogs"))
        .read(thread, 1, None)
        .unwrap();
    let r = receipt::from_records(&log);
    assert_eq!(
        r.asked_by.as_deref(),
        Some("ana"),
        "the receipt names who asked"
    );
    assert_eq!((r.asks, r.allowed), (1, 1));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_viewers_prompt_never_starts_a_run() {
    let (mut w, ana) = world_with_pilot();
    let p = anas_prompt(&mut w, ana, "@pilot anything");
    // A viewer's prompt is delivered to the sink but never admitted: the refusal says what
    // happened and what to do.
    let why = admit(&p, "claude", Role::Viewer, None).unwrap_err();
    sequence_core::refusal::check(&why).expect("a refusal reads in two parts");
    for word in ["Ana", "view", "admin"] {
        assert!(why.contains(word), "{why:?} names {word}");
    }
    // Nothing registered: the run never exists on the owner's machine.
    let (hub, mut asks) = ApprovalHub::new(Mode::Skip);
    assert!(!hub.is_peer(&p.root_run));
    let dir = std::env::temp_dir().join(format!("seq-t6-viewer-{}", std::process::id()));
    let (store, thread) = run_store(&dir);
    assert!(store.message_authors(thread).unwrap().is_empty());
    assert!(asks.try_recv().is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_owner_sees_who_asked() {
    let (mut w, ana) = world_with_pilot();
    w.host.take_events();
    let p = anas_prompt(&mut w, ana, "@pilot look at this");
    // The owner's machine names the teammate on the delivery event and on the run's row.
    let asked = w.host.take_events().iter().find_map(|e| match e {
        HostEvent::Delivered { prompt } => Some((prompt.from.clone(), prompt.from_name.clone())),
        _ => None,
    });
    assert_eq!(asked, Some(("ana".to_string(), "Ana".to_string())));
    let admitted = admit(&p, "claude", Role::Member, None).unwrap();
    let dir = std::env::temp_dir().join(format!("seq-t6-seen-{}", std::process::id()));
    let (store, thread) = run_store(&dir);
    store
        .add_run_message_by(
            &p.root_run,
            thread,
            "user",
            "text",
            &p.text,
            Some(admitted.by.as_str()),
        )
        .unwrap();
    let authors: Vec<String> = store
        .message_authors(thread)
        .unwrap()
        .into_iter()
        .map(|(_, a)| a)
        .collect();
    assert_eq!(authors, ["ana"]);
    let _ = std::fs::remove_dir_all(&dir);
}
