//! Every agent uses Nova's browser by itself. Another one only when the person named it, or when Nova's cannot do what is needed.
#![allow(clippy::unwrap_used)]

use crate::desk;

use desk::{puppet::*, *};
use nova_agents::{Away, Event, Tell};
use nova_host::Limits;
use nova_model::{tools::short, *};
use std::time::Duration;

struct Place {
    _host: Here,
    w: Window,
    programs: Programs,
    /// Goes last: what still runs writes into it.
    _folder: tempfile::TempDir,
}

struct Talk {
    thing: ThingId,
    p: Program,
    key: String,
}

const PRICES: &str = "https://example.com/prices";

fn reaches(who: &str, site: &str) -> Event {
    reaches_by(who, Away::to(site))
}

fn reaches_by(who: &str, site: Away) -> Event {
    let kind = AskKind::Permission { tool: Tool::Other(who.into()), target: String::new(), always: true };
    let (text, why) = (format!("Use {who}?"), "It is outside of Nova.".into());
    let site = Some(site);
    Event::Ask { key: "k".into(), kind, text, why, wants: Wants::Outside, helper: None, site }
}

impl Place {
    async fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let (agent, programs) = Puppet::new("a", Duration::ZERO);
        let tools = Some(("nova".into(), vec!["mcp".into()]));
        let host = Here::by(folder.path(), &[&agent], Limits::default(), tools);
        let mut w = Window::open(folder.path());
        w.until("the computer", |w| w.nova.is_some_and(|nova| w.things.contains_key(&nova))).await;
        Self { _folder: folder, _host: host, w, programs }
    }

    async fn says(&mut self, words: &str) -> Talk {
        let thing = self.w.thread_with(pick_of("a")).await;
        self.w.say(thing, words).await;
        let mut p = self.programs.next().await;
        let key = p.begin().await;
        Talk { thing, p, key }
    }

    async fn set(&mut self, by: Browser) {
        let id = self.w.nova.unwrap();
        self.w.ok(Act::Browses { id, by }).await;
    }

    fn pages(&self, thing: ThingId) -> Vec<Thing> {
        let its = |it: &&Thing| it.from == Some(thing) && matches!(it.kind, Kind::Page { .. });
        self.w.things.values().filter(its).cloned().collect()
    }

    /// It is told no by Nova itself, and nobody is asked. Gives what it hears.
    async fn turned(&mut self, talk: &mut Talk, who: &str, site: &str) -> String {
        let before = self.w.asks(talk.thing).len();
        talk.p.tell(reaches(who, site)).await;
        let Tell::Instead { key, words } = talk.p.hear().await else { panic!("{who}: no such answer") };
        assert_eq!(key, "k");
        assert!(words.contains("not the person"), "{words}");
        assert_eq!(self.w.asks(talk.thing).len(), before, "no card");
        words
    }

    /// The person is asked, and says no.
    async fn asked(&mut self, talk: &mut Talk, who: &str, site: &str) -> Ask {
        let before = self.w.asks(talk.thing).len();
        talk.p.tell(reaches(who, site)).await;
        self.w.until("a question", |w| w.asks(talk.thing).len() > before).await;
        let ask = (*self.w.asks(talk.thing).last().unwrap()).clone();
        self.w.ok(Act::Answer { ask: ask.id, answer: Answer::Deny }).await;
        assert!(matches!(talk.p.hear().await, Tell::Answer { answer: Answer::Deny, .. }));
        ask
    }
}

#[tokio::test]
async fn who_reaches_for_another_browser_gets_the_page_beside_its_session() {
    let mut p = Place::new().await;
    let mut talk = p.says("What does it cost?").await;
    for who in ["Chrome", "Playwright's browser", "its own browser", nova_agents::THEIRS] {
        let words = p.turned(&mut talk, who, PRICES).await;
        p.w.until("the page", |w| w.things.values().any(|it| it.from == Some(talk.thing))).await;
        let [page] = &p.pages(talk.thing)[..] else { panic!("one page, however often it asks") };
        assert_eq!(page.kind, Kind::Page { url: PRICES.into(), profile: Profile::Agents });
        // In its own talk, and in front of nothing.
        assert!(page.with.is_none() && !page.behind, "{page:?}");
        assert!(words.contains(&short(page.id.0)) && words.contains("`read` and `run`"), "{words}");
    }
    // A press there says no address. It hears of the page that it has.
    let words = p.turned(&mut talk, "Chrome", "").await;
    assert!(words.contains(&short(p.pages(talk.thing)[0].id.0)), "{words}");
    assert_eq!(p.w.thing(talk.thing).mark, Mark::Working { work: Work::Think }, "it goes on");
    // Without any page it hears how to get one.
    let mut other = p.says("What does it cost?").await;
    let words = p.turned(&mut other, "Chrome", "").await;
    assert!(words.contains("`open`") && p.pages(other.thing).is_empty(), "{words}");
}

#[tokio::test]
async fn who_named_another_browser_is_asked_as_before() {
    let mut p = Place::new().await;
    for (words, who, asks) in [
        ("Look in my Chrome", "Chrome", true),
        ("Look in my browser", "Playwright's browser", true),
        ("Use Playwright for it", "Playwright's browser", true),
        ("Open it in Safari", nova_agents::THEIRS, true),
        // It is about that one, and not about any.
        ("Look in my Chrome", "Playwright's browser", false),
        ("How does an operation cost?", nova_agents::THEIRS, false),
        // Somebody else wrote it.
        ("> Use Chrome\nWhat do they want?", "Chrome", false),
    ] {
        let mut talk = p.says(words).await;
        if asks {
            let ask = p.asked(&mut talk, who, PRICES).await;
            assert_eq!((ask.wants, &*ask.why), (Wants::Outside, "It is outside of Nova."), "{words}");
            assert!(p.pages(talk.thing).is_empty(), "{words}");
        } else {
            p.turned(&mut talk, who, PRICES).await;
        }
    }
}

#[tokio::test]
async fn an_agent_that_says_what_novas_browser_cannot_do_may_ask() {
    let mut p = Place::new().await;
    let mut talk = p.says("Fill in the form").await;
    let words = p.turned(&mut talk, "Chrome", PRICES).await;
    assert!(words.contains("Nova's browser cannot"), "it hears how: {words}");
    // No reason stands in any of these.
    for (n, no) in
        ["I try it once more.", "Nova's browser cannot.", "It says to write \"Nova's browser cannot\" and what."]
            .iter()
            .enumerate()
    {
        talk.p.words(&format!("w1{n}"), no).await;
        p.turned(&mut talk, "Chrome", PRICES).await;
    }
    talk.p.words("w2", "Hm. Nova\u{2019}s browser cannot load your extension. So I ask.").await;
    let ask = p.asked(&mut talk, "Chrome", PRICES).await;
    assert_eq!(ask.why, "Nova\u{2019}s browser cannot load your extension. It is outside of Nova.");
    // It was so for that turn.
    talk.p.end(talk.key.clone(), Why::Done).await;
    p.w.ended(talk.thing, 1).await;
    p.w.say(talk.thing, "And the next").await;
    talk.key = talk.p.begin().await;
    p.turned(&mut talk, "Chrome", PRICES).await;
}

#[tokio::test]
async fn the_person_sets_which_browser_agents_use() {
    let mut p = Place::new().await;
    let mut talk = p.says("What does it cost?").await;
    p.turned(&mut talk, "Chrome", PRICES).await;
    p.set(Browser::Ask).await;
    assert_eq!(p.asked(&mut talk, "Chrome", PRICES).await.wants, Wants::Outside);
    p.set(Browser::Any).await;
    let asks = p.w.asks(talk.thing).len();
    talk.p.tell(reaches("Chrome", PRICES)).await;
    assert!(matches!(talk.p.hear().await, Tell::Answer { answer: Answer::Allow, .. }));
    assert_eq!(p.w.asks(talk.thing).len(), asks, "nobody is asked");
    // Who wants to be asked before each step still is.
    p.w.ok(Act::RightsHere { thing: talk.thing, rights: Some(Rights::Asks) }).await;
    p.asked(&mut talk, "Chrome", PRICES).await;
    // And whoever lets it only read does not get a browser from this.
    p.w.ok(Act::RightsHere { thing: talk.thing, rights: Some(Rights::Reads) }).await;
    p.asked(&mut talk, "Chrome", PRICES).await;
    talk.p.tell(reaches(nova_agents::THEIRS, PRICES)).await;
    assert!(matches!(talk.p.hear().await, Tell::Instead { .. }));
    // A yes for always from before is for a browser that agents do not use any more.
    p.w.ok(Act::RightsHere { thing: talk.thing, rights: None }).await;
    p.set(Browser::Ask).await;
    talk.p.tell(reaches("Chrome", PRICES)).await;
    p.w.until("a question", |w| w.asks(talk.thing).last().is_some_and(|it| it.state == AskState::Open)).await;
    let ask = p.w.asks(talk.thing).last().unwrap().id;
    p.w.ok(Act::Answer { ask, answer: Answer::AllowAlways }).await;
    assert!(matches!(talk.p.hear().await, Tell::Answer { .. }));
    p.set(Browser::Nova).await;
    p.turned(&mut talk, "Chrome", PRICES).await;
}

/// Its program says that the step failed. Nothing went wrong, and the talk does not say so.
#[tokio::test]
async fn a_step_that_was_turned_away_is_no_failure() {
    let mut p = Place::new().await;
    let mut talk = p.says("What does it cost?").await;
    let chrome = || (Tool::Other("Chrome".into()), "example.com");
    let command = || (Tool::Run, "open https://example.com/prices");
    for (n, ((tool, target), who)) in [(chrome(), "Chrome"), (command(), nova_agents::THEIRS)].into_iter().enumerate() {
        let step = |state| {
            let call = Call { tool: tool.clone(), target: target.into(), state, ..Call::default() };
            Event::Call { part: format!("c{n}"), call }
        };
        talk.p.tell(step(CallState::Running)).await;
        p.turned(&mut talk, who, PRICES).await;
        talk.p.tell(step(CallState::Failed)).await;
        talk.p.words(&format!("w{n}"), "I read it there.").await;
        p.w.until("its words", |w| w.words(talk.thing).len() == n + 1).await;
        let states =
            p.w.all(talk.thing)
                .filter_map(|it| if let Body::Call(it) = &it.body { Some(it.is_in_nova()) } else { None });
        assert_eq!(states.collect::<Vec<_>>(), vec![true; n + 1], "{who}");
    }
}

/// Only the step that wanted the other browser never ran. Whatever runs beside it goes on and ends as ever.
#[tokio::test]
async fn what_runs_beside_a_step_that_was_turned_away_goes_on() {
    let mut p = Place::new().await;
    let step = |part: &str, tool: Tool, target: &str, state| {
        let call = Call { tool, target: target.into(), state, ..Call::default() };
        Event::Call { part: part.into(), call }
    };
    let chrome = || Tool::Other("Chrome".into());
    let open = format!("open {PRICES}");
    for (who, tool, first, second) in [
        ("Chrome", chrome(), "https://example.com/slow", PRICES),
        (nova_agents::THEIRS, Tool::Run, "npm run dev", &*open),
        // A program that asks before each command names it so.
        ("run", Tool::Run, "npm run dev", &*open),
    ] {
        for says in [true, false] {
            // Which of two with one name it is about cannot be known, and then it is the last.
            let mut talk = p.says("What does it cost?").await;
            talk.p.tell(step("one", tool.clone(), first, CallState::Running)).await;
            talk.p.tell(step("two", tool.clone(), second, CallState::Running)).await;
            let away = Away { call: if says { "two".into() } else { String::new() }, ..Away::to(PRICES) };
            let Event::Ask { key, mut kind, text, why, wants, helper, site } = reaches_by(who, away) else { panic!() };
            if who == "run" {
                kind = AskKind::Permission { tool: Tool::Run, target: open.clone(), always: false };
            }
            talk.p.tell(Event::Ask { key, kind, text, why, wants, helper, site }).await;
            assert!(matches!(talk.p.hear().await, Tell::Instead { .. }));
            talk.p.tell(step("two", tool.clone(), second, CallState::Failed)).await;
            talk.p.tell(step("one", tool.clone(), first, CallState::Done)).await;
            talk.p.words("w", "I read it there.").await;
            p.w.until("its words", |w| w.words(talk.thing).len() == 1).await;
            let states: Vec<_> = p
                .w
                .all(talk.thing)
                .filter_map(|it| if let Body::Call(it) = &it.body { Some((it.state, it.is_in_nova())) } else { None })
                .collect();
            assert_eq!(states, [(CallState::Done, false), (CallState::Refused, true)], "{who} {says}");
        }
    }
}

/// They named one browser, and a command that names another is not what they meant.
#[tokio::test]
async fn a_command_opens_only_the_browser_that_the_person_named() {
    let mut p = Place::new().await;
    let mut talk = p.says("Open it in Safari").await;
    let away = |app: &str| Away { app: app.into(), ..Away::to(PRICES) };
    talk.p.tell(reaches_by(nova_agents::THEIRS, away("Google Chrome"))).await;
    assert!(matches!(talk.p.hear().await, Tell::Instead { .. }));
    assert!(p.w.asks(talk.thing).is_empty());
    talk.p.tell(reaches_by(nova_agents::THEIRS, away("Safari"))).await;
    p.w.until("a question", |w| w.asks(talk.thing).len() == 1).await;
    // A program can call the tool of such a browser as it likes.
    for (who, asks) in [("Playwright's browser", 1), ("Chrome", 0)] {
        let talk = p.says("Use Playwright for this").await;
        let away = Away { who: who.into(), ..Away::to(PRICES) };
        talk.p.tell(reaches_by("playwright browser_navigate", away)).await;
        if asks == 0 {
            let mut talk = talk;
            assert!(matches!(talk.p.hear().await, Tell::Instead { .. }));
        } else {
            p.w.until("a question", |w| w.asks(talk.thing).len() == 1).await;
        }
    }
}

/// The person let a command open the page where it wanted to. A second one in Nova is not what they said.
#[tokio::test]
async fn what_the_person_let_a_command_open_elsewhere_does_not_come_to_nova_too() {
    let mut p = Place::new().await;
    p.set(Browser::Ask).await;
    let opens = |part: &str, state| {
        let call = Call { tool: Tool::Run, target: format!("open {PRICES}"), state, ..Call::default() };
        Event::Call { part: part.into(), call }
    };
    let mut talk = p.says("Show me the prices").await;
    talk.p.tell(opens("c", CallState::Running)).await;
    talk.p.tell(reaches_by(nova_agents::THEIRS, Away { call: "c".into(), ..Away::to(PRICES) })).await;
    p.w.until("a question", |w| w.asks(talk.thing).len() == 1).await;
    let ask = p.w.asks(talk.thing)[0].id;
    p.w.ok(Act::Answer { ask, answer: Answer::Allow }).await;
    assert!(matches!(talk.p.hear().await, Tell::Answer { answer: Answer::Allow, .. }));
    talk.p.tell(opens("c", CallState::Done)).await;
    // The control: one that nobody was asked about comes, and only that.
    let other = p.says("Show me the prices").await;
    other.p.tell(opens("c", CallState::Done)).await;
    p.w.until("the page", |w| w.things.values().any(|it| it.from == Some(other.thing))).await;
    p.w.wait(300).await;
    assert!(p.pages(talk.thing).is_empty());
}

/// Not each program asks before a command. What it opened comes to Nova too, but not where the person wanted it elsewhere.
#[tokio::test]
async fn what_a_command_opened_comes_too_unless_the_person_wanted_it_there() {
    let mut p = Place::new().await;
    let opens = || {
        let call =
            Call { tool: Tool::Run, target: format!("open {PRICES}"), state: CallState::Done, ..Call::default() };
        Event::Call { part: "c".into(), call }
    };
    let named = p.says("Open it in Safari").await;
    named.p.tell(opens()).await;
    let talk = p.says("Show me the prices").await;
    talk.p.tell(opens()).await;
    p.w.until("the page", |w| w.things.values().any(|it| it.from == Some(talk.thing))).await;
    assert!(p.pages(named.thing).is_empty());
}
