//! Every agent uses Nova's browser by itself. Another one only when the person named it, or when Nova's cannot do what is needed.
//! Decided: Nova adds no permission question of its own. Each agent runs in the mode of its own maker, and only what the
//! maker's program asks is asked. In Bypass nothing is asked.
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

/// Its program asks by itself before it does this.
fn asks_itself(who: &str, site: &str) -> Event {
    let Event::Ask { key, kind, text, why, helper, site, .. } = reaches(who, site) else { unreachable!() };
    Event::Ask { key, kind, text, why, wants: Wants::Leave, helper, site }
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

    /// It goes there, and nobody is asked.
    async fn goes(&mut self, talk: &mut Talk, who: &str, site: &str) {
        for event in [reaches(who, site), asks_itself(who, site)] {
            let before = self.w.asks(talk.thing).len();
            talk.p.tell(event).await;
            assert!(matches!(talk.p.hear().await, Tell::Answer { answer: Answer::Allow, .. }), "{who}");
            assert_eq!(self.w.asks(talk.thing).len(), before, "no card");
        }
    }

    async fn may(&mut self, talk: &Talk, rights: Rights) {
        self.w.ok(Act::RightsHere { thing: talk.thing, rights: Some(rights) }).await;
    }

    /// Its program asks the person, and they say no.
    async fn asked(&mut self, talk: &mut Talk, who: &str, site: &str) -> Ask {
        self.answered(talk, asks_itself(who, site)).await
    }

    async fn answered(&mut self, talk: &mut Talk, event: Event) -> Ask {
        let before = self.w.asks(talk.thing).len();
        talk.p.tell(event).await;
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
async fn who_named_another_browser_gets_it_and_is_asked_only_as_its_program_asks() {
    let mut p = Place::new().await;
    for (words, who, named) in [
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
        if named {
            p.goes(&mut talk, who, PRICES).await;
            p.may(&talk, Rights::Asks).await;
            // Nova adds no question of its own to the one of the program.
            talk.p.tell(reaches(who, PRICES)).await;
            assert!(matches!(talk.p.hear().await, Tell::Answer { answer: Answer::Allow, .. }), "{words}");
            assert!(p.w.asks(talk.thing).is_empty(), "{words}");
            let ask = p.asked(&mut talk, who, PRICES).await;
            assert_eq!((ask.wants, &*ask.why), (Wants::Leave, "It is outside of Nova."), "{words}");
            assert!(p.pages(talk.thing).is_empty(), "{words}");
        } else {
            p.turned(&mut talk, who, PRICES).await;
        }
    }
}

#[tokio::test]
async fn an_agent_that_says_what_novas_browser_cannot_do_may_go_elsewhere() {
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
    p.goes(&mut talk, "Chrome", PRICES).await;
    p.may(&talk, Rights::Asks).await;
    let ask = p.asked(&mut talk, "Chrome", PRICES).await;
    assert_eq!(ask.why, "Nova\u{2019}s browser cannot load your extension. It is outside of Nova.");
    // It was so for that turn.
    talk.p.end(talk.key.clone(), Why::Done).await;
    p.w.ended(talk.thing, 1).await;
    p.w.say(talk.thing, "And the next").await;
    // It may less than the program was started with, so another one takes its place.
    talk.p = p.programs.next().await;
    talk.key = talk.p.begin().await;
    p.turned(&mut talk, "Chrome", PRICES).await;
}

#[tokio::test]
async fn the_person_sets_which_browser_agents_use() {
    let mut p = Place::new().await;
    let mut talk = p.says("What does it cost?").await;
    p.turned(&mut talk, "Chrome", PRICES).await;
    for by in [Browser::Ask, Browser::Any] {
        p.set(by).await;
        p.may(&talk, Rights::All).await;
        p.goes(&mut talk, "Chrome", PRICES).await;
        // Who wants to be asked before each step still is, by the program.
        p.may(&talk, Rights::Asks).await;
        p.asked(&mut talk, "Chrome", PRICES).await;
    }
    // And whoever lets it only read does not get a browser from this.
    p.w.ok(Act::RightsHere { thing: talk.thing, rights: Some(Rights::Reads) }).await;
    p.asked(&mut talk, "Chrome", PRICES).await;
    talk.p.tell(reaches(nova_agents::THEIRS, PRICES)).await;
    assert!(matches!(talk.p.hear().await, Tell::Instead { .. }));
    // Where the program works by itself, who wants to be asked about this is.
    p.may(&talk, Rights::Auto).await;
    p.set(Browser::Ask).await;
    // Each time, and also after a yes for always to its program, which is about something else.
    talk.p.tell(asks_itself("Chrome", PRICES)).await;
    p.w.until("a question", |w| w.asks(talk.thing).last().is_some_and(|it| it.state == AskState::Open)).await;
    let ask = p.w.asks(talk.thing).last().unwrap().id;
    p.w.ok(Act::Answer { ask, answer: Answer::AllowAlways }).await;
    assert!(matches!(talk.p.hear().await, Tell::Answer { .. }));
    for _ in 0..2 {
        let ask = p.answered(&mut talk, reaches("Chrome", PRICES)).await;
        let offers = matches!(ask.kind, AskKind::Permission { always: true, .. });
        assert_eq!((ask.wants, offers), (Wants::Leave, false), "it offers no yes for always");
    }
    // The yes for always from before is for a browser that agents do not use any more.
    p.set(Browser::Nova).await;
    p.turned(&mut talk, "Chrome", PRICES).await;
    talk.p.tell(asks_itself("Chrome", PRICES)).await;
    assert!(matches!(talk.p.hear().await, Tell::Instead { .. }));
}

/// The card about where a page opens offers no yes for always. Whatever window sends one all the same, it is a yes for once and
/// allows its program nothing.
#[tokio::test]
async fn a_yes_for_always_where_none_was_offered_is_one_for_once() {
    let mut p = Place::new().await;
    let mut talk = p.says("What does it cost?").await;
    p.set(Browser::Ask).await;
    p.may(&talk, Rights::Auto).await;
    talk.p.tell(reaches("Chrome", PRICES)).await;
    p.w.until("a question", |w| w.asks(talk.thing).last().is_some_and(|it| it.state == AskState::Open)).await;
    let ask = p.w.asks(talk.thing).last().unwrap().id;
    p.w.ok(Act::Answer { ask, answer: Answer::AllowAlways }).await;
    assert!(matches!(talk.p.hear().await, Tell::Answer { answer: Answer::Allow, .. }));
    assert!(!p.w.thing(talk.thing).allowed);
    p.may(&talk, Rights::Asks).await;
    p.answered(&mut talk, asks_itself("Chrome", PRICES)).await;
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
    assert!(matches!(talk.p.hear().await, Tell::Answer { answer: Answer::Allow, .. }));
    // A program can call the tool of such a browser as it likes.
    for (who, named) in [("Playwright's browser", true), ("Chrome", false)] {
        let mut talk = p.says("Use Playwright for this").await;
        let away = Away { who: who.into(), ..Away::to(PRICES) };
        talk.p.tell(reaches_by("playwright browser_navigate", away)).await;
        let heard = talk.p.hear().await;
        let goes = matches!(heard, Tell::Answer { answer: Answer::Allow, .. });
        assert_eq!((goes, matches!(heard, Tell::Instead { .. })), (named, !named), "{who}: {heard:?}");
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
    p.may(&talk, Rights::Auto).await;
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
