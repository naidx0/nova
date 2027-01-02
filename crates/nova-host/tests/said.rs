//! What a person said, and what became of it, with an agent that the test moves by hand.
#![allow(clippy::unwrap_used)]

use crate::desk;

use desk::{puppet::*, *};
use nova_agents::{Event, Tell};
use nova_host::Limits;
use nova_model::*;
use std::{
    sync::atomic::Ordering::SeqCst,
    time::{Duration, Instant},
};
use tokio::time::{sleep, timeout};

const NONE: Duration = Duration::ZERO;

#[tokio::test]
async fn stopped_before_it_was_handed_over_it_is_not_sent_and_the_program_stays() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "first").await;
    let mut p = programs.next().await;
    p.answer("hello").await;
    w.ended(thing, 1).await;
    // It is busy and listens to nothing, so what it is told next stays in the host.
    while p.told.len() < p.told.max_capacity() {
        let kind = AskKind::Choice { options: vec![], many: false, free: true };
        p.tell(Event::Ask {
            key: "late".into(),
            kind,
            text: "?".into(),
            why: String::new(),
            wants: Wants::Leave,
            helper: None,
            site: None,
        })
        .await;
        sleep(Duration::from_millis(5)).await;
    }
    let second = w.say(thing, "second").await;
    w.until("a turn", |w| w.sent(second) == Some(Sent::Starting)).await;
    w.ok(Act::Stop { thing }).await;
    w.ended(thing, 2).await;
    assert_eq!((w.sent(second), w.ends(thing)), (Some(Sent::NotSent), vec![Why::Done, Why::Stopped]));
    // What it would call the talk was asked with the first message.
    let heard: Vec<Tell> =
        std::iter::from_fn(|| p.told.try_recv().ok()).filter(|t| !matches!(t, Tell::Name(_))).collect();
    assert!(heard.iter().all(|t| matches!(t, Tell::Answer { .. })), "{heard:?}");
    // The same program takes the next one.
    let third = w.say(thing, "third").await;
    p.answer("here").await;
    w.ended(thing, 3).await;
    assert_eq!(w.sent(third), Some(Sent::Taken));
}

/// Its program dies: the turn ends, and a moment later it says that it is gone. What the person said in between went to the
/// dead one, and that turn failed as well.
#[tokio::test]
async fn what_is_said_right_after_its_program_died_goes_to_a_new_one() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "first").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    p.end(key, Why::CutOff).await;
    tokio::spawn(async move {
        sleep(Duration::from_millis(300)).await;
        p.tell(Event::Gone(Why::Failed("it stopped unexpectedly".into()))).await;
    });
    w.ended(thing, 1).await;
    let second = w.say(thing, "second").await;
    programs.next().await.answer("here").await;
    w.ended(thing, 2).await;
    assert_eq!((w.sent(second), w.ends(thing)), (Some(Sent::Taken), vec![Why::CutOff, Why::Done]));
}

/// It is asked what it can do when it is first used, and that takes it a while.
#[tokio::test]
async fn words_for_now_go_in_once_the_agent_said_that_it_can() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", Duration::from_millis(500));
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "first").await;
    let mut p = programs.next().await;
    p.begin().await;
    let (now, act) = say_now(thing, "not that folder!");
    w.ok(act).await;
    let told = p.hear().await;
    assert!(matches!(&told, Tell::Steer { text, .. } if text == "not that folder!"), "{told:?}");
    p.tell(Event::Steered { key: now.to_string(), taken: true }).await;
    w.until("it is in", |w| w.sent(now) == Some(Sent::Taken)).await;
}

/// It could not sign in, and by then others had decided something.
#[tokio::test]
async fn an_agent_that_could_not_start_is_told_later_what_it_missed() {
    let folder = tempfile::tempdir().unwrap();
    let ((a, mut of_a), (b, mut of_b)) = (Puppet::new("a", NONE), Puppet::new("b", NONE));
    let _host = Here::start(folder.path(), &[&a, &b]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("b")).await;
    w.say(thing, "first, for b").await;
    of_b.next().await.answer("b is here").await;
    w.ended(thing, 1).await;
    w.say_to(thing, "we use the blue design", "a").await;
    of_a.next().await.answer("blue it is").await;
    w.ended(thing, 2).await;
    b.broken.store(true, SeqCst);
    let again = w.say_to(thing, "build it", "b").await;
    w.ended(thing, 3).await;
    assert_eq!(w.sent(again), Some(Sent::NotSent));
    b.broken.store(false, SeqCst);
    // One that cannot begin leaves the one before chosen, so it is chosen anew. "Send again" is for who is chosen by then.
    w.ok(Act::Pick { id: thing, pick: pick_of("b") }).await;
    w.ok(Act::SendAgain { item: again }).await;
    let mut p = of_b.next().await;
    assert_eq!(p.resume.as_deref(), Some("b-talk"));
    let Tell::Say { text, .. } = p.hear().await else { panic!("not a message") };
    assert!(text.contains("we use the blue design") && !text.contains("b is here"), "{text:?}");
}

#[tokio::test]
async fn an_agent_that_takes_over_hears_the_end_of_a_long_answer() {
    let folder = tempfile::tempdir().unwrap();
    let ((a, mut of_a), (b, mut of_b)) = (Puppet::new("a", NONE), Puppet::new("b", NONE));
    let _host = Here::start(folder.path(), &[&a, &b]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "write the plan").await;
    of_a.next().await.answer(&format!("{} ends in żółć", "a long plan ".repeat(2_200))).await;
    w.ended(thing, 1).await;
    w.say_to(thing, "build it", "b").await;
    let about = of_b.next().await.about;
    assert!(about.ends_with("ends in żółć") && (24_000..26_000).contains(&about.len()), "{} bytes", about.len());
}

fn soon_idle() -> Limits {
    let ms = Duration::from_millis;
    Limits {
        start: ms(3_000),
        stop: ms(500),
        quiet: ms(60_000),
        idle: ms(300),
        hold: ms(300),
        page: ms(300),
        ..Limits::default()
    }
}

#[tokio::test]
async fn a_program_with_work_left_running_is_not_idle() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let host = Here::with(folder.path(), &[&a], soon_idle());
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "run the build in the background and tell me").await;
    let mut p = programs.next().await;
    p.tell(Event::Left(1, vec!["cargo build".into()])).await;
    p.answer("It runs. I will tell you.").await;
    w.ended(thing, 1).await;
    assert_eq!(w.thing(thing).background.as_ref().map(|work| work.count), Some(1));
    assert_eq!(w.thing(thing).background.as_ref().unwrap().names, ["cargo build"]);
    // It turns out to be a server, and then to run beside one.
    for serves in [true, false] {
        p.tell(Event::Serves(serves)).await;
        w.until("the row", |w| w.thing(thing).background.as_ref().is_some_and(|it| it.serves == serves)).await;
        assert_eq!(w.thing(thing).waits(), !serves);
    }
    w.wait(1_500).await;
    assert!(!p.events.is_closed(), "its program was ended in the middle of the build");
    p.tell(Event::Left(0, vec![])).await;
    p.tell(Event::Began(None)).await;
    p.words("w", "The build is done.").await;
    p.tell(Event::Ended(None, Why::Done)).await;
    w.ended(thing, 2).await;
    assert_eq!(w.words(thing).last(), Some(&"The build is done."));
    assert!(w.thing(thing).background.is_none());
    // With nothing left it is idle, and that is nobody's business.
    timeout(LONG_ENOUGH, p.events.closed()).await.expect("it stays for ever");
    w.wait(100).await;
    assert!(w.notes(thing).is_empty() && w.thing(thing).mark == Mark::Fresh);

    // The next one is ended with the host, and the thread does not go on promising.
    w.say(thing, "again").await;
    let mut p = programs.next().await;
    p.tell(Event::Left(2, vec![])).await;
    p.answer("I will tell you.").await;
    w.ended(thing, 3).await;
    drop(host);
    let _host = Here::with(folder.path(), &[&a], soon_idle());
    // The agent goes on by itself with that. Nobody has to ask it.
    let mut p = programs.next().await;
    let Tell::Say { key, text, .. } = p.hear().await else { panic!("not a message") };
    assert!(
        text.contains("Nova ended, and what you waited for") && text.contains("What you had left running"),
        "{text:?}"
    );
    w.until("the row", |w| w.thing(thing).background.is_none()).await;
    p.tell(Event::Began(Some(key.clone()))).await;
    p.words("w", "I ran it again.").await;
    p.tell(Event::Ended(Some(key), Why::Done)).await;
    w.ended(thing, 4).await;
    assert_eq!(w.words(thing).last(), Some(&"I ran it again."));
}

/// Most programs do not say what they left running, and the system does. Where nothing ran, their end says nothing that a
/// person needs. What did run is named: see `what_ends_with_an_agent_is_named`.
#[tokio::test]
async fn an_agent_that_does_not_say_what_it_left_ends_without_a_word_when_nothing_ran() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::with("a", NONE, false);
    // On Windows it has a while in which it could say what came of something.
    let _host = Here::with(folder.path(), &[&a], Limits { wakes: Duration::from_millis(300), ..soon_idle() });
    let mut w = Window::open(folder.path());
    let (talks, runs) = (w.thread_with(pick_of("a")).await, w.thread_with(pick_of("a")).await);
    w.say(talks, "hello").await;
    let mut one = programs.next().await;
    one.answer("hello").await;
    w.say(runs, "run the build").await;
    let mut two = programs.next().await;
    let key = two.begin().await;
    let call = Call {
        out: String::new(),
        tool: Tool::Run,
        target: "build &".into(),
        result: String::new(),
        state: CallState::Done,
        took: None,
        ..Call::default()
    };
    two.tell(Event::Call { part: "c".into(), call }).await;
    two.end(key, Why::Done).await;
    timeout(LONG_ENOUGH, one.events.closed()).await.expect("it stays for ever");
    timeout(LONG_ENOUGH, two.events.closed()).await.expect("it stays for ever");
    w.wait(100).await;
    assert_eq!([talks, runs].map(|it| w.notes(it).len()), [0, 0], "{:?}", w.notes(runs));
}

/// A program that rests holds its folder on Windows, and the person could not delete that for ten minutes.
#[tokio::test]
async fn a_program_that_nobody_looks_at_leaves_its_folder_soon() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::with(
        folder.path(),
        &[&a],
        Limits { unseen: Duration::from_millis(400), idle: Duration::from_secs(60), ..soon_idle() },
    );
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "hello").await;
    let mut p = programs.next().await;
    p.answer("hello").await;
    w.ended(thing, 1).await;
    w.look_at(thing).await;
    w.wait(1_200).await;
    assert!(!p.events.is_closed(), "one looks at it, so the next answer comes at once");
    w.send(Up::Close { thing });
    timeout(LONG_ENOUGH, p.events.closed()).await.expect("it holds the folder for as long as before");
    // What it left running is work.
    w.look_at(thing).await;
    w.say(thing, "build").await;
    let mut p = programs.next().await;
    assert_eq!(p.resume.as_deref(), Some("a-talk"));
    p.tell(Event::Left(1, vec!["cargo build".into()])).await;
    p.answer("It runs.").await;
    w.ended(thing, 2).await;
    w.send(Up::Close { thing });
    w.wait(1_200).await;
    assert!(!p.events.is_closed(), "its build was cut off");
}

/// Each holds 40 to 150 MB, so with many sessions open that is most of what they take. Here with room for five of them.
#[tokio::test]
async fn five_programs_stay_ready_and_the_one_that_rested_longest_goes() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::with(folder.path(), &[&a], Limits { ready: 5, ..Limits::default() });
    let mut w = Window::open(folder.path());
    let mut all = vec![];
    for n in 0..7 {
        let thing = w.thread_with(pick_of("a")).await;
        w.say(thing, "hello").await;
        let mut p = programs.next().await;
        if n == 0 {
            p.tell(Event::Left(1, vec!["cargo build".into()])).await;
        }
        p.answer("hello").await;
        w.ended(thing, 1).await;
        all.push((thing, p));
    }
    let there = |all: &[(ThingId, Program)]| all.iter().map(|(_, p)| !p.events.is_closed()).collect::<Vec<_>>();
    // The second is looked at in another window.
    let mut other = Window::open(folder.path());
    other.look_at(all[1].0).await;
    all.iter().for_each(|(thing, _)| w.send(Up::Close { thing: *thing }));
    w.wait(200).await;
    assert_eq!(there(&all), [true; 7], "one has a build that runs on, one is looked at");
    other.close().await;
    timeout(LONG_ENOUGH, all[1].1.events.closed()).await.expect("all seven stay");
    w.wait(200).await;
    assert_eq!(there(&all), [true, false, true, true, true, true, true]);
    // It goes on where it was, and then another one has rested longest.
    let thing = all[1].0;
    w.look_at(all[2].0).await;
    w.look_at(thing).await;
    w.say(thing, "and now?").await;
    let mut p = programs.next().await;
    assert_eq!(p.resume.as_deref(), Some("a-talk"));
    p.answer("here").await;
    w.ended(thing, 2).await;
    all[1].1 = p;
    w.wait(200).await;
    assert_eq!(there(&all), [true; 7], "one goes in front of the person");
    w.send(Up::Close { thing: all[2].0 });
    timeout(LONG_ENOUGH, all[2].1.events.closed()).await.expect("six are ready");
    w.wait(200).await;
    assert_eq!(there(&all), [true, true, false, true, true, true, true]);
    // The build is over, and its program is about to say so.
    all[0].1.tell(Event::Left(0, vec![])).await;
    timeout(LONG_ENOUGH, all[3].1.events.closed()).await.expect("six are ready");
    w.wait(200).await;
    assert_eq!(there(&all), [true, true, false, false, true, true, true]);
}

/// Twenty messages wait when the host starts. It does not start twenty programs at once.
#[tokio::test]
async fn many_agents_start_a_few_at_a_time() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    a.slow.store(100, SeqCst);
    let host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let mut all = vec![];
    for _ in 0..20 {
        let thing = w.thread_with(pick_of("a")).await;
        all.push(w.say(thing, "hello").await);
    }
    drop(host);
    a.starts.store(0, SeqCst);
    a.most.store(0, SeqCst);
    let _host = Here::start(folder.path(), &[&a]);
    w.until("every message", |w| all.iter().all(|i| w.sent(*i) != Some(Sent::Waiting))).await;
    let most = a.most.load(SeqCst);
    assert!((2..=4).contains(&most), "{most} programs started at once");
    drop(programs.next().await);
}

/// A command it left running ended, and it wakes just before it reads the next message.
#[tokio::test]
async fn a_message_the_agent_never_read_is_not_called_taken() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "start the build").await;
    let mut p = programs.next().await;
    p.answer("It runs.").await;
    w.ended(thing, 1).await;
    let second = w.say(thing, "then commit").await;
    w.until("it lies in the pipe", |_| p.told.len() == 1).await;
    p.tell(Event::Began(None)).await;
    p.words("w", "The build is done.").await;
    p.tell(Event::Ended(None, Why::Done)).await;
    w.until("the end of its own turn", |w| w.ends(thing).len() == 2).await;
    // It dies, and the message still lies there.
    drop(p);
    w.ended(thing, 3).await;
    assert_eq!(w.sent(second), Some(Sent::Unsure));
}

#[tokio::test]
async fn an_intervening_wake_cannot_revive_a_stopped_message() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::tools(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    let workspace = w.thing(thing).workspace;
    let page = ThingId::new();
    let kind = Kind::Page { url: "https://shop.example".into(), profile: Profile::Agents };
    w.ok(Act::Make { id: page, workspace, kind, name: Some("Till".into()) }).await;
    w.send(Up::Pages(vec![page]));
    w.say(thing, "first").await;
    let mut p = programs.next().await;
    p.answer("It runs.").await;
    w.ended(thing, 1).await;
    w.say(thing, "second").await;
    let Tell::Say { key, .. } = p.hear().await else { panic!() };
    w.ok(Act::Stop { thing }).await;
    assert!(matches!(p.hear().await, Tell::Stop));
    // The agent wakes on its own before acknowledging either the message or Stop.
    let proof = p.proof.clone();
    let run = |id| {
        let want = Want::Run { page: tools::short(page.0), program: "press(1)".into(), ask: None };
        let call = Use { proof: proof.clone(), id: uuid::Uuid::now_v7(), want };
        Up::Get { id, get: Get::Use(call) }
    };
    for (n, name) in ["First wake", "Second wake"].into_iter().enumerate() {
        p.tell(Event::Began(None)).await;
        p.words(name, name).await;
        w.until("the wake is live", |w| w.words(thing).contains(&name)).await;
        for during in [true, false] {
            if !during {
                p.tell(Event::Ended(None, Why::Done)).await;
                w.until("the intervening turn", |w| w.ends(thing).len() == n + 2).await;
            }
            let prior = w.no.len();
            w.send(run((prior + 1) as _));
            w.until("refusal or dispatch", |w| w.no.len() > prior || !w.pages.is_empty()).await;
            assert!(w.pages.is_empty(), "a request escaped Stop, wake {n}, during = {during}");
            assert_eq!(w.no[prior].words, "Your turn has ended.");
        }
    }
    p.end(key, Why::Stopped).await;
    w.ended(thing, 4).await;
    p.tell(Event::Began(None)).await;
    p.words("fresh", "Fresh wake").await;
    w.until("a fresh turn", |w| w.words(thing).contains(&"Fresh wake")).await;
    w.send(run(5));
    w.until("dispatch in the new turn", |w| !w.pages.is_empty() || w.no.len() > 4).await;
    assert_eq!(w.no.len(), 4);
    assert_eq!(w.pages[0].page, page);
    w.send(Up::Paged { id: w.pages[0].id, answer: PageAnswer { ok: true, ..Default::default() } });
    w.until("the fresh receipt", |w| !w.got.is_empty() || w.no.len() > 4).await;
    assert_eq!(w.no.len(), 4);
    p.tell(Event::Ended(None, Why::Done)).await;
    w.ended(thing, 5).await;
}

/// The agent is through, and Nova still looks at the site that it named.
#[tokio::test]
async fn a_stop_that_comes_too_late_does_not_end_the_next_message() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    let site = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = site.local_addr().unwrap().port();
    w.say(thing, "first").await;
    let mut p = programs.next().await;
    let first = p.begin().await;
    let call = Call { tool: Tool::Run, target: format!("serve {port}"), state: CallState::Done, ..Call::default() };
    p.tell(Event::Call { part: "serve".into(), call }).await;
    p.words("w", &format!("It is at http://localhost:{port}/")).await;
    p.end(first, Why::Done).await;
    let held = tokio::time::timeout(LONG_ENOUGH, site.accept()).await.expect("nobody looked at the site").unwrap();
    assert!(w.busy(thing));
    w.ok(Act::Stop { thing }).await;
    let second = w.say(thing, "second").await;
    drop(held);
    let key = p.begin().await;
    p.words("w2", "here").await;
    w.until("the second is at work", |w| w.words(thing).contains(&"here")).await;
    p.end(key, Why::Done).await;
    w.ended(thing, 2).await;
    assert_eq!((w.sent(second), w.ends(thing).last()), (Some(Sent::Taken), Some(&Why::Done)));
}

#[tokio::test]
async fn an_end_said_twice_does_not_end_the_next_message() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "first").await;
    let mut p = programs.next().await;
    let first = p.begin().await;
    w.ok(Act::Stop { thing }).await;
    assert!(matches!(p.hear().await, Tell::Stop));
    p.end(first.clone(), Why::Stopped).await;
    w.ended(thing, 1).await;
    let second = w.say(thing, "second").await;
    let key = p.begin().await;
    p.end(first, Why::Stopped).await;
    p.words("w", "here").await;
    p.end(key, Why::Done).await;
    w.ended(thing, 2).await;
    assert_eq!((w.sent(second), w.ends(thing)), (Some(Sent::Taken), vec![Why::Stopped, Why::Done]));
}

/// The driver could not put the second message into the turn, but says so only after its end.
async fn late_rejection(why: Why) {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "build").await;
    let mut p = programs.next().await;
    let first = p.begin().await;
    let (item, act) = say_now(thing, "check");
    w.ok(act).await;
    let Tell::Steer { key, .. } = p.hear().await else { panic!() };
    assert_eq!(key, item.to_string());
    p.end(first, why.clone()).await;
    w.ended(thing, 1).await;
    assert_eq!(w.sent(item), Some(Sent::Unsure));
    p.tell(Event::Steered { key, taken: false }).await;
    if why != Why::Done {
        w.until("the driver answered", |w| w.sent(item) != Some(Sent::Unsure)).await;
        assert_eq!(w.sent(item), Some(Sent::NotSent));
        assert!(!w.busy(thing));
        w.ok(Act::SendAgain { item }).await;
    }
    let Tell::Say { key, text, .. } = p.hear().await else { panic!() };
    assert_eq!(text, "check");
    p.tell(Event::Began(Some(key.clone()))).await;
    p.end(key, Why::Done).await;
    w.ended(thing, 2).await;
    assert_eq!((w.sent(item), w.ends(thing)), (Some(Sent::Taken), vec![why, Why::Done]));
}

#[tokio::test]
async fn a_late_rejection_after_failure_needs_send_again() {
    late_rejection(Why::Failed("build failed".into())).await;
}

#[tokio::test]
async fn a_late_rejection_at_the_limit_needs_send_again() {
    late_rejection(Why::Limit { until: None }).await;
}

#[tokio::test]
async fn a_late_rejection_after_success_starts_the_next_turn() {
    late_rejection(Why::Done).await;
}

mod late_receipts {
    use super::*;

    async fn steer_r(p: &mut Program) -> String {
        let told = p.hear().await;
        let Tell::Steer { key, text, .. } = told else { panic!("{told:?}") };
        assert_eq!(text, "R");
        key
    }

    async fn next_say(p: &mut Program) -> (String, String) {
        let told = p.hear().await;
        let Tell::Say { key, text, .. } = told else { panic!("{told:?}") };
        (key, text)
    }

    async fn begin(p: &mut Program, expected: &str) -> String {
        let (key, text) = next_say(p).await;
        assert_eq!(text, expected);
        p.tell(Event::Began(Some(key.clone()))).await;
        key
    }

    async fn stopped_steer(w: &mut Window, thing: ThingId, programs: &mut Programs) -> (Program, ItemId, String) {
        w.say(thing, "P").await;
        let mut p = programs.next().await;
        let first = begin(&mut p, "P").await;
        let (r, act) = say_now(thing, "R");
        w.ok(act).await;
        let old = steer_r(&mut p).await;
        w.ok(Act::Stop { thing }).await;
        assert_eq!(p.hear().await, Tell::Stop);
        p.end(first, Why::Stopped).await;
        w.ended(thing, 1).await;
        assert_eq!(w.sent(r), Some(Sent::Unsure));
        (p, r, old)
    }

    async fn retry(receipt: Option<bool>) {
        let folder = tempfile::tempdir().unwrap();
        let (a, mut programs) = Puppet::new("a", NONE);
        let _host = Here::start(folder.path(), &[&a]);
        let mut w = Window::open(folder.path());
        let thing = w.thread_with(pick_of("a")).await;
        let (mut p, r, old) = stopped_steer(&mut w, thing, &mut programs).await;

        w.ok(Act::SendAgain { item: r }).await;
        let (key, text) = next_say(&mut p).await;
        assert_eq!(text, "R");
        let v = w.say(thing, "V").await;
        w.until("retry dispatched", |w| w.sent(r) == Some(Sent::Starting)).await;
        assert_eq!(w.sent(v), Some(Sent::Waiting));
        if let Some(taken) = receipt {
            p.tell(Event::Steered { key: old, taken }).await;
        }
        // Left passes through the same event queue without acknowledging the retry.
        p.tell(Event::Left(1, vec!["build".into()])).await;
        w.until("before Began", |w| w.thing(thing).background.is_some()).await;
        let before = w.sent(r);
        p.tell(Event::Left(0, vec![])).await;
        p.tell(Event::Began(Some(key.clone()))).await;
        p.words("retry", "Retry began").await;
        w.until("after Began", |w| w.words(thing).contains(&"Retry began")).await;
        let after = w.sent(r);
        p.end(key, Why::Done).await;
        let (next, text) = next_say(&mut p).await;
        assert_eq!((before, after, text.as_str()), (Some(Sent::Starting), Some(Sent::Taken), "V"));
        p.tell(Event::Began(Some(next.clone()))).await;
        p.end(next, Why::Done).await;
        w.ended(thing, 3).await;
        assert_eq!(w.ends(thing), [Why::Stopped, Why::Done, Why::Done]);
        assert_eq!([r, v].map(|id| w.sent(id)), [Some(Sent::Taken); 2]);
    }

    #[tokio::test]
    async fn an_old_refusal_cannot_send_the_retry_twice() {
        retry(Some(false)).await;
    }

    #[tokio::test]
    async fn an_old_acceptance_cannot_take_the_retry_before_it_begins() {
        retry(Some(true)).await;
    }

    #[tokio::test]
    async fn the_retry_runs_once_without_a_receipt() {
        retry(None).await;
    }

    #[tokio::test]
    async fn an_old_acceptance_cannot_answer_a_fresh_steer_of_the_same_message() {
        let folder = tempfile::tempdir().unwrap();
        let (a, mut programs) = Puppet::new("a", NONE);
        let _host = Here::start(folder.path(), &[&a]);
        let mut w = Window::open(folder.path());
        let thing = w.thread_with(pick_of("a")).await;
        let (mut p, r, old) = stopped_steer(&mut w, thing, &mut programs).await;
        let u = w.say(thing, "U").await;
        let current = begin(&mut p, "U").await;
        w.until("U began", |w| w.sent(u) == Some(Sent::Taken)).await;
        w.ok(Act::SendAgain { item: r }).await;
        w.ok(Act::SendNow { item: r }).await;
        let fresh = steer_r(&mut p).await;
        w.until("new steer dispatched", |w| w.sent(r) == Some(Sent::Starting)).await;
        p.tell(Event::Steered { key: old, taken: true }).await;
        p.words("old", "Still working on U").await;
        w.until("past the old receipt", |w| w.words(thing).contains(&"Still working on U")).await;
        assert_eq!(w.sent(r), Some(Sent::Starting));
        p.tell(Event::Steered { key: fresh, taken: false }).await;
        assert_eq!(p.hear().await, Tell::Stop);
        p.end(current, Why::Stopped).await;
        let key = begin(&mut p, "R").await;
        p.end(key, Why::Done).await;
        w.ended(thing, 3).await;
        assert_eq!(w.ends(thing), [Why::Stopped, Why::Stopped, Why::Done]);
        assert_eq!(w.sent(r), Some(Sent::Taken));
    }

    enum Receipt {
        FreshRefusal,
        LateRefusal,
        LateAcceptance,
    }

    async fn priority(receipt: Receipt) {
        let folder = tempfile::tempdir().unwrap();
        let (a, mut programs) = Puppet::new("a", NONE);
        let _host = Here::start(folder.path(), &[&a]);
        let mut w = Window::open(folder.path());
        let thing = w.thread_with(pick_of("a")).await;
        w.say(thing, "P").await;
        let mut p = programs.next().await;
        let first = begin(&mut p, "P").await;
        let u = w.say(thing, "U").await;
        let v = w.say(thing, "V").await;
        let r = w.say(thing, "R").await;
        assert_eq!([u, v, r].map(|id| w.sent(id)), [Some(Sent::Waiting); 3]);
        w.ok(Act::SendNow { item: r }).await;
        let key = steer_r(&mut p).await;
        let mut ends = vec![];
        let remaining: &[&str] = if matches!(receipt, Receipt::FreshRefusal) {
            p.tell(Event::Steered { key, taken: false }).await;
            assert_eq!(p.hear().await, Tell::Stop);
            p.end(first, Why::Stopped).await;
            ends.push(Why::Stopped);
            &["R", "U", "V"]
        } else {
            p.end(first, Why::Done).await;
            let current = begin(&mut p, "U").await;
            w.until("U began", |w| w.sent(u) == Some(Sent::Taken)).await;
            assert_eq!((w.sent(r), w.sent(v)), (Some(Sent::Unsure), Some(Sent::Waiting)));
            let taken = matches!(receipt, Receipt::LateAcceptance);
            p.tell(Event::Steered { key, taken }).await;
            p.words("u", "U continues").await;
            w.until("past the receipt", |w| w.words(thing).contains(&"U continues")).await;
            assert_eq!(w.sent(r), Some(if taken { Sent::Taken } else { Sent::Waiting }));
            p.end(current, Why::Done).await;
            ends.extend([Why::Done, Why::Done]);
            if taken { &["V"] } else { &["R", "V"] }
        };
        for expected in remaining {
            let key = begin(&mut p, expected).await;
            p.end(key, Why::Done).await;
            ends.push(Why::Done);
        }
        w.ended(thing, ends.len()).await;
        assert_eq!(w.ends(thing), ends);
        assert_eq!([u, v, r].map(|id| w.sent(id)), [Some(Sent::Taken); 3]);
    }

    #[tokio::test]
    async fn a_late_refusal_preserves_send_now_priority_without_stopping_u() {
        priority(Receipt::LateRefusal).await;
    }

    #[tokio::test]
    async fn a_late_acceptance_leaves_only_v_queued() {
        priority(Receipt::LateAcceptance).await;
    }

    #[tokio::test]
    async fn a_fresh_refusal_stops_p_and_puts_r_first() {
        priority(Receipt::FreshRefusal).await;
    }

    /// One works, R is for it and has reached it, and what waits is for another agent.
    async fn has_both(w: &mut Window, programs: &mut Programs) -> (ThingId, Program, [String; 2], [ItemId; 2]) {
        let thing = w.thread_with(pick_of("a")).await;
        w.say(thing, "P").await;
        let mut p = programs.next().await;
        let first = begin(&mut p, "P").await;
        let u = w.say_to(thing, "U", "b").await;
        let (r, mut act) = say_now(thing, "R");
        let Act::Say { pick, .. } = &mut act else { unreachable!() };
        *pick = Some(pick_of("a"));
        w.ok(act).await;
        let key = steer_r(&mut p).await;
        (thing, p, [first, key], [r, u])
    }

    /// Its turn is over, and it has not said yet what became of R.
    async fn another_is_next(w: &mut Window, programs: &mut Programs) -> (ThingId, Program, String, [ItemId; 2]) {
        let (thing, p, [first, key], both) = has_both(w, programs).await;
        p.end(first, Why::Done).await;
        w.until("the end of its turn", |w| w.ends(thing).len() == 1).await;
        assert_eq!(w.sent(both[0]), Some(Sent::Unsure));
        (thing, p, key, both)
    }

    /// A program of this agent begins, reads this and is done with it.
    async fn reads(programs: &mut Programs, words: &str) {
        let mut p = programs.next().await;
        let (key, text) = next_say(&mut p).await;
        // What was said here before it came stands before that.
        assert!(text.ends_with(words), "{text}");
        p.tell(Event::Began(Some(key.clone()))).await;
        p.end(key, Why::Done).await;
    }

    #[tokio::test]
    async fn a_refusal_right_after_the_end_counts_though_another_agent_is_next() {
        let folder = tempfile::tempdir().unwrap();
        let ((a, mut of_a), (b, mut of_b)) = (Puppet::new("a", NONE), Puppet::new("b", NONE));
        let _host = Here::start(folder.path(), &[&a, &b]);
        let mut w = Window::open(folder.path());
        let (thing, p, key, both) = another_is_next(&mut w, &mut of_a).await;
        p.tell(Event::Steered { key, taken: false }).await;
        // It waits again, behind what was written before it.
        reads(&mut of_b, "U").await;
        reads(&mut of_a, "R").await;
        w.ended(thing, 3).await;
        assert_eq!(both.map(|id| w.sent(id)), [Some(Sent::Taken); 2]);
    }

    /// Claude Code does it so: what it has not read at the end of a turn begins one of its own.
    #[tokio::test]
    async fn what_it_reads_right_after_the_end_it_answers_before_another_agent_begins() {
        let folder = tempfile::tempdir().unwrap();
        let ((a, mut of_a), (b, mut of_b)) = (Puppet::new("a", NONE), Puppet::new("b", NONE));
        let _host = Here::start(folder.path(), &[&a, &b]);
        let mut w = Window::open(folder.path());
        let (thing, p, key, both) = another_is_next(&mut w, &mut of_a).await;
        p.tell(Event::Began(None)).await;
        p.tell(Event::Steered { key, taken: true }).await;
        p.words("r", "R is done").await;
        w.until("its answer", |w| w.words(thing).contains(&"R is done")).await;
        assert!(of_b.none());
        p.tell(Event::Ended(None, Why::Done)).await;
        reads(&mut of_b, "U").await;
        w.ended(thing, 3).await;
        assert_eq!(both.map(|id| w.sent(id)), [Some(Sent::Taken); 2]);
    }

    #[tokio::test]
    async fn without_a_receipt_another_agent_begins_all_the_same() {
        let folder = tempfile::tempdir().unwrap();
        let ((a, mut of_a), (b, mut of_b)) = (Puppet::new("a", NONE), Puppet::new("b", NONE));
        let _host = Here::start(folder.path(), &[&a, &b]);
        let mut w = Window::open(folder.path());
        let (thing, mut p, _, both) = another_is_next(&mut w, &mut of_a).await;
        reads(&mut of_b, "U").await;
        p.gone().await;
        w.ended(thing, 2).await;
        assert_eq!(both.map(|id| w.sent(id)), [Some(Sent::Unsure), Some(Sent::Taken)]);
    }

    /// It was stopped for somebody else, and begins one more turn with what it had not read, as Claude Code does.
    async fn stops_and_begins_again(mut p: Program, [first, key]: [String; 2]) -> Program {
        assert_eq!(p.hear().await, Tell::Stop);
        p.end(first, Why::Stopped).await;
        p.tell(Event::Began(None)).await;
        p.tell(Event::Steered { key, taken: true }).await;
        p
    }

    /// The person does not want to wait, and it was stopped for that.
    #[tokio::test]
    async fn sent_now_to_another_agent_it_waits_for_no_receipt() {
        let folder = tempfile::tempdir().unwrap();
        let ((a, mut of_a), (b, mut of_b)) = (Puppet::new("a", NONE), Puppet::new("b", NONE));
        let _host = Here::start(folder.path(), &[&a, &b]);
        let mut w = Window::open(folder.path());
        let (thing, p, keys, both) = has_both(&mut w, &mut of_a).await;
        w.ok(Act::SendNow { item: both[1] }).await;
        let mut p = stops_and_begins_again(p, keys).await;
        reads(&mut of_b, "U").await;
        p.gone().await;
        w.ended(thing, 2).await;
        assert_eq!(w.ends(thing), [Why::Stopped, Why::Done]);
        assert_eq!(both.map(|id| w.sent(id)), [Some(Sent::Unsure), Some(Sent::Taken)]);
    }

    #[tokio::test]
    async fn another_agent_that_takes_over_waits_for_no_receipt() {
        let folder = tempfile::tempdir().unwrap();
        let ((a, mut of_a), (b, mut of_b)) = (Puppet::new("a", NONE), Puppet::new("b", NONE));
        let _host = Here::start(folder.path(), &[&a, &b]);
        let mut w = Window::open(folder.path());
        let (thing, p, keys, both) = has_both(&mut w, &mut of_a).await;
        w.ok(Act::Switch { thing, pick: pick_of("b") }).await;
        let mut p = stops_and_begins_again(p, keys).await;
        let mut other = of_b.next().await;
        for words in [TAKES_OVER, "U"] {
            let (key, text) = next_say(&mut other).await;
            assert!(text.ends_with(words), "{text}");
            other.tell(Event::Began(Some(key.clone()))).await;
            other.end(key, Why::Done).await;
        }
        p.gone().await;
        w.ended(thing, 3).await;
        assert_eq!(both.map(|id| w.sent(id)), [Some(Sent::Unsure), Some(Sent::Taken)]);
    }

    /// The one that waits for that word has not begun, so one press takes it back.
    #[tokio::test]
    async fn a_stop_takes_back_the_one_that_waits_for_a_receipt() {
        let folder = tempfile::tempdir().unwrap();
        let ((a, mut of_a), (b, mut of_b)) = (Puppet::new("a", NONE), Puppet::new("b", NONE));
        let _host = Here::start(folder.path(), &[&a, &b]);
        let mut w = Window::open(folder.path());
        let (thing, p, key, [r, u]) = another_is_next(&mut w, &mut of_a).await;
        w.ok(Act::Stop { thing }).await;
        w.until("it rests", |w| !w.busy(thing)).await;
        p.tell(Event::Steered { key, taken: true }).await;
        w.until("its receipt", |w| w.sent(r) == Some(Sent::Taken)).await;
        assert_eq!(w.sent(u), Some(Sent::NotSent));
        assert!(of_b.none());
    }
}

/// One press stops all of it: what was written meanwhile does not begin by itself, or one would press again and again.
#[tokio::test]
async fn one_stop_is_enough_also_when_more_was_written() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "first").await;
    let mut p = programs.next().await;
    let first = p.begin().await;
    let ask = Event::Ask {
        helper: None,
        site: None,
        key: "q".into(),
        kind: AskKind::Choice { options: vec![], many: false, free: true },
        text: "?".into(),
        why: String::new(),
        wants: Wants::Leave,
    };
    p.tell(ask).await;
    w.until("it asks", |w| w.thing(thing).mark == Mark::Asks).await;
    // Both go into the turn that waits for an answer, which cannot take them.
    let ((second, one), (third, two)) = (say_now(thing, "second"), say_now(thing, "third"));
    w.ok(one).await;
    w.ok(two).await;
    let steers = [p.hear().await, p.hear().await];
    let [Tell::Steer { key: one, .. }, Tell::Steer { key: two, .. }] = &steers else { panic!("{steers:?}") };
    w.ok(Act::Stop { thing }).await;
    assert!(matches!(p.hear().await, Tell::Stop));
    // One comes back before the end, the other after it.
    p.tell(Event::Steered { key: one.clone(), taken: false }).await;
    p.end(first, Why::Stopped).await;
    w.ended(thing, 1).await;
    p.tell(Event::Steered { key: two.clone(), taken: false }).await;
    w.until("both can be sent again", |w| [second, third].iter().all(|it| w.sent(*it) == Some(Sent::NotSent))).await;
    w.wait(200).await;
    assert_eq!((w.thing(thing).mark, w.ends(thing)), (Mark::Seen, vec![Why::Stopped]));
    assert!(p.told.try_recv().is_err(), "it was told something after the stop");
    w.ok(Act::SendAgain { item: second }).await;
    let key = p.begin().await;
    p.end(key, Why::Done).await;
    w.ended(thing, 2).await;
    assert_eq!((w.sent(second), w.sent(third)), (Some(Sent::Taken), Some(Sent::NotSent)));
}

#[tokio::test]
async fn what_is_written_after_the_stop_goes_out_when_it_has_stopped() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "first").await;
    let mut p = programs.next().await;
    let first = p.begin().await;
    w.ok(Act::Stop { thing }).await;
    assert!(matches!(p.hear().await, Tell::Stop));
    let (other, act) = say_now(thing, "do this instead");
    w.ok(act).await;
    p.end(first, Why::Stopped).await;
    let key = p.begin().await;
    p.end(key, Why::Done).await;
    w.ended(thing, 2).await;
    assert_eq!((w.sent(other), w.ends(thing)), (Some(Sent::Taken), vec![Why::Stopped, Why::Done]));
}

/// It takes nothing into its turn, so that is stopped. The one that was pressed goes first, and no other is lost.
#[tokio::test]
async fn a_message_that_waits_is_sent_now() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "first").await;
    let mut p = programs.next().await;
    let first = p.begin().await;
    let (second, third) = (w.say(thing, "second").await, w.say(thing, "third").await);
    w.wait(100).await;
    assert_eq!([second, third].map(|it| w.sent(it)), [Some(Sent::Waiting); 2]);
    w.ok(Act::SendNow { item: third }).await;
    let told = p.hear().await;
    let Tell::Steer { key, text, .. } = &told else { panic!("{told:?}") };
    assert_eq!(text, "third");
    p.tell(Event::Steered { key: key.clone(), taken: false }).await;
    assert!(matches!(p.hear().await, Tell::Stop));
    p.end(first, Why::Stopped).await;
    for text in ["third", "second"] {
        let told = p.hear().await;
        let Tell::Say { key, text: heard, .. } = told else { panic!("{told:?}") };
        assert_eq!(heard, text);
        p.tell(Event::Began(Some(key.clone()))).await;
        p.end(key, Why::Done).await;
    }
    w.ended(thing, 3).await;
    assert_eq!(w.ends(thing), [Why::Stopped, Why::Done, Why::Done]);
    assert_eq!([second, third].map(|it| w.sent(it)), [Some(Sent::Taken); 2]);
    assert_eq!(w.no(Act::SendNow { item: third }).await, NoCode::Late);
}

/// Its program has it, and does not read it for as long as a command runs. One that can say whether it read it is asked
/// first, so nothing is stopped for what is read already. Any other is stopped, and has it next.
#[tokio::test]
async fn what_its_program_has_and_has_not_read_is_sent_now() {
    for (name, read) in [("a", false), ("a", true), ("keeps", false)] {
        let folder = tempfile::tempdir().unwrap();
        let (a, mut programs) = Puppet::new(name, NONE);
        let _host = Here::start(folder.path(), &[&a]);
        let mut w = Window::open(folder.path());
        let thing = w.thread_with(pick_of(name)).await;
        w.say(thing, "first").await;
        let mut p = programs.next().await;
        let first = p.begin().await;
        let (second, act) = say_now(thing, "second");
        w.ok(act).await;
        let told = p.hear().await;
        let Tell::Steer { key, .. } = told else { panic!("{told:?}") };
        w.until("it has it", |w| w.sent(second) == Some(Sent::Starting)).await;
        w.ok(Act::SendNow { item: second }).await;
        if name == "a" {
            assert_eq!(p.hear().await, Tell::TakeBack { key: key.clone() });
        } else {
            assert_eq!(p.hear().await, Tell::Stop);
        }
        p.tell(Event::Steered { key, taken: read }).await;
        if read {
            w.until("it was read", |w| w.sent(second) == Some(Sent::Taken)).await;
            p.end(first, Why::Done).await;
            w.ended(thing, 1).await;
            assert_eq!(w.ends(thing), [Why::Done], "nothing was stopped");
            continue;
        }
        if name == "a" {
            assert_eq!(p.hear().await, Tell::Stop);
        }
        p.end(first, Why::Stopped).await;
        let told = p.hear().await;
        let Tell::Say { key, text, .. } = told else { panic!("{told:?}") };
        assert_eq!(text, "second", "{name}");
        p.tell(Event::Began(Some(key.clone()))).await;
        p.end(key, Why::Done).await;
        w.ended(thing, 2).await;
        assert_eq!((w.ends(thing), w.sent(second)), (vec![Why::Stopped, Why::Done], Some(Sent::Taken)), "{name}");
    }
}

#[tokio::test]
async fn sent_now_it_goes_into_the_turn_when_its_agent_takes_it() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "first").await;
    let mut p = programs.next().await;
    let first = p.begin().await;
    let second = w.say(thing, "second").await;
    w.ok(Act::SendNow { item: second }).await;
    let told = p.hear().await;
    let Tell::Steer { key, .. } = &told else { panic!("{told:?}") };
    p.tell(Event::Steered { key: key.clone(), taken: true }).await;
    w.until("it went in", |w| w.sent(second) == Some(Sent::Taken)).await;
    p.end(first, Why::Done).await;
    w.ended(thing, 1).await;
    w.wait(100).await;
    assert_eq!(w.ends(thing), [Why::Done]);
    assert!(p.told.try_recv().is_err(), "nothing was stopped");
}

/// It waited for the turn, and now it is to be read. Its program takes it and says nothing more, because a step runs: that
/// one is left for it, and it is not read whenever the step is through.
#[tokio::test]
async fn sent_now_out_of_the_waiting_ones_it_does_not_wait_for_the_step_that_runs() {
    for name in ["a", "keeps"] {
        let folder = tempfile::tempdir().unwrap();
        let (a, mut programs) = Puppet::new(name, NONE);
        let _host = Here::start(folder.path(), &[&a]);
        let mut w = Window::open(folder.path());
        let thing = w.thread_with(pick_of(name)).await;
        w.say(thing, "first").await;
        let mut p = programs.next().await;
        let first = p.begin().await;
        let second = w.say(thing, "second").await;
        w.wait(100).await;
        assert_eq!(w.sent(second), Some(Sent::Waiting), "{name}");
        w.ok(Act::SendNow { item: second }).await;
        let told = p.hear().await;
        let Tell::Steer { key, .. } = told else { panic!("{name}: {told:?}") };
        if name == "a" {
            assert_eq!(p.hear().await, Tell::TakeBack { key: key.clone() });
            p.tell(Event::Steered { key, taken: false }).await;
            assert_eq!(p.hear().await, Tell::Stop);
        } else {
            assert_eq!(p.hear().await, Tell::Stop);
            p.tell(Event::Steered { key, taken: false }).await;
        }
        p.end(first, Why::Stopped).await;
        let told = p.hear().await;
        let Tell::Say { key, text, .. } = told else { panic!("{name}: {told:?}") };
        assert_eq!(text, "second", "{name}");
        p.tell(Event::Began(Some(key.clone()))).await;
        p.end(key, Why::Done).await;
        w.ended(thing, 2).await;
        assert_eq!((w.ends(thing), w.sent(second)), (vec![Why::Stopped, Why::Done], Some(Sent::Taken)), "{name}");
    }
}

/// It is named while it still waits, or in the moment in which it is handed over. A step that runs would hold it up, so its
/// program is asked for it back, and the turn makes way.
#[tokio::test]
async fn sent_now_a_step_does_not_hold_it_up_however_soon_that_is_said() {
    for pause in [0, 0, 0, 1, 2, 5, 20] {
        let folder = tempfile::tempdir().unwrap();
        let (a, mut programs) = Puppet::new("a", NONE);
        let _host = Here::start(folder.path(), &[&a]);
        let mut w = Window::open(folder.path());
        let thing = w.thread_with(pick_of("a")).await;
        w.say(thing, "first").await;
        let mut p = programs.next().await;
        let first = p.begin().await;
        let (second, act) = say_now(thing, "second");
        w.ok(act).await;
        w.wait(pause).await;
        w.ok(Act::SendNow { item: second }).await;
        let told = p.hear().await;
        let Tell::Steer { key, .. } = told else { panic!("{pause}: {told:?}") };
        assert_eq!(p.hear().await, Tell::TakeBack { key: key.clone() }, "{pause}");
        p.tell(Event::Steered { key, taken: false }).await;
        assert_eq!(p.hear().await, Tell::Stop, "{pause}");
        p.end(first, Why::Stopped).await;
        let told = p.hear().await;
        let Tell::Say { key, text, .. } = told else { panic!("{pause}: {told:?}") };
        assert_eq!(text, "second", "{pause}");
        p.tell(Event::Began(Some(key.clone()))).await;
        p.end(key, Why::Done).await;
        w.ended(thing, 2).await;
        assert_eq!(w.sent(second), Some(Sent::Taken), "{pause}");
    }
}

/// Claude Code moves a long command behind its turn and reads the words after that, within about a second. The turn is not
/// stopped before, whether it can give words back or not, and whether it had them already when they were to be read now.
#[tokio::test]
async fn sent_now_its_program_has_the_time_to_move_a_command_behind_the_turn() {
    let one = async |name: &'static str, pause: Option<u64>| {
        let folder = tempfile::tempdir().unwrap();
        let (a, mut programs) = Puppet::new(name, NONE);
        let _host = Here::start(folder.path(), &[&a]);
        let mut w = Window::open(folder.path());
        let thing = w.thread_with(pick_of(name)).await;
        w.say(thing, "first").await;
        let mut p = programs.next().await;
        let first = p.begin().await;
        let (second, act) = say_now(thing, "second");
        w.ok(act).await;
        let mut told = None;
        match pause {
            Some(pause) => w.wait(pause).await,
            None => told = Some(p.hear().await),
        }
        w.ok(Act::SendNow { item: second }).await;
        let told = if let Some(told) = told { told } else { p.hear().await };
        let Tell::Steer { key, .. } = told else { panic!("{name}, {pause:?}: {told:?}") };
        w.wait(1_000).await;
        assert!(p.told.try_recv().is_err(), "{name}, {pause:?}: it has its time");
        p.tell(Event::Steered { key, taken: true }).await;
        w.until("it was read", |w| w.sent(second) == Some(Sent::Taken)).await;
        w.wait(1_000).await;
        assert!(p.told.try_recv().is_err(), "{name}, {pause:?}: nothing is stopped for what was read");
        p.end(first, Why::Done).await;
        w.ended(thing, 1).await;
        assert_eq!(w.ends(thing), [Why::Done], "{name}, {pause:?}");
    };
    for name in ["a", "keeps"] {
        for pause in [Some(0), Some(1), Some(5), Some(20), None] {
            one(name, pause).await;
        }
    }
}

/// "Send now" while the same words are just going there: they go once, and its program still has the time to read them.
#[tokio::test]
async fn sent_now_as_it_is_handed_over_its_program_still_has_its_time() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "first").await;
    let mut p = programs.next().await;
    for n in 0..40 {
        let turn = p.begin().await;
        let (second, act) = say_now(thing, "second");
        w.send(Up::Do(Do { id: ActId::new(), act }));
        w.send(Up::Do(Do { id: ActId::new(), act: Act::SendNow { item: second } }));
        let told = p.hear().await;
        let Tell::Steer { key, .. } = told else { panic!("{n}: {told:?}") };
        w.wait(150).await;
        assert_eq!(p.told.try_recv().ok(), None, "{n}: it had no time to read it");
        p.tell(Event::Steered { key, taken: true }).await;
        w.until("it was read", |w| w.sent(second) == Some(Sent::Taken)).await;
        p.end(turn, Why::Done).await;
        w.ended(thing, n + 1).await;
        w.say(thing, "go on").await;
    }
}

/// It reads just before its time is over, or just after, while it is asked for the words or stopped for them already. They were
/// read, so they are said to nobody a second time.
#[tokio::test]
async fn sent_now_words_that_were_read_at_the_last_moment_are_not_said_twice() {
    for (name, late) in [("a", false), ("a", true), ("keeps", false), ("keeps", true)] {
        let folder = tempfile::tempdir().unwrap();
        let (a, mut programs) = Puppet::new(name, NONE);
        let _host = Here::start(folder.path(), &[&a]);
        let mut w = Window::open(folder.path());
        let thing = w.thread_with(pick_of(name)).await;
        w.say(thing, "first").await;
        let mut p = programs.next().await;
        let first = p.begin().await;
        let (second, act) = say_now(thing, "second");
        w.ok(act).await;
        let told = p.hear().await;
        let Tell::Steer { key, .. } = told else { panic!("{name}, {late}: {told:?}") };
        w.ok(Act::SendNow { item: second }).await;
        let mut stopped = false;
        if late {
            // 1.5 s, and a tenth more.
            match p.hear().await {
                Tell::TakeBack { .. } => assert_eq!(name, "a"),
                Tell::Stop => stopped = true,
                other => panic!("{name}: {other:?}"),
            }
            w.wait(100).await;
        } else {
            w.wait(1_400).await;
        }
        p.tell(Event::Steered { key, taken: true }).await;
        w.until("it was read", |w| w.sent(second) == Some(Sent::Taken)).await;
        assert_eq!(stopped, late && name == "keeps", "{name}, {late}");
        w.wait(400).await;
        assert!(p.told.try_recv().is_err(), "{name}, {late}: nothing more is done for what was read");
        let why = if stopped { Why::Stopped } else { Why::Done };
        p.end(first, why.clone()).await;
        w.ended(thing, 1).await;
        w.wait(300).await;
        assert!(p.told.try_recv().is_err(), "{name}, {late}: it was said twice");
        assert_eq!((w.ends(thing), w.sent(second)), (vec![why], Some(Sent::Taken)), "{name}, {late}");
        assert!(!w.busy(thing), "{name}, {late}");
    }
}

/// One that never says that it read them, and cannot give them back, makes way when its time is over.
#[tokio::test]
async fn sent_now_a_turn_that_does_not_read_is_stopped_when_its_time_is_over() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("keeps", NONE);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("keeps")).await;
    w.say(thing, "first").await;
    let mut p = programs.next().await;
    p.begin().await;
    let (second, act) = say_now(thing, "second");
    w.ok(act).await;
    let told = p.hear().await;
    assert!(matches!(told, Tell::Steer { .. }), "{told:?}");
    let began = std::time::Instant::now();
    w.ok(Act::SendNow { item: second }).await;
    // A second press does not begin the time again.
    w.wait(700).await;
    w.ok(Act::SendNow { item: second }).await;
    assert_eq!(p.hear().await, Tell::Stop);
    let took = began.elapsed().as_millis();
    assert!((1_400..2_100).contains(&took), "{took} ms");
}

/// How often it was told since it was asked last that its turn is over. A message may be on its way to it meanwhile.
fn over(p: &mut Program) -> usize {
    let mut all = vec![];
    while let Ok(told) = p.told.try_recv() {
        all.push(told);
    }
    all.iter().filter(|it| **it == Tell::Over).count()
}

/// A server printed something after the end, and with that a turn began that nobody ends. The next message does not wait
/// for it. A turn of its own in which the agent speaks is one that it does wait for, and so is one that nobody waits for.
#[tokio::test]
async fn a_turn_that_nobody_asked_for_and_that_says_nothing_holds_no_message_back() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let limits = Limits { nobody: Duration::from_millis(400), ..Limits::default() };
    let _host = Here::with(folder.path(), &[&a], limits);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "first").await;
    let mut p = programs.next().await;
    p.answer("It runs.").await;
    w.ended(thing, 1).await;
    let server = Call { tool: Tool::Run, target: "server.py".into(), state: CallState::Running, ..Call::default() };
    let prints = |n: usize| Event::Call { part: "s".into(), call: Call { out: "GET /\n".repeat(n), ..server.clone() } };

    p.tell(Event::Began(None)).await;
    p.words("w", "I look at something.").await;
    p.tell(prints(1)).await;
    // Else the message may go out first, and `over` would take it for nothing.
    w.until("its words", |w| w.words(thing).len() == 2).await;
    let second = w.say(thing, "second").await;
    w.wait(900).await;
    assert_eq!(over(&mut p), 0, "it was in the middle of a sentence");
    p.tell(Event::Ended(None, Why::Done)).await;
    p.answer("Second.").await;
    w.ended(thing, 3).await;

    p.tell(Event::Began(None)).await;
    p.tell(prints(1)).await;
    w.wait(900).await;
    assert_eq!(over(&mut p), 0, "nobody waits for it");
    let third = w.say(thing, "third").await;
    p.tell(prints(2)).await;
    assert_eq!(p.hear().await, Tell::Over);
    p.tell(Event::Call { part: "s".into(), call: Call { behind: true, ..server.clone() } }).await;
    p.tell(Event::Ended(None, Why::Done)).await;
    p.answer("Third.").await;
    w.ended(thing, 5).await;
    assert_eq!([second, third].map(|it| w.sent(it)), [Some(Sent::Taken); 2]);
    assert_eq!(w.words(thing).last(), Some(&"Third."));
}

#[tokio::test]
async fn while_its_helpers_work_the_list_says_so() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "look at both").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    let (target, result) = ("the old parser".into(), String::new());
    let call = Call {
        out: String::new(),
        tool: Tool::Agent,
        target,
        result,
        state: CallState::Running,
        took: None,
        ..Call::default()
    };
    p.tell(Event::Call { part: "c".into(), call: call.clone() }).await;
    w.until("helpers", |w| w.thing(thing).mark == Mark::Working { work: Work::Help }).await;
    assert_eq!(w.thing(thing).line, "Asking a helper: the old parser");
    // Words can arrive before a helper finishes. The running call keeps the line until its own end.
    p.words("w", "Both are fine.").await;
    w.until("words during the call", |w| w.words(thing) == ["Both are fine."]).await;
    assert_eq!(w.thing(thing).mark, Mark::Working { work: Work::Help });
    assert_eq!(w.thing(thing).line, "Asking a helper: the old parser");
    let call = Call { state: CallState::Done, took: Some(10), ..call };
    p.tell(Event::Call { part: "c".into(), call }).await;
    w.until("its own words", |w| w.thing(thing).mark == Mark::Working { work: Work::Think }).await;
    p.end(key, Why::Done).await;
    w.ended(thing, 1).await;
}

/// Newer models of Codex ask in passing: the question stands, whatever comes after it, and the answer is said.
#[tokio::test]
async fn a_question_in_passing_stands_until_it_is_answered() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "make a drink").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    let ask = |text: &str| Event::Question { text: text.into(), options: vec!["Tea".into(), "Coffee".into()] };
    p.tell(ask("Tea or coffee?")).await;
    p.words("1", "I look for cups meanwhile").await;
    w.until("both", |w| w.asks(thing).len() == 1 && w.words(thing).len() == 1).await;
    // It works, and still it is the person who is needed.
    assert_eq!((w.thing(thing).mark, &*w.thing(thing).line), (Mark::Asks, "Tea or coffee?"));
    let draft = DraftId::of(thing, uuid::Uuid::from_u128(2));
    let saved =
        DoDraft { thing, draft, on: "Phone".into(), text: "You".into(), again: false, over: vec![], last: None };
    w.ok(Act::Draft(saved.clone())).await;
    w.until("saved", |w| w.drafts.contains_key(&draft)).await;
    let before = w.drafts[&draft].clone();
    let first = w.asks(thing)[0].id;
    w.ok(Act::Answer { ask: first, answer: Answer::Picked(vec![1]) }).await;
    let told = p.hear().await;
    let Tell::Steer { key: steer, text, .. } = &told else { panic!("{told:?}") };
    assert_eq!(text, "You asked: Tea or coffee?\nMy answer: Coffee");
    p.tell(Event::Steered { key: steer.clone(), taken: true }).await;
    p.words("2", "Coffee it is").await;
    w.until("it goes on", |w| matches!(w.thing(thing).mark, Mark::Working { .. })).await;

    // The turn ends before the person came to it.
    p.tell(ask("And in which cup?")).await;
    p.end(key, Why::Done).await;
    w.until("the end", |w| w.ends(thing) == [Why::Done]).await;
    assert_eq!((w.thing(thing).mark, &w.asks(thing)[1].state), (Mark::Asks, &AskState::Open));
    let second = w.asks(thing)[1].id;
    w.ok(Act::Answer { ask: second, answer: Answer::Words("the blue one".into()) }).await;
    let told = p.hear().await;
    let Tell::Say { key, text, .. } = told else { panic!("{told:?}") };
    assert_eq!(text, "You asked: And in which cup?\nMy answer: the blue one");
    p.tell(Event::Began(Some(key))).await;

    // What nobody could press an answer to is said, and nothing of it is lost.
    p.tell(Event::Question { text: "Which one?".into(), options: vec!["x".repeat(300)] }).await;
    w.until("the words", |w| w.words(thing).last().is_some_and(|it| it.starts_with("Which one?\n- xxx"))).await;
    assert_eq!(w.asks(thing).len(), 2);
    assert_eq!(w.drafts[&draft], before);
    w.ok(Act::Draft(DoDraft { text: String::new(), ..saved })).await;
    w.until("cleared", |w| !w.drafts.contains_key(&draft)).await;
    crate::drafts::check_generated(&mut w, thing, "You asked").await;
}

/// A command that runs for minutes would make the fastest model look like the slowest.
#[tokio::test]
async fn how_fast_a_model_was_counts_only_the_time_in_which_it_was_at_work() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(Pick { model: Some("big".into()), ..pick_of("a") }).await;
    let spent = || Event::Spent(Spent { output: Some(400), ..Spent::default() });
    let call = |state| Event::Call {
        part: "c".into(),
        call: Call { tool: Tool::Run, target: "cargo test".into(), state, ..Call::default() },
    };
    w.say(thing, "first").await;
    let mut p = programs.next().await;
    let began = Instant::now();
    let key = p.begin().await;
    p.words("1", "I run it.").await;
    sleep(Duration::from_millis(300)).await;
    p.tell(call(CallState::Running)).await;
    sleep(Duration::from_millis(900)).await;
    p.tell(call(CallState::Done)).await;
    p.tell(spent()).await;
    p.end(key, Why::Done).await;
    w.ended(thing, 1).await;
    let all = began.elapsed();
    // One that is stopped in the middle says nothing.
    w.say(thing, "second").await;
    let key = p.begin().await;
    p.tell(spent()).await;
    p.end(key, Why::Stopped).await;
    w.ended(thing, 2).await;

    w.send(Up::Get { id: 1, get: Get::Paces });
    w.until("how fast", |w| !w.got.is_empty()).await;
    let Got::Paces(paces) = &w.got[0] else { panic!("{:?}", w.got) };
    let [it] = &paces[..] else { panic!("{paces:?}") };
    assert_eq!((&*it.agent, &*it.model, it.tokens), ("a", "big", 400));
    let own = Duration::from_millis(it.ms);
    assert!(own >= Duration::from_millis(290) && own + Duration::from_millis(500) < all, "{own:?} of {all:?}");

    // The next message is for another model, and the program does not say its name again.
    let small = Pick { model: Some("small".into()), ..pick_of("a") };
    let (item, text, how) = (ItemId::new(), "third".into(), How::Next);
    w.ok(Act::Say { thing, item, text, files: vec![], pick: Some(small), how, chosen: vec![], by_hand: vec![] }).await;
    let key = p.begin().await;
    sleep(Duration::from_millis(50)).await;
    p.tell(spent()).await;
    p.end(key, Why::Done).await;
    w.ended(thing, 3).await;
    w.got.clear();
    w.send(Up::Get { id: 2, get: Get::Paces });
    w.until("how fast", |w| !w.got.is_empty()).await;
    let Got::Paces(paces) = &w.got[0] else { panic!("{:?}", w.got) };
    let mut tokens: Vec<_> = paces.iter().map(|it| (&*it.model, it.tokens)).collect();
    tokens.sort_unstable();
    assert_eq!(tokens, [("big", 400), ("small", 400)]);

    // What was used counts the one that was stopped as well.
    w.got.clear();
    w.send(Up::Get { id: 3, get: Get::Spent { since: 0 } });
    w.until("what was used", |w| !w.got.is_empty()).await;
    let Got::Spent(spent) = &w.got[0] else { panic!("{:?}", w.got) };
    let of =
        |model: &str| spent.iter().filter(|it| it.model == model && it.agent == "a").map(|it| it.tokens).sum::<u64>();
    assert_eq!((of("big"), of("small")), (800, 400), "{spent:?}");
}

pub(crate) mod start_stop {
    use super::*;
    use nova_agents::{Agent, Later, Session, Start};
    use nova_host::{Options, Within};
    use std::sync::{Arc, Mutex, mpsc as sync};
    use tokio::sync::mpsc;

    struct Delayed {
        programs: mpsc::UnboundedSender<Program>,
        steer: bool,
        first: Mutex<Option<sync::Receiver<()>>>,
    }

    const READY: Event = Event::Ready { resume: None, model: None };

    impl Agent for Delayed {
        fn name(&self) -> &str {
            "a"
        }

        fn look(&self) -> Later<'_, AgentInfo> {
            Box::pin(async {
                let can = Can { steer: self.steer, ..Can::default() };
                AgentInfo { name: "a".into(), signed_in: Some(true), can, ..AgentInfo::default() }
            })
        }

        fn holds(&self, _: Rights) -> bool {
            true
        }

        fn start(&self, start: Start) -> Later<'_, Session> {
            Box::pin(async move {
                let (tell, told) = mpsc::channel(8);
                let (events, heard) = mpsc::channel(8);
                let first = self.first.lock().unwrap().take();
                if first.is_none() {
                    events.try_send(READY).unwrap();
                }
                let program = Program {
                    about: start.about,
                    proof: String::new(),
                    who: vec![],
                    resume: start.resume,
                    told,
                    events,
                };
                assert!(self.programs.send(program).is_ok());
                // Stay inside the poll of the startup branch. Its first event, if any, wins before orders are polled.
                if let Some(go) = first {
                    tokio::task::block_in_place(|| go.recv_timeout(LONG_ENOUGH)).unwrap();
                }
                Session { tell, events: heard, straight: Default::default() }
            })
        }
    }

    async fn begin(program: &mut Program, expected: &str, who: &str) -> String {
        let told = program.hear().await;
        let Tell::Say { key, text, pick, .. } = told else { panic!("{told:?}") };
        assert_eq!(text, expected);
        assert_eq!(pick, pick_of(who));
        program.tell(Event::Began(Some(key.clone()))).await;
        key
    }

    async fn finish(program: &mut Program, expected: &str) {
        let key = begin(program, expected, "a").await;
        program.end(key, Why::Done).await;
    }

    pub(crate) fn delayed(
        folder: &std::path::Path,
        other: Option<Arc<Puppet>>,
    ) -> (Within, sync::Sender<()>, mpsc::UnboundedReceiver<Program>) {
        gated(folder, other, false)
    }

    fn gated(
        folder: &std::path::Path,
        other: Option<Arc<Puppet>>,
        steer: bool,
    ) -> (Within, sync::Sender<()>, mpsc::UnboundedReceiver<Program>) {
        let (programs, started) = mpsc::unbounded_channel();
        let (release, wait) = sync::channel();
        let a = Delayed { programs, steer, first: Mutex::new(Some(wait)) };
        let mut agents: Vec<Arc<dyn Agent>> = vec![Arc::new(a)];
        if let Some(other) = other {
            agents.push(other);
        }
        let options = Options {
            folder: folder.into(),
            name: "Here".into(),
            agents,
            limits: Limits::default(),
            tools: None,
            outside: vec![],
            keys: None,
        };
        // Bind the release after the host so a failed assertion frees the worker before the host waits for it.
        (Within::new(options, None), release, started)
    }

    async fn startup(stop: bool, event: Option<Event>) {
        let folder = tempfile::tempdir().unwrap();
        let (_host, go, mut started) = delayed(folder.path(), None);
        let mut w = Window::open(folder.path());
        let thing = w.thread_with(pick_of("a")).await;
        let p = w.say(thing, "P").await;
        let mut program = timeout(LONG_ENOUGH, started.recv()).await.unwrap().unwrap();
        assert_eq!(w.sent(p), Some(Sent::Waiting));
        assert!(w.busy(thing) && !w.thing(thing).waits && w.ends(thing).is_empty());
        if stop {
            w.ok(Act::Stop { thing }).await;
        }
        let before_q = (w.sent(p), w.busy(thing));
        let q = w.say(thing, "Q").await;
        assert_eq!(w.sent(q), Some(Sent::Waiting));
        if let Some(event) = &event {
            program.events.try_send(event.clone()).unwrap();
        }
        go.send(()).unwrap();

        // Observe the first claim or withdrawal, including a lost Q, without waiting for a missing Say.
        w.until("claim or withdrawal", |w| w.sent(p) == Some(Sent::Starting) || w.sent(q) != Some(Sent::Waiting)).await;
        if stop {
            assert_eq!((w.sent(p), w.sent(q)), (Some(Sent::NotSent), Some(Sent::Starting)));
            assert_eq!(before_q, (Some(Sent::NotSent), false));
            assert!(w.ends(thing).is_empty());
            if program.is_gone() {
                program.gone().await;
                program = started.try_recv().unwrap();
            }
            finish(&mut program, "Q").await;
            w.ended(thing, 1).await;
            assert_eq!((w.sent(p), w.sent(q)), (Some(Sent::NotSent), Some(Sent::Taken)));
            assert_eq!(w.ends(thing), [Why::Done]);
            w.ok(Act::SendAgain { item: p }).await;
            finish(&mut program, "P").await;
        } else if let Some(Event::Gone(why)) = event {
            program.gone().await;
            w.ended(thing, 1).await;
            assert_eq!(w.ends(thing), [why]);
            assert_eq!([p, q].map(|id| w.sent(id)), [Some(Sent::NotSent); 2]);
            assert!(started.is_empty());
            return;
        } else {
            finish(&mut program, "P").await;
            finish(&mut program, "Q").await;
        }
        w.ended(thing, 2).await;
        assert_eq!([p, q].map(|id| w.sent(id)), [Some(Sent::Taken); 2]);
        assert_eq!(w.ends(thing), [Why::Done, Why::Done]);
        assert!(started.is_empty());
        no_more(&mut program);
    }

    pub(crate) fn no_more(program: &mut Program) {
        while let Ok(told) = program.told.try_recv() {
            assert!(matches!(told, Tell::Name(_)), "{told:?}");
        }
    }

    async fn retry(who: &str) {
        let folder = tempfile::tempdir().unwrap();
        let (b, mut of_b) = Puppet::new("b", NONE);
        let (_host, go, mut of_a) = delayed(folder.path(), Some(b));
        let mut w = Window::open(folder.path());
        let thing = w.thread_with(pick_of("a")).await;
        let p = w.say(thing, "P").await;
        let mut old = timeout(LONG_ENOUGH, of_a.recv()).await.unwrap().unwrap();
        assert_eq!(w.sent(p), Some(Sent::Waiting));
        w.ok(Act::Stop { thing }).await;
        assert_eq!((w.sent(p), w.busy(thing)), (Some(Sent::NotSent), false));
        let q = w.say_to(thing, "Q", who).await;
        w.ok(Act::SendAgain { item: p }).await;
        assert_eq!([p, q].map(|id| w.sent(id)), [Some(Sent::Waiting); 2]);
        old.events.try_send(Event::Gone(Why::Failed("Old start failed.".into()))).unwrap();
        go.send(()).unwrap();
        old.gone().await;

        // Sending P again keeps its original place, even though Q was queued before the retry.
        w.until("claim or withdrawal", |w| [p, q].iter().any(|id| w.sent(*id) != Some(Sent::Waiting))).await;
        assert_eq!((w.sent(p), w.sent(q)), (Some(Sent::Starting), Some(Sent::Waiting)));
        assert!(w.ends(thing).is_empty());
        let mut fresh = if who == "a" { of_a.try_recv().unwrap() } else { of_b.next().await };
        for expected in ["P", "Q"] {
            let key = begin(&mut fresh, expected, who).await;
            fresh.end(key, Why::Done).await;
        }
        w.ended(thing, 2).await;
        assert_eq!([p, q].map(|id| w.sent(id)), [Some(Sent::Taken); 2]);
        assert_eq!(w.ends(thing), [Why::Done, Why::Done]);
        for item in w.all(thing) {
            if let Body::Ended(end) = &item.body {
                assert_eq!(end.agent, who);
            }
        }
        assert!(of_a.is_empty() && of_b.none());
        no_more(&mut fresh);
    }

    #[tokio::test]
    async fn an_old_failure_cannot_discard_an_immediate_retry_with_the_same_pick() {
        retry("a").await;
    }

    #[tokio::test]
    async fn an_old_failure_cannot_discard_an_immediate_retry_with_another_pick() {
        retry("b").await;
    }

    #[tokio::test]
    async fn send_now_for_a_stopped_message_cannot_cut_the_next_turn() {
        let folder = tempfile::tempdir().unwrap();
        let (_host, go, mut started) = delayed(folder.path(), None);
        let mut w = Window::open(folder.path());
        let thing = w.thread_with(pick_of("a")).await;
        w.send(Up::Get { id: 1, get: Get::Agents });
        w.until("the agent", |w| !w.got.is_empty()).await;
        let Got::Agents(all) = &w.got[0] else { panic!("{:?}", w.got) };
        assert!(all.iter().any(|a| a.name == "a" && a.signed_in == Some(true) && !a.can.steer));

        let p = w.say(thing, "P").await;
        let mut program = timeout(LONG_ENOUGH, started.recv()).await.unwrap().unwrap();
        let r = w.say(thing, "R").await;
        w.ok(Act::SendNow { item: r }).await;
        assert_eq!([p, r].map(|id| w.sent(id)), [Some(Sent::Waiting); 2]);
        w.ok(Act::Stop { thing }).await;
        assert_eq!([p, r].map(|id| w.sent(id)), [Some(Sent::NotSent); 2]);
        let q = w.say(thing, "Q").await;
        assert_eq!(w.sent(q), Some(Sent::Waiting));
        program.events.try_send(READY).unwrap();
        go.send(()).unwrap();
        w.until("Q claimed or withdrawn", |w| w.sent(q) != Some(Sent::Waiting)).await;
        assert_eq!(w.sent(q), Some(Sent::Starting));
        if program.is_gone() {
            program.gone().await;
            program = started.try_recv().unwrap();
        }
        let key = begin(&mut program, "Q", "a").await;

        // The answer must pass through the worker behind SendNow and Stop. A stopped turn ignores the question.
        let options = vec![Choice { label: "Yes".into(), note: String::new() }];
        let kind = AskKind::Choice { options, many: false, free: false };
        program
            .tell(Event::Ask {
                key: "q".into(),
                kind,
                text: "Continue?".into(),
                why: String::new(),
                wants: Wants::Leave,
                helper: None,
                site: None,
            })
            .await;
        tokio::select! {
            told = program.hear() => panic!("while Q was asking: {told:?}"),
            () = w.until("Q asks", |w| !w.asks(thing).is_empty()) => {}
        }
        let ask = w.asks(thing)[0].id;
        let answer = Answer::Picked(vec![0]);
        w.ok(Act::Answer { ask, answer: answer.clone() }).await;
        assert_eq!(program.hear().await, Tell::Answer { key: "q".into(), answer });
        program.end(key, Why::Done).await;
        w.ended(thing, 1).await;
        assert_eq!([p, r].map(|id| w.sent(id)), [Some(Sent::NotSent); 2]);
        assert_eq!(w.sent(q), Some(Sent::Taken));
        assert_eq!(w.ends(thing), [Why::Done]);
        assert!(started.is_empty());
        no_more(&mut program);
    }

    async fn selected(stop: bool) {
        let folder = tempfile::tempdir().unwrap();
        let (b, mut of_b) = Puppet::new("b", NONE);
        let (_host, go, mut started) = delayed(folder.path(), Some(b));
        let mut w = Window::open(folder.path());
        let thing = w.thread_with(pick_of("b")).await;
        let first = w.say(thing, "B").await;
        let mut b = of_b.next().await;
        let key = begin(&mut b, "B", "b").await;
        w.until("B began", |w| w.sent(first) == Some(Sent::Taken)).await;
        let u = w.say_to(thing, "U", "a").await;
        let r = w.say_to(thing, "R", "a").await;
        w.ok(Act::SendNow { item: r }).await;
        assert_eq!(b.hear().await, Tell::Stop);
        b.end(key, Why::Stopped).await;

        let mut a = timeout(LONG_ENOUGH, started.recv()).await.unwrap().unwrap();
        w.until("B ended", |w| !w.ends(thing).is_empty()).await;
        assert!(w.all(thing).any(|it| matches!(&it.body, Body::Ended(end) if end.goes_on == Some(r))));
        assert_eq!([u, r].map(|id| w.sent(id)), [Some(Sent::Waiting); 2]);
        if stop {
            w.ok(Act::Stop { thing }).await;
            assert_eq!([u, r].map(|id| w.sent(id)), [Some(Sent::NotSent); 2]);
            w.ok(Act::SendAgain { item: u }).await;
            w.ok(Act::SendAgain { item: r }).await;
            assert_eq!([u, r].map(|id| w.sent(id)), [Some(Sent::Waiting); 2]);
        }
        a.events.try_send(READY).unwrap();
        go.send(()).unwrap();

        w.until("first claim or withdrawal", |w| [u, r].iter().any(|id| w.sent(*id) != Some(Sent::Waiting))).await;
        if a.is_gone() {
            a.gone().await;
            a = started.try_recv().unwrap();
        }
        let order = if stop { ["U", "R"] } else { ["R", "U"] };
        for text in order {
            finish(&mut a, text).await;
        }
        w.ended(thing, 3).await;
        assert_eq!(w.ends(thing), [Why::Stopped, Why::Done, Why::Done]);
        assert_eq!([first, u, r].map(|id| w.sent(id)), [Some(Sent::Taken); 3]);
        assert!(started.is_empty() && of_b.none());
        no_more(&mut a);
        no_more(&mut b);
    }

    #[tokio::test]
    async fn stop_during_startup_retires_the_selected_priority() {
        selected(true).await;
    }

    #[tokio::test]
    async fn without_stop_the_selected_message_goes_first() {
        selected(false).await;
    }

    enum Priority {
        OldSendNow,
        FreshSendNow,
        OldSteer,
        FreshSteer,
    }

    async fn reopened(priority: Priority) {
        let steer = matches!(priority, Priority::OldSteer | Priority::FreshSteer);
        let folder = tempfile::tempdir().unwrap();
        let (_host, go, mut started) = gated(folder.path(), None, steer);
        let mut w = Window::open(folder.path());
        let thing = w.thread_with(pick_of("a")).await;
        w.send(Up::Get { id: 1, get: Get::Agents });
        w.until("the agent", |w| !w.got.is_empty()).await;
        let Got::Agents(all) = &w.got[0] else { panic!("{:?}", w.got) };
        assert!(all.iter().any(|a| a.name == "a" && a.signed_in == Some(true) && a.can.steer == steer));

        let p = w.say(thing, "P").await;
        let mut program = timeout(LONG_ENOUGH, started.recv()).await.unwrap().unwrap();
        let u = w.say(thing, "U").await;
        let r = if matches!(priority, Priority::OldSteer) {
            let (item, act) = say_now(thing, "R");
            w.ok(act).await;
            item
        } else {
            w.say(thing, "R").await
        };
        assert_eq!([p, u, r].map(|id| w.sent(id)), [Some(Sent::Waiting); 3]);
        let before = w.all(thing).find(|it| it.id == r).unwrap().rev;
        if matches!(priority, Priority::OldSendNow) {
            w.ok(Act::SendNow { item: r }).await;
        }
        w.ok(Act::Stop { thing }).await;
        assert_eq!([p, u, r].map(|id| w.sent(id)), [Some(Sent::NotSent); 3]);
        w.ok(Act::SendAgain { item: u }).await;
        w.ok(Act::SendAgain { item: r }).await;
        assert_eq!([u, r].map(|id| w.sent(id)), [Some(Sent::Waiting); 2]);
        assert_ne!(w.all(thing).find(|it| it.id == r).unwrap().rev, before);
        if matches!(priority, Priority::FreshSendNow) {
            w.ok(Act::SendNow { item: r }).await;
        }
        let fresh = if matches!(priority, Priority::FreshSteer) {
            let (item, act) = say_now(thing, "S");
            w.ok(act).await;
            Some(item)
        } else {
            None
        };
        program.events.try_send(READY).unwrap();
        go.send(()).unwrap();

        w.until("U claimed or withdrawn", |w| w.sent(u) != Some(Sent::Waiting)).await;
        assert_eq!((w.sent(u), w.sent(r)), (Some(Sent::Starting), Some(Sent::Waiting)));
        assert!(w.ends(thing).is_empty());
        if program.is_gone() {
            program.gone().await;
            program = started.try_recv().unwrap();
        }
        let key = begin(&mut program, "U", "a").await;
        if let Some(item) = fresh {
            let told = program.hear().await;
            let Tell::Steer { key, text, .. } = told else { panic!("{told:?}") };
            assert_eq!(key, item.to_string());
            assert_eq!(text, "S");
            program.tell(Event::Steered { key, taken: true }).await;
            w.until("S went into U", |w| w.sent(item) == Some(Sent::Taken)).await;
        }
        let why = if matches!(priority, Priority::FreshSendNow) {
            assert_eq!(program.hear().await, Tell::Stop);
            Why::Stopped
        } else {
            // The worker must handle the earlier orders before it can deliver this answer.
            let options = vec![Choice { label: "Yes".into(), note: String::new() }];
            let kind = AskKind::Choice { options, many: false, free: false };
            program
                .tell(Event::Ask {
                    key: "u".into(),
                    kind,
                    text: "Continue?".into(),
                    why: String::new(),
                    wants: Wants::Leave,
                    helper: None,
                    site: None,
                })
                .await;
            tokio::select! {
                told = program.hear() => panic!("while U was asking: {told:?}"),
                () = w.until("U asks", |w| !w.asks(thing).is_empty()) => {}
            }
            let ask = w.asks(thing)[0].id;
            let answer = Answer::Picked(vec![0]);
            w.ok(Act::Answer { ask, answer: answer.clone() }).await;
            assert_eq!(program.hear().await, Tell::Answer { key: "u".into(), answer });
            assert_eq!(w.sent(r), Some(Sent::Waiting));
            Why::Done
        };
        program.end(key, why.clone()).await;
        finish(&mut program, "R").await;
        w.ended(thing, 2).await;
        assert_eq!(w.sent(p), Some(Sent::NotSent));
        assert_eq!([u, r].map(|id| w.sent(id)), [Some(Sent::Taken); 2]);
        assert_eq!(w.ends(thing), [why, Why::Done]);
        assert!(started.is_empty());
        no_more(&mut program);
    }

    #[tokio::test]
    async fn an_old_send_now_cannot_cut_a_turn_for_a_reopened_message() {
        reopened(Priority::OldSendNow).await;
    }

    #[tokio::test]
    async fn a_fresh_send_now_can_cut_a_turn_for_a_reopened_message() {
        reopened(Priority::FreshSendNow).await;
    }

    #[tokio::test]
    async fn an_old_implicit_steer_cannot_take_a_reopened_message() {
        reopened(Priority::OldSteer).await;
    }

    #[tokio::test]
    async fn a_fresh_implicit_steer_can_join_a_reopened_turn() {
        reopened(Priority::FreshSteer).await;
    }

    #[tokio::test]
    async fn stop_before_ready_keeps_the_next_message() {
        startup(true, None).await;
    }

    #[tokio::test]
    async fn ready_after_stop_cannot_claim_the_old_message() {
        startup(true, Some(READY)).await;
    }

    #[tokio::test]
    async fn failure_after_stop_cannot_discard_the_next_message() {
        startup(true, Some(Event::Gone(Why::Failed("Cannot start.".into())))).await;
    }

    #[tokio::test]
    async fn without_stop_both_messages_run_in_order() {
        startup(false, Some(READY)).await;
    }

    #[tokio::test]
    async fn without_stop_a_failed_start_leaves_both_unsent() {
        startup(false, Some(Event::Gone(Why::Failed("Cannot start.".into())))).await;
    }
}

/// Words into a turn that runs: from the press until the agent reads them.
mod steers {
    use super::*;

    struct Steers {
        w: Window,
        p: Program,
        thing: ThingId,
        first: String,
        programs: Programs,
        _host: Here,
        _folder: tempfile::TempDir,
    }

    /// What is for the end of the turn says so while it waits, also to an agent that could take it before. Then it goes out
    /// like any other.
    #[tokio::test]
    async fn what_waits_for_the_end_of_the_turn_says_so_until_it_goes_out() {
        let mut s = works().await;
        let next = s.w.say(s.thing, "And the docs").await;
        s.w.until("it waits", |w| w.sent(next) == Some(Sent::Waiting)).await;
        let it = s.item(next);
        assert_eq!((it.run, it.stands), (None, Some(it.n)));
        // One that goes into the turn does not say that.
        let (_, key) = s.steer("The milk").await;
        s.receipt(&key, true).await;
        s.p.end(s.first.clone(), Why::Done).await;
        let told = s.p.hear().await;
        let Tell::Say { key, text, .. } = told else { panic!("{told:?}") };
        assert_eq!(text, "And the docs");
        s.p.tell(Event::Began(Some(key.clone()))).await;
        s.w.until("it was read", |w| w.sent(next) == Some(Sent::Taken)).await;
        assert!(s.item(next).run.is_some() && s.item(next).stands.is_none());
        s.p.end(key, Why::Done).await;
        s.w.ended(s.thing, 2).await;
    }

    /// Its agent is at work.
    async fn works() -> Steers {
        let folder = tempfile::tempdir().unwrap();
        let (a, mut programs) = Puppet::new("a", NONE);
        let host = Here::start(folder.path(), &[&a]);
        let mut w = Window::open(folder.path());
        let thing = w.thread_with(pick_of("a")).await;
        w.say(thing, "first").await;
        let mut p = programs.next().await;
        let first = p.begin().await;
        p.words("a", "I look.").await;
        w.until("it works", |w| w.words(thing).contains(&"I look.")).await;
        Steers { w, p, thing, first, programs, _host: host, _folder: folder }
    }

    impl Steers {
        async fn steer(&mut self, text: &str) -> (ItemId, String) {
            let (item, act) = say_now(self.thing, text);
            self.w.ok(act).await;
            let told = self.p.hear().await;
            let Tell::Steer { key, text: heard, .. } = told else { panic!("{told:?}") };
            assert_eq!(heard, text);
            self.w.until("it is there", |w| w.sent(item) == Some(Sent::Starting)).await;
            (item, key)
        }

        async fn receipt(&mut self, key: &str, taken: bool) {
            self.p.tell(Event::Steered { key: key.into(), taken }).await;
        }

        fn item(&self, id: ItemId) -> &Item {
            self.w.all(self.thing).find(|it| it.id == id).unwrap()
        }

        fn place(&self, words: &str) -> u64 {
            let is = |it: &&Item| matches!(&it.body, Body::Words { text, .. } if text == words);
            self.w.all(self.thing).find(is).unwrap().n
        }
    }

    #[tokio::test]
    async fn it_stands_where_it_was_read() {
        let mut s = works().await;
        let (item, key) = s.steer("And the milk").await;
        assert!(s.item(item).stands.is_some(), "whoever looks knows that it went into a turn");
        s.p.words("b", "Still the tea.").await;
        let thing = s.thing;
        s.w.until("more", |w| w.words(thing).contains(&"Still the tea.")).await;
        s.receipt(&key, true).await;
        s.w.until("it was read", |w| w.sent(item) == Some(Sent::Taken)).await;
        s.p.words("c", "Now the milk.").await;
        s.w.until("its answer", |w| w.words(thing).contains(&"Now the milk.")).await;
        assert_eq!(s.item(item).stands, Some(s.place("Still the tea.")));
        assert!(s.place("Now the milk.") > s.place("Still the tea."));
    }

    #[tokio::test]
    async fn what_was_not_read_comes_back_and_goes_nowhere() {
        let mut s = works().await;
        let (item, key) = s.steer("And the milk").await;
        s.w.ok(Act::TakeBack { item }).await;
        assert_eq!(s.p.hear().await, Tell::TakeBack { key: key.clone() });
        assert_eq!(s.w.sent(item), Some(Sent::Starting), "nobody knows yet whether it was read");
        s.receipt(&key, false).await;
        s.w.until("it is back", |w| w.sent(item) == Some(Sent::TakenBack)).await;
        s.p.end(s.first.clone(), Why::Done).await;
        s.w.ended(s.thing, 1).await;
        s.w.wait(200).await;
        assert_eq!((s.w.sent(item), s.w.ends(s.thing)), (Some(Sent::TakenBack), vec![Why::Done]));
        assert!(s.p.told.try_recv().is_err(), "it was said all the same");
    }

    /// Its program could not give it back. That is no "Taken back", for the agent has read it, and it is not said again.
    #[tokio::test]
    async fn what_it_was_told_to_leave_out_says_so_and_the_next_one_stays() {
        let mut s = works().await;
        let (item, key) = s.steer("And the milk").await;
        let (other, second) = s.steer("And the tea").await;
        s.w.ok(Act::TakeBack { item }).await;
        assert_eq!(s.p.hear().await, Tell::TakeBack { key: key.clone() });
        s.p.tell(Event::LeftOut(key)).await;
        s.receipt(&second, true).await;
        s.w.until("both were read", |w| w.sent(other) == Some(Sent::Taken)).await;
        assert_eq!(s.w.sent(item), Some(Sent::Taken));
        assert!(s.w.all(s.thing).any(|it| it.id == item && matches!(&it.body, Body::Said(it) if it.left_out)));
        assert_eq!(s.w.no(Act::TakeBack { item }).await, NoCode::Late);
        s.p.end(s.first.clone(), Why::Done).await;
        s.w.ended(s.thing, 1).await;
        s.w.wait(200).await;
        assert!(s.p.told.try_recv().is_err(), "it was said once more");
    }

    /// Its program could not, and that is said. Nobody knows whether it was read, so nothing else is claimed.
    #[tokio::test]
    async fn what_could_not_be_taken_back_says_so_and_stays_as_it_was() {
        let mut s = works().await;
        let (item, key) = s.steer("And the milk").await;
        let notes = |s: &Steers| {
            let is = |it: &&Item| matches!(&it.body, Body::Note(it) if it == nova_model::NOT_BACK);
            s.w.all(s.thing).filter(is).count()
        };
        for n in 1..=2 {
            s.w.ok(Act::TakeBack { item }).await;
            assert_eq!(s.p.hear().await, Tell::TakeBack { key: key.clone() }, "it can be tried again");
            s.p.tell(Event::NotBack(key.clone())).await;
            let thing = s.thing;
            let is = |it: &Item| matches!(&it.body, Body::Note(it) if it == nova_model::NOT_BACK);
            s.w.until("it says so", |w| w.all(thing).filter(|it| is(it)).count() == n).await;
            assert_eq!(s.w.sent(item), Some(Sent::Starting));
        }
        // Without a wish of the person it is no news.
        s.p.tell(Event::NotBack(key.clone())).await;
        s.receipt(&key, true).await;
        s.w.until("it was read", |w| w.sent(item) == Some(Sent::Taken)).await;
        assert_eq!(notes(&s), 2);
        s.p.end(s.first.clone(), Why::Done).await;
        s.w.ended(s.thing, 1).await;
    }

    /// Nobody can say whether it was read, so the turn is stopped for it, as with a program that never says.
    #[tokio::test]
    async fn what_is_to_be_read_now_and_cannot_be_given_back_stops_the_turn() {
        let mut s = works().await;
        let (item, key) = s.steer("And the milk").await;
        s.w.ok(Act::SendNow { item }).await;
        assert_eq!(s.p.hear().await, Tell::TakeBack { key: key.clone() });
        s.p.tell(Event::NotBack(key.clone())).await;
        assert_eq!(s.p.hear().await, Tell::Stop);
        s.receipt(&key, false).await;
        s.p.end(s.first.clone(), Why::Stopped).await;
        let told = s.p.hear().await;
        let Tell::Say { key, text, .. } = told else { panic!("{told:?}") };
        assert_eq!(text, "And the milk");
        s.p.tell(Event::Began(Some(key.clone()))).await;
        s.p.end(key, Why::Done).await;
        s.w.ended(s.thing, 2).await;
        assert!(!s.w.all(s.thing).any(|it| matches!(it.body, Body::Note(_))), "nobody wanted it back");
        assert_eq!(steered(&s), [Some(item), None], "nobody stopped the work");
    }

    /// For which message each turn was cut.
    fn steered(s: &Steers) -> Vec<Option<ItemId>> {
        let end = |it: &Item| if let Body::Ended(end) = &it.body { Some(end.steered) } else { None };
        s.w.all(s.thing).filter_map(end).collect()
    }

    /// The person presses "Send now" and stops all of it before its program has let go.
    #[tokio::test]
    async fn who_stops_after_all_has_stopped_it() {
        let mut s = works().await;
        let (item, key) = s.steer("And the milk").await;
        s.w.ok(Act::SendNow { item }).await;
        assert_eq!(s.p.hear().await, Tell::TakeBack { key: key.clone() });
        s.p.tell(Event::NotBack(key.clone())).await;
        assert_eq!(s.p.hear().await, Tell::Stop);
        s.w.ok(Act::Stop { thing: s.thing }).await;
        s.receipt(&key, false).await;
        s.p.end(s.first.clone(), Why::Stopped).await;
        s.w.ended(s.thing, 1).await;
        assert_eq!((s.w.ends(s.thing), steered(&s)), (vec![Why::Stopped], vec![None]));
    }

    #[tokio::test]
    async fn what_was_read_meanwhile_stays_said() {
        let mut s = works().await;
        let (item, key) = s.steer("And the milk").await;
        s.w.ok(Act::TakeBack { item }).await;
        s.receipt(&key, true).await;
        s.w.until("it was read", |w| w.sent(item) == Some(Sent::Taken)).await;
        assert_eq!(s.w.no(Act::TakeBack { item }).await, NoCode::Late);
    }

    #[tokio::test]
    async fn three_in_a_row_are_each_read_once_and_in_order() {
        let mut s = works().await;
        let mut all = vec![];
        for text in ["one", "two", "three"] {
            all.push(s.steer(text).await);
        }
        for (_, key) in &all {
            s.receipt(key, true).await;
        }
        let last = all[2].0;
        s.w.until("all were read", |w| w.sent(last) == Some(Sent::Taken)).await;
        assert!(all.iter().all(|it| s.w.sent(it.0) == Some(Sent::Taken)));
        assert!(all.windows(2).all(|two| s.item(two[0].0).n < s.item(two[1].0).n));
        s.p.end(s.first.clone(), Why::Done).await;
        s.w.ended(s.thing, 1).await;
        s.w.wait(200).await;
        assert_eq!(s.w.ends(s.thing), [Why::Done]);
        assert!(s.p.told.try_recv().is_err(), "one of them was said twice");
    }

    #[tokio::test]
    async fn its_files_go_with_it() {
        let mut s = works().await;
        let till = s._folder.path().join("till.png");
        std::fs::write(&till, "").unwrap();
        let (_, mut act) = say_now(s.thing, "Look at this");
        if let Act::Say { files, .. } = &mut act {
            files.push(till.to_string_lossy().into_owned());
        }
        s.w.ok(act).await;
        let told = s.p.hear().await;
        let Tell::Steer { files, .. } = told else { panic!("{told:?}") };
        assert_eq!(files, [till]);
    }

    /// Nobody can know whether it was read, so it is not said again by itself, and it does not look as if it had been.
    #[tokio::test]
    async fn when_its_program_dies_the_person_hears_that_nobody_knows() {
        let mut s = works().await;
        let (item, _) = s.steer("And the milk").await;
        let Steers { mut w, p, thing, mut programs, _host, _folder, .. } = s;
        drop(p);
        w.ended(thing, 1).await;
        assert_eq!(w.sent(item), Some(Sent::Unsure));
        w.wait(200).await;
        assert!(programs.none(), "it was said once more");
    }
}
