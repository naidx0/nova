//! No screen offers what the agent of that talk cannot do. All that a program can say of itself (`Can`) stands in one table,
//! with the place that offers it, and each of the six is taken through all of those places.

use nova_desk::{Desk, known};
use nova_model::{Can, Rights, ThingId};
use serde_json::{Value, json};
use stencil_ui::PointerButton::Secondary;
use stencil_ui::{Key, Modifiers};

use crate::rooms;
use crate::tests::Screen;

const CTRL: Modifiers = Modifiers { primary: true, secondary: false, shift: false, alt: false, alt_right: false };

/// What each of them cannot, as its driver says it (`a_look_says_what_is_there` and
/// `what_nova_offers_is_what_the_driver_does` in nova-agents), and one that can next to nothing.
const CANNOT: [(&str, &str, &[&str]); 7] = [
<<<<<<< the-base
    ("claude", "Claude Code", &["leaves_out", "unseen", "tells_helper"]),
    ("codex", "Codex", &["take_back", "unseen", "plan", "offers", "rooms", "tells_helper", "own_first"]),
||||||| d0ad81d337
    ("claude", "Claude Code", &["leaves_out", "unseen"]),
    ("codex", "Codex", &["take_back", "unseen", "plan", "offers", "rooms"]),
=======
    ("claude", "Claude Code", &["leaves_out", "unseen", "tells_helper"]),
    ("codex", "Codex", &["take_back", "unseen", "plan", "offers", "rooms", "tells_helper"]),
>>>>>>> as-it-was
    (
        "antigravity",
        "Antigravity",
        &[
            "take_back",
            "ask",
            "plan",
            "shorten",
            "holds_reads",
            "alone",
            "rooms",
            "thinks",
            "offers",
            "ends_helper",
            "names",
            "accounts",
            "tells_helper",
            "patient",
            "own_first",
        ],
    ),
    (
        "grok",
        "Grok Build",
<<<<<<< the-base
        &[
            "take_back",
            "unseen",
            "alone",
            "rooms",
            "thinks",
            "offers",
            "names",
            "accounts",
            "tells_helper",
            "patient",
            "own_first",
        ],
||||||| d0ad81d337
        &["take_back", "unseen", "alone", "rooms", "thinks", "offers", "names", "accounts", "patient"],
=======
        &["take_back", "unseen", "alone", "rooms", "thinks", "offers", "names", "accounts", "tells_helper", "patient"],
>>>>>>> as-it-was
    ),
    (
        "omp",
        "OMP",
        &[
            "leaves_out",
            "unseen",
            "holds_auto",
            "alone",
            "rooms",
            "thinks",
            "offers",
            "names",
            "accounts",
            "signs_out",
            "patient",
            "own_first",
        ],
    ),
    (
        "devin",
        "Devin",
        &[
            "take_back",
            "plan",
            "shorten",
            "alone",
            "rooms",
            "thinks",
            "offers",
            "ends_helper",
            "names",
            "accounts",
            "tells_helper",
            "patient",
            "own_first",
        ],
    ),
    (
        "little",
        "Little",
        &[
            "take_back",
            "leaves_out",
            "unseen",
            "ask",
            "plan",
            "pictures",
            "shorten",
            "holds_asks",
            "holds_reads",
            "holds_auto",
            "alone",
            "rooms",
            "thinks",
            "offers",
            "ends_helper",
            "slashes",
            "names",
            "accounts",
            "signs_out",
            "tells_helper",
            "patient",
            "own_first",
        ],
    ),
];

/// When it is looked for: while the agent works, once it rests, or with no talk at all.
#[derive(Clone, Copy, PartialEq)]
enum When {
    Works,
    Rests,
    /// Nothing offers it. Why that is so stands beside it.
    Never,
}

type Offered = fn(&mut Screen, ThingId, &str) -> bool;

fn nowhere(_: &mut Screen, _: ThingId, _: &str) -> bool {
    false
}

/// The menu of the tab in front, as a press with the other button opens it.
fn in_menu(s: &mut Screen, words: &str) -> bool {
    let tab = s.one(".tab.on");
    s.press_with(tab, Secondary);
    s.run(400.0);
    let there = s.text().contains(words);
    assert!(s.text().contains("Rename"), "it is the menu: {}", s.text());
    s.key(Key::Escape, Modifiers::default());
    s.run(300.0);
    there
}

/// As the person set it nobody warns of this one.
fn is_held(s: &mut Screen, to: Rights) -> bool {
    s.window.nova.act(|d| d.let_agents(0, to));
    s.run(400.0);
    let held = s.all(".pane.on .talk-held").is_empty();
    s.window.nova.act(|d| d.let_agents(0, Rights::All));
    s.run(200.0);
    held
}

fn info<'a>(d: &'a Desk, agent: &str) -> &'a nova_model::AgentInfo {
    d.agents_at(0).unwrap().iter().find(|it| it.name == agent).unwrap()
}

/// What a program can say of itself, and where a screen offers that.
<<<<<<< the-base
const PLACES: [(&str, When, &str, Offered); 23] = [
||||||| d0ad81d337
const PLACES: [(&str, When, &str, Offered); 21] = [
=======
const PLACES: [(&str, When, &str, Offered); 22] = [
>>>>>>> as-it-was
    ("steer", When::Never, "one can always write; the row says when it is read", nowhere),
    ("take_back", When::Works, "a press on what one said while it works, at the box, changes it", |s, thing, _| {
        s.types("say And the tea");
        s.key(Key::Enter, Modifiers::default());
        s.until("it is with the agent", |s| {
            s.window.nova.desk.said_waiting(thing).iter().any(|it| it.text.contains("And the tea") && it.there)
        });
        s.run(300.0);
        !s.all(".pane.on .waits-line:not(.waits-late)").is_empty()
    }),
    ("leaves_out", When::Never, "the same button: it is told to leave it out", nowhere),
    ("unseen", When::Never, "the row says Sent and not when", nowhere),
    ("resume", When::Never, "the engine tells a new talk what was said", nowhere),
    ("ask", When::Never, "a question comes from the agent", nowhere),
    ("plan", When::Never, "a plan stands there when there is one", nowhere),
    ("pictures", When::Never, "one that cannot see it gets the path", nowhere),
    ("shorten", When::Rests, "Shorten now, and /compact", |s, thing, _| s.window.nova.desk.can_shorten(thing)),
    ("holds_asks", When::Rests, "nothing warns when agents ask first", |s, _, _| is_held(s, Rights::Asks)),
    ("holds_reads", When::Rests, "nothing warns when agents only read", |s, _, _| is_held(s, Rights::Reads)),
    ("holds_auto", When::Rests, "Auto, behind the three dots of its session", |s, _, _| {
        s.press(".pane.on [aria-label=More]");
        s.run(400.0);
        s.choose("May: as in the settings");
        s.run(400.0);
        let auto = s.each(".pop:not(.closing) .mi").iter().any(|it| it.trim().starts_with("Auto"));
        s.key(Key::Escape, Modifiers::default());
        s.run(300.0);
        auto
    }),
    ("alone", When::Never, "Nova takes one that can for what happens by itself", nowhere),
    ("rooms", When::Rests, "Invite somebody", |s, thing, _| rooms::invites(&s.window.nova, thing)),
    ("thinks", When::Never, "Nova asks whoever can, and nobody chooses that", nowhere),
    ("offers", When::Rests, "whose plan Offer what to say next counts toward", |s, _, agent| {
        let label = info(&s.window.nova.desk, agent).label.clone();
        s.window.nova.desk.setting("help-next").unwrap().about.contains(&label)
    }),
    ("ends_helper", When::Works, "Stop at one helper", |s, thing, _| {
        let helper = s.window.nova.desk.helpers_of(thing)[0].thing.unwrap();
        s.window.nova.desk.can_stop(helper)
    }),
<<<<<<< the-base
    ("tells_helper", When::Works, "what stands in the box of a helper goes at once", |s, thing, _| {
        let d = &s.window.nova.desk;
        d.hears_itself(d.helpers_of(thing)[0].thing.unwrap(), "Leave out the tea")
    }),
    ("own_first", When::Never, "whoever has the default has the name of that model in the box", nowhere),
||||||| d0ad81d337
=======
    ("tells_helper", When::Works, "what stands in the box of a helper goes at once", |s, thing, _| {
        let d = &s.window.nova.desk;
        d.hears_itself(d.helpers_of(thing)[0].thing.unwrap(), "Leave out the tea")
    }),
>>>>>>> as-it-was
    ("slashes", When::Never, "what it lists is what stands there", nowhere),
    ("names", When::Rests, "Find a better name", |s, _, _| in_menu(s, "Find a better name")),
    ("accounts", When::Rests, "Add another account", |s, _, agent| s.window.nova.desk.accounts(0, agent).is_some()),
    ("signs_out", When::Rests, "Sign out", |s, _, agent| known::signs_out(info(&s.window.nova.desk, agent)).is_some()),
];
/// This one is told to nobody: how long the engine lets one of its calls take.
const INSIDE: [&str; 1] = ["patient"];

pub(crate) fn agents(but: &[&str]) -> Value {
    let names: Vec<_> = json!(Can::default()).as_object().unwrap().keys().cloned().collect();
    let one = |(name, label, cannot): &(&str, &str, &[&str])| {
        let can: serde_json::Map<_, _> =
            names.iter().map(|it| (it.clone(), json!(!cannot.contains(&it.as_str())))).collect();
        json!({"name": name, "label": label, "version": "1.0.0", "signed_in": true, "models": [format!("{label} One")],
            "sign_in": format!("{name} login"), "accounts": !cannot.contains(&"accounts"), "can": can})
    };
    CANNOT.iter().filter(|it| !but.contains(&it.0)).map(one).collect()
}

fn screen(but: &[&str]) -> Screen {
    let mut s = Screen::with(|data| {
        std::fs::write(data.join("absent"), "").unwrap();
        std::fs::write(data.join("accounts"), "").unwrap();
        std::fs::write(data.join("agents.json"), agents(but).to_string()).unwrap();
    });
    let count = agents(but).as_array().unwrap().len();
    s.until("who is here", |s| {
        s.window.nova.desk.agents_at(0).is_some_and(|all| all.len() > count && all.iter().all(|it| !it.silent()))
    });
    s
}

#[test]
fn all_that_a_program_can_say_of_itself_has_its_place() {
    let mut known: Vec<_> = PLACES.iter().map(|it| it.0).chain(INSIDE).collect();
    known.sort_unstable();
    let all = json!(Can::default());
    let mut all: Vec<_> = all.as_object().unwrap().keys().map(String::as_str).collect();
    all.sort_unstable();
    assert_eq!(all, known, "say in PLACES which screen offers it, or why none does");
    for (what, when, place, _) in PLACES {
        assert!(!place.is_empty(), "{what}");
        if when != When::Never {
            let can = |it: &(&str, &str, &[&str])| !it.2.contains(&what);
            assert!(
                CANNOT.iter().any(can) && !CANNOT.iter().all(can),
                "{what}: one can and one cannot, or it proves nothing"
            );
        }
    }
}

#[test]
fn no_screen_offers_what_the_agent_of_that_talk_cannot_do() {
    for (agent, label, cannot) in CANNOT {
        let mut s = screen(&[]);
        s.window.nova.act(|d| d.begin_with(0, agent));
        s.key(Key::Char('t'), CTRL);
        s.run(300.0);
        // It reads between two steps, and this step takes until somebody writes `go`.
        s.say("between\nfull 42\nsay I look at the prices.\nhelp a asks Explore | Check the prices | Read all of them.\nhelp a behind\nhold");
        s.until("it works", |s| s.says(".pane.on .answer").contains("the prices"));
        let thing = s.window.nova.here().unwrap();
        s.until("its helper", |s| s.window.nova.desk.helpers_of(thing).iter().any(|it| it.thing.is_some()));
        s.run(300.0);
        for now in [When::Works, When::Rests] {
            for (what, _, place, offered) in PLACES.iter().filter(|it| it.1 == now) {
                // Who cannot give words back can be told to leave them out: one button for both.
                let can = !cannot.contains(what) || *what == "take_back" && !cannot.contains(&"leaves_out");
                assert_eq!(offered(&mut s, thing, agent), can, "{label}, {what}: {place}");
            }
            s.window.nova.act(|d| d.stop(thing));
            s.until("it rests", |s| s.window.nova.desk.running().is_empty());
            s.run(500.0);
        }
    }
}

<<<<<<< the-base
/// Nobody stands between the person and a helper that hears them itself, so the note names that one and not its session.
#[test]
fn who_has_the_words_is_who_is_named() {
    for (agent, helper) in [("omp", true), ("claude", false)] {
        let mut s = screen(&[]);
        s.window.nova.act(|d| d.begin_with(0, agent));
        s.key(Key::Char('t'), CTRL);
        s.run(300.0);
        s.say("say I ask one.\nhelp a asks Explore | Check the prices | Read all of them.\nhelp a behind\nwait");
        s.watch();
        s.until("one works", |s| s.all(".helper").len() == 1);
        s.run(300.0);
        s.goes_to(s.one(".helper"));
        s.until("its talk", |s| !s.all(".looks-on .field").is_empty());
        s.press(".looks-on .field");
        s.types("Leave out the tea");
        s.key(Key::Enter, Modifiers::default());
        let note = s.window.nova.note().unwrap_or_default().to_owned();
        assert!(note.contains("has your words"), "{note}");
        assert_eq!(note.contains("Check the prices"), helper, "{agent}: {note}");
        // In its talk beside the session its box says it, too.
        let thing = s.window.nova.desk.things().find(|it| !it.inside && it.name.starts_with("Say I ask")).unwrap().id;
        let one = s.window.nova.desk.helpers_of(thing)[0].thing.unwrap();
        crate::helpers::goes(&mut s.window.nova, thing, one);
        s.until("its box there", |s| !s.all(".helpers-talk .field").is_empty());
        s.run(400.0);
        assert_eq!(s.text().contains(crate::helpers::PASSED_ON), !helper, "{agent}, one: {}", s.text());
    }
}

||||||| d0ad81d337
=======
/// Nobody stands between the person and a helper that hears them itself, so the note names that one and not its session.
#[test]
fn who_has_the_words_is_who_is_named() {
    for (agent, helper) in [("omp", true), ("claude", false)] {
        let mut s = screen(&[]);
        s.window.nova.act(|d| d.begin_with(0, agent));
        s.key(Key::Char('t'), CTRL);
        s.run(300.0);
        s.say("say I ask one.\nhelp a asks Explore | Check the prices | Read all of them.\nhelp a behind\nwait");
        s.watch();
        s.until("one works", |s| s.all(".helper").len() == 1);
        s.run(300.0);
        s.goes_to(s.one(".helper"));
        s.until("its talk", |s| !s.all(".looks-on .field").is_empty());
        s.press(".looks-on .field");
        s.types("Leave out the tea");
        s.key(Key::Enter, Modifiers::default());
        let note = s.window.nova.note().unwrap_or_default().to_owned();
        assert!(note.contains("has your words"), "{note}");
        assert_eq!(note.contains("Check the prices"), helper, "{agent}: {note}");
        // In the list beside the talk, in the box of that one and in the one for all.
        let thing = s.window.nova.desk.things().find(|it| !it.inside && it.name.starts_with("Say I ask")).unwrap().id;
        let one = s.window.nova.desk.helpers_of(thing)[0].thing.unwrap();
        crate::helpers::goes(&mut s.window.nova, thing, one);
        s.until("its box in the list", |s| !s.all(".helpers-below .looks-on .field, .helpers-below .field").is_empty());
        s.run(400.0);
        assert_eq!(s.text().contains(crate::helpers::PASSED_ON), !helper, "{agent}, one: {}", s.text());
        crate::helpers::tells_all(&mut s.window.nova, thing);
        s.until("the box for all", |s| !s.all(".helpers-all .field").is_empty());
        s.run(400.0);
        assert_eq!(s.text().contains(crate::helpers::PASSED_ON), !helper, "{agent}, all: {}", s.text());
    }
}

>>>>>>> as-it-was
/// Another account of it has no words of the person, so that is the way out.
#[test]
fn who_tells_what_is_only_the_persons_says_so_where_one_invites() {
    let mut s = screen(&[]);
    s.window.nova.act(|d| d.begin_with(0, "codex"));
    s.key(Key::Char('t'), CTRL);
    s.run(300.0);
    s.say("say Here");
    s.until("it said so", |s| s.says(".pane.on .answer").contains("Here"));
    let thing = s.window.nova.here().unwrap();
    rooms::open(&mut s.window.nova, thing);
    s.run(600.0);
    assert!(s.text().contains(&nova_model::rooms::tells_own("Codex")), "{}", s.text());
    s.still("able-room-codex");
    s.press("#room-account");
    s.run(600.0);
    let terminals = s.window.nova.desk.things().filter(|it| matches!(it.kind, nova_model::Kind::Terminal { .. }));
    assert_eq!(terminals.count(), 1, "its sign-in begins beside this");
    assert!(!s.text().contains("for rooms"), "and nothing lies over it: {}", s.text());
}

/// Routines were offered where none could run: each said so only when its time had come.
#[test]
fn a_routine_is_offered_only_where_one_can_run() {
    for (but, can) in [(&[][..], true), (&["claude", "codex"], false)] {
        let mut s = screen(but);
        crate::control::itself::show(&mut s.window.nova, None);
        s.run(600.0);
        let news = s.all("#new-routine").len();
        assert_eq!((news, s.text().contains(nova_desk::words::NOBODY_ALONE)), (usize::from(can), !can), "{}", s.text());
        assert_eq!(s.all(".to-start .pill").is_empty(), !can);
        assert_eq!(s.says(".reach-first").contains("every morning"), can, "nor does Nova's own talk begin with one");
        s.still(&format!("able-routines-{can}"));
    }
}

#[test]
fn room_names_explain_why_an_invitation_is_unavailable() {
    unavailable_invitation();
}

fn unavailable_invitation() -> Screen {
    let mut s = screen(&[]);
    s.window.nova.act(|d| d.begin_with(0, "codex"));
    s.key(Key::Char('t'), CTRL);
    s.run(300.0);
    s.say("say Here");
    s.until("the answer", |s| s.says(".pane.on .answer").contains("Here"));
    s.press(".pane.on [aria-label=More]");
    s.run(400.0);
    assert!(s.says(".pop .mi").contains("Invite somebody"), "{}", s.text());
    assert!(s.says(".pop .mi").contains("Shares personal instructions"), "{}", s.text());
    s
}

#[test]
#[ignore = "offscreen invitation pictures"]
fn room_names_invitation_pictures() {
    let mut s = unavailable_invitation();
    for ground in ["night", "black"] {
        s.window.nova.act(|d| d.set("frame", ground));
        s.shots(&format!("names-invite-{ground}"), &[(860.0, 900.0), (1440.0, 900.0)], 400.0);
        assert!(s.says(".pop .mi").contains("Shares personal instructions"));
    }
}
