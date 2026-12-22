//! `thread://child`: what a lead's thread shows of a side thread working ("Opened a sub-thread" and then nothing of what the
//! child was doing).
use sequence_core::approval::Decision;
use sequence_core::event::{AgentEvent, StepKind, StepStatus};
use sequence_core::threadstatus::ChildPulse;
use serde_json::json;

fn step(kind: StepKind, label: &str, target: &str) -> AgentEvent {
    AgentEvent::Step {
        kind,
        label: label.into(),
        target: target.into(),
        status: StepStatus::Running,
        id: None,
        detail: None,
        added: None,
        removed: None,
        patch: None,
        exit_code: None,
        output_hash: None,
        duration_ms: None,
        place: None,
        output: None,
        output_bytes: None,
        tool: None,
        result: None,
    }
}

#[test]
fn a_side_threads_steps_and_questions_become_a_state_and_a_last_step() {
    let mut pulse = ChildPulse::default();
    // Text and thinking say nothing new: no payload (negative control).
    assert_eq!(
        pulse.after(
            1,
            7,
            &AgentEvent::Text {
                delta: "hi".into(),
                phase: None
            }
        ),
        None
    );
    // An answer to a question nobody saw changes nothing either.
    let resolved = AgentEvent::ApprovalResolved {
        id: "a0".into(),
        decision: Decision::Allow,
    };
    assert_eq!(pulse.after(1, 7, &resolved), None);
    // The first step names itself.
    let edit = step(StepKind::Edit, "Edited", "index.html");
    assert_eq!(
        pulse.after(1, 7, &edit),
        Some(json!({"parent": 1, "thread_id": 7, "state": "running",
                    "step": {"kind": "edit", "label": "Edited", "target": "index.html"}}))
    );
    // The same step again (a start and its end) is one line, not two.
    assert_eq!(pulse.after(1, 7, &edit), None);
    // A question: the child waits for the person, the step is the ask.
    let ask = AgentEvent::Approval {
        id: "a1".into(),
        label: "Run git push".into(),
        tool: "shell".into(),
        input: json!({}),
    };
    let waiting = pulse.after(1, 7, &ask).unwrap();
    assert_eq!(waiting["state"], "waiting");
    assert_eq!(waiting["step"]["label"], "Run git push");
    // The answer puts it back to work on the ask's step; the next step replaces it.
    let resolved = AgentEvent::ApprovalResolved {
        id: "a1".into(),
        decision: Decision::Allow,
    };
    assert_eq!(pulse.after(1, 7, &resolved).unwrap()["state"], "running");
    let next = pulse
        .after(1, 7, &step(StepKind::Term, "Ran", "cargo test"))
        .unwrap();
    assert_eq!(next["step"]["target"], "cargo test");
}
