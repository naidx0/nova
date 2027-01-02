//! A yes for always holds in its thread, whatever becomes of the program that asked. Nothing else gets a yes from it.
#![allow(clippy::unwrap_used)]

use crate::desk;

use desk::{puppet::*, *};
use nova_agents::{Event, Tell};
use nova_model::*;
use std::{sync::atomic::Ordering::SeqCst, time::Duration};

fn may(tool: Tool, target: &str) -> Event {
    let kind = AskKind::Permission { tool, target: target.into(), always: true };
    Event::Ask {
        key: "k".into(),
        kind,
        text: "May I?".into(),
        why: String::new(),
        wants: Wants::Leave,
        helper: None,
        site: None,
    }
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
    w.ok(Act::Rights(Rights::Asks)).await;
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
    w.ok(Act::Rights(Rights::Asks)).await;
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "test it").await;
    let mut p = programs.next().await;
    p.begin().await;
    let titled = |why: &str| {
        let kind = AskKind::Permission { tool: Tool::Run, target: "Run command".into(), always: true };
        Event::Ask {
            key: why.into(),
            kind,
            text: "May I?".into(),
            why: why.into(),
            wants: Wants::Title,
            helper: None,
            site: None,
        }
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
    w.ok(Act::Rights(Rights::Asks)).await;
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

/// A program can know the yes itself. Its turn had just ended when the person took it back, and their next message was there
/// before anybody looked.
#[tokio::test]
async fn what_is_taken_back_right_behind_a_turn_is_gone_in_the_next() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", Duration::ZERO);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    w.ok(Act::Rights(Rights::Asks)).await;
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "test it").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    let test = (Tool::Run, "npm test");
    asked(&mut w, &mut p, thing, test.clone(), Answer::AllowAlways).await;
    let at = |what: &str| folder.path().join(format!("{what}-ends"));
    std::fs::write(at("holds"), thing.to_string()).unwrap();
    p.end(key, Why::Done).await;
    w.ended(thing, 1).await;
    while !at("held").exists() {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    w.ok(Act::Disallow { thing }).await;
    w.say(thing, "again").await;
    std::fs::remove_file(at("holds")).unwrap();
    let mut next = programs.next().await;
    next.begin().await;
    asked(&mut w, &mut next, thing, test, Answer::Deny).await;
}

/// Another agent works in the talk by now, and the program of the first one is still there for what it left running.
#[tokio::test]
async fn what_is_taken_back_is_gone_for_one_that_worked_there_before() {
    let folder = tempfile::tempdir().unwrap();
    let ((a, mut programs), (b, mut others)) = (Puppet::new("a", Duration::ZERO), Puppet::new("b", Duration::ZERO));
    let _host = Here::start(folder.path(), &[&a, &b]);
    let mut w = Window::open(folder.path());
    w.ok(Act::Rights(Rights::Asks)).await;
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "test it").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    let test = (Tool::Run, "npm test");
    asked(&mut w, &mut p, thing, test.clone(), Answer::AllowAlways).await;
    p.tell(Event::Left(1, vec!["npm run dev".into()])).await;
    p.end(key, Why::Done).await;
    w.ended(thing, 1).await;
    w.say_to(thing, "and you", "b").await;
    others.next().await.answer("Yes.").await;
    w.ended(thing, 2).await;
    assert!(!p.is_gone(), "what it left running goes on");
    w.ok(Act::Disallow { thing }).await;
    w.say_to(thing, "again", "a").await;
    let mut next = programs.next().await;
    next.begin().await;
    asked(&mut w, &mut next, thing, test, Answer::Deny).await;
}

/// Taken back while a program starts: that one never heard a yes, so the next message is for it, too, and what it left running
/// goes on.
#[tokio::test]
async fn one_that_starts_while_it_is_taken_back_goes_on() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", Duration::ZERO);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    w.ok(Act::Rights(Rights::Asks)).await;
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "test it").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    asked(&mut w, &mut p, thing, (Tool::Run, "npm test"), Answer::AllowAlways).await;
    p.end(key, Why::Done).await;
    w.ended(thing, 1).await;
    p.leaves().await;
    a.slow.store(700, SeqCst);
    w.say(thing, "again").await;
    while a.starts.load(SeqCst) == 0 {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    w.ok(Act::Disallow { thing }).await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    p.tell(Event::Left(1, vec!["npm run dev".into()])).await;
    p.end(key, Why::Done).await;
    w.ended(thing, 2).await;
    w.say(thing, "go on").await;
    // Where it was ended, it hears nothing more.
    p.begin().await;
}

/// Who chose Bypass is never asked whether an agent may do something, whichever agent it is and whatever its program calls it.
/// What the agent wants to know, and a plan to read first, are questions all the same.
#[tokio::test]
async fn decided_with_bypass_nobody_is_asked_whether_an_agent_may() {
    const SIX: [&str; 6] = ["claude", "codex", "antigravity", "grok", "omp", "devin"];
    let folder = tempfile::tempdir().unwrap();
    let (puppets, programs): (Vec<_>, Vec<_>) = SIX.iter().map(|name| Puppet::new(name, Duration::ZERO)).unzip();
    let _host = Here::start(folder.path(), &puppets.iter().collect::<Vec<_>>());
    let mut w = Window::open(folder.path());
    w.ok(Act::Rights(Rights::All)).await;
    let other = |name: &str| Tool::Other(name.into());
    let page = "https://example.com/in?state=1";
    for (name, mut programs) in SIX.into_iter().zip(programs) {
        let thing = w.thread_with(pick_of(name)).await;
        w.say_to(thing, "go", name).await;
        let mut p = programs.next().await;
        p.begin().await;
        for (tool, target, wants, key) in [
            (Tool::Run, "rm -rf old", Wants::Leave, "command".to_owned()),
            (Tool::Run, "open https://example.com", Wants::Leave, "another browser".into()),
            (Tool::Write, "/etc/hosts", Wants::Leave, "file".into()),
            (other("more rights"), "the network", Wants::Leave, "rights".into()),
            (other("pay of shop"), r#"{"euros":7}"#, Wants::Leave, "server".into()),
            (other(""), "", Wants::Title, "title".into()),
            (other("Chrome"), "", Wants::Leave, "browser".into()),
            (other("the computer"), "", Wants::Leave, "computer".into()),
            (Tool::Web, page, Wants::Leave, format!("{}1", nova_agents::OPENS)),
        ] {
            let kind = AskKind::Permission { tool, target: target.into(), always: true };
            let (text, why) = ("May I?".into(), String::new());
            p.tell(Event::Ask { key: key.clone(), kind, text, why, wants, helper: None, site: None }).await;
            let told = p.hear().await;
            assert!(
                matches!(&told, Tell::Answer { key: of, answer: Answer::Allow } if *of == key),
                "{name}, {key}: {told:?}"
            );
        }
        assert!(w.asks(thing).is_empty() && w.thing(thing).mark != Mark::Asks, "{name}");
        let opened =
            |it: &&Thing| it.with == Some(thing) && it.kind == Kind::Page { url: page.into(), profile: Profile::Mine };
        w.until("the page", |w| w.things.values().filter(opened).count() == 1).await;

        let choice = AskKind::Choice { options: vec![], many: false, free: true };
        let plan = AskKind::Permission { tool: other("the plan"), target: String::new(), always: false };
        for (at, (kind, wants)) in [(choice, Wants::Word), (plan.clone(), Wants::Plan)].into_iter().enumerate() {
            let (text, why) = ("Which one?".into(), String::new());
            p.tell(Event::Ask { key: at.to_string(), kind, text, why, wants, helper: None, site: None }).await;
            w.until("a question", |w| w.asks(thing).len() == at + 1).await;
        }
        // It holds from the next question on, also in a turn that began otherwise.
        w.ok(Act::RightsHere { thing, rights: Some(Rights::Asks) }).await;
        p.tell(may(Tool::Run, "rm -rf old")).await;
        w.until("a question", |w| w.asks(thing).len() == 3).await;
    }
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
    w.ok(Act::Rights(Rights::Asks)).await;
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
        let (text, why) = ("Allow opening this address?".to_owned(), String::new());
        p.tell(Event::Ask { key: key.clone(), kind, text, why, wants: Wants::Leave, helper: None, site: None }).await;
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
    w.ok(Act::Rights(Rights::Asks)).await;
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

/// What an agent read is kept as it was then: the picture that its program gave, else the file at that moment. A file that
/// only calls itself a picture is none.
#[tokio::test]
async fn a_picture_that_was_read_is_kept_as_it_was() {
    let folder = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", Duration::ZERO);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "look at them").await;
    let mut p = programs.next().await;
    p.begin().await;
    let png = |more: &str| [b"\x89PNG\r\n\x1a\n", more.as_bytes()].concat();
    let at = |name: &str| work.path().join(name);
    std::fs::write(at("live.png"), png("first")).unwrap();
    std::fs::write(at("words.png"), "no picture").unwrap();
    std::fs::write(at("notes.md"), png("as words")).unwrap();
    let reads = |part: &str, name: &str, state, saw: &str| Event::Call {
        part: part.into(),
        call: Call {
            tool: Tool::Read,
            target: at(name).to_string_lossy().into(),
            state,
            saw: saw.into(),
            ..Call::default()
        },
    };
    p.tell(reads("c1", "live.png", CallState::Running, "")).await;
    p.tell(reads("c1", "live.png", CallState::Done, "")).await;
    p.tell(reads("c2", "live.png", CallState::Done, "iVBORw0KGgo=")).await;
    p.tell(reads("c3", "words.png", CallState::Done, "")).await;
    p.tell(reads("c4", "notes.md", CallState::Done, "")).await;
    p.tell(reads("c5", "gone.png", CallState::Done, "")).await;
    p.tell(reads("c6", "live.png", CallState::Failed, "")).await;
    let all = |w: &Window| {
        let one =
            |it: &Item| if let Body::Call(call) = &it.body { Some((call.state, call.picture.clone())) } else { None };
        w.all(thing).filter_map(one).collect::<Vec<_>>()
    };
    w.until("all of them", |w| all(w).len() == 6 && all(w)[0].0 == CallState::Done).await;
    // Written anew and said once more: it stays what was read.
    std::fs::write(at("live.png"), png("second")).unwrap();
    p.tell(reads("c1", "live.png", CallState::Done, "")).await;
    w.wait(200).await;
    let has: Vec<_> = all(&w).into_iter().map(|it| it.1.map(|it| std::fs::read(it).unwrap())).collect();
    assert_eq!(has, [Some(png("first")), Some(png("")), None, None, None, None]);
}

/// Its person sees it at another computer of theirs, by its step, and small.
#[tokio::test]
async fn a_picture_that_was_read_is_seen_from_another_computer() {
    use base64::prelude::{BASE64_STANDARD, Engine};
    let folder = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", Duration::ZERO);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "look at them").await;
    let mut p = programs.next().await;
    p.begin().await;
    let plan = work.path().join("plan.png");
    // Every dot is another one than that beside it, so it weighs what it weighs.
    let dots = image::RgbImage::from_fn(800, 500, |x, y| {
        let n = x.wrapping_mul(2_654_435_761) ^ y.wrapping_mul(1_597_334_677);
        image::Rgb([(n >> 8) as u8, (n >> 16) as u8, (n >> 24) as u8])
    });
    dots.save(&plan).unwrap();
    let anim = work.path().join("anim.gif");
    std::fs::write(&anim, [b"GIF89a".to_vec(), vec![1; 90_000]].concat()).unwrap();
    for (part, at) in [("c1", &plan), ("c2", &anim)] {
        let target = at.to_string_lossy().into();
        let call = Call { tool: Tool::Read, target, state: CallState::Done, ..Call::default() };
        p.tell(Event::Call { part: part.into(), call }).await;
    }
    let kept = |w: &Window| {
        let one = |it: &Item| {
            let Body::Call(call) = &it.body else { return None };
            Some((it.id, call.picture.clone()?))
        };
        w.all(thing).filter_map(one).collect::<Vec<_>>()
    };
    w.until("both are kept", |w| kept(w).len() == 2).await;
    let [(plan_at, plan_kept), (anim_at, _)] = kept(&w).try_into().unwrap();
    // Written anew, it stays what was read.
    std::fs::write(&plan, "something else").unwrap();
    async fn asks(w: &mut Window, thing: ThingId, item: ItemId) -> Result<FilePiece, NoCode> {
        let (got, no) = (w.got.len(), w.no.len());
        w.send(Up::Get { id: 0, get: Get::Seen { thing, item } });
        w.until("an answer", |w| w.got.len() + w.no.len() > got + no).await;
        match w.got.get(got) {
            Some(Got::File(it)) => Ok(it.clone()),
            Some(other) => panic!("{other:?}"),
            None => Err(w.no[no].code),
        }
    }
    let small = asks(&mut w, thing, plan_at).await.unwrap();
    let bytes = BASE64_STANDARD.decode(&small.piece).unwrap();
    assert!(bytes.len() <= 60 << 10 && small.size == bytes.len() as u64, "{} bytes", bytes.len());
    let it = image::load_from_memory(&bytes).unwrap();
    let bends = (it.width() * 5).abs_diff(it.height() * 8);
    assert!(it.width() <= 480 && bends <= 8, "all of it: {} by {}", it.width(), it.height());
    // One that cannot be made small is not sent large instead.
    assert_eq!(asks(&mut w, thing, anim_at).await, Err(NoCode::Failed));
    // Nothing but a picture of this very step: none of a step elsewhere, and none that is gone.
    let said = w.all(thing).next().unwrap().id;
    for (thing, item) in [(ThingId::new(), plan_at), (thing, said), (thing, ItemId::new())] {
        assert_eq!(asks(&mut w, thing, item).await, Err(NoCode::Missing));
    }
    std::fs::remove_file(plan_kept).unwrap();
    assert_eq!(asks(&mut w, thing, plan_at).await, Err(NoCode::Missing));
}

/// A day of several agents stays. Beyond that the oldest goes, and what was just read never does.
#[tokio::test]
async fn two_hundred_megabytes_of_what_was_read_stay() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", Duration::ZERO);
    let _host = Here::start(folder.path(), &[&a]);
    let seen = folder.path().join("seen");
    std::fs::create_dir_all(&seen).unwrap();
    let weighs = |name: &str, megabytes: u64, ago: u64| {
        let file = std::fs::File::create(seen.join(name)).unwrap();
        file.set_len(megabytes << 20).unwrap();
        file.set_modified(std::time::SystemTime::now() - Duration::from_secs(ago)).unwrap();
    };
    weighs("morning.png", 90, 3_000);
    weighs("noon.png", 100, 2_000);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "look at them").await;
    let mut p = programs.next().await;
    p.begin().await;
    let there = |w: &Window| {
        let one = |it: &Item| if let Body::Call(call) = &it.body { call.picture.clone() } else { None };
        w.all(thing).filter_map(one).filter(|it| std::path::Path::new(it).exists()).count()
    };
    for (n, all) in [["morning.png", "noon.png"].as_slice(), &["noon.png"]].into_iter().enumerate() {
        let call = Call {
            tool: Tool::Read,
            target: "shot.png".into(),
            state: CallState::Done,
            saw: "iVBORw0KGgo=".into(),
            ..Call::default()
        };
        p.tell(Event::Call { part: format!("c{n}"), call }).await;
        w.until("it is kept", |w| there(w) == n + 1).await;
        let left: Vec<_> = ["morning.png", "noon.png"].into_iter().filter(|it| seen.join(it).exists()).collect();
        assert_eq!(left, all);
        weighs("evening.png", 11, 1_000);
    }
}

/// The same of what a helper read.
#[tokio::test]
async fn a_picture_that_a_helper_read_is_kept_too() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", Duration::ZERO);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "send somebody").await;
    let mut p = programs.next().await;
    p.begin().await;
    let sent = Call { tool: Tool::Agent, target: "Look".into(), state: CallState::Running, ..Call::default() };
    p.tell(Event::Call { part: "h".into(), call: sent }).await;
    let read = Call {
        tool: Tool::Read,
        target: "shot.png".into(),
        state: CallState::Done,
        saw: "iVBORw0KGgo=".into(),
        ..Call::default()
    };
    let event = Box::new(Event::Call { part: "c1".into(), call: read });
    p.tell(Event::Helper { part: "h".into(), event }).await;
    w.until("the helper", |w| w.things.values().any(|it| it.from == Some(thing))).await;
    let helper = w.things.values().find(|it| it.from == Some(thing)).unwrap().id;
    w.look_at(helper).await;
    let picture = |w: &Window| {
        w.all(helper).find_map(|it| if let Body::Call(call) = &it.body { call.picture.clone() } else { None })
    };
    w.until("its picture", |w| picture(w).is_some()).await;
    assert_eq!(std::fs::read(picture(&w).unwrap()).unwrap(), b"\x89PNG\r\n\x1a\n");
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
