//! Helpers within an agent's program, and commands that run on behind its turn: each is there with its state, from its
//! first sign to its end, whatever becomes of the thread, the program and the host.
#![allow(clippy::unwrap_used)]

use crate::desk;

use desk::{puppet::*, *};
use nova_agents::{Event, Tell};
use nova_model::*;
use std::time::Duration;

const NONE: Duration = Duration::ZERO;

fn runs(tool: Tool, target: &str) -> Call {
    Call { tool, target: target.into(), state: CallState::Running, ..Call::default() }
}

fn done(call: &Call, out: &str) -> Call {
    Call { state: CallState::Done, out: out.into(), ..call.clone() }
}

async fn call(p: &Program, part: &str, call: &Call) {
    p.tell(Event::Call { part: part.into(), call: call.clone() }).await;
}

async fn helper(p: &Program, part: &str, event: Event) {
    p.tell(Event::Helper { part: part.into(), event: Box::new(event) }).await;
}

fn calls(w: &Window, thing: ThingId) -> Vec<Call> {
    w.all(thing).filter_map(|i| if let Body::Call(call) = &i.body { Some(call.clone()) } else { None }).collect()
}

async fn helper_of(w: &mut Window, thing: ThingId) -> ThingId {
    let its = move |w: &Window| w.things.values().find(|it| it.from == Some(thing)).map(|it| it.id);
    w.until("a helper", |w| its(w).is_some()).await;
    let it = its(w).unwrap();
    w.look_at(it).await;
    it
}

/// A thread that has asked a helper, which has said its first words and runs a command. Gives the helper's session.
async fn asked(w: &mut Window, p: &Program, thing: ThingId) -> ThingId {
    call(p, "h", &runs(Tool::Agent, "Count the files")).await;
    helper(p, "h", Event::Began(Some("Count all files here.".into()))).await;
    helper(p, "h", Event::Ready { resume: None, model: Some("small".into()) }).await;
    helper(p, "h", Event::Words { part: "1".into(), more: "I count.".into() }).await;
    helper(p, "h", Event::Call { part: "r".into(), call: runs(Tool::Run, "ls") }).await;
    let it = helper_of(w, thing).await;
    w.until("its command", |w| calls(w, it).len() == 1).await;
    it
}

#[tokio::test]
async fn a_helper_is_a_session_to_look_into_until_the_call_that_asked_it_ends() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "count").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    let it = asked(&mut w, &p, thing).await;
    let row = w.thing(it);
    assert_eq!((&*row.name, row.inside, row.settled), ("Count the files", true, false));
    assert_eq!((&*row.line, &row.mark), ("Running ls", &Mark::Working { work: Work::Run }));
    assert_eq!(calls(&w, thing)[0].helper, Some(it), "the call leads to it");
    let said = w.all(it).next().unwrap();
    assert!(matches!(&said.body, Body::Said(s) if s.text == "Count all files here." && s.by == Who::Agent(thing)));
    // Its program gives no way to write to it, and so nobody can.
    assert_eq!(w.no(say(it, "faster").1).await, NoCode::Invalid);
    helper(&p, "h", Event::Call { part: "r".into(), call: done(&runs(Tool::Run, "ls"), "a b c") }).await;
    // A helper may ask one of its own, which ends with it at the latest.
    helper(&p, "h", Event::Call { part: "n".into(), call: runs(Tool::Agent, "Count one folder") }).await;
    helper(&p, "n", Event::Words { part: "1".into(), more: "I look.".into() }).await;
    let below = helper_of(&mut w, it).await;
    assert_eq!((&*w.thing(below).name, w.words(below)), ("Count one folder", vec!["I look."]));
    call(&p, "h", &done(&runs(Tool::Agent, "Count the files"), "Three.")).await;
    w.ended(it, 1).await;
    assert_eq!(w.ends(it), [Why::Done]);
    w.assert_closed(it);
    let row = w.thing(it);
    assert_eq!((&*row.line, &row.mark, row.settled), ("Three.", &Mark::Seen, true));
    let model = |i: &Item| if let Body::Ended(ended) = &i.body { ended.model.clone() } else { None };
    assert_eq!(w.all(it).find_map(model).as_deref(), Some("small"));
    // Its program only hands over what came of it, and its own page says that too.
    assert_eq!((calls(&w, it)[0].state, w.words(it)), (CallState::Done, vec!["I count.", "Three."]));
    w.ended(below, 1).await;
    assert_eq!((w.ends(below), calls(&w, it)[1].state), (vec![Why::CutOff], CallState::CutOff));
    p.end(key, Why::Done).await;
    w.ended(thing, 1).await;
    // With the thread goes what its helpers said.
    w.ok(Act::Delete { id: thing }).await;
    w.until("all gone", |w| [thing, it, below].iter().all(|id| w.gone.contains(id))).await;
}

/// It asks through its session, where the answer goes. The question says who wants to know.
#[tokio::test]
async fn a_question_of_a_helper_stands_in_its_session_with_who_asks() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "count").await;
    let mut p = programs.next().await;
    let _key = p.begin().await;
    let it = asked(&mut w, &p, thing).await;
    // One that its program names and that nobody knows here is nobody's.
    w.ok(Act::Rights(Rights::Asks)).await;
    for (part, who) in [(Some("h"), Some(it)), (None, None), (Some("nobody"), None)] {
        let kind = AskKind::Permission { tool: Tool::Run, target: "rm a".into(), always: false };
        let (key, helper) = (format!("{part:?}"), part.map(Into::into));
        let ask = Event::Ask {
            key,
            kind,
            text: "May I?".into(),
            why: String::new(),
            wants: Wants::Leave,
            helper,
            site: None,
        };
        p.tell(ask).await;
        w.until("it asks", |w| w.asks(thing).iter().any(|it| it.state == AskState::Open)).await;
        let ask = w.asks(thing).into_iter().find(|it| it.state == AskState::Open).unwrap();
        assert_eq!((ask.helper, w.asks(it).len()), (who, 0));
        assert!(matches!(w.thing(it).mark, Mark::Working { .. }), "its own row stays as it is");
        w.ok(Act::Answer { ask: ask.id, answer: Answer::Allow }).await;
        assert!(matches!(p.hear().await, Tell::Answer { answer: Answer::Allow, .. }));
    }
}

/// The program gives the result in the closing call. Sometimes the helper already said it.
#[tokio::test]
async fn a_helper_keeps_its_final_answer_once_after_progress_and_reconnection() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "count").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    let count = runs(Tool::Agent, "Count the files");
    let mut ids = vec![];
    for (part, said) in [("a", "Counting."), ("b", "Three.")] {
        call(&p, part, &count).await;
        helper(&p, part, Event::Words { part: "1".into(), more: said.into() }).await;
        w.until("the helper has spoken", |w| {
            calls(w, thing).len() == ids.len() + 1 && calls(w, thing).last().unwrap().helper.is_some()
        })
        .await;
        ids.push(calls(&w, thing).last().unwrap().helper.unwrap());
    }
    drop(w);
    for part in ["b", "a"] {
        call(&p, part, &done(&count, "Three.")).await;
    }
    p.end(key, Why::Done).await;
    let mut w = Window::open(folder.path());
    w.look_at(thing).await;
    w.ended(thing, 1).await;
    for id in &ids {
        w.look_at(*id).await;
        w.ended(*id, 1).await;
        w.assert_closed(*id);
    }
    assert_eq!(w.words(ids[1]), ["Three."]);
    assert_eq!(w.words(ids[0]), ["Counting.", "Three."]);
}

/// The parent stops while one of its own helpers is still sending updates. A late step cannot start another turn.
#[tokio::test]
async fn a_stopped_helper_does_not_leave_its_child_running_after_a_late_step() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "count").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    let parent = asked(&mut w, &p, thing).await;
    helper(&p, "h", Event::Call { part: "n".into(), call: runs(Tool::Agent, "One folder") }).await;
    helper(&p, "n", Event::Words { part: "one".into(), more: "Found two.".into() }).await;
    let child = helper_of(&mut w, parent).await;
    let id = w.all(thing).find(|it| matches!(it.body, Body::Call(_))).unwrap().id;
    let stop = Act::StopCall { thing, call: id };
    let request = ActId::new();
    assert_eq!(w.act_as(request, stop.clone()).await, Outcome::Ok);
    assert_eq!(p.hear().await, Tell::StopCall("h".into()));
    drop(w);
    let mut w = Window::open(folder.path());
    assert_eq!(w.act_as(request, stop).await, Outcome::Ok);
    call(&p, "h", &Call { state: CallState::CutOff, ..runs(Tool::Agent, "Count the files") }).await;
    helper(&p, "n", Event::Call { part: "late".into(), call: runs(Tool::Run, "ls") }).await;
    helper(&p, "n", Event::Words { part: "two".into(), more: "Late.".into() }).await;
    p.end(key, Why::Done).await;
    w.look_at(thing).await;
    w.ended(thing, 1).await;
    w.look_at(parent).await;
    w.ended(parent, 1).await;
    w.look_at(child).await;
    w.until("the nested answer", |w| !w.ends(child).is_empty()).await;
    assert_eq!(w.ends(parent), [Why::Stopped]);
    assert!(!w.busy(child), "the child woke after its end: {:?}", w.thing(child).mark);
    assert_eq!(w.words(child), ["Found two."]);
    assert_eq!(w.ends(child).len(), 1);
    for id in [thing, parent, child] {
        w.assert_closed(id);
    }
    w.say(thing, "continue").await;
    p.answer("Still here.").await;
    w.ended(thing, 2).await;
    assert_eq!(w.words(thing), ["Still here."]);
}

/// Both windows press Stop before the program acknowledges the first request. A different helper can still be stopped.
#[tokio::test]
async fn two_windows_stop_each_helper_once_in_front_and_behind() {
    for behind in [false, true] {
        let folder = tempfile::tempdir().unwrap();
        let (a, mut programs) = Puppet::new("a", NONE);
        let _host = Here::start(folder.path(), &[&a]);
        let (mut w, mut other) = (Window::open(folder.path()), Window::open(folder.path()));
        let thing = w.thread_with(pick_of("a")).await;
        w.say(thing, "count").await;
        let mut p = programs.next().await;
        let key = p.begin().await;
        let count = Call { behind, ..runs(Tool::Agent, "Count the files") };
        for part in ["left", "right"] {
            call(&p, part, &count).await;
            helper(&p, part, Event::Began(Some("Count here.".into()))).await;
        }
        if behind {
            p.end(key.clone(), Why::Done).await;
            w.ended(thing, 1).await;
        }
        w.until("both helpers", |w| calls(w, thing).iter().filter(|c| c.helper.is_some()).count() == 2).await;
        let stop = |i| Act::StopCall {
            thing,
            call: w.all(thing).filter(|it| matches!(it.body, Body::Call(_))).nth(i).unwrap().id,
        };
        let (left, right) = (stop(0), stop(1));
        w.ok(left.clone()).await;
        assert_eq!(p.hear().await, Tell::StopCall("left".into()));
        other.ok(left).await;
        other.ok(right).await;
        assert_eq!(p.hear().await, Tell::StopCall("right".into()), "behind = {behind}");
        for part in ["right", "left"] {
            call(&p, part, &Call { state: CallState::CutOff, ..count.clone() }).await;
        }
        if !behind {
            p.end(key, Why::Done).await;
        }
        w.until("both stopped", |w| calls(w, thing).iter().all(|it| it.result == STOPPED)).await;
        w.assert_closed(thing);
        w.say(thing, "continue").await;
        p.answer("Both stopped.").await;
        w.ended(thing, 2).await;
    }
}

/// Two programs use the same names. A late start in one and a repeated result in the other cannot change who did what.
#[tokio::test]
async fn a_repeated_result_keeps_the_right_helper_in_each_session() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut first) = Puppet::new("a", NONE);
    let (b, mut second) = Puppet::new("b", NONE);
    let _host = Here::start(folder.path(), &[&a, &b]);
    let mut w = Window::open(folder.path());
    let (one, two) = (w.thread_with(pick_of("a")).await, w.thread_with(pick_of("b")).await);
    w.say(one, "count").await;
    w.say(two, "count").await;
    let (mut p, mut q) = (first.next().await, second.next().await);
    let (x, y) = (p.begin().await, q.begin().await);
    let (left, right) = (asked(&mut w, &p, one).await, asked(&mut w, &q, two).await);
    let count = runs(Tool::Agent, "Count the files");
    helper(&p, "h", Event::Call { part: "n".into(), call: runs(Tool::Agent, "One folder") }).await;
    call(&p, "h", &Call { state: CallState::Failed, out: "Offline".into(), ..count.clone() }).await;
    helper(&p, "n", Event::Began(Some("Too late".into()))).await;
    p.end(x, Why::Done).await;
    w.ended(one, 1).await;
    w.ended(left, 1).await;
    assert_eq!(w.ends(left), [Why::Failed("Offline".into())]);
    assert!(!w.things.values().any(|it| it.from == Some(left)));
    assert!(w.busy(right));
    let msg = "1234".repeat(1200);
    helper(&q, "h", Event::Words { part: "2".into(), more: msg.clone() }).await;
    for _ in 0..2 {
        call(&q, "h", &done(&count, &format!("{}\n…", &msg[..4096]))).await;
    }
    q.end(y, Why::Done).await;
    w.ended(two, 1).await;
    w.ended(right, 1).await;
    assert_eq!(w.words(right), ["I count.", &msg]);
    assert_eq!(w.ends(right), [Why::Done]);
    for (thread, helper) in [(one, left), (two, right)] {
        w.assert_closed(thread);
        w.assert_closed(helper);
        assert_eq!(calls(&w, thread)[0].helper, Some(helper));
    }
}

/// Words that a helper was to hear while its session stood still: they wait, and when it is done first the session hears that.
#[tokio::test]
async fn words_for_a_helper_that_is_done_meanwhile_say_so() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "count").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    let it = asked(&mut w, &p, thing).await;
    let item = w.say(thing, &nova_model::for_helpers(&["Count the files"], true, "leave out the tea")).await;
    w.wait(100).await;
    assert_eq!(w.sent(item), Some(Sent::Waiting));
    call(&p, "h", &done(&runs(Tool::Agent, "Count the files"), "Three.")).await;
    w.ended(it, 1).await;
    p.end(key, Why::Done).await;
    p.begin().await;
    let text = |i: &Item| if let Body::Said(said) = &i.body { Some(said.text.clone()) } else { None };
    let about = "About your helper \"Count the files\", which is done: leave out the tea";
    w.until("it says that it is done", |w| {
        w.all(thing).filter(|i| i.id == item).find_map(text).as_deref() == Some(about)
    })
    .await;
}

<<<<<<< the-base
/// Where its program lets the person speak to one helper, their words go there at once, though the session stands still, and stand
/// in the helper's talk as theirs. What it does not take the session hears, as with every other program.
#[tokio::test]
async fn a_helper_hears_the_person_itself_where_its_program_can() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("tells", NONE);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("tells")).await;
    w.say_to(thing, "count", "tells").await;
    let mut p = programs.next().await;
    let _key = p.begin().await;
    let it = asked(&mut w, &p, thing).await;
    let told = |text: &str, all: &[ThingId]| {
        let (id, mut act) = say(thing, &nova_model::for_helpers(&["Count the files"], true, text));
        if let Act::Say { files, how, pick, .. } = &mut act {
            *files = all.iter().map(|it| format!("{}{it}", nova_model::tools::HELPER)).collect();
            (*how, *pick) = (How::Now, Some(pick_of("tells")));
        }
        (id, act)
    };
    let (item, act) = told("leave out the tea", &[it]);
    w.ok(act).await;
    let Tell::ToHelper { key, part, text } = p.hear().await else { panic!("it goes to the helper") };
    assert_eq!((&*part, &*text), ("h", "leave out the tea"));
    p.tell(Event::Steered { key, taken: true }).await;
    helper(&p, "h", Event::Heard(text)).await;
    w.until("it is there", |w| w.sent(item) == Some(Sent::Taken)).await;
    let own = |i: &Item| matches!(&i.body, Body::Said(s) if s.by == Who::Me && s.text == "leave out the tea");
    w.until("it stands in its talk", |w| w.all(it).any(own)).await;

    // A command, and words for two, are for the session to pass on.
    for (text, all) in [("/clear", vec![it]), ("be quick", vec![it, ThingId::new()])] {
        w.ok(told(text, &all).1).await;
        let Tell::Steer { key, text: heard, .. } = p.hear().await else { panic!("{text} goes to the session") };
        assert!(heard.contains("Pass this on") && heard.contains(text), "{heard}");
        p.tell(Event::Steered { key, taken: true }).await;
    }
}

/// Words for a helper keep their place, too: behind a message that somebody changes they wait until that is done.
#[tokio::test]
async fn words_for_a_helper_wait_behind_one_that_is_being_changed() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("tells", NONE);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("tells")).await;
    w.say_to(thing, "count", "tells").await;
    let mut p = programs.next().await;
    let _key = p.begin().await;
    let it = asked(&mut w, &p, thing).await;
    let first = w.say_to(thing, "then tidy up", "tells").await;
    let by = uuid::Uuid::from_u128(1);
    let does = |does| Act::Waiting { thing, does };
    w.ok(does(DoWaiting::Hold { item: first, by, draft: Default::default() })).await;
    let (item, mut act) = say(thing, &nova_model::for_helpers(&["Count the files"], true, "leave out the tea"));
    if let Act::Say { files, how, pick, .. } = &mut act {
        *files = vec![format!("{}{it}", nova_model::tools::HELPER)];
        (*how, *pick) = (How::Now, Some(pick_of("tells")));
    }
    w.ok(act).await;
    w.wait(300).await;
    while let Ok(told) = p.told.try_recv() {
        assert!(matches!(told, Tell::Name(_)), "{told:?}");
    }
    assert_eq!(w.sent(item), Some(Sent::Waiting));
    w.ok(does(DoWaiting::LetGo { item: first, by })).await;
    let Tell::ToHelper { text, .. } = p.hear().await else { panic!("it goes to the helper") };
    assert_eq!(text, "leave out the tea");
}

/// The turn of its session is over and the helper works on: words for it begin no turn there. What it does not take, the
/// session hears, and when nobody says what became of them that is what stands there.
#[tokio::test]
async fn words_for_a_helper_behind_a_session_that_rests_go_to_it_alone() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("tells", NONE);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("tells")).await;
    w.say_to(thing, "count", "tells").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    call(&p, "h", &Call { behind: true, ..runs(Tool::Agent, "Count the files") }).await;
    helper(&p, "h", Event::Began(Some("Count here.".into()))).await;
    let it = helper_of(&mut w, thing).await;
    p.end(key, Why::Done).await;
    w.ended(thing, 1).await;
    let told = |text: &str| {
        let (id, mut act) = say(thing, &nova_model::for_helpers(&["Count the files"], true, text));
        if let Act::Say { files, pick, .. } = &mut act {
            (*files, *pick) = (vec![format!("{}{it}", nova_model::tools::HELPER)], Some(pick_of("tells")));
        }
        (id, act)
    };

    let (item, act) = told("leave out the tea");
    w.ok(act).await;
    let Tell::ToHelper { key, part, text } = p.hear().await else { panic!("it goes to the helper") };
    assert_eq!((&*part, &*text), ("h", "leave out the tea"));
    p.tell(Event::Steered { key, taken: true }).await;
    w.until("it is there", |w| w.sent(item) == Some(Sent::Taken)).await;
    assert_eq!((w.ends(thing).len(), w.busy(thing)), (1, false), "its session has no turn for that");

    let (item, act) = told("be quick");
    w.ok(act).await;
    let Tell::ToHelper { key, .. } = p.hear().await else { panic!("it goes to the helper") };
    p.tell(Event::Steered { key, taken: false }).await;
    let Tell::Say { key, text, .. } = p.hear().await else { panic!("its session hears what it did not take") };
    assert!(text.contains("Pass this on") && text.contains("be quick"), "{text}");
    p.tell(Event::Began(Some(key.clone()))).await;
    p.end(key, Why::Done).await;
    w.ended(thing, 2).await;
    assert_eq!(w.sent(item), Some(Sent::Taken));

    let (item, act) = told("say it twice");
    w.ok(act).await;
    let Tell::ToHelper { .. } = p.hear().await else { panic!("it goes to the helper") };
    p.leaves().await;
    w.until("nobody knows", |w| w.sent(item) == Some(Sent::Unsure)).await;
    assert_eq!(w.ends(thing).len(), 2, "its session has no turn for that");
}

/// The person speaks with somebody else in the session by now, and its helper from before works on. It hears them all the
/// same, while the other one rests and while it works.
#[tokio::test]
async fn words_for_a_helper_reach_it_whoever_the_session_speaks_with_now() {
    let folder = tempfile::tempdir().unwrap();
    let ((a, mut programs), (b, mut others)) = (Puppet::new("tells", NONE), Puppet::new("b", NONE));
    let _host = Here::start(folder.path(), &[&a, &b]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("tells")).await;
    w.say_to(thing, "count", "tells").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    call(&p, "h", &Call { behind: true, ..runs(Tool::Agent, "Count the files") }).await;
    helper(&p, "h", Event::Began(Some("Count here.".into()))).await;
    let it = helper_of(&mut w, thing).await;
    p.tell(Event::Left(1, vec!["Count the files".into()])).await;
    p.end(key, Why::Done).await;
    w.ended(thing, 1).await;
    let told = |text: &str, how: How, pick: &str| {
        let (id, mut act) = say(thing, &nova_model::for_helpers(&["Count the files"], true, text));
        if let Act::Say { files, how: when, pick: who, .. } = &mut act {
            *files = vec![format!("{}{it}", nova_model::tools::HELPER)];
            (*when, *who) = (how, Some(pick_of(pick)));
        }
        (id, act)
    };
    // Only chosen, and nothing said to that one yet.
    let (item, act) = told("leave out the tea", How::Next, "b");
    w.ok(act).await;
    let Tell::ToHelper { key, .. } = p.hear().await else { panic!("it goes to the helper") };
    p.tell(Event::Steered { key, taken: true }).await;
    w.until("it is there", |w| w.sent(item) == Some(Sent::Taken)).await;

    w.say_to(thing, "And you?", "b").await;
    let mut q = others.next().await;
    let turn = q.begin().await;
    w.until("the other one works", |w| w.busy(thing)).await;
    let (item, act) = told("be quick", How::Now, "b");
    w.ok(act).await;
    let Tell::ToHelper { key, .. } = p.hear().await else { panic!("it goes to the helper") };
    p.tell(Event::Steered { key, taken: true }).await;
    w.until("it is there, too", |w| w.sent(item) == Some(Sent::Taken)).await;
    q.end(turn, Why::Done).await;
    w.ended(thing, 2).await;
    assert_eq!(w.ends(thing), [Why::Done, Why::Done], "nobody was stopped for it");

    // It rests, and that one from before ends with the words on their way.
    let (item, act) = told("say it twice", How::Next, "b");
    w.ok(act).await;
    let Tell::ToHelper { .. } = p.hear().await else { panic!("it goes to the helper") };
    p.leaves().await;
    w.until("nobody knows", |w| w.sent(item) == Some(Sent::Unsure)).await;
    assert_eq!(w.ends(thing).len(), 2);
}

||||||| d0ad81d337
=======
/// Where its program lets the person speak to one helper, their words go there at once, though the session stands still, and stand
/// in the helper's talk as theirs. What it does not take the session hears, as with every other program.
#[tokio::test]
async fn a_helper_hears_the_person_itself_where_its_program_can() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("tells", NONE);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("tells")).await;
    w.say_to(thing, "count", "tells").await;
    let mut p = programs.next().await;
    let _key = p.begin().await;
    let it = asked(&mut w, &p, thing).await;
    let told = |text: &str, all: &[ThingId]| {
        let (id, mut act) = say(thing, &nova_model::for_helpers(&["Count the files"], true, text));
        if let Act::Say { files, how, pick, .. } = &mut act {
            *files = all.iter().map(|it| format!("{}{it}", nova_model::tools::HELPER)).collect();
            (*how, *pick) = (How::Now, Some(pick_of("tells")));
        }
        (id, act)
    };
    let (item, act) = told("leave out the tea", &[it]);
    w.ok(act).await;
    let Tell::ToHelper { key, part, text } = p.hear().await else { panic!("it goes to the helper") };
    assert_eq!((&*part, &*text), ("h", "leave out the tea"));
    p.tell(Event::Steered { key, taken: true }).await;
    helper(&p, "h", Event::Heard(text)).await;
    w.until("it is there", |w| w.sent(item) == Some(Sent::Taken)).await;
    let own = |i: &Item| matches!(&i.body, Body::Said(s) if s.by == Who::Me && s.text == "leave out the tea");
    w.until("it stands in its talk", |w| w.all(it).any(own)).await;

    // A command, and words for two, are for the session to pass on.
    for (text, all) in [("/clear", vec![it]), ("be quick", vec![it, ThingId::new()])] {
        w.ok(told(text, &all).1).await;
        let Tell::Steer { key, text: heard, .. } = p.hear().await else { panic!("{text} goes to the session") };
        assert!(heard.contains("Pass this on") && heard.contains(text), "{heard}");
        p.tell(Event::Steered { key, taken: true }).await;
    }
}

/// The turn of its session is over and the helper works on: words for it begin no turn there. What it does not take, the
/// session hears, and when nobody says what became of them that is what stands there.
#[tokio::test]
async fn words_for_a_helper_behind_a_session_that_rests_go_to_it_alone() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("tells", NONE);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("tells")).await;
    w.say_to(thing, "count", "tells").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    call(&p, "h", &Call { behind: true, ..runs(Tool::Agent, "Count the files") }).await;
    helper(&p, "h", Event::Began(Some("Count here.".into()))).await;
    let it = helper_of(&mut w, thing).await;
    p.end(key, Why::Done).await;
    w.ended(thing, 1).await;
    let told = |text: &str| {
        let (id, mut act) = say(thing, &nova_model::for_helpers(&["Count the files"], true, text));
        if let Act::Say { files, pick, .. } = &mut act {
            (*files, *pick) = (vec![format!("{}{it}", nova_model::tools::HELPER)], Some(pick_of("tells")));
        }
        (id, act)
    };

    let (item, act) = told("leave out the tea");
    w.ok(act).await;
    let Tell::ToHelper { key, part, text } = p.hear().await else { panic!("it goes to the helper") };
    assert_eq!((&*part, &*text), ("h", "leave out the tea"));
    p.tell(Event::Steered { key, taken: true }).await;
    w.until("it is there", |w| w.sent(item) == Some(Sent::Taken)).await;
    assert_eq!((w.ends(thing).len(), w.busy(thing)), (1, false), "its session has no turn for that");

    let (item, act) = told("be quick");
    w.ok(act).await;
    let Tell::ToHelper { key, .. } = p.hear().await else { panic!("it goes to the helper") };
    p.tell(Event::Steered { key, taken: false }).await;
    let Tell::Say { key, text, .. } = p.hear().await else { panic!("its session hears what it did not take") };
    assert!(text.contains("Pass this on") && text.contains("be quick"), "{text}");
    p.tell(Event::Began(Some(key.clone()))).await;
    p.end(key, Why::Done).await;
    w.ended(thing, 2).await;
    assert_eq!(w.sent(item), Some(Sent::Taken));

    let (item, act) = told("say it twice");
    w.ok(act).await;
    let Tell::ToHelper { .. } = p.hear().await else { panic!("it goes to the helper") };
    p.leaves().await;
    w.until("nobody knows", |w| w.sent(item) == Some(Sent::Unsure)).await;
    assert_eq!(w.ends(thing).len(), 2, "its session has no turn for that");
}

/// The person speaks with somebody else in the session by now, and its helper from before works on. It hears them all the
/// same, while the other one rests and while it works.
#[tokio::test]
async fn words_for_a_helper_reach_it_whoever_the_session_speaks_with_now() {
    let folder = tempfile::tempdir().unwrap();
    let ((a, mut programs), (b, mut others)) = (Puppet::new("tells", NONE), Puppet::new("b", NONE));
    let _host = Here::start(folder.path(), &[&a, &b]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("tells")).await;
    w.say_to(thing, "count", "tells").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    call(&p, "h", &Call { behind: true, ..runs(Tool::Agent, "Count the files") }).await;
    helper(&p, "h", Event::Began(Some("Count here.".into()))).await;
    let it = helper_of(&mut w, thing).await;
    p.tell(Event::Left(1, vec!["Count the files".into()])).await;
    p.end(key, Why::Done).await;
    w.ended(thing, 1).await;
    let told = |text: &str, how: How, pick: &str| {
        let (id, mut act) = say(thing, &nova_model::for_helpers(&["Count the files"], true, text));
        if let Act::Say { files, how: when, pick: who, .. } = &mut act {
            *files = vec![format!("{}{it}", nova_model::tools::HELPER)];
            (*when, *who) = (how, Some(pick_of(pick)));
        }
        (id, act)
    };
    // Only chosen, and nothing said to that one yet.
    let (item, act) = told("leave out the tea", How::Next, "b");
    w.ok(act).await;
    let Tell::ToHelper { key, .. } = p.hear().await else { panic!("it goes to the helper") };
    p.tell(Event::Steered { key, taken: true }).await;
    w.until("it is there", |w| w.sent(item) == Some(Sent::Taken)).await;

    w.say_to(thing, "And you?", "b").await;
    let mut q = others.next().await;
    let turn = q.begin().await;
    w.until("the other one works", |w| w.busy(thing)).await;
    let (item, act) = told("be quick", How::Now, "b");
    w.ok(act).await;
    let Tell::ToHelper { key, .. } = p.hear().await else { panic!("it goes to the helper") };
    p.tell(Event::Steered { key, taken: true }).await;
    w.until("it is there, too", |w| w.sent(item) == Some(Sent::Taken)).await;
    q.end(turn, Why::Done).await;
    w.ended(thing, 2).await;
    assert_eq!(w.ends(thing), [Why::Done, Why::Done], "nobody was stopped for it");

    // It rests, and that one from before ends with the words on their way.
    let (item, act) = told("say it twice", How::Next, "b");
    w.ok(act).await;
    let Tell::ToHelper { .. } = p.hear().await else { panic!("it goes to the helper") };
    p.leaves().await;
    w.until("nobody knows", |w| w.sent(item) == Some(Sent::Unsure)).await;
    assert_eq!(w.ends(thing).len(), 2);
}

>>>>>>> as-it-was
/// What it does is its newest step as long as nothing else is known, and never that it waits for its model. The events come
/// as Claude Code sends them: whole messages, and nothing between the end of a call and the next one.
#[tokio::test]
async fn a_helper_says_its_newest_step_and_never_that_it_waits() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "look").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    let asks = Call { kind: "Explore".into(), ..runs(Tool::Agent, "Look at the till") };
    call(&p, "h", &asks).await;
    helper(&p, "h", Event::Began(Some("Look at it.".into()))).await;
    let it = helper_of(&mut w, thing).await;
    let row = w.thing(it).clone();
    assert_eq!((&*row.line, &*row.role, row.steps), ("At work", "Explore", 0));
    let (read, run) = (runs(Tool::Read, "/work/shop/src/pay.rs"), runs(Tool::Run, "cd /work/shop && npm test"));
    let own = |part: &str, call: Call| Event::Call { part: part.into(), call };
    for (event, line, work, steps) in [
        (own("1", read.clone()), "Reading pay.rs", Work::Read, 1),
        (own("2", run.clone()), "Running npm test", Work::Run, 2),
        (own("2", done(&run, "ok")), "Reading pay.rs", Work::Read, 2),
        (own("1", done(&read, "")), "Read pay.rs", Work::Think, 2),
        (Event::Words { part: "w".into(), more: "It is fine.".into() }, "Read pay.rs", Work::Think, 2),
        (own("3", run.clone()), "Running npm test", Work::Run, 3),
        // An agent that says what a step is for is taken at its word.
        (own("4", Call { why: "Checking the till".into(), ..read.clone() }), "Checking the till", Work::Read, 4),
    ] {
        helper(&p, "h", event).await;
        let is = move |w: &Window| {
            let it = w.thing(it);
            (it.line.clone(), it.mark, it.steps) == (line.into(), Mark::Working { work }, steps)
        };
        w.until(line, is).await;
    }
    call(&p, "h", &done(&asks, "**Fine.**")).await;
    p.end(key, Why::Done).await;
    w.ended(thing, 1).await;
    assert_eq!(w.thing(it).line, "Fine.");
}

#[tokio::test]
async fn a_late_exit_after_failure_or_limit_waits_for_the_person_once() {
    for why in [Why::Done, Why::Failed("failed".into()), Why::Limit { until: None }] {
        let folder = tempfile::tempdir().unwrap();
        let (a, mut programs) = Puppet::new("a", NONE);
        let _host = Here::start(folder.path(), &[&a]);
        let mut w = Window::open(folder.path());
        let thing = w.thread_with(pick_of("a")).await;
        w.say(thing, "check").await;
        let mut p = programs.next().await;
        let key = p.begin().await;
        let job = Call { behind: true, ..runs(Tool::Run, "check") };
        call(&p, "job", &runs(Tool::Run, "check")).await;
        call(&p, "job", &job).await;
        p.tell(Event::Left(1, vec!["check".into()])).await;
        p.end(key, why.clone()).await;
        w.ended(thing, 1).await;
        call(&p, "job", &Call { state: CallState::Failed, report_exit: Some(3), ..job }).await;
        w.until("exit", |w| calls(w, thing)[0].state == CallState::Failed).await;
        if why != Why::Done {
            assert_eq!(w.all(thing).filter(|it| matches!(it.body, Body::Said(_))).count(), 1, "{why:?}");
            w.say(thing, "resume work").await;
        }
        let Tell::Say { key, text, .. } = p.hear().await else { panic!("no result") };
        assert_eq!(text.contains("resume work"), why != Why::Done, "{text}");
        assert_eq!(text.matches("exit code 3").count(), 1, "{text}");
        p.tell(Event::Began(Some(key.clone()))).await;
        p.end(key, Why::Done).await;
        w.ended(thing, 2).await;
        w.say(thing, "continue").await;
        let Tell::Say { text, .. } = p.hear().await else { panic!("no message") };
        assert!(!text.contains("exit code 3"), "{text}");
    }
}

/// Some programs end a command by the clock and say nothing of it to the session, which could not go on.
#[tokio::test]
async fn a_session_hears_that_the_clock_ended_its_command() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "check").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    let job = Call { behind: true, ..runs(Tool::Run, "check") };
    call(&p, "job", &job).await;
    p.tell(Event::Left(1, vec!["check".into()])).await;
    p.end(key, Why::Done).await;
    w.ended(thing, 1).await;
    let result = "Stopped after 10 hours by Grok Build's time limit";
    call(&p, "job", &Call { state: CallState::CutOff, result: result.into(), unheard: true, ..job }).await;
    p.tell(Event::Left(0, vec![])).await;
    let Tell::Say { key, text, .. } = p.hear().await else { panic!("nobody told it") };
    assert!(
        text.contains("\nYour command was stopped after 10 hours by Grok Build's time limit. It did not fail.\n"),
        "{text}"
    );
    p.tell(Event::Began(Some(key.clone()))).await;
    p.end(key, Why::Done).await;
    w.ended(thing, 2).await;
    assert_eq!((calls(&w, thing)[0].state, &*calls(&w, thing)[0].result), (CallState::CutOff, result));
}

#[tokio::test]
async fn a_late_exit_after_restart_mentions_only_interrupted_commands_once() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let mut threads = vec![];
    for server in [false, true] {
        let thing = w.thread_with(pick_of("a")).await;
        w.say(thing, "check").await;
        let mut p = programs.next().await;
        let key = p.begin().await;
        call(&p, "job", &Call { behind: true, ..runs(Tool::Run, "check") }).await;
        p.tell(Event::Left(1, vec!["check".into()])).await;
        p.tell(Event::Serves(server)).await;
        p.end(key, Why::Done).await;
        w.ended(thing, 1).await;
        threads.push((thing, server, p));
    }
    drop(w);
    drop(host);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    for (thing, server, _old) in threads {
        w.look_at(thing).await;
        assert_eq!(w.all(thing).filter(|it| matches!(it.body, Body::Said(_))).count(), 1);
        w.say(thing, "resume work").await;
        let mut p = programs.next().await;
        let Tell::Say { key, text, .. } = p.hear().await else { panic!("no message") };
        assert!(text.contains("resume work"), "{text}");
        assert_eq!(text.matches("was interrupted").count(), usize::from(!server), "{text}");
        p.tell(Event::Began(Some(key.clone()))).await;
        p.end(key, Why::Done).await;
        w.ended(thing, 2).await;
        w.say(thing, "continue").await;
        let Tell::Say { text, .. } = p.hear().await else { panic!("no message") };
        assert!(!text.contains("was interrupted"), "{text}");
    }
}

#[tokio::test]
async fn a_late_exit_corrects_the_same_line_after_the_unknown_message() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "check").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    let job = Call { behind: true, ..runs(Tool::Run, "check") };
    call(&p, "job", &job).await;
    p.tell(Event::Left(1, vec!["check".into()])).await;
    p.end(key, Why::Done).await;
    w.ended(thing, 1).await;
    p.tell(Event::Left(0, vec![])).await;
    let unknown = Call { state: CallState::Done, exit_unknown: true, ..job.clone() };
    call(&p, "job", &unknown).await;
    let Tell::Say { key, text, .. } = p.hear().await else { panic!("no status") };
    assert!(text.contains("Exit status unknown") && !text.contains("exit code 0"), "{text}");
    p.tell(Event::Began(Some(key.clone()))).await;
    p.end(key, Why::Done).await;
    w.ended(thing, 2).await;
    let over = Call { state: CallState::Failed, report_exit: Some(3), ..job };
    call(&p, "job", &over).await;
    call(&p, "job", &over).await;
    let Tell::Say { key, text, .. } = p.hear().await else { panic!("no correction") };
    assert!(text.contains("exit code 3"), "{text}");
    p.tell(Event::Began(Some(key.clone()))).await;
    p.end(key, Why::Done).await;
    w.ended(thing, 3).await;
    assert_eq!(calls(&w, thing).len(), 1);
    assert_eq!(calls(&w, thing)[0].state, CallState::Failed);
    assert_eq!(w.all(thing).filter(|it| matches!(it.body, Body::Said(_))).count(), 3);
}

#[tokio::test]
async fn a_late_exit_from_the_previous_agent_reaches_the_new_one() {
    let folder = tempfile::tempdir().unwrap();
    let ((a, mut programs), (b, mut others)) = (Puppet::new("a", NONE), Puppet::new("b", NONE));
    let _host = Here::start(folder.path(), &[&a, &b]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    w.say_to(thing, "check", "a").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    let job = Call { behind: true, ..runs(Tool::Run, "check") };
    call(&p, "job", &job).await;
    p.tell(Event::Left(1, vec!["check".into()])).await;
    p.end(key, Why::Done).await;
    w.ended(thing, 1).await;
    w.say_to(thing, "go on", "b").await;
    let mut q = others.next().await;
    let key = q.begin().await;
    q.end(key, Why::Done).await;
    w.ended(thing, 2).await;
    call(&p, "job", &Call { state: CallState::Failed, report_exit: Some(3), ..job }).await;
    let Tell::Say { text, .. } = q.hear().await else { panic!("no result") };
    assert!(text.contains("exit code 3"), "{text}");
}

#[tokio::test]
async fn a_late_exit_leaves_stopped_and_settled_sessions_alone() {
    for case in ["natural", "call", "session", "resumed", "settled", "server"] {
        let folder = tempfile::tempdir().unwrap();
        let (a, mut programs) = Puppet::new("a", NONE);
        let _host = Here::start(folder.path(), &[&a]);
        let mut w = Window::open(folder.path());
        let thing = w.thread_with(pick_of("a")).await;
        w.say(thing, "check").await;
        let mut p = programs.next().await;
        let key = p.begin().await;
        let job = Call { behind: true, ..runs(Tool::Run, "check") };
        call(&p, "job", &job).await;
        p.tell(Event::Left(1, vec!["check".into()])).await;
        if case == "server" {
            p.tell(Event::Serves(true)).await;
        }
        if matches!(case, "session" | "resumed") {
            w.until("command", |w| !calls(w, thing).is_empty()).await;
            w.ok(Act::Stop { thing }).await;
            assert_eq!(p.hear().await, Tell::Stop);
        }
        p.end(key, if matches!(case, "session" | "resumed") { Why::Stopped } else { Why::Done }).await;
        w.ended(thing, 1).await;
        if case == "call" {
            let call = w.all(thing).find(|i| matches!(i.body, Body::Call(_))).unwrap().id;
            w.ok(Act::StopCall { thing, call }).await;
            assert_eq!(p.hear().await, Tell::StopCall("job".into()));
        }
        if case == "settled" {
            w.ok(Act::Settle { id: thing, settled: true, at: None }).await;
        }
        if case == "resumed" {
            w.say(thing, "another turn").await;
            p.answer("finished").await;
            w.ended(thing, 2).await;
        }
        call(&p, "job", &Call { state: CallState::Failed, report_exit: Some(3), ..job }).await;
        if case == "natural" {
            let Tell::Say { text, .. } = p.hear().await else { panic!("no result") };
            assert!(text.contains("exit code 3"), "{text}");
            continue;
        }
        w.until("the command ended", |w| calls(w, thing)[0].state != CallState::Running).await;
        let said = w.all(thing).filter(|it| matches!(it.body, Body::Said(_))).count();
        assert_eq!(said, if case == "resumed" { 2 } else { 1 }, "{case}");
    }
}

#[tokio::test]
async fn a_command_exit_reported_after_the_turn_reaches_its_agent_once() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "check").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    let job = Call { behind: true, ..runs(Tool::Run, "check") };
    call(&p, "job", &job).await;
    p.end(key, Why::Done).await;
    w.ended(thing, 1).await;
    let over = Call { state: CallState::Failed, report_exit: Some(3), ..job };
    call(&p, "job", &over).await;
    let Tell::Say { key, text, .. } = p.hear().await else { panic!("no message") };
    assert!(text.contains("exit code 3") && text.contains("check"), "{text}");
    p.tell(Event::Began(Some(key.clone()))).await;
    p.end(key, Why::Done).await;
    w.ended(thing, 2).await;
    assert_eq!(calls(&w, thing).len(), 1);
    assert_eq!(w.all(thing).filter(|it| matches!(it.body, Body::Said(_))).count(), 2);
}

#[tokio::test]
async fn what_runs_behind_goes_on_after_the_turn_and_says_its_end() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "start the server").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    let (server, front) = (runs(Tool::Run, "serve"), runs(Tool::Run, "sleep 9"));
    let behind = Call { behind: true, ..server.clone() };
    call(&p, "s", &server).await;
    call(&p, "s", &behind).await;
    call(&p, "f", &front).await;
    let it = asked(&mut w, &p, thing).await;
    call(&p, "h", &Call { behind: true, ..runs(Tool::Agent, "Count the files") }).await;
    p.end(key, Why::Done).await;
    w.ended(thing, 1).await;
    let state = |w: &Window| calls(w, thing).iter().map(|it| (it.behind, it.state)).collect::<Vec<_>>();
    use CallState::{CutOff, Done, Running};
    assert_eq!(state(&w), [(true, Running), (false, CutOff), (true, Running)], "only what was in front ends with it");
    // Between two turns, and in the middle of the next.
    helper(&p, "h", Event::Words { part: "2".into(), more: "Still.".into() }).await;
    call(&p, "s", &done(&behind, "stopped by itself")).await;
    w.until("its end", |w| state(w)[0] == (true, Done) && w.words(it).len() == 2).await;
    assert_eq!(calls(&w, thing)[0].out, "stopped by itself");
    assert!(!w.busy(thing) && w.ends(it).is_empty());
    w.say(thing, "and now?").await;
    let key = p.begin().await;
    call(&p, "h", &done(&Call { behind: true, ..runs(Tool::Agent, "Count the files") }, "Three.")).await;
    w.ended(it, 1).await;
    assert_eq!(w.ends(it), [Why::Done]);
    p.end(key, Why::Done).await;
    w.ended(thing, 2).await;
    assert_eq!(state(&w), [(true, Done), (false, CutOff), (true, Done)], "said where it began, and once");
    w.assert_closed(it);
}

/// The end of a command is written where it began, and is no entry of its own: between two turns, and in the middle of the next.
#[tokio::test]
async fn what_ends_behind_its_turn_changes_in_its_place() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "start both").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    let both = ["serve", "watch"].map(|it| Call { behind: true, ..runs(Tool::Run, it) });
    for it in &both {
        call(&p, &it.target, it).await;
    }
    p.words("w", "They run.").await;
    p.end(key, Why::Done).await;
    w.ended(thing, 1).await;
    let places = |w: &Window| -> Vec<_> {
        w.all(thing).filter(|i| matches!(i.body, Body::Call(_))).map(|i| (i.n, i.id, i.run, i.at)).collect()
    };
    let states = |w: &Window| calls(w, thing).iter().map(|it| it.state).collect::<Vec<_>>();
    let (began, whole) = (places(&w), w.all(thing).count());
    use CallState::{Done, Running};
    assert_eq!((began.len(), states(&w)), (2, vec![Running; 2]));
    call(&p, "serve", &done(&both[0], "stopped by itself")).await;
    w.until("the first end", |w| states(w) == [Done, Running]).await;
    assert_eq!((places(&w), w.all(thing).count()), (began.clone(), whole), "between two turns");
    w.say(thing, "and now?").await;
    let key = p.begin().await;
    call(&p, "watch", &done(&both[1], "")).await;
    w.until("the second end", |w| states(w) == [Done; 2]).await;
    p.end(key, Why::Done).await;
    w.ended(thing, 2).await;
    assert_eq!(places(&w), began, "in the middle of the next");
}

/// Nothing looks as if it still went on when its program is gone, or the host was killed under it.
#[tokio::test]
async fn with_the_program_or_the_host_everything_behind_ends() {
    for killed in [false, true] {
        let folder = tempfile::tempdir().unwrap();
        let (a, mut programs) = Puppet::new("a", NONE);
        let mut host = Here::start(folder.path(), &[&a]);
        let mut w = Window::open(folder.path());
        let thing = w.thread_with(pick_of("a")).await;
        w.say(thing, "start the server").await;
        let mut p = programs.next().await;
        let key = p.begin().await;
        call(&p, "s", &Call { behind: true, ..runs(Tool::Run, "serve") }).await;
        let it = asked(&mut w, &p, thing).await;
        call(&p, "h", &Call { behind: true, ..runs(Tool::Agent, "Count the files") }).await;
        p.end(key, Why::Done).await;
        w.ended(thing, 1).await;
        if killed {
            drop(host);
            host = Here::start(folder.path(), &[&a]);
            w = Window::open(folder.path());
            w.look_at(thing).await;
            w.look_at(it).await;
        } else {
            drop(p);
        }
        w.until("the end of all", |w| calls(w, thing).iter().all(|c| c.state == CallState::CutOff)).await;
        w.ended(it, 1).await;
        w.assert_closed(it);
        w.assert_closed(thing);
        assert_eq!((w.ends(it), &w.thing(it).mark), (vec![Why::CutOff], &Mark::Stopped), "killed: {killed}");
        drop(host);
    }
}

/// One in the middle of a turn: it ends, and the turn goes on. What is no command, or is over, is not stopped.
#[tokio::test]
async fn one_command_in_a_turn_is_stopped_and_the_turn_goes_on() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "test it").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    call(&p, "test", &runs(Tool::Run, "npm test")).await;
    call(&p, "look", &runs(Tool::Read, "a.rs")).await;
    w.until("both", |w| calls(w, thing).len() == 2).await;
    let of = |w: &Window, n: usize| w.all(thing).filter(|i| matches!(i.body, Body::Call(_))).nth(n).unwrap().id;
    let (test, look) = (of(&w, 0), of(&w, 1));
    assert!(matches!(w.act(Act::StopCall { thing, call: look }).await, Outcome::No(_)));
    assert_eq!(w.act(Act::StopCall { thing, call: test }).await, Outcome::Ok);
    assert_eq!(p.hear().await, Tell::StopCall("test".into()));
    w.until("it says so", |w| calls(w, thing)[0].result == "Stopping").await;
    call(&p, "test", &Call { state: CallState::CutOff, ..runs(Tool::Run, "npm test") }).await;
    call(&p, "look", &done(&runs(Tool::Read, "a.rs"), "")).await;
    p.words("w", "I go on.").await;
    p.end(key, Why::Done).await;
    w.ended(thing, 1).await;
    assert_eq!((w.ends(thing), w.words(thing)), (vec![Why::Done], vec!["I go on."]));
    assert_eq!(calls(&w, thing)[0].state, CallState::CutOff);
    assert!(matches!(w.act(Act::StopCall { thing, call: test }).await, Outcome::No(No { code: NoCode::Late, .. })));
}

/// A helper that its session waits for has a stop of its own, as one behind the turn has.
#[tokio::test]
async fn a_helper_in_front_is_stopped_and_the_turn_goes_on() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "count").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    let it = asked(&mut w, &p, thing).await;
    let id = w.all(thing).find(|i| matches!(i.body, Body::Call(_))).unwrap().id;
    assert_eq!(w.act(Act::StopCall { thing, call: id }).await, Outcome::Ok);
    assert_eq!(p.hear().await, Tell::StopCall("h".into()));
    call(&p, "h", &Call { state: CallState::CutOff, ..runs(Tool::Agent, "Count the files") }).await;
    p.words("w", "I go on.").await;
    p.end(key, Why::Done).await;
    w.ended(thing, 1).await;
    assert_eq!(w.words(thing), ["I go on."]);
    // The person did that, so it did not fail.
    w.until("it rests", |w| !w.thing(it).busy()).await;
    assert_eq!((w.thing(it).fares(0), w.ends(it)), (nova_model::Fares::Stopped { failed: false }, vec![Why::Stopped]));
    // "Go on without" is kept by the engine, also for a window that comes later.
    assert!(w.thing(it).undecided());
    assert_eq!(w.act(Act::Settle { id: it, settled: true, at: None }).await, Outcome::Ok);
    drop(w);
    let mut w = Window::open(folder.path());
    w.look_at(thing).await;
    w.until("its row", |w| w.things.contains_key(&it)).await;
    assert!(w.thing(it).without && !w.thing(it).undecided());
    // The talk has only the call, so that says it too.
    assert_eq!(calls(&w, thing)[0].result, nova_model::STOPPED);
    // Who stops the whole turn stops those who help in it: they did not fail either.
    w.say(thing, "count again").await;
    p.begin().await;
    let was = it;
    call(&p, "h2", &runs(Tool::Agent, "Count the cups")).await;
    helper(&p, "h2", Event::Began(Some("Count them.".into()))).await;
    let one = |w: &Window| w.things.values().find(|it| it.from == Some(thing) && it.id != was).map(|it| it.id);
    w.until("another one", |w| one(w).is_some()).await;
    let it = one(&w).unwrap();
    assert_eq!(w.act(Act::Stop { thing }).await, Outcome::Ok);
    w.until("it rests", |w| !w.thing(it).busy()).await;
    assert_eq!(w.thing(it).fares(0), nova_model::Fares::Stopped { failed: false });
}

/// Two commands run on behind. Each is stopped by itself, while the agent works and while it rests, and one that is over
/// cannot be. One that its program did not stop runs again, and can be stopped again.
#[tokio::test]
async fn one_command_behind_a_turn_is_stopped_and_the_other_runs_on() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "run both").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    for part in ["shop", "mail"] {
        call(&p, part, &Call { behind: true, ..runs(Tool::Run, part) }).await;
    }
    w.until("both", |w| calls(w, thing).len() == 2).await;
    let of = |w: &Window, target: &str| {
        let its = |i: &&Item| matches!(&i.body, Body::Call(call) if call.target == target);
        w.all(thing).find(its).unwrap().id
    };
    let (shop, mail) = (of(&w, "shop"), of(&w, "mail"));
    assert_eq!(w.act(Act::StopCall { thing, call: shop }).await, Outcome::Ok);
    assert_eq!(p.hear().await, Tell::StopCall("shop".into()));
    w.until("it says so", |w| calls(w, thing)[0].result == "Stopping").await;
    call(&p, "shop", &Call { behind: true, state: CallState::CutOff, ..runs(Tool::Run, "shop") }).await;
    p.end(key, Why::Done).await;
    w.ended(thing, 1).await;
    assert_eq!(calls(&w, thing).iter().map(|it| it.state).collect::<Vec<_>>(), [CallState::CutOff, CallState::Running]);
    assert!(matches!(w.act(Act::StopCall { thing, call: shop }).await, Outcome::No(No { code: NoCode::Late, .. })));

    for _ in 0..2 {
        assert_eq!(w.act(Act::StopCall { thing, call: mail }).await, Outcome::Ok);
        assert_eq!(p.hear().await, Tell::StopCall("mail".into()));
        w.until("it says so", |w| calls(w, thing)[1].result == "Stopping").await;
        call(&p, "mail", &Call { behind: true, ..runs(Tool::Run, "mail") }).await;
        w.until("it runs", |w| calls(w, thing)[1].result.is_empty()).await;
    }
}

/// Two can have one name. When the one that the words are for is done, the session hears that, also while the other one works.
#[tokio::test]
async fn words_for_a_helper_do_not_wait_for_another_of_its_name() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "count").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    for part in ["one", "two"] {
        call(&p, part, &Call { behind: true, ..runs(Tool::Agent, "Count the tea") }).await;
        helper(&p, part, Event::Began(Some("Count it.".into()))).await;
    }
    let its = |w: &Window, busy| {
        w.things.values().filter(|it| it.from == Some(thing) && it.busy() == busy).map(|it| it.id).collect::<Vec<_>>()
    };
    w.until("both", |w| its(w, true).len() == 2).await;
    call(&p, "one", &Call { behind: true, ..done(&runs(Tool::Agent, "Count the tea"), "Three.") }).await;
    w.until("one is done", |w| its(w, false).len() == 1).await;
    let text = nova_model::for_helpers(&["Count the tea"], true, "leave out the salt");
    for busy in [false, true] {
        let files = vec![format!("{}{}", nova_model::tools::HELPER, its(&w, busy)[0])];
        w.ok(Act::Say {
            thing,
            item: ItemId::new(),
            text: text.clone(),
            files,
            pick: None,
            how: How::Next,
            chosen: vec![],
        })
        .await;
    }
    p.end(key, Why::Done).await;
    for is in ["About your helper \"Count the tea\", which is done: leave out the salt", &text] {
        let Tell::Say { key, text: heard, .. } = p.hear().await else { panic!("no message") };
        assert!(heard.contains(is), "{heard}");
        p.end(key, Why::Done).await;
    }
}

/// The same for several: as long as one of them works the session is to pass it on, and then it hears that they are done.
#[tokio::test]
async fn words_for_several_helpers_wait_until_all_are_done() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::start(folder.path(), &[&a]);
    for all_done in [false, true] {
        let mut w = Window::open(folder.path());
        let thing = w.thread_with(pick_of("a")).await;
        w.say(thing, "count").await;
        let mut p = programs.next().await;
        let key = p.begin().await;
        for (part, does) in [("one", "Count the tea"), ("two", "Count the milk")] {
            call(&p, part, &Call { behind: true, ..runs(Tool::Agent, does) }).await;
            helper(&p, part, Event::Began(Some(does.into()))).await;
        }
        w.until("both", |w| w.things.values().filter(|it| it.from == Some(thing)).count() == 2).await;
        let text = nova_model::for_helpers(&["Count the tea", "Count the milk"], true, "leave out the salt");
        w.say(thing, &text).await;
        let ends = if all_done {
            vec![("one", "Count the tea"), ("two", "Count the milk")]
        } else {
            vec![("one", "Count the tea")]
        };
        for (part, does) in ends {
            call(&p, part, &Call { behind: true, ..done(&runs(Tool::Agent, does), "Three.") }).await;
        }
        w.until("they are done", |w| {
            w.things.values().filter(|it| it.from == Some(thing) && !it.busy()).count() == if all_done { 2 } else { 1 }
        })
        .await;
        p.end(key, Why::Done).await;
        // What its agent hears, and not only what stands there.
        let is = if all_done {
            "About your helpers \"Count the tea\", \"Count the milk\", which are done: leave out the salt"
        } else {
            &*text
        };
        let Tell::Say { text: heard, .. } = p.hear().await else { panic!("no message") };
        assert!(heard.contains(is), "{heard}");
    }
}

#[tokio::test]
async fn failed_lists_warn_once_and_keep_the_wait_for_unknown_and_real_exit() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "check").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    let job = Call { behind: true, ..runs(Tool::Run, "check task") };
    call(&p, "job", &job).await;
    p.tell(Event::Left(1, vec![job.target.clone()])).await;
    p.end(key, Why::Done).await;
    w.ended(thing, 1).await;

    let notice = "Nova cannot see whether your command still runs.";
    let unseen = Call { result: notice.into(), ..job.clone() };
    let unknown = Call { state: CallState::Done, exit_unknown: true, ..job.clone() };
    let over = Call { state: CallState::Failed, report_exit: Some(3), ..job };
    for (index, (update, expected)) in
        [(&unseen, notice), (&unknown, "Exit status unknown"), (&over, "exit code 3")].into_iter().enumerate()
    {
        if index == 1 {
            p.tell(Event::Left(0, vec![])).await;
        }
        call(&p, "job", update).await;
        call(&p, "job", update).await;
        let Tell::Say { key, text, .. } = p.hear().await else { panic!("missing {expected}") };
        assert_eq!(text.matches(expected).count(), 1, "{text}");
        assert!(text.contains("<data ") && text.contains("from=\"command\">\ncheck task\n</data "), "{text}");
        if index == 0 {
            assert!(!["ended", "failed", "exit code"].iter().any(|word| text.contains(*word)), "{text}");
        } else {
            assert!(!text.contains(notice), "{text}");
        }
        p.tell(Event::Began(Some(key.clone()))).await;
        p.end(key, Why::Done).await;
        w.ended(thing, index + 2).await;
        let lines = calls(&w, thing);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].state, update.state);
    }
    assert_eq!(w.all(thing).filter(|it| matches!(it.body, Body::Said(_))).count(), 4);
}

#[tokio::test]
async fn command_wait_keeps_a_delivered_answer_across_restart() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "check").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    call(&p, "job", &Call { behind: true, ..runs(Tool::Run, "check") }).await;
    p.tell(Event::Left(1, vec!["check".into()])).await;
    p.words("reply", "Here is the answer").await;
    p.end(key, Why::Done).await;
    w.ended(thing, 1).await;
    drop(w);
    drop(host);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    w.until("its row", |w| w.things.contains_key(&thing)).await;
    w.look_at(thing).await;
    w.until("it is over", |w| w.thing(thing).fares(0) == Fares::Done && !w.notes(thing).is_empty()).await;
    assert!(w.notes(thing).iter().any(|line| line.contains("Exit status unknown")), "{:?}", w.notes(thing));
    assert!(w.words(thing).contains(&"Here is the answer"));
    assert_eq!(w.all(thing).filter(|it| matches!(it.body, Body::Said(_))).count(), 1);
}

#[tokio::test]
async fn failed_lists_warn_again_after_recovery() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "check").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    let job = Call { behind: true, ..runs(Tool::Run, "check") };
    call(&p, "job", &job).await;
    p.tell(Event::Left(1, vec!["check".into()])).await;
    p.end(key, Why::Done).await;
    w.ended(thing, 1).await;
    let notice = "Nova cannot see whether your command still runs.";
    let unseen = Call { result: notice.into(), ..job.clone() };
    for n in 2..=3 {
        call(&p, "job", &unseen).await;
        call(&p, "job", &unseen).await;
        let Tell::Say { key, text, .. } = p.hear().await else { panic!("no notice") };
        assert_eq!(text.matches(notice).count(), 1);
        p.tell(Event::Began(Some(key.clone()))).await;
        p.end(key, Why::Done).await;
        w.ended(thing, n).await;
        call(&p, "job", &job).await;
    }
    assert_eq!(w.all(thing).filter(|it| matches!(it.body, Body::Said(_))).count(), 3);
}

/// The list came back and failed again without end, and each time a turn began that the person pays for.
#[tokio::test]
async fn a_list_that_fails_again_and_again_wakes_nobody_without_end() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "check").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    let job = Call { behind: true, ..runs(Tool::Run, "check") };
    call(&p, "job", &job).await;
    p.tell(Event::Left(1, vec!["check".into()])).await;
    p.end(key, Why::Done).await;
    w.ended(thing, 1).await;
    let unseen = Call { result: "Nova cannot see whether your command still runs.".into(), ..job.clone() };
    for n in 2..=3 {
        call(&p, "job", &unseen).await;
        let Tell::Say { key, .. } = p.hear().await else { panic!("no notice") };
        p.tell(Event::Began(Some(key.clone()))).await;
        p.end(key, Why::Done).await;
        w.ended(thing, n).await;
        call(&p, "job", &job).await;
    }
    for _ in 0..5 {
        call(&p, "job", &unseen).await;
        call(&p, "job", &job).await;
    }
    // Its real end is still said, and is the next thing that it hears.
    let over = Call { state: CallState::Failed, report_exit: Some(3), ..job };
    p.tell(Event::Left(0, vec![])).await;
    call(&p, "job", &over).await;
    let Tell::Say { text, .. } = p.hear().await else { panic!("nobody heard of its end") };
    assert!(text.contains("exit code 3") && !text.contains("cannot see"), "{text}");
}
