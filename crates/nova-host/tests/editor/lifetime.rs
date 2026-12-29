//! Drive delivery, receipts, recovery and unrelated work through real host lines.
use super::*;
use crate::desk::{
    self, Engine, Window,
    puppet::{Here, Puppet, pick_of},
};
use nova_agents::{Event, Tell};
use nova_link::{Ear, Line};
use std::{path::Path, time::Duration};

async fn approved(folder: &Path, owner: &mut Window, thing: ThingId, text: &str) -> (Ear, Line) {
    let nova = owner.nova.unwrap();
    owner.look_at(nova).await;
    let road = Local::of(folder).unwrap();
    let (ear, line, send) = nova_link::open(road.dial().await.unwrap());
    tokio::spawn(send);
    let prompt = json!({"editor":{"prompt":{"sessionId":thing,"text":text}}});
    line.send(Out::words(&prompt).unwrap());
    owner.until("a question", |w| w.asks(nova).iter().any(|a| a.state == AskState::Open)).await;
    let ask = owner.asks(nova).into_iter().find(|a| a.state == AskState::Open).unwrap();
    assert!(ask.text.contains(text), "{}", ask.text);
    owner.ok(Act::Answer { ask: ask.id, answer: Answer::Picked(vec![0]) }).await;
    (ear, line)
}

async fn result(mut ear: Ear, line: Line) -> Result<Value, String> {
    let answer = timeout(LONG_ENOUGH, ear.next()).await.unwrap().unwrap();
    line.end(None);
    answer
}

#[tokio::test]
async fn restarting_withdraws_the_editors_waiting_message_and_keeps_the_persons() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path();
    let mut engine = Engine::start(path);
    let mut owner = Window::open(path);
    let thing = owner.thread_with(desk::pick("slow")).await;
    let (ear, line) = approved(path, &mut owner, thing, "say abandoned").await;
    owner.until("the waiting prompt", |w| w.all(thing).any(|i| w.sent_of(i) == Some(Sent::Waiting))).await;
    let first = owner.all(thing).find(|it| owner.sent_of(it) == Some(Sent::Waiting)).unwrap().id;
    let next = owner.say(thing, "say continue").await;
    assert_eq!([first, next].map(|id| owner.sent(id)), [Some(Sent::Waiting); 2]);
    engine.kill();
    drop(owner);
    line.end(None);
    drop(ear);
    assert_eq!(desk::times_told(path, "say abandoned"), 0);
    std::fs::write(path.join("go"), []).unwrap();
    engine.start_again();
    let mut back = Window::open(path);
    // A snapshot can arrive before the list that busy() reads.
    back.until("the restored session", |w| w.things.contains_key(&thing)).await;
    back.look_at(thing).await;
    back.until("the person's reply", |w| w.words(thing).contains(&"continue") && !w.busy(thing)).await;
    assert_eq!(desk::times_told(path, "say continue"), 1);
    assert_eq!(desk::times_told(path, "say abandoned"), 0);
    assert_eq!(back.sent(first), Some(Sent::TakenBack));
    assert_eq!(back.sent(next), Some(Sent::Taken));
}

#[tokio::test]
async fn an_autonomous_turn_while_starting_does_not_finish_an_editor_prompt() {
    let folder = tempfile::tempdir().unwrap();
    let (agent, mut programs) = Puppet::new("a", Duration::ZERO);
    let _host = Here::start(folder.path(), &[&agent]);
    let mut owner = Window::open(folder.path());
    let thing = owner.thread_with(pick_of("a")).await;
    let (ear, line) = approved(folder.path(), &mut owner, thing, "tell me").await;
    let mut program = programs.next().await;
    let Tell::Say { key, .. } = program.hear().await else { panic!("prompt") };
    program.tell(Event::Began(None)).await;
    program.words("own", "unrelated").await;
    owner.until("the other turn", |w| w.words(thing).contains(&"unrelated")).await;
    program.tell(Event::Ended(None, Why::Done)).await;
    owner.until("the end of that turn", |w| w.ends(thing) == [Why::Done]).await;
    program.tell(Event::Began(Some(key.clone()))).await;
    program.words("reply", "requested").await;
    program.end(key, Why::Done).await;
    owner.ended(thing, 2).await;
    assert_eq!(result(ear, line).await.unwrap(), json!({"text":"requested"}));
}

async fn retried(cancel: bool) {
    let folder = tempfile::tempdir().unwrap();
    let (agent, mut programs) = Puppet::new("a", Duration::ZERO);
    let _host = Here::start(folder.path(), &[&agent]);
    let mut owner = Window::open(folder.path());
    let thing = owner.thread_with(pick_of("a")).await;
    owner.say(thing, "first").await;
    let mut program = programs.next().await;
    let first = program.begin().await;
    let (retry, send) = desk::say_now(thing, "older message");
    owner.ok(send).await;
    assert!(matches!(program.hear().await, Tell::Steer { .. }));
    owner.ok(Act::Stop { thing }).await;
    assert_eq!(program.hear().await, Tell::Stop);
    program.end(first, Why::Stopped).await;
    owner.ended(thing, 1).await;
    assert_eq!(owner.sent(retry), Some(Sent::Unsure));

    let (mut ear, line) = approved(folder.path(), &mut owner, thing, "current prompt").await;
    let current = program.begin().await;
    program.words("public", "initial").await;
    owner.until("the editor turn", |w| w.words(thing).contains(&"initial")).await;
    owner.ok(Act::SendAgain { item: retry }).await;
    owner.ok(Act::SendNow { item: retry }).await;
    let Tell::Steer { key, .. } = program.hear().await else { panic!("fresh steer") };
    program.tell(Event::Steered { key, taken: true }).await;
    program.words("reply", "private reply").await;
    owner.until("the retry", |w| w.sent(retry) == Some(Sent::Taken) && w.words(thing).contains(&"private reply")).await;
    if cancel {
        // A second frame closes only this editor call. Wait until the host has done its cleanup.
        line.send(Out::words(&json!({})).unwrap());
        assert!(timeout(LONG_ENOUGH, ear.frame()).await.unwrap().is_err());
    }
    program.end(current, Why::Done).await;
    owner.ended(thing, 2).await;
    assert_eq!(owner.ends(thing), [Why::Stopped, Why::Done]);
    if !cancel {
        let error = result(ear, line).await.unwrap_err();
        assert!(!error.contains("private reply"));
    }
}

#[tokio::test]
async fn a_retry_that_joins_the_turn_keeps_its_reply_in_nova() {
    retried(false).await;
}

#[tokio::test]
async fn cancelling_does_not_stop_a_retry_that_joined_the_turn() {
    retried(true).await;
}

#[tokio::test]
async fn moving_a_session_during_startup_withdraws_the_approved_message() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path();
    let _host = Engine::start(path);
    let mut owner = Window::open(path);
    let thing = owner.thread_with(desk::pick("slow")).await;
    let workspace = owner.workspace().await;
    let (ear, line) = approved(path, &mut owner, thing, "say wrong-project").await;
    owner.until("the waiting prompt", |w| w.all(thing).any(|i| w.sent_of(i) == Some(Sent::Waiting))).await;
    owner.ok(Act::Move { id: thing, workspace }).await;
    std::fs::write(path.join("go"), []).unwrap();
    assert!(result(ear, line).await.is_err());
    owner.until("withdrawal", |w| !w.busy(thing)).await;
    assert_eq!(desk::times_told(path, "say wrong-project"), 0);
    assert!(owner.all(thing).any(|i| owner.sent_of(i) == Some(Sent::TakenBack)));
    owner.say(thing, "say in-new-project").await;
    owner.until("a fresh message", |w| w.words(thing).contains(&"in-new-project")).await;
}

#[tokio::test]
async fn a_persons_queued_message_stays_queued_when_an_editor_cancels() {
    let folder = tempfile::tempdir().unwrap();
    let (agent, mut programs) = Puppet::new("a", Duration::ZERO);
    let _host = Here::start(folder.path(), &[&agent]);
    let mut owner = Window::open(folder.path());
    let thing = owner.thread_with(pick_of("a")).await;
    let (mut ear, line) = approved(folder.path(), &mut owner, thing, "first prompt").await;
    let mut program = programs.next().await;
    let current = program.begin().await;
    program.words("waiting", "started").await;
    owner.until("the editor turn", |w| w.words(thing).contains(&"started")).await;
    let queued = owner.say(thing, "afterwards").await;
    assert_eq!(owner.sent(queued), Some(Sent::Waiting));
    line.send(Out::words(&json!({})).unwrap());
    // A Windows pipe can take two seconds to close. The agent has only 500 ms to answer Stop.
    let next = timeout(Duration::from_secs(5), program.hear()).await.expect("stop the isolated prompt");
    assert_eq!(next, Tell::StopPrompt(current.clone()));
    program.end(current, Why::Stopped).await;
    let Tell::Say { key, text, .. } = program.hear().await else { panic!("the person's message") };
    assert!(text.contains("afterwards"));
    program.tell(Event::Began(Some(key.clone()))).await;
    program.end(key, Why::Done).await;
    owner.ended(thing, 2).await;
    assert_eq!(owner.sent(queued), Some(Sent::Taken));
    assert_eq!(owner.ends(thing), [Why::Stopped, Why::Done]);
    assert!(timeout(LONG_ENOUGH, ear.frame()).await.unwrap().is_err());
}

#[tokio::test]
async fn cancelling_during_an_autonomous_turn_stops_only_the_pending_prompt() {
    let folder = tempfile::tempdir().unwrap();
    let (agent, mut programs) = Puppet::new("a", Duration::ZERO);
    let _host = Here::start(folder.path(), &[&agent]);
    let mut owner = Window::open(folder.path());
    let thing = owner.thread_with(pick_of("a")).await;
    let (mut ear, line) = approved(folder.path(), &mut owner, thing, "pending").await;
    let mut program = programs.next().await;
    let Tell::Say { key, .. } = program.hear().await else { panic!("prompt") };
    program.tell(Event::Began(None)).await;
    program.words("own", "other work").await;
    owner.until("the other turn", |w| w.words(thing).contains(&"other work")).await;
    line.send(Out::words(&json!({})).unwrap());
    assert!(timeout(LONG_ENOUGH, ear.frame()).await.unwrap().is_err());
    program.tell(Event::Ended(None, Why::Done)).await;
    let next = timeout(Duration::from_secs(5), program.hear()).await.expect("stop the pending prompt");
    assert_eq!(next, Tell::StopPrompt(key.clone()));
    program.end(key, Why::Stopped).await;
    owner.ended(thing, 2).await;
    assert_eq!(owner.ends(thing), [Why::Done, Why::Stopped]);
}

#[tokio::test]
async fn switching_the_model_during_startup_cannot_leave_an_orphaned_prompt() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path();
    let _host = Engine::start(path);
    let mut owner = Window::open(path);
    let thing = owner.thread_with(desk::pick("slow")).await;
    let (ear, line) = approved(path, &mut owner, thing, "say old-request").await;
    owner.until("the waiting prompt", |w| w.all(thing).any(|i| w.sent_of(i) == Some(Sent::Waiting))).await;
    let prompt = owner.all(thing).find(|it| owner.sent_of(it) == Some(Sent::Waiting)).unwrap().id;
    owner.ok(Act::Switch { thing, pick: desk::pick("fine") }).await;
    std::fs::write(path.join("go"), []).unwrap();
    assert!(result(ear, line).await.is_err());
    owner.until("withdrawal", |w| !w.busy(thing)).await;
    assert_eq!(owner.sent(prompt), Some(Sent::TakenBack));
    assert_eq!(desk::times_told(path, "say old-request"), 0);
    owner.say(thing, "say fresh-request").await;
    owner.until("a fresh message", |w| w.words(thing).contains(&"fresh-request")).await;
}

#[tokio::test]
async fn cancelling_an_editor_turn_also_withdraws_its_pending_agent_question() {
    let folder = tempfile::tempdir().unwrap();
    let (agent, mut programs) = Puppet::new("a", Duration::ZERO);
    let limits = nova_host::Limits { stop: LONG_ENOUGH, ..Default::default() };
    let _host = Here::with(folder.path(), &[&agent], limits);
    let mut owner = Window::open(folder.path());
    let thing = owner.thread_with(pick_of("a")).await;
    let (mut ear, line) = approved(folder.path(), &mut owner, thing, "please ask first").await;
    let mut program = programs.next().await;
    let current = program.begin().await;
    program
        .tell(Event::Ask {
            key: "agent-question".into(),
            kind: AskKind::Choice { options: vec![], many: false, free: true },
            text: "Which one?".into(),
            why: String::new(),
            wants: Wants::Leave,
            helper: None,
        })
        .await;
    owner.until("a question from the agent", |w| w.asks(thing).iter().any(|a| a.state == AskState::Open)).await;
    let ask = owner.asks(thing)[0].id;
    line.send(Out::words(&json!({})).unwrap());
    assert_eq!(program.hear().await, Tell::StopPrompt(current.clone()));
    // The program still has the run. The old question cannot authorize a late answer to it.
    assert_eq!(owner.no(Act::Answer { ask, answer: Answer::Words("late".into()) }).await, NoCode::Late);
    program.end(current, Why::Stopped).await;
    owner.ended(thing, 1).await;
    assert_eq!(owner.asks(thing)[0].state, AskState::Over);
    assert!(timeout(LONG_ENOUGH, ear.frame()).await.unwrap().is_err());
}

async fn after_refusal(joined: bool) {
    let folder = tempfile::tempdir().unwrap();
    let (agent, mut programs) = Puppet::new("a", Duration::ZERO);
    let _host = Here::start(folder.path(), &[&agent]);
    let mut owner = Window::open(folder.path());
    let thing = owner.thread_with(pick_of("a")).await;
    let (ear, line) = approved(folder.path(), &mut owner, thing, "editor question").await;
    let mut program = programs.next().await;
    let current = program.begin().await;
    program.words("part", "start").await;
    owner.until("the first part", |w| w.words(thing).contains(&"start")).await;
    for taken in [true, false].into_iter().filter(|&taken| !taken || joined) {
        let (item, send) = desk::say_now(thing, if taken { "personal" } else { "too late" });
        owner.ok(send).await;
        let Tell::Steer { key, .. } = program.hear().await else { panic!("steering") };
        owner.until("the handoff", |w| w.sent(item) == Some(Sent::Starting)).await;
        program.tell(Event::Steered { key, taken }).await;
        let sent = if taken { Sent::Taken } else { Sent::Waiting };
        owner.until("the receipt", |w| w.sent(item) == Some(sent)).await;
        if !taken {
            owner.ok(Act::TakeBack { item }).await;
        }
    }
    program.words("reply", "answer").await;
    program.end(current, Why::Done).await;
    owner.ended(thing, 1).await;
    let reply = result(ear, line).await;
    if joined {
        assert!(!reply.unwrap_err().contains("answer"));
    } else {
        assert_eq!(reply.unwrap(), json!({"text":"start\nanswer"}));
    }
}

#[tokio::test]
async fn a_message_the_agent_refused_never_joined_the_editor_turn() {
    after_refusal(false).await;
}

#[tokio::test]
async fn a_refusal_cannot_undo_another_message_the_agent_accepted() {
    after_refusal(true).await;
}

#[tokio::test]
async fn a_stop_before_the_agent_acknowledges_the_prompt_is_still_a_stop() {
    let folder = tempfile::tempdir().unwrap();
    let (agent, mut programs) = Puppet::new("a", Duration::ZERO);
    let _host = Here::start(folder.path(), &[&agent]);
    let mut owner = Window::open(folder.path());
    let thing = owner.thread_with(pick_of("a")).await;
    let (ear, line) = approved(folder.path(), &mut owner, thing, "starting").await;
    let mut program = programs.next().await;
    let Tell::Say { key, .. } = program.hear().await else { panic!("the editor's prompt") };
    owner.ok(Act::Stop { thing }).await;
    assert_eq!(program.hear().await, Tell::Stop);
    program.end(key, Why::Stopped).await;
    owner.ended(thing, 1).await;
    assert_eq!(owner.ends(thing), [Why::Stopped]);
    assert_eq!(result(ear, line).await.unwrap(), json!({"stopReason":"cancelled"}));
}

#[tokio::test]
async fn stopping_during_startup_cancels_the_request_and_leaves_retry_to_the_person() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path();
    let _host = Engine::start(path);
    let mut owner = Window::open(path);
    let thing = owner.thread_with(desk::pick("slow")).await;
    let (ear, line) = approved(path, &mut owner, thing, "say manually-retried").await;
    owner.until("the waiting prompt", |w| w.all(thing).any(|i| w.sent_of(i) == Some(Sent::Waiting))).await;
    let item = owner.all(thing).find(|it| owner.sent_of(it) == Some(Sent::Waiting)).unwrap().id;
    owner.ok(Act::Stop { thing }).await;
    owner.until("the person's stop", |w| w.sent(item) == Some(Sent::NotSent)).await;
    assert_eq!(desk::times_told(path, "say manually-retried"), 0);
    owner.ok(Act::SendAgain { item }).await;
    std::fs::write(path.join("go"), []).unwrap();
    owner.until("the manual reply", |w| w.words(thing).contains(&"manually-retried") && !w.busy(thing)).await;
    assert_eq!(desk::times_told(path, "say manually-retried"), 1);
    assert_eq!(result(ear, line).await.unwrap(), json!({"stopReason":"cancelled"}));
}

#[tokio::test]
async fn a_late_autonomous_wake_cannot_inherit_an_editor_stop() {
    let folder = tempfile::tempdir().unwrap();
    let (agent, mut programs) = Puppet::new("a", Duration::ZERO);
    let limits = nova_host::Limits { stop: LONG_ENOUGH, ..Default::default() };
    let _host = Here::with(folder.path(), &[&agent], limits);
    let mut owner = Window::open(folder.path());
    let thing = owner.thread_with(pick_of("a")).await;
    let (mut ear, line) = approved(folder.path(), &mut owner, thing, "pending").await;
    let mut program = programs.next().await;
    let Tell::Say { key, .. } = program.hear().await else { panic!("pending prompt") };
    line.send(Out::words(&json!({})).unwrap());
    assert_eq!(program.hear().await, Tell::StopPrompt(key.clone()));
    // The stop and the program's own wake passed each other in flight.
    program.tell(Event::Began(None)).await;
    program.words("own", "separate work").await;
    program.tell(Event::Ended(None, Why::Done)).await;
    owner.until("the other turn's result", |w| w.ends(thing).len() == 1).await;
    assert_eq!(owner.ends(thing), [Why::Done]);
    program.end(key, Why::Stopped).await;
    owner.ended(thing, 2).await;
    assert_eq!(owner.ends(thing), [Why::Done, Why::Stopped]);
    assert!(timeout(LONG_ENOUGH, ear.frame()).await.unwrap().is_err());
}

#[tokio::test]
async fn a_person_can_end_a_program_that_did_not_confirm_an_editor_stop() {
    let folder = tempfile::tempdir().unwrap();
    let (agent, mut programs) = Puppet::new("a", Duration::ZERO);
    let limits = nova_host::Limits { stop: LONG_ENOUGH, ..Default::default() };
    let _host = Here::with(folder.path(), &[&agent], limits);
    let mut owner = Window::open(folder.path());
    let thing = owner.thread_with(pick_of("a")).await;
    let (mut ear, line) = approved(folder.path(), &mut owner, thing, "command").await;
    let mut program = programs.next().await;
    let current = program.begin().await;
    program.words("started", "running").await;
    owner.until("the command", |w| w.words(thing).contains(&"running")).await;
    program
        .tell(Event::Ask {
            key: "old".into(),
            kind: AskKind::Permission { tool: Tool::Run, target: "old".into(), always: false },
            text: "Run another command?".into(),
            why: String::new(),
            wants: Wants::Leave,
            helper: None,
        })
        .await;
    owner.until("the original question", |w| w.asks(thing).iter().any(|a| a.state == AskState::Open)).await;
    let old = owner.asks(thing)[0].id;
    line.send(Out::words(&json!({})).unwrap());
    assert_eq!(program.hear().await, Tell::StopPrompt(current.clone()));
    let key = nova_agents::END_PROGRAM.to_owned();
    let option = Choice { label: "End program".into(), note: String::new() };
    program
        .tell(Event::Ask {
            key: key.clone(),
            kind: AskKind::Choice { options: vec![option], many: false, free: false },
            text: "The command is still running".into(),
            why: String::new(),
            wants: Wants::Leave,
            helper: None,
        })
        .await;
    owner
        .until("the cleanup question", |w| w.asks(thing).iter().any(|a| a.id != old && a.state == AskState::Open))
        .await;
    let ask = owner.asks(thing).into_iter().find(|a| a.id != old).unwrap().id;
    assert_eq!(owner.no(Act::Answer { ask: old, answer: Answer::Allow }).await, NoCode::Late);
    assert_eq!(owner.asks(thing).into_iter().find(|a| a.id == old).unwrap().state, AskState::Over);
    let answer = Answer::Picked(vec![0]);
    owner.ok(Act::Answer { ask, answer: answer.clone() }).await;
    assert_eq!(program.hear().await, Tell::Answer { key, answer });
    program.end(current, Why::Stopped).await;
    owner.ended(thing, 1).await;
    assert_eq!(owner.ends(thing), [Why::Stopped]);
    assert!(timeout(LONG_ENOUGH, ear.frame()).await.unwrap().is_err());
}

async fn cancel_before_receipt(taken: bool) {
    let folder = tempfile::tempdir().unwrap();
    let (agent, mut programs) = Puppet::new("a", Duration::ZERO);
    let _host = Here::start(folder.path(), &[&agent]);
    let mut owner = Window::open(folder.path());
    let thing = owner.thread_with(pick_of("a")).await;
    let (mut ear, line) = approved(folder.path(), &mut owner, thing, "editor prompt").await;
    let mut program = programs.next().await;
    let current = program.begin().await;
    program.words("part", "started").await;
    owner.until("the prompt", |w| w.words(thing).contains(&"started")).await;
    let (item, send) = desk::say_now(thing, "personal");
    owner.ok(send).await;
    let Tell::Steer { key, .. } = program.hear().await else { panic!("steering") };
    owner.until("the handoff", |w| w.sent(item) == Some(Sent::Starting)).await;
    line.send(Out::words(&json!({})).unwrap());
    assert!(timeout(LONG_ENOUGH, ear.frame()).await.unwrap().is_err());
    program.tell(Event::Steered { key, taken }).await;
    if taken {
        owner.until("receipt", |w| w.sent(item) == Some(Sent::Taken)).await;
        program.end(current, Why::Done).await;
        owner.ended(thing, 1).await;
        assert_eq!(owner.ends(thing), [Why::Done]);
    } else {
        assert_eq!(program.hear().await, Tell::StopPrompt(current.clone()));
        program.end(current, Why::Stopped).await;
        let Tell::Say { key, text, .. } = program.hear().await else { panic!("personal retry") };
        assert!(text.contains("personal"));
        program.tell(Event::Began(Some(key.clone()))).await;
        program.end(key, Why::Done).await;
        owner.ended(thing, 2).await;
        assert_eq!(owner.ends(thing), [Why::Stopped, Why::Done]);
    }
    assert_eq!(owner.sent(item), Some(Sent::Taken));
    let (ear, line) = approved(folder.path(), &mut owner, thing, "next prompt").await;
    program.answer("fresh").await;
    assert_eq!(result(ear, line).await.unwrap(), json!({"text":"fresh"}));
}

#[tokio::test]
async fn a_late_refusal_completes_the_editor_stop_and_requeues_personal_work() {
    cancel_before_receipt(false).await;
}

#[tokio::test]
async fn a_late_acceptance_protects_the_persons_turn_and_frees_the_next_prompt() {
    cancel_before_receipt(true).await;
}

async fn personal_answer(answer: Answer, cancel: bool) {
    let folder = tempfile::tempdir().unwrap();
    let (agent, mut programs) = Puppet::new("a", Duration::ZERO);
    let _host = Here::start(folder.path(), &[&agent]);
    let mut owner = Window::open(folder.path());
    let thing = owner.thread_with(pick_of("a")).await;
    let (mut ear, line) = approved(folder.path(), &mut owner, thing, "please ask").await;
    let mut program = programs.next().await;
    let current = program.begin().await;
    let key = "question".to_owned();
    let (options, wants) = if matches!(answer, Answer::Picked(_)) {
        (vec![Choice { label: "personal words".into(), note: String::new() }], Wants::Word)
    } else {
        (vec![], Wants::Leave)
    };
    program
        .tell(Event::Ask {
            key: key.clone(),
            kind: AskKind::Choice { options, many: false, free: true },
            text: "Which one?".into(),
            why: String::new(),
            wants,
            helper: None,
        })
        .await;
    owner.until("the question", |w| w.asks(thing).iter().any(|a| a.state == AskState::Open)).await;
    let ask = owner.asks(thing)[0].id;
    owner.ok(Act::Answer { ask, answer: answer.clone() }).await;
    assert_eq!(program.hear().await, Tell::Answer { key, answer });
    if cancel {
        line.send(Out::words(&json!({})).unwrap());
        assert!(timeout(LONG_ENOUGH, ear.frame()).await.unwrap().is_err());
    }
    program.words("reply", "personal words").await;
    program.end(current, Why::Done).await;
    owner.ended(thing, 1).await;
    assert_eq!(owner.ends(thing), [Why::Done]);
    assert!(owner.words(thing).contains(&"personal words"));
    if !cancel {
        assert!(!result(ear, line).await.unwrap_err().contains("personal words"));
    }
}

#[tokio::test]
async fn a_reply_to_a_typed_answer_stays_in_nova() {
    personal_answer(Answer::Words("personal words".into()), false).await;
}

#[tokio::test]
async fn a_typed_answer_protects_the_persons_turn_from_editor_cancellation() {
    personal_answer(Answer::Words("personal words".into()), true).await;
}

#[tokio::test]
async fn a_reply_to_a_picked_answer_stays_in_nova() {
    personal_answer(Answer::Picked(vec![0]), false).await;
}

#[tokio::test]
async fn a_picked_answer_protects_the_persons_turn_from_editor_cancellation() {
    personal_answer(Answer::Picked(vec![0]), true).await;
}

async fn personal_mcp_answer(answer: Answer, cancel: bool) {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path();
    let _host = Engine::start(path);
    let mut owner = Window::open(path);
    let thing = owner.thread().await;
    let mut question = json!({"question":"Which one?"});
    if matches!(answer, Answer::Picked(_)) {
        question["answers"] = json!(["other words", "personal words"]);
    }
    let prompt = format!("tool ask {question}\nhold\nsay finished");
    let (mut ear, line) = approved(path, &mut owner, thing, &prompt).await;
    owner.until("the MCP question", |w| w.asks(thing).iter().any(|a| a.state == AskState::Open)).await;
    let ask = owner.asks(thing)[0].id;
    owner.ok(Act::Answer { ask, answer }).await;
    owner
        .until("the answer came through the tool", |w| w.words(thing).contains(&"The person answers: personal words"))
        .await;
    if cancel {
        line.send(Out::words(&json!({})).unwrap());
        assert!(timeout(LONG_ENOUGH, ear.frame()).await.unwrap().is_err());
    }
    std::fs::write(path.join("go"), []).unwrap();
    owner.ended(thing, 1).await;
    assert_eq!(owner.ends(thing), [Why::Done]);
    assert_eq!(owner.words(thing), ["The person answers: personal words", "finished"]);
    if !cancel {
        let error = result(ear, line).await.unwrap_err();
        assert!(!error.contains("personal words") && !error.contains("finished"), "{error}");
    }
    let (ear, line) = approved(path, &mut owner, thing, "say fresh").await;
    assert_eq!(result(ear, line).await.unwrap(), json!({"text":"fresh"}));
}

#[tokio::test]
async fn a_reply_to_a_held_mcp_answer_stays_in_nova() {
    personal_mcp_answer(Answer::Words("personal words".into()), false).await;
}

#[tokio::test]
async fn a_held_mcp_answer_protects_the_turn_from_editor_cancellation() {
    personal_mcp_answer(Answer::Words("personal words".into()), true).await;
}

#[tokio::test]
async fn a_reply_to_a_picked_mcp_answer_stays_in_nova() {
    personal_mcp_answer(Answer::Picked(vec![1]), false).await;
}

#[tokio::test]
async fn a_picked_mcp_answer_protects_the_turn_from_editor_cancellation() {
    personal_mcp_answer(Answer::Picked(vec![1]), true).await;
}

#[tokio::test]
async fn an_unanswered_mcp_question_outlives_its_editor_turn() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path();
    let _host = Engine::start(path);
    let mut owner = Window::open(path);
    let thing = owner.thread().await;
    let prompt = "alongside ask {\"question\":\"Which one?\"}\nhold\nsay waiting";
    let (ear, line) = approved(path, &mut owner, thing, prompt).await;
    owner.until("the open question", |w| w.asks(thing).iter().any(|a| a.state == AskState::Open)).await;
    let ask = owner.asks(thing)[0].id;
    std::fs::write(path.join("go"), []).unwrap();
    assert_eq!(result(ear, line).await.unwrap(), json!({"text":"waiting"}));
    owner
        .until("the question still waits", |w| w.ends(thing) == [Why::Done] && w.thing(thing).mark == Mark::Asks)
        .await;
    assert_eq!(owner.asks(thing)[0].state, AskState::Open);
    owner.ok(Act::Answer { ask, answer: Answer::Words("later".into()) }).await;
    owner.ended(thing, 2).await;
    assert_eq!(owner.words(thing), ["waiting", "The answer: later"]);
}

#[tokio::test]
async fn stopping_a_joined_turn_reports_cancellation_without_any_words() {
    let folder = tempfile::tempdir().unwrap();
    let (agent, mut programs) = Puppet::new("a", Duration::ZERO);
    let _host = Here::start(folder.path(), &[&agent]);
    let mut owner = Window::open(folder.path());
    let thing = owner.thread_with(pick_of("a")).await;
    let (ear, line) = approved(folder.path(), &mut owner, thing, "ask").await;
    let mut program = programs.next().await;
    let current = program.begin().await;
    program.words("part", "started").await;
    owner.until("the prompt", |w| w.words(thing).contains(&"started")).await;
    let (item, send) = desk::say_now(thing, "personal");
    owner.ok(send).await;
    let Tell::Steer { key, .. } = program.hear().await else { panic!("steering") };
    program.tell(Event::Steered { key, taken: true }).await;
    owner.until("receipt", |w| w.sent(item) == Some(Sent::Taken)).await;
    owner.ok(Act::Stop { thing }).await;
    assert_eq!(program.hear().await, Tell::Stop);
    program.end(current, Why::Stopped).await;
    owner.ended(thing, 1).await;
    assert_eq!(result(ear, line).await.unwrap(), json!({"stopReason":"cancelled"}));
}

async fn ask_in_nova(folder: &Path, owner: &mut Window, call: Value, allow: bool) -> Result<Value, String> {
    let nova = owner.nova.unwrap();
    owner.look_at(nova).await;
    let stream = Local::of(folder).unwrap().dial().await.unwrap();
    let press = async {
        owner.until("editor approval", |w| w.asks(nova).iter().any(|a| a.state == AskState::Open)).await;
        let ask = owner.asks(nova).into_iter().find(|a| a.state == AskState::Open).unwrap().id;
        owner.ok(Act::Answer { ask, answer: Answer::Picked(vec![u32::from(!allow)]) }).await;
    };
    tokio::join!(call_on(stream, call), press).0
}

#[tokio::test]
async fn an_editor_request_is_never_part_of_an_unrelated_agents_starting_context() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path();
    let (agent, mut programs) = Puppet::new("a", Duration::ZERO);
    let _host = Here::start(path, &[&agent]);
    let mut owner = Window::open(path);
    let thing = owner.thread_with(pick_of("a")).await;
    let nova = owner.nova.unwrap();
    let request = json!({"prompt":{"sessionId":thing,"text":"declined-phrase"}});
    assert!(ask_in_nova(path, &mut owner, request, false).await.is_err());
    let request = json!({"inbox":{"words":"approved-phrase"}});
    assert!(ask_in_nova(path, &mut owner, request, true).await.is_ok());
    let (mut ear, line, send) = nova_link::open(Local::of(path).unwrap().dial().await.unwrap());
    tokio::spawn(send);
    line.send(Out::words(&json!({"editor":{"inbox":{"words":"pending-phrase"}}})).unwrap());
    owner.until("open consent", |w| w.asks(nova).iter().any(|a| a.state == AskState::Open)).await;
    owner.say_to(nova, "unrelated question", "a").await;
    let mut program = programs.next().await;
    assert!(program.resume.is_none());
    for phrase in ["declined-phrase", "approved-phrase", "pending-phrase"] {
        assert!(!program.about.contains(phrase), "editor request in the agent's history: {phrase}");
    }
    program.answer("unrelated answer").await;
    line.send(Out::words(&json!({})).unwrap());
    assert!(timeout(LONG_ENOUGH, ear.frame()).await.unwrap().is_err());
    owner.ended(nova, 1).await;
}

async fn starting(agent: &Puppet) {
    timeout(LONG_ENOUGH, async {
        while agent.starts.load(std::sync::atomic::Ordering::SeqCst) == 0 {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("the agent is starting");
}

#[tokio::test]
async fn dismissing_an_editor_question_preserves_stop_during_personal_startup() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path();
    let (agent, mut programs) = Puppet::new("a", Duration::ZERO);
    agent.slow.store(60_000, std::sync::atomic::Ordering::SeqCst);
    let _host = Here::with(path, &[&agent], Default::default());
    let mut owner = Window::open(path);
    owner.until("welcome", |w| w.nova.is_some()).await;
    let main = owner.nova.unwrap();
    owner.look_at(main).await;
    let item = owner.say_to(main, "personal message", "a").await;
    starting(&agent).await;
    assert!(ask_in_nova(path, &mut owner, json!({"sessions":{}}), false).await.is_err());
    owner.until("the editor question is closed", |w| w.asks(main).iter().any(|a| a.state != AskState::Open)).await;
    assert_eq!(owner.sent(item), Some(Sent::Waiting));
    assert!(owner.busy(main), "the person's agent is still starting");
    owner.ok(Act::Stop { thing: main }).await;
    owner.until("the message stopped", |w| w.sent(item) == Some(Sent::NotSent)).await;
    assert!(programs.none());
}

#[tokio::test]
async fn withdrawing_during_startup_immediately_starts_the_persons_other_agent() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path();
    let (slow, mut stalled) = Puppet::new("slow", Duration::ZERO);
    slow.slow.store(60_000, std::sync::atomic::Ordering::SeqCst);
    let (fast, mut programs) = Puppet::new("fast", Duration::ZERO);
    let _host = Here::with(path, &[&slow, &fast], Default::default());
    let mut owner = Window::open(path);
    let thing = owner.thread_with(pick_of("slow")).await;
    let (mut ear, line) = approved(path, &mut owner, thing, "abandoned").await;
    starting(&slow).await;
    let next = owner.say_to(thing, "personal", "fast").await;
    owner.until("the second message", |w| w.sent(next) == Some(Sent::Waiting)).await;
    // Let the initial Look reach the worker while the first message still owns startup.
    owner.wait(50).await;
    line.send(Out::words(&json!({})).unwrap());
    let mut fast = timeout(Duration::from_secs(5), programs.next()).await.expect("release the stalled startup");
    let Tell::Say { key, text, .. } = fast.hear().await else { panic!("personal message") };
    assert!(text.contains("personal") && !text.contains("abandoned"));
    fast.tell(Event::Began(Some(key.clone()))).await;
    fast.end(key, Why::Done).await;
    owner.ended(thing, 1).await;
    assert_eq!(owner.sent(next), Some(Sent::Taken));
    assert!(stalled.none());
    assert!(timeout(LONG_ENOUGH, ear.frame()).await.unwrap().is_err());
}

fn block_withdrawal(path: &Path) -> rusqlite::Connection {
    let database = rusqlite::Connection::open(path.join("nova.db")).unwrap();
    database
        .execute_batch(
            "CREATE TRIGGER block_withdrawal BEFORE DELETE ON kept
             WHEN OLD.kind = 'editor-prompt' BEGIN SELECT RAISE(ABORT, 'disk full'); END;",
        )
        .unwrap();
    database
}

#[tokio::test]
async fn retrying_a_stopped_prompt_belongs_to_the_person_even_when_cleanup_rolls_back() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path();
    let _host = Engine::start(path);
    let mut owner = Window::open(path);
    let thing = owner.thread_with(desk::pick("slow")).await;
    let (ear, line) = approved(path, &mut owner, thing, "say personal-retry").await;
    owner.until("the waiting prompt", |w| w.all(thing).any(|i| w.sent_of(i) == Some(Sent::Waiting))).await;
    let item = owner.all(thing).find(|it| owner.sent_of(it) == Some(Sent::Waiting)).unwrap().id;
    let database = block_withdrawal(path);
    owner.ok(Act::Stop { thing }).await;
    assert_eq!(result(ear, line).await.unwrap(), json!({"stopReason":"cancelled"}));
    owner.until("the person's stop", |w| w.sent(item) == Some(Sent::NotSent)).await;
    let queued = "SELECT count(*) FROM kept WHERE kind = 'editor-prompt'";
    assert_eq!(database.query_row(queued, [], |r| r.get::<_, i64>(0)).unwrap(), 1);
    owner.ok(Act::SendAgain { item }).await;
    owner.until("the manual retry waits for its program", |w| w.sent(item) == Some(Sent::Waiting)).await;
    std::fs::write(path.join("go"), []).unwrap();
    owner
        .until("the manual retry finishes", |w| {
            !w.busy(thing) && matches!(w.sent(item), Some(Sent::Taken | Sent::NotSent))
        })
        .await;
    assert_eq!(desk::times_told(path, "say personal-retry"), 1);
    assert_eq!(owner.sent(item), Some(Sent::Taken));
    owner.until("the personal reply", |w| w.words(thing).contains(&"personal-retry")).await;
    database.execute_batch("DROP TRIGGER block_withdrawal").unwrap();
}

async fn failed_withdrawal(ready: bool) {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path();
    let _host = Engine::start(path);
    let mut owner = Window::open(path);
    let thing = owner.thread_with(desk::pick("slow")).await;
    let (mut ear, line) = approved(path, &mut owner, thing, "say abandoned").await;
    owner.until("the waiting prompt", |w| w.all(thing).any(|i| w.sent_of(i) == Some(Sent::Waiting))).await;
    let first = owner.all(thing).find(|it| owner.sent_of(it) == Some(Sent::Waiting)).unwrap().id;
    owner.until("the busy row", |w| w.busy(thing)).await;
    let database = block_withdrawal(path);
    line.send(Out::words(&json!({})).unwrap());
    assert!(timeout(LONG_ENOUGH, ear.frame()).await.unwrap().is_err());
    let queued = "SELECT count(*) FROM kept WHERE kind = 'editor-prompt'";
    assert_eq!(database.query_row(queued, [], |r| r.get::<_, i64>(0)).unwrap(), 1, "the write rolled back");
    database.execute_batch("DROP TRIGGER block_withdrawal").unwrap();
    if ready {
        std::fs::write(path.join("go"), []).unwrap();
    }
    timeout(Duration::from_secs(5), owner.until("the queue was revisited", |w| !w.busy(thing)))
        .await
        .expect("withdraw even when the agent never starts");
    owner.until("the item caught up with the row", |w| w.sent(first) != Some(Sent::Waiting)).await;
    assert_eq!(desk::times_told(path, "say abandoned"), 0);
    assert_eq!(owner.sent(first), Some(Sent::TakenBack));
    assert_eq!(database.query_row(queued, [], |r| r.get::<_, i64>(0)).unwrap(), 0);
    std::fs::write(path.join("go"), []).unwrap();
    let (ear, line) = approved(path, &mut owner, thing, "say fresh").await;
    assert_eq!(result(ear, line).await.unwrap(), json!({"text":"fresh"}));
}

#[tokio::test]
async fn a_failed_withdrawal_write_cannot_revive_an_abandoned_editor_prompt() {
    failed_withdrawal(true).await;
}

#[tokio::test]
async fn a_failed_withdrawal_is_retried_even_when_the_agent_never_starts() {
    failed_withdrawal(false).await;
}

async fn replay(path: &Path, owner: &mut Window, thing: ThingId) -> Result<Value, String> {
    ask_in_nova(path, owner, json!({"read_session":{"sessionId":thing}}), true).await
}

#[tokio::test]
async fn replay_follows_turns_and_the_receipt_of_a_delayed_steer() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path();
    let (agent, mut programs) = Puppet::new("a", Duration::ZERO);
    let _host = Here::start(path, &[&agent]);
    let mut owner = Window::open(path);
    let thing = owner.thread_with(pick_of("a")).await;
    owner.say(thing, "first").await;
    let mut program = programs.next().await;
    let first = program.begin().await;
    owner.say(thing, "second").await;
    program.words("one", "first reply").await;
    owner.until("the first reply", |w| w.words(thing).contains(&"first reply")).await;
    let (item, send) = desk::say_now(thing, "steer");
    owner.ok(send).await;
    let Tell::Steer { key, .. } = program.hear().await else { panic!("steering") };
    program.words("two", "before receipt").await;
    owner.until("words before the receipt", |w| w.words(thing).contains(&"before receipt")).await;
    program.tell(Event::Steered { key, taken: true }).await;
    owner.until("the receipt", |w| w.sent(item) == Some(Sent::Taken)).await;
    program.words("three", "steer reply").await;
    program.end(first, Why::Done).await;
    program.answer("second reply").await;
    owner.ended(thing, 2).await;
    let history = replay(path, &mut owner, thing).await.unwrap();
    assert_eq!(
        history["messages"],
        json!([
            {"role":"user","text":"first"},
            {"role":"agent","text":"first reply"},
            {"role":"agent","text":"before receipt"},
            {"role":"user","text":"steer"},
            {"role":"agent","text":"steer reply"},
            {"role":"user","text":"second"},
            {"role":"agent","text":"second reply"}
        ])
    );
}

#[tokio::test]
async fn replay_omits_a_message_the_agent_was_told_to_leave_out() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path();
    let (agent, mut programs) = Puppet::new("a", Duration::ZERO);
    let _host = Here::start(path, &[&agent]);
    let mut owner = Window::open(path);
    let thing = owner.thread_with(pick_of("a")).await;
    owner.say(thing, "first").await;
    let mut program = programs.next().await;
    let first = program.begin().await;
    program.words("one", "answer").await;
    owner.until("the answer", |w| w.words(thing).contains(&"answer")).await;
    let (item, send) = desk::say_now(thing, "discarded");
    owner.ok(send).await;
    let Tell::Steer { key, .. } = program.hear().await else { panic!("steering") };
    owner.until("the handoff", |w| w.sent(item) == Some(Sent::Starting)).await;
    owner.ok(Act::TakeBack { item }).await;
    assert_eq!(program.hear().await, Tell::TakeBack { key: key.clone() });
    program.tell(Event::LeftOut(key)).await;
    owner
        .until("left out", |w| w.all(thing).any(|i| i.id == item && matches!(&i.body, Body::Said(s) if s.left_out)))
        .await;
    program.end(first, Why::Done).await;
    owner.ended(thing, 1).await;
    assert_eq!(owner.sent(item), Some(Sent::Taken));
    let history = replay(path, &mut owner, thing).await.unwrap();
    assert_eq!(history["messages"], json!([{"role":"user","text":"first"},{"role":"agent","text":"answer"}]));
}

#[tokio::test]
async fn a_reply_cut_off_by_restart_cannot_replay_as_complete() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path();
    let mut engine = Engine::start(path);
    let mut owner = Window::open(path);
    let thing = owner.thread_with(desk::pick("fine")).await;
    owner.say(thing, "say unfinished\nhold").await;
    owner.until("the partial answer", |w| w.words(thing).contains(&"unfinished")).await;
    engine.kill();
    drop(owner);
    engine.start_again();
    let mut back = Window::open(path);
    // The thread's items can arrive before the initial list that ended() reads.
    back.until("the restored session", |w| w.things.contains_key(&thing)).await;
    back.look_at(thing).await;
    back.ended(thing, 1).await;
    assert_eq!(back.ends(thing), [Why::CutOff]);
    assert!(back.words(thing).contains(&"unfinished"));
    let failure = replay(path, &mut back, thing).await.unwrap_err();
    assert!(failure.contains("interrupted") && !failure.contains("unfinished"), "{failure}");
}

#[tokio::test]
async fn replay_counts_a_retried_message_at_its_new_turn_even_beyond_the_page() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path();
    let (agent, mut programs) = Puppet::new("a", Duration::ZERO);
    let _host = Here::start(path, &[&agent]);
    let mut owner = Window::open(path);
    let thing = owner.thread_with(pick_of("a")).await;
    owner.say(thing, "first").await;
    let mut program = programs.next().await;
    let first = program.begin().await;
    let (retry, send) = desk::say_now(thing, "retry");
    owner.ok(send).await;
    assert!(matches!(program.hear().await, Tell::Steer { .. }));
    owner.ok(Act::Stop { thing }).await;
    assert_eq!(program.hear().await, Tell::Stop);
    program.end(first, Why::Stopped).await;
    owner.ended(thing, 1).await;
    assert_eq!(owner.sent(retry), Some(Sent::Unsure));
    owner.say(thing, "middle").await;
    let middle = program.begin().await;
    for n in 0..105 {
        program.words(&format!("part-{n}"), &format!("words-{n}")).await;
    }
    program.end(middle, Why::Done).await;
    owner.ended(thing, 2).await;
    assert_eq!(owner.words(thing).len(), 105);
    owner.ok(Act::SendAgain { item: retry }).await;
    program.answer("retry reply").await;
    owner.ended(thing, 3).await;
    let history = replay(path, &mut owner, thing).await.unwrap();
    let messages = history["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 100);
    assert_eq!(messages[98], json!({"role":"user","text":"retry"}));
    assert_eq!(messages[99], json!({"role":"agent","text":"retry reply"}));
    assert_eq!(messages[0], json!({"role":"agent","text":"words-7"}));
}

#[tokio::test]
async fn the_main_agent_cannot_read_editor_questions_back_with_its_thread_tool() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path();
    let (agent, mut programs) = Puppet::new("a", Duration::ZERO);
    let _host = Here::tools(path, &[&agent]);
    let mut owner = Window::open(path);
    let thing = owner.thread_with(pick_of("a")).await;
    let nova = owner.nova.unwrap();
    let request = json!({"prompt":{"sessionId":thing,"text":"withheld-phrase"}});
    assert!(ask_in_nova(path, &mut owner, request, false).await.is_err());
    owner.say_to(nova, "ordinary question", "a").await;
    let mut program = programs.next().await;
    let turn = program.begin().await;
    program.words("one", "ordinary answer").await;
    owner.until("the main agent", |w| w.words(nova).contains(&"ordinary answer")).await;
    let (mut ear, line, send) = nova_link::open(Local::of(path).unwrap().dial().await.unwrap());
    tokio::spawn(send);
    line.send(Out::words(&json!({"editor":{"inbox":{"words":"pending-search"}}})).unwrap());
    owner
        .until("the pending request and its status", |w| {
            w.thing(nova).mark == Mark::Asks
                && w.asks(nova).iter().any(|a| a.state == AskState::Open && a.text.contains("pending-search"))
        })
        .await;
    let status = owner.thing(nova).line.clone();
    let want = Want::Read { what: tools::short(nova.0), from: None };
    let call = Use { proof: program.proof.clone(), id: uuid::Uuid::now_v7(), want };
    let before = owner.got.len();
    owner.send(Up::Get { id: 1, get: Get::Use(call) });
    owner.until("thread history", |w| w.got.len() > before || !w.no.is_empty()).await;
    let Some(Got::Used { text, .. }) = owner.got.get(before) else { panic!("{:?}", owner.no) };
    assert!(text.contains("ordinary question") && text.contains("ordinary answer"), "{text}");
    assert!(!text.contains("withheld-phrase"), "{text}");
    assert!(!text.contains("pending-search") && !status.contains("pending-search"), "{status} {text}");
    line.send(Out::words(&json!({})).unwrap());
    assert!(timeout(LONG_ENOUGH, ear.frame()).await.unwrap().is_err());
    program.end(turn, Why::Done).await;
    owner.ended(nova, 1).await;
}

#[tokio::test]
async fn a_failed_withdrawal_of_a_permission_question_is_retried_after_disconnect() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path();
    let _host = Engine::start(path);
    let mut owner = Window::open(path);
    owner.until("welcome", |w| w.nova.is_some()).await;
    let main = owner.nova.unwrap();
    owner.look_at(main).await;
    let (mut ear, line, send) = nova_link::open(Local::of(path).unwrap().dial().await.unwrap());
    tokio::spawn(send);
    line.send(Out::words(&json!({"editor":{"sessions":{}}})).unwrap());
    owner.until("the question", |w| w.asks(main).iter().any(|a| a.state == AskState::Open)).await;
    let ask = owner.asks(main).into_iter().find(|a| a.state == AskState::Open).unwrap().id;
    let db = rusqlite::Connection::open(path.join("nova.db")).unwrap();
    db.execute_batch(
        "CREATE TRIGGER block_close BEFORE DELETE ON kept
         WHEN OLD.kind = 'editor-ask' BEGIN SELECT RAISE(ABORT, 'disk full'); END;",
    )
    .unwrap();
    line.send(Out::words(&json!({})).unwrap());
    assert!(timeout(LONG_ENOUGH, ear.frame()).await.unwrap().is_err());
    let pending = "SELECT count(*) FROM kept WHERE kind = 'editor-ask'";
    assert_eq!(db.query_row(pending, [], |r| r.get::<_, i64>(0)).unwrap(), 1);
    db.execute_batch("DROP TRIGGER block_close").unwrap();
    owner
        .until("the abandoned question closes", |w| {
            w.asks(main).iter().any(|a| a.id == ask && a.state == AskState::Over) && !w.busy(main)
        })
        .await;
    assert_eq!(db.query_row(pending, [], |r| r.get::<_, i64>(0)).unwrap(), 0);
    assert_eq!(owner.no(Act::Answer { ask, answer: Answer::Picked(vec![0]) }).await, NoCode::Late);
    assert!(ask_in_nova(path, &mut owner, json!({"sessions":{}}), true).await.is_ok());
}

#[tokio::test]
async fn replay_includes_a_steer_received_while_the_oldest_paragraph_was_streaming() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path();
    let (agent, mut programs) = Puppet::new("a", Duration::ZERO);
    let _host = Here::start(path, &[&agent]);
    let mut owner = Window::open(path);
    let thing = owner.thread_with(pick_of("a")).await;
    owner.say(thing, "first").await;
    let mut program = programs.next().await;
    let run = program.begin().await;
    program.words("first", "one").await;
    owner.until("the first answer", |w| w.words(thing).contains(&"one")).await;
    let (item, send) = desk::say_now(thing, "steer");
    owner.ok(send).await;
    let Tell::Steer { key, .. } = program.hear().await else { panic!("steering") };
    program.words("opening", "before receipt").await;
    owner.until("words before receipt", |w| w.words(thing).contains(&"before receipt")).await;
    program.tell(Event::Steered { key, taken: true }).await;
    owner.until("the receipt", |w| w.sent(item) == Some(Sent::Taken)).await;
    for n in 0..99 {
        program.words(&format!("part-{n}"), &format!("reply-{n}")).await;
    }
    program.end(run, Why::Done).await;
    owner.ended(thing, 1).await;
    let history = replay(path, &mut owner, thing).await.unwrap();
    let messages = history["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 100);
    assert_eq!(messages[0], json!({"role":"user","text":"steer"}));
    assert_eq!(messages[1], json!({"role":"agent","text":"reply-0"}));
    assert_eq!(messages[99], json!({"role":"agent","text":"reply-98"}));
}

#[tokio::test]
async fn a_late_receipt_does_not_bring_an_older_prompt_back_into_replay() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path();
    let (agent, mut programs) = Puppet::new("a", Duration::ZERO);
    let _host = Here::start(path, &[&agent]);
    let mut owner = Window::open(path);
    let thing = owner.thread_with(pick_of("a")).await;
    owner.say(thing, "earlier").await;
    let mut program = programs.next().await;
    let first = program.begin().await;
    let next = owner.say(thing, "later").await;
    let (item, send) = desk::say_now(thing, "steer");
    owner.ok(send).await;
    let Tell::Steer { key, .. } = program.hear().await else { panic!("steering") };
    program.end(first, Why::Done).await;
    let second = program.begin().await;
    // The second turn is running, so an idle thread cannot be our barrier here.
    owner.until("the next turn started", |w| w.sent(next) == Some(Sent::Taken) && w.ends(thing) == [Why::Done]).await;
    assert_eq!(owner.sent(item), Some(Sent::Unsure));
    for n in 0..105 {
        program.words(&format!("part-{n}"), &format!("reply-{n}")).await;
    }
    owner.until("all the words before the receipt", |w| w.words(thing).contains(&"reply-104")).await;
    program.tell(Event::Steered { key, taken: true }).await;
    owner.until("the late receipt", |w| w.sent(item) == Some(Sent::Taken)).await;
    program.end(second, Why::Done).await;
    owner.ended(thing, 2).await;
    assert_eq!(owner.ends(thing), [Why::Done, Why::Done]);
    let history = replay(path, &mut owner, thing).await.unwrap();
    let messages = history["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 100);
    for (n, message) in messages[..99].iter().enumerate() {
        assert_eq!(*message, json!({"role":"agent","text":format!("reply-{}", n+6)}));
    }
    assert_eq!(messages[99], json!({"role":"user","text":"steer"}));
}
