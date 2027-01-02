//! What Nova is at: the list is right at every moment, whatever Nova forgets and whatever dies.
#![allow(clippy::unwrap_used)]

use crate::desk;

use desk::*;
use nova_model::*;
use serde_json::json;
use std::{fs, path::Path};

async fn nova(w: &mut Window) -> ThingId {
    w.until("Nova", |w| w.nova.is_some()).await;
    let nova = w.nova.unwrap();
    w.look_at(nova).await;
    nova
}

async fn tell(w: &mut Window, nova: ThingId, text: &str) {
    let (item, files, pick) = (ItemId::new(), vec![], Some(pick("fine")));
    w.ok(Act::Say {
        thing: nova,
        item,
        text: text.into(),
        files,
        pick,
        how: How::Next,
        chosen: vec![],
        by_hand: vec![],
    })
    .await;
}

/// The only one there is.
fn it(w: &Window) -> &Errand {
    assert_eq!(w.errands.len(), 1, "{:?}", w.errands);
    w.errands.values().next().unwrap()
}

async fn stands(w: &mut Window, state: Stands) {
    w.until("how it stands", |w| w.errands.values().next().is_some_and(|it| it.state == state)).await;
}

/// What Nova does each time it hears that an errand was left.
fn left(folder: &Path, lines: &[&str]) {
    fs::write(folder.join("left"), lines.join("\n")).unwrap();
}

fn reminded(folder: &Path) -> usize {
    told(folder).iter().filter(|line| line.contains("Nobody works on what you still have open")).count()
}

const WHAT: &str = "Bring December back";
const DONE: &str = "December is back, 212 orders.";

/// Nova writes an errand down, starts a helper for it that takes this long, and ends its turn.
fn begins(folder: &Path, helper: &str) -> String {
    let start = json!({"words": helper, "name": "Hosting", "project": folder.display().to_string()});
    format!(
        "tool errand {}\ntool start {start}\ntool errand {}\nsay On it",
        json!({"what": WHAT}),
        json!({"thread": "Hosting"})
    )
}

fn ends() -> String {
    format!("tool errand {}\nsay {DONE}", json!({"state": "done", "say": DONE}))
}

#[tokio::test]
async fn an_errand_is_at_it_then_waits_for_an_answer_and_is_done_in_two_windows() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let (mut w, mut other) = (Window::open(at), Window::open(at));
    let nova = nova(&mut w).await;
    let ask = "Shall it go over the old one?";
    left(at, &[&format!("tool errand {}", json!({"state": "waits", "say": ask}))]);
    tell(&mut w, nova, &begins(at, "sleep 400\nsay It is back")).await;
    w.until("its session", |w| w.errands.values().any(|it| it.thing.is_some())).await;
    let thread = it(&w).thing.unwrap();
    assert_eq!((&*it(&w).what, &it(&w).state), (WHAT, &Stands::AtIt));
    assert_eq!(w.thing(thread).name, "Hosting");
    // The helper is done, Nova heard of it and has a question. Nobody has to remind it.
    for w in [&mut w, &mut other] {
        stands(w, Stands::Waits(ask.into())).await;
    }
    assert_eq!(reminded(at), 0);
    w.until("it rests", |w| w.thing(nova).mark == Mark::Fresh).await;
    w.wait(200).await;
    assert_eq!(it(&w).state, Stands::Waits(ask.into()), "nobody hurries what waits for the person");
    tell(&mut w, nova, &format!("sleep 200\n{}", ends())).await;
    // It was answered, so nothing waits for the person any more.
    for w in [&mut w, &mut other] {
        stands(w, Stands::AtIt).await;
        stands(w, Stands::Done(DONE.into())).await;
    }
    assert_eq!(reminded(at), 0);
}

#[tokio::test]
async fn what_nova_was_at_when_the_engine_died_goes_on_and_ends_once() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let mut host = Engine::start(at);
    let mut w = Window::open(at);
    let nova = nova(&mut w).await;
    left(at, &[&format!("tool errand {}", json!({"state": "done", "say": DONE}))]);
    tell(&mut w, nova, &format!("tool errand {}\nwait", json!({"what": WHAT}))).await;
    stands(&mut w, Stands::AtIt).await;
    host.kill_and_start();
    stands(&mut w, Stands::Done(DONE.into())).await;
    assert_eq!(reminded(at), 1);
    let mut later = Window::open(at);
    stands(&mut later, Stands::Done(DONE.into())).await;
}

#[tokio::test]
async fn an_errand_that_nova_forgets_is_given_up_after_two_words_to_it() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let nova = nova(&mut w).await;
    tell(&mut w, nova, &format!("tool errand {}\nsay Later", json!({"what": WHAT}))).await;
    stands(&mut w, Stands::GaveUp("Nova stopped without a word about it.".into())).await;
    assert_eq!(reminded(at), 2);
}

#[tokio::test]
async fn who_stops_nova_has_ended_its_errand() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let nova = nova(&mut w).await;
    tell(&mut w, nova, &format!("tool errand {}\nwait", json!({"what": WHAT}))).await;
    stands(&mut w, Stands::AtIt).await;
    w.ok(Act::Stop { thing: nova }).await;
    stands(&mut w, Stands::GaveUp("You stopped it.".into())).await;
    assert_eq!(reminded(at), 0);
}

#[tokio::test]
async fn only_nova_has_errands() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let thread = w.thread().await;
    w.say(thread, &format!("tool errand {}", json!({"what": WHAT}))).await;
    w.ended(thread, 1).await;
    assert!(told(at).iter().any(|line| line.contains("tool errand refused")), "{:?}", told(at));
    assert!(w.errands.is_empty());
}

/// Nova has opened a page. The window says that the person has it, and why, or that nobody waits for them any more.
async fn page(w: &mut Window, nova: ThingId) -> impl Fn(&Window, Option<Option<&str>>) + use<> {
    tell(w, nova, &format!("tool open {}", json!({"what": "https://shop.example/pay"}))).await;
    w.until("its page", |w| w.things.values().any(|it| matches!(it.kind, Kind::Page { .. })) && !w.busy(nova)).await;
    let page = w.things.values().find(|it| matches!(it.kind, Kind::Page { .. })).unwrap().id;
    move |w, why| {
        let one = |turn: Option<&str>| Yours { page, by: nova, turn: turn.map(Into::into) };
        w.send(Up::Yours(why.map(one).into_iter().collect()));
    }
}

const CODE: &str = "The site asks for a code.";

#[tokio::test]
async fn an_errand_waits_while_the_person_has_the_page_and_goes_on_after() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let nova = nova(&mut w).await;
    let yours = page(&mut w, nova).await;
    left(at, &[&format!("tool errand {}", json!({"state": "done", "say": DONE}))]);
    tell(&mut w, nova, &format!("tool errand {}\nsleep 500\nsay It is yours", json!({"what": WHAT}))).await;
    stands(&mut w, Stands::AtIt).await;
    yours(&w, Some(None));
    stands(&mut w, Stands::Waits("You have its page. Let it go on when you are done.".into())).await;
    // Another reason takes the place of this one.
    yours(&w, Some(Some(CODE)));
    stands(&mut w, Stands::Waits(CODE.into())).await;
    w.until("the end of its turn", |w| !w.busy(nova)).await;
    w.wait(400).await;
    assert_eq!((&it(&w).state, reminded(at)), (&Stands::Waits(CODE.into()), 0), "nobody hurries it meanwhile");
    yours(&w, None);
    stands(&mut w, Stands::Done(DONE.into())).await;
    assert_eq!((&*it(&w).what, reminded(at)), (WHAT, 1));
}

/// Nova wrote nothing down, so one errand says it, for as long as it waits: also when the line to the engine breaks, and
/// when the window is closed in the middle.
#[tokio::test]
async fn a_page_that_waits_for_the_person_says_so_though_nova_wrote_no_errand_down() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let mut host = Engine::start(at);
    let (mut w, mut other) = (Window::open(at), Window::open(at));
    let nova = nova(&mut w).await;
    let yours = page(&mut w, nova).await;
    // What another agent waits for is said in its own talk, and who took a page knows that.
    let page = w.things.values().find(|it| matches!(it.kind, Kind::Page { .. })).unwrap().id;
    w.send(Up::Yours(vec![Yours { page, by: ThingId::new(), turn: Some(CODE.into()) }]));
    yours(&w, Some(None));
    w.wait(300).await;
    assert!(w.errands.is_empty(), "{:?}", w.errands);
    yours(&w, Some(Some(CODE)));
    for w in [&mut w, &mut other] {
        stands(w, Stands::Waits(CODE.into())).await;
    }
    assert_eq!(it(&w).what, "shop.example/pay");
    let starts = w.starts.len();
    host.kill_and_start();
    w.until("the next engine", |w| w.starts.len() > starts).await;
    w.wait(500).await;
    assert_eq!(it(&w).state, Stands::Waits(CODE.into()));
    yours(&w, None);
    for w in [&mut w, &mut other] {
        w.until("nothing to wait", |w| w.errands.is_empty()).await;
    }
    yours(&w, Some(Some(CODE)));
    stands(&mut other, Stands::Waits(CODE.into())).await;
    w.close().await;
    other.wait(300).await;
    assert_eq!(it(&other).state, Stands::Waits(CODE.into()));
}

/// What the agent of this program was told at its last start.
fn about(folder: &Path) -> String {
    told(folder).into_iter().rfind(|line| line.starts_with("about ")).unwrap()
}

#[tokio::test]
async fn a_sentence_that_is_forgotten_is_gone_from_the_open_talk_of_nova_and_no_thread_had_it() {
    // One that hears it anew when it goes on, and one that keeps its first message for good.
    for keeps in [false, true] {
        let folder = tempfile::tempdir().unwrap();
        let at = folder.path();
        if keeps {
            fs::write(at.join("keeps"), "").unwrap();
        }
        let _host = Engine::start(at);
        let mut w = Window::open(at);
        let nova = nova(&mut w).await;
        let id = MemoryId::new();
        let remember = |text: &str| Act::Remember { id, text: text.into(), folder: None, at: None };
        w.ok(remember("The shop is shut on Mondays")).await;
        let thread = w.thread().await;
        for it in [thread, nova] {
            tell(&mut w, it, "say One").await;
            w.ended(it, 1).await;
            assert_eq!(about(at).contains("shut on Mondays"), it == nova);
        }
        let starts = |at: &Path| told(at).iter().filter(|line| line.starts_with("start ")).count();
        tell(&mut w, nova, "say Two").await;
        w.ended(nova, 2).await;
        assert_eq!(starts(at), 2, "as long as nothing changed it stays the same program");

        w.ok(remember("The shop is shut on Tuesdays")).await;
        tell(&mut w, nova, "say Three").await;
        w.ended(nova, 3).await;
        assert!(about(at).contains("on Tuesdays") && !about(at).contains("on Mondays"), "{}", about(at));
        w.ok(Act::Forget { id, at: None }).await;
        tell(&mut w, nova, "say Four").await;
        w.ended(nova, 4).await;
        assert!(!about(at).contains("The shop is shut"), "{}", about(at));
        let last = told(at).into_iter().rfind(|line| line.starts_with("start ")).unwrap();
        assert_eq!(last.contains("resume=None"), keeps, "its old talk still has the sentence: {last}");
        tell(&mut w, thread, "say Two").await;
        w.ended(thread, 2).await;
        assert_eq!(starts(at), 4, "and the program of the thread is the one that it had");
    }
}

/// What Nova's agent was told with the message that begins like this.
fn with(folder: &Path, text: &str) -> String {
    let lines = told(folder);
    let is = |line: &&String| line.starts_with(&format!("say {text}")) || line.starts_with(&format!("steer {text}"));
    lines.iter().rfind(is).cloned().unwrap_or_else(|| panic!("never told {text}: {lines:?}"))
}

const WRITTEN: &str = "What is written down about what they may mean";

/// The person's wishes in a row, a shortened talk between, and back to the first: it comes from what is written down.
#[tokio::test]
async fn back_at_an_earlier_errand_nova_has_all_that_is_written_down_about_it() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::quick(at);
    let mut w = Window::open(at);
    let nova = nova(&mut w).await;
    let start = |name: &str, says: &str| {
        format!("tool start {}\nsay On it", json!({"words": format!("say {says}"), "name": name}))
    };
    tell(
        &mut w,
        nova,
        &format!(
            "> Compare Tesla prices in Oslo\n{}",
            start("Tesla prices", "Model Y is 41 900 at the dealer in Lysaker")
        ),
    )
    .await;
    w.until("the first result", |w| w.errands.values().any(|it| it.what == "Tesla prices" && it.state.over())).await;
    tell(
        &mut w,
        nova,
        &format!("> Find a dentist for Friday\n{}", start("Dentist on Friday", "Dr Lund has 14:30 free")),
    )
    .await;
    w.until("the second", |w| w.errands.values().filter(|it| it.state.over()).count() == 2).await;
    // It did this one itself, and forgot to say so.
    tell(&mut w, nova, "> Which bin goes out tonight?\nread a.md, b.md, c.md\nfull 62\nsay The blue one goes out")
        .await;
    w.until("the third", |w| w.errands.values().filter(|it| it.state.over()).count() == 3).await;
    w.until("a shorter talk", |w| w.thing(nova).fill.is_some_and(|it| it.shortened == 1)).await;

    let back = async |w: &mut Window, text: &str| {
        let ends = w.ends(nova).len();
        tell(w, nova, &format!("> {text}\nstream 1")).await;
        w.ended(nova, ends + 1).await;
        with(at, &format!("> {text}"))
    };
    let tesla = back(&mut w, "Go on with the Tesla thing").await;
    let (list, record) = tesla.split_once(WRITTEN).expect(&tesla);
    assert!(
        list.contains("Dentist on Friday") && list.contains("Which bin goes out tonight?"),
        "all of the list: {list}"
    );
    assert!(record.contains("The person said: > Compare Tesla prices in Oslo"), "{record}");
    assert!(record.contains("Model Y is 41 900 at the dealer in Lysaker"), "{record}");
    assert!(!record.contains("Dr Lund") && !record.contains("blue one"), "only what they mean: {record}");
    let bin = back(&mut w, "And the bin?").await;
    assert!(bin.split_once(WRITTEN).is_some_and(|it| it.1.contains("The blue one goes out")), "{bin}");
    // No word of any of them: then it has the last ones to choose from.
    let first = back(&mut w, "Now back to what I wanted earlier").await;
    assert!(first.split_once(WRITTEN).is_some_and(|it| it.1.contains("41 900") && it.1.contains("Dr Lund")), "{first}");
    // Nothing is made up about what is in no list.
    let none = back(&mut w, "How tall is the Eiffel tower").await;
    assert!(!none.contains(WRITTEN), "{none}");
}

/// Whoever works for Nova has a line of their own. Nova is free meanwhile, and there is nothing to stop.
#[tokio::test]
async fn nova_is_free_while_others_work_for_it() {
    let folder = tempfile::tempdir().unwrap();
    let _host = Engine::quick(folder.path());
    let mut w = Window::open(folder.path());
    let nova = nova(&mut w).await;
    tell(&mut w, nova, &format!("tool start {}\nsay On it", json!({"words": "wait", "name": "Hotel"}))).await;
    w.ended(nova, 1).await;
    w.until("it rests", |w| !w.thing(nova).busy()).await;
    assert!(w.errands.values().any(|it| it.what == "Hotel" && !it.state.over()));
}

/// Ten wishes within a moment, two of them about an earlier one. Each has its session, and the results come as they are
/// done, each under the wish that it answers.
#[tokio::test]
async fn ten_wishes_at_once_are_ten_things_and_each_result_comes_when_it_is_there() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let nova = nova(&mut w).await;
    let names = ["Hotel", "Taxes", "Garden", "Piano", "Bicycle", "Passport", "Bakery", "Radio"];
    for (n, name) in names.iter().enumerate() {
        // The very first one takes the longest, however slow the computer is.
        let takes = if n == 0 { "hold".into() } else { format!("sleep {}", 3_000 - 300 * n) };
        let words = format!("{takes}\nsay {name} is found");
        tell(
            &mut w,
            nova,
            &format!(
                "called Look after the {name}\ntool start {}\nsay {name}, on it",
                json!({"words": words, "name": name})
            ),
        )
        .await;
    }
    for name in ["Taxes", "Piano"] {
        tell(
            &mut w,
            nova,
            &format!(
                "called The {name} please in blue\ntool say {}",
                json!({"to": name, "words": format!("say {name} in blue")})
            ),
        )
        .await;
    }
    w.until("eight things", |w| w.errands.len() == 8).await;
    assert!(w.errands.values().all(|it| it.thing.is_some()));
    w.until("all others done", |w| w.errands.values().filter(|it| it.state.over()).count() == 7).await;
    std::fs::write(at.join("go"), "").unwrap();
    w.until("all of them done", |w| w.errands.values().all(|it| it.state.over())).await;
    w.until("it rests", |w| !w.busy(nova)).await;
    let answers: Vec<_> = w
        .all(nova)
        .filter_map(|item| match &item.body {
            Body::Did(did) if did.what == tools::What::Answers => Some((did.name.clone(), did.thing.unwrap())),
            _ => None,
        })
        .collect();
    assert!(answers.len() >= 8, "one by one: {answers:?}");
    let place = |name: &str| answers.iter().position(|it| it.0.contains(name)).unwrap();
    assert!(place("Radio") < place("Hotel"), "as they are done: {answers:?}");
    for (asked, thing) in &answers {
        assert!(asked.contains(&w.thing(*thing).name), "{asked} is not what {} was for", w.thing(*thing).name);
    }
    // The later wish went into the work and not behind it, so the session heard it before it was done.
    let taxes = w.errands.values().find(|it| it.what == "Taxes").unwrap().clone();
    assert!(matches!(&taxes.state, Stands::Done(_)), "{:?}", taxes.state);
    let taxes = taxes.thing.unwrap();
    w.look_at(taxes).await;
    w.until("it heard it", |w| w.words(taxes).iter().any(|it| it.contains("in blue"))).await;
}

/// What a session says to more words comes back by itself, too, and not only once everybody else is done.
#[tokio::test]
async fn an_errand_that_was_told_more_is_over_while_another_goes_on() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let nova = nova(&mut w).await;
    let state = |w: &Window, name: &str| w.errands.values().find(|it| it.what == name).map(|it| it.state.clone());
    for (name, words) in [("Hotel", "hold\nsay Hotel is found"), ("Taxes", "say Taxes is found")] {
        tell(&mut w, nova, &format!("tool start {}\nsay On it", json!({"words": words, "name": name}))).await;
    }
    w.until("the first result", |w| matches!(state(w, "Taxes"), Some(Stands::Done(_)))).await;
    w.until("it rests", |w| !w.busy(nova)).await;
    tell(&mut w, nova, &format!("tool say {}", json!({"to": "Taxes", "words": "say Taxes in blue"}))).await;
    w.until("the second", |w| matches!(state(w, "Taxes"), Some(Stands::Done(says)) if says.contains("in blue"))).await;
    assert_eq!(state(&w, "Hotel"), Some(Stands::AtIt));
    let came = w
        .all(nova)
        .filter(
            |it| matches!(&it.body, Body::Said(it) if it.text.contains("Taxes in blue") && it.by == Who::Agent(nova)),
        )
        .count();
    assert_eq!(came, 1, "once");
}

/// The first answer of its session came while a command of that still ran. The errand is done with the last one.
#[tokio::test]
async fn an_errand_is_not_done_while_its_session_still_waits_for_a_command() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let nova = nova(&mut w).await;
    let words = "behind npm test\nsay The tests still run";
    tell(&mut w, nova, &format!("tool start {}\nsay On it", json!({"words": words, "name": "Hotel"}))).await;
    let said = |w: &Window, what: &str| {
        w.all(nova).any(|it| matches!(&it.body, Body::Said(it) if it.text.contains(what) && it.by == Who::Agent(nova)))
    };
    w.ended(nova, 2).await;
    assert!(said(&w, "still waits for: npm test"), "{:?}", w.words(nova));
    assert_eq!(it(&w).state, Stands::AtIt);
    let hotel = w.things.values().find(|it| it.name == "Hotel").unwrap().id;
    w.ok(Act::Stop { thing: hotel }).await;
    w.until("the last answer", |w| said(w, "what it waited for was stopped")).await;
    w.until("it is done", |w| matches!(it(w).state, Stands::Done(_))).await;
}

/// Its agent hears nothing while it is in the middle of something. Whoever says something then has a word within two seconds.
#[tokio::test]
async fn who_talks_to_a_busy_nova_is_heard_within_two_seconds() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let nova = nova(&mut w).await;
    tell(&mut w, nova, "misses\nhold\nsay One").await;
    w.until("it is at it", |w| w.busy(nova)).await;
    w.wait(100).await;
    let said = std::time::Instant::now();
    tell(&mut w, nova, "say Two").await;
    tell(&mut w, nova, "say Three").await;
    let last = std::time::Instant::now();
    w.until("a word", |w| !w.words(nova).is_empty()).await;
    assert!(said.elapsed().as_millis() < 2_000, "{:?}", said.elapsed());
    assert_eq!(w.words(nova), ["Got both."]);
    // Nova looks a second and a half after each of them, so its agent is silent until that is over for the last one.
    w.wait(2_000u64.saturating_sub(last.elapsed().as_millis() as u64)).await;
    fs::write(at.join("go"), "").unwrap();
    w.until("all of it", |w| w.words(nova).contains(&"Three")).await;
    assert_eq!(w.words(nova), ["Got both.", "One", "Two", "Three"], "once, and only while it was silent");
    assert!(!told(at).iter().any(|line| line.contains("Got both")), "its agent never said that");
}

/// Its agent's program needs a while to start. What is said meanwhile is heard as well, and the message that it starts for
/// is not counted.
#[tokio::test]
async fn who_talks_to_nova_while_its_agent_starts_is_heard_too() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let nova = nova(&mut w).await;
    let say = |text: &str| {
        let (item, files, pick) = (ItemId::new(), vec![], Some(pick("slow")));
        Act::Say { thing: nova, item, text: text.into(), files, pick, how: How::Next, chosen: vec![], by_hand: vec![] }
    };
    w.ok(say("say One")).await;
    w.until("it is at it", |w| w.busy(nova)).await;
    w.wait(1_700).await;
    assert!(w.words(nova).is_empty(), "one alone sees that Nova is busy: {:?}", w.words(nova));
    w.ok(say("say Two")).await;
    w.until("a word", |w| !w.words(nova).is_empty()).await;
    assert_eq!(w.words(nova), ["Got it."]);
    std::fs::write(at.join("go"), "").unwrap();
    w.until("all of it", |w| w.words(nova).contains(&"Two")).await;
    assert_eq!(w.words(nova), ["Got it.", "One", "Two"]);
}

/// One session still has a live helper behind its turn, and needs its Stop. Until then it is not done for Nova either.
#[tokio::test]
async fn nova_puts_a_worker_away_only_after_its_last_background_helper_ends() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let nova = nova(&mut w).await;
    let start = |name: &str, words: &str| format!("tool start {}\nsay On it", json!({"name": name, "words": words}));
    tell(&mut w, nova, &start("Count", "help h asks Explore | Check | Count again\nhelp h behind\nsay Counted.")).await;
    w.until("its session", |w| w.errands.values().any(|it| it.what == "Count" && it.thing.is_some())).await;
    let worker = w.errands.values().find(|it| it.what == "Count").unwrap().thing.unwrap();
    let done = |w: &Window| w.errands.values().any(|it| it.what == "Count" && matches!(it.state, Stands::Done(_)));
    // All that Nova heard of this one, but for what the person said.
    let heard = |w: &Window| -> Vec<String> {
        let of = |it: &Item| match &it.body {
            Body::Said(it) if it.by == Who::Agent(nova) && it.text.contains("\"Count\"") => Some(it.text.clone()),
            _ => None,
        };
        w.all(nova).filter_map(of).collect()
    };
    w.until("Nova hears of it", |w| !heard(w).is_empty()).await;
    assert!(heard(&w)[0].contains("\"Count\" still waits for: Check. It says:"), "{:?}", heard(&w));
    w.look_at(worker).await;
    w.ended(worker, 1).await;
    let (call, helper) = w
        .all(worker)
        .find_map(|it| match &it.body {
            Body::Call(c) if c.behind => Some((it.id, c.helper.unwrap())),
            _ => None,
        })
        .unwrap();
    // A second completed errand proves the host has had a chance to say that the first is done, and to put it away.
    tell(&mut w, nova, &start("Mail", "say Sent.")).await;
    w.until("the other worker is put away", |w| w.things.values().any(|it| it.name == "Mail" && it.settled)).await;
    assert!(w.thing(worker).waits() && w.busy(helper));
    assert!(!w.thing(worker).settled, "the only session with a live helper disappeared");
    assert!(!done(&w) && heard(&w).len() == 1, "it is over while its helper works: {:?}", heard(&w));
    w.ok(Act::StopCall { thing: worker, call }).await;
    w.look_at(helper).await;
    w.ended(helper, 1).await;
    w.until("Nova told the result", done).await;
    assert!(heard(&w).len() == 2 && heard(&w)[1].contains("is done"), "{:?}", heard(&w));
    w.until("now it leaves", |w| w.thing(worker).settled && w.thing(worker).background.is_none()).await;
    assert_eq!(w.ends(helper), [Why::Stopped]);
    assert_eq!(w.words(worker), ["Counted."]);
    w.assert_closed(worker);
    assert_eq!(told(at).iter().filter(|line| *line == "stop help-h").count(), 1);
}

/// Nova told what came of it, and the session that it started for that is out of the list. More words bring it back, and one
/// stays where the person wrote themselves, or that did not get to its end.
#[tokio::test]
async fn a_session_that_nova_started_is_put_away_once_its_result_is_told() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let nova = nova(&mut w).await;
    for (name, words) in [("Taxes", "hold\nsay Taxes is found"), ("Hotel", "say Hotel is found")] {
        tell(&mut w, nova, &format!("tool start {}\nsay On it", json!({"words": words, "name": name}))).await;
        w.until("its session", |w| w.errands.values().any(|it| it.what == name && it.thing.is_some())).await;
    }
    let of = |w: &Window, name: &str| w.errands.values().find(|it| it.what == name).unwrap().thing.unwrap();
    let (taxes, hotel) = (of(&w, "Taxes"), of(&w, "Hotel"));
    w.until("the hotel is put away", |w| w.thing(hotel).settled).await;
    assert!(w.errands.values().any(|it| it.thing == Some(hotel) && it.state.over()) && !w.thing(taxes).settled);
    // It goes on with more words, and leaves again.
    tell(&mut w, nova, &format!("tool say {}", json!({"to": "Hotel", "words": "sleep 300\nsay Hotel in blue"}))).await;
    w.until("it is back", |w| !w.thing(hotel).settled).await;
    w.until("it is put away again", |w| w.thing(hotel).settled && w.thing(hotel).line.contains("blue")).await;
    // Who brings it back keeps it.
    w.ok(Act::Settle { id: hotel, settled: false, at: None }).await;
    // Here the person has a word themselves.
    tell(&mut w, taxes, "say And in red").await;
    std::fs::write(at.join("go"), "").unwrap();
    w.until("all is done", |w| w.errands.values().all(|it| it.state.over()) && !w.busy(nova) && !w.busy(taxes)).await;
    w.wait(500).await;
    assert!(!w.thing(taxes).settled && !w.thing(hotel).settled);
}

/// Nova says what is done by naming the session. What came out of that one is what the person wants to see.
#[tokio::test]
async fn what_nova_says_of_one_session_has_the_result_of_that_session() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let nova = nova(&mut w).await;
    let start = |name: &str, words: &str| {
        format!("tool start {}", json!({"words": words, "name": name, "project": at.display().to_string()}))
    };
    let page = "edit shop.html <h1>Bread</h1>\nedit notes.md # Notes\nsay The shop is in shop.html, see notes.md.";
    // The end of the turn in which it said this. What the sessions bring it has turns of its own, and those can end around it.
    let end = |w: &Window, words: &str| {
        let run = w.all(nova).find(|it| matches!(&it.body, Body::Words { text, .. } if text == words))?.run;
        let mut its = w.all(nova).filter(|it| it.run == run);
        its.find_map(|it| if let Body::Ended(it) = &it.body { Some(it.shown.clone()) } else { None })
    };
    left(at, &["say Good"; 4]);
    tell(&mut w, nova, &[start("Shop", page), start("Talk", "say Good morning."), "say On it".into()].join("\n")).await;
    let called =
        |w: &Window, name: &str| w.things.values().find(|it| it.name == name).map(|it| (it.id, it.mark.clone()));
    for name in ["Shop", "Talk"] {
        w.until("it is done", |w| called(w, name).is_some_and(|it| matches!(it.1, Mark::Fresh | Mark::Seen))).await;
    }
    // Each of the two is told to Nova, and between them it can rest for a moment.
    let heard = |w: &Window| {
        let of = |it: &&Item| matches!(&it.body, Body::Said(it) if it.by == Who::Agent(nova) && it.sent == Sent::Taken);
        w.all(nova).filter(of).count()
    };
    w.until("Nova heard of both and rests", |w| heard(w) == 2 && !w.thing(nova).busy()).await;
    let link = |w: &Window, name: &str| format!("[{name}](nova:{})", tools::short(called(w, name).unwrap().0.0));
    let (shop, talk) = (link(&w, "Shop"), link(&w, "Talk"));
    for (words, is) in [
        (format!("{shop} is ready."), true),
        (format!("{talk} is done."), false),
        (format!("{shop} and {talk} are done."), false),
        ("All is well.".to_owned(), false),
    ] {
        tell(&mut w, nova, &format!("say {words}")).await;
        w.until("its end", |w| end(w, &words).is_some()).await;
        assert_eq!(end(&w, &words).flatten().is_some_and(|it| it.ends_with("/shop.html")), is, "{words}");
    }
}
