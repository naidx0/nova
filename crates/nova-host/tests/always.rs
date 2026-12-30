//! A yes for always holds in its thread, whatever becomes of the program that asked. Nothing else gets a yes from it.
#![allow(clippy::unwrap_used)]

use crate::desk;

use desk::{puppet::*, *};
use nova_agents::{Event, Tell};
use nova_model::*;
use std::time::Duration;

fn may(tool: Tool, target: &str) -> Event {
    let kind = AskKind::Permission { tool, target: target.into(), always: true };
    Event::Ask { key: "k".into(), kind, text: "May I?".into(), why: String::new(), wants: Wants::Leave, helper: None }
}

/// The program wants this. The person is asked, and answers.
async fn asked(w: &mut Window, p: &mut Program, thing: ThingId, (tool, target): (Tool, &str), answer: Answer) {
    let before = w.asks(thing).len();
    p.tell(may(tool, target)).await;
    w.until("a question", |w| w.asks(thing).len() > before && w.thing(thing).mark == Mark::Asks).await;
    let ask = w.asks(thing).last().unwrap().id;
    w.ok(Act::Answer { ask, answer: answer.clone() }).await;
    assert!(matches!(p.hear().await, Tell::Answer { answer: heard, .. } if heard == answer));
}

/// The program wants this, and has its yes at once.
async fn goes(w: &mut Window, p: &mut Program, thing: ThingId, (tool, target): (Tool, &str)) {
    let before = w.asks(thing).len();
    p.tell(may(tool, target)).await;
    assert!(matches!(p.hear().await, Tell::Answer { answer: Answer::AllowAlways, .. }), "{target}");
    assert_eq!(w.asks(thing).len(), before, "nobody is asked again");
}

#[tokio::test]
async fn allowed_for_always_holds_when_the_program_starts_anew() {
    let folder = tempfile::tempdir().unwrap();
    let ((a, mut programs), (b, mut others)) = (Puppet::new("a", Duration::ZERO), Puppet::new("b", Duration::ZERO));
    let mut host = Here::start(folder.path(), &[&a, &b]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "test it").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    let (test, clean, git) = ((Tool::Run, "npm test"), (Tool::Run, "npm run clean"), Tool::Other("git push".into()));
    asked(&mut w, &mut p, thing, test.clone(), Answer::AllowAlways).await;
    asked(&mut w, &mut p, thing, clean.clone(), Answer::Allow).await;
    asked(&mut w, &mut p, thing, (git.clone(), ""), Answer::AllowAlways).await;
    // It does not say what it would write.
    asked(&mut w, &mut p, thing, (Tool::Write, ""), Answer::AllowAlways).await;
    // Nor what it is at all.
    asked(&mut w, &mut p, thing, (Tool::Other(String::new()), ""), Answer::AllowAlways).await;
    // A program that asks again although it was told gets the same answer.
    goes(&mut w, &mut p, thing, test.clone()).await;
    p.end(key, Why::Done).await;
    w.ended(thing, 1).await;
    p.leaves().await;
    for restarted in [false, true] {
        if restarted {
            drop(host);
            host = Here::start(folder.path(), &[&a, &b]);
            w = Window::open(folder.path());
            w.look_at(thing).await;
        }
        w.say(thing, "again").await;
        let mut p = programs.next().await;
        let key = p.begin().await;
        goes(&mut w, &mut p, thing, test.clone()).await;
        goes(&mut w, &mut p, thing, (git.clone(), "")).await;
        // Everything else is asked: what was allowed once, what is only alike, and what nobody could see.
        for other in [
            clean.clone(),
            (Tool::Run, "npm test --all"),
            (Tool::Write, "npm test"),
            (Tool::Write, ""),
            (Tool::Other(String::new()), ""),
        ] {
            asked(&mut w, &mut p, thing, other, Answer::Deny).await;
        }
        p.end(key, Why::Done).await;
        w.ended(thing, if restarted { 3 } else { 2 }).await;
    }
    // It was said to that agent, and in that thread.
    w.say_to(thing, "you too", "b").await;
    let mut other = others.next().await;
    other.begin().await;
    asked(&mut w, &mut other, thing, test.clone(), Answer::Deny).await;
    let second = w.thread_with(pick_of("a")).await;
    w.say(second, "test it").await;
    let mut p = programs.next().await;
    p.begin().await;
    asked(&mut w, &mut p, second, test.clone(), Answer::AllowAlways).await;
    // Who lets agents only read is asked again.
    w.ok(Act::Rights(Rights::Reads)).await;
    asked(&mut w, &mut p, second, test, Answer::Deny).await;
}

/// "Run command" may be another command each time. Its program hears the yes for always and does with it what it does.
#[tokio::test]
async fn a_yes_to_a_title_is_not_one_to_the_next_command_with_that_title() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", Duration::ZERO);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "test it").await;
    let mut p = programs.next().await;
    p.begin().await;
    let titled = |why: &str| {
        let kind = AskKind::Permission { tool: Tool::Run, target: "Run command".into(), always: true };
        Event::Ask { key: why.into(), kind, text: "May I?".into(), why: why.into(), wants: Wants::Title, helper: None }
    };
    for (n, command) in ["npm test", "rm -r old"].into_iter().enumerate() {
        p.tell(titled(command)).await;
        w.until("a question", |w| w.asks(thing).len() == n + 1).await;
        let ask = w.asks(thing).last().unwrap().id;
        w.ok(Act::Answer { ask, answer: Answer::AllowAlways }).await;
        assert!(matches!(p.hear().await, Tell::Answer { answer: Answer::AllowAlways, .. }));
    }
    // Nor is what was cut taken for the whole.
    let long = (Tool::Web, "https://a.test/…");
    asked(&mut w, &mut p, thing, long.clone(), Answer::AllowAlways).await;
    asked(&mut w, &mut p, thing, long, Answer::Deny).await;
}

/// One press, and it is asked again: by Nova at once, and by a program that kept the yes itself with the next message.
#[tokio::test]
async fn what_was_allowed_for_always_can_be_taken_back() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", Duration::ZERO);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "test it").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    let test = (Tool::Run, "npm test");
    asked(&mut w, &mut p, thing, test.clone(), Answer::Allow).await;
    assert!(!w.thing(thing).allowed, "once is not for always");
    asked(&mut w, &mut p, thing, test.clone(), Answer::AllowAlways).await;
    w.until("its row says so", |w| w.thing(thing).allowed).await;
    goes(&mut w, &mut p, thing, test.clone()).await;
    w.ok(Act::Disallow { thing }).await;
    w.until("its row says so", |w| !w.thing(thing).allowed).await;
    asked(&mut w, &mut p, thing, test.clone(), Answer::AllowAlways).await;
    w.ok(Act::Disallow { thing }).await;
    p.end(key, Why::Done).await;
    w.ended(thing, 1).await;
    // The program had its yes from the person. So this one hears no more, and a new one asks.
    w.say(thing, "again").await;
    let mut next = programs.next().await;
    let key = next.begin().await;
    asked(&mut w, &mut next, thing, test.clone(), Answer::AllowAlways).await;
    next.end(key, Why::Done).await;
    w.ended(thing, 2).await;
    // And while it rests.
    w.ok(Act::Disallow { thing }).await;
    w.say(thing, "once more").await;
    let mut last = programs.next().await;
    last.begin().await;
    asked(&mut w, &mut last, thing, test, Answer::Deny).await;
}

/// Its program asks about its browser every time, only because it is made so. One yes is enough, until it is taken back.
#[tokio::test]
async fn a_yes_to_what_is_outside_holds_in_every_session_of_that_agent_until_it_is_taken_back() {
    let folder = tempfile::tempdir().unwrap();
    let ((a, mut programs), (b, mut others)) = (Puppet::new("a", Duration::ZERO), Puppet::new("b", Duration::ZERO));
    let mut host = Here::start(folder.path(), &[&a, &b]);
    let mut w = Window::open(folder.path());
    let browser = || {
        let kind = AskKind::Permission { tool: Tool::Other("Chrome".into()), target: String::new(), always: true };
        let (text, why) = ("Use Chrome, outside of Nova?".into(), String::new());
        Event::Ask { key: "k".into(), kind, text, why, wants: Wants::Outside, helper: None }
    };
    let first = w.thread_with(pick_of("a")).await;
    w.say(first, "look").await;
    let mut p = programs.next().await;
    p.begin().await;
    p.tell(browser()).await;
    w.until("a question", |w| w.asks(first).len() == 1).await;
    let ask = w.asks(first)[0].clone();
    assert_eq!(ask.wants, Wants::Outside, "the window says how far the yes goes");
    w.ok(Act::Answer { ask: ask.id, answer: Answer::AllowAlways }).await;
    assert!(matches!(p.hear().await, Tell::Answer { answer: Answer::Allow, .. }), "its program keeps none of it");
    assert!(!w.thing(first).allowed, "it is not one of that session");
    let nova = w.nova.unwrap();
    let lasting = Lasting { agent: "a".into(), tool: Tool::Other("Chrome".into()), target: String::new() };
    w.until("it stands with the computer", |w| w.things[&nova].lasting == [lasting.clone()]).await;

    drop(host);
    let _host = Here::start(folder.path(), &[&a, &b]);
    let mut w = Window::open(folder.path());
    w.until("the computer", |w| w.nova.is_some_and(|nova| w.things.contains_key(&nova))).await;
    let second = w.thread_with(pick_of("a")).await;
    w.say(second, "look").await;
    let mut p = programs.next().await;
    p.begin().await;
    p.tell(browser()).await;
    assert!(matches!(p.hear().await, Tell::Answer { answer: Answer::Allow, .. }));
    assert!(w.asks(second).is_empty());

    // It was not said to another agent, and not for a session in which the person wants to be asked.
    let third = w.thread_with(pick_of("b")).await;
    w.say_to(third, "look", "b").await;
    let mut other = others.next().await;
    other.begin().await;
    other.tell(browser()).await;
    w.until("a question", |w| w.asks(third).len() == 1).await;
    w.ok(Act::RightsHere { thing: second, rights: Some(Rights::Asks) }).await;
    p.tell(browser()).await;
    w.until("a question", |w| w.asks(second).len() == 1).await;
    let ask = w.asks(second)[0].clone();
    assert_eq!(ask.wants, Wants::Leave, "a yes there is one for that session");
    w.ok(Act::Answer { ask: ask.id, answer: Answer::Deny }).await;
    assert!(matches!(p.hear().await, Tell::Answer { answer: Answer::Deny, .. }));

    w.ok(Act::RightsHere { thing: second, rights: None }).await;
    w.ok(Act::DropLasting(lasting)).await;
    p.tell(browser()).await;
    w.until("a question", |w| w.asks(second).len() == 2).await;
}

#[tokio::test]
async fn what_its_program_does_not_let_an_agent_do_stands_with_its_session() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", Duration::ZERO);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "look").await;
    let mut p = programs.next().await;
    p.begin().await;
    p.tell(Event::Forbidden(true)).await;
    w.until("it says so", |w| w.thing(thing).forbidden.as_deref() == Some("a")).await;
    p.tell(Event::Forbidden(false)).await;
    w.until("not any more", |w| w.thing(thing).forbidden.is_none()).await;
}

/// A server of an agent wants the person to sign in somewhere. Nova opens it, for the program does not.
#[tokio::test]
async fn an_address_that_was_allowed_opens_beside_the_session_and_is_the_persons() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", Duration::ZERO);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "sign in").await;
    let mut p = programs.next().await;
    p.begin().await;
    let pages = |w: &Window| {
        let page = |it: &&Thing| matches!(it.kind, Kind::Page { .. });
        w.things.values().filter(page).cloned().collect::<Vec<_>>()
    };
    let address = "https://example.com/in?state=1";
    for (at, (target, answer, heard)) in [
        (address, Answer::Deny, Answer::Deny),
        ("file:///etc/hosts", Answer::Allow, Answer::Deny),
        (address, Answer::Allow, Answer::Allow),
    ]
    .into_iter()
    .enumerate()
    {
        assert!(pages(&w).is_empty(), "nothing opens before the person says so");
        let kind = AskKind::Permission { tool: Tool::Web, target: target.into(), always: false };
        let key = format!("{}{at}", nova_agents::OPENS);
        let (text, why) = ("Open this address?".to_owned(), String::new());
        p.tell(Event::Ask { key: key.clone(), kind, text, why, wants: Wants::Leave, helper: None }).await;
        w.until("a question", |w| w.asks(thing).len() > at).await;
        let ask = w.asks(thing).last().unwrap().id;
        w.ok(Act::Answer { ask, answer }).await;
        assert!(matches!(p.hear().await, Tell::Answer { key: of, answer } if of == key && answer == heard), "{target}");
    }
    w.until("the page", |w| !pages(w).is_empty()).await;
    let [page] = &pages(&w)[..] else { panic!("one page") };
    assert_eq!(page.kind, Kind::Page { url: address.into(), profile: Profile::Mine });
    // `from` would give its agent a right to it.
    assert_eq!((page.with, page.from), (Some(thing), None));
}

/// The program waits no longer, so nobody is asked to answer.
#[tokio::test]
async fn a_question_that_its_program_takes_back_is_over() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", Duration::ZERO);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "test it").await;
    let mut p = programs.next().await;
    p.begin().await;
    p.tell(may(Tool::Run, "npm test")).await;
    w.until("a question", |w| w.asks(thing).len() == 1 && w.thing(thing).mark == Mark::Asks).await;
    p.tell(Event::NotAsked("k".into())).await;
    w.until("its end", |w| w.asks(thing)[0].state == AskState::Over && w.thing(thing).mark != Mark::Asks).await;
    assert!(w.busy(thing), "the turn goes on");
}

/// What an agent saw outside of Nova is kept as a file, as what it saw in a page.
#[tokio::test]
async fn the_picture_of_a_step_outside_is_kept_beside_it() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", Duration::ZERO);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "look at it").await;
    let mut p = programs.next().await;
    p.begin().await;
    let call = Call {
        tool: Tool::Other("Chrome".into()),
        target: "Reading".into(),
        state: CallState::Done,
        saw: "iVBORw0KGgo=".into(),
        ..Call::default()
    };
    p.tell(Event::Call { part: "c1".into(), call }).await;
    let picture = |w: &Window| {
        w.all(thing).find_map(|it| if let Body::Call(call) = &it.body { call.picture.clone() } else { None })
    };
    w.until("its picture", |w| picture(w).is_some()).await;
    assert_eq!(std::fs::read(picture(&w).unwrap()).unwrap(), b"\x89PNG\r\n\x1a\n");
}
