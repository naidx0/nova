//! A card over the box as a person sees it, for the pictures and the film that the owner looks at. It stands by itself, so that it
//! draws the same talk in the version before: there it needs only its line in `mod.rs`.
//!
//! `NOVA_PICTURES=<folder>` and `shown::over_look:: --ignored`.

use nova_desk::Ground;
use stencil_ui::NodeId;

use super::card_tests::{AGREES, EASTER};
use crate::pages::look_tests::Film;
use crate::talk::tests::thing;
use crate::tests::Screen;

pub const WORDS: &str = "The orders of last year are here. I filled in what I would take.";
const ASKS: &str = "Make the page for Easter";
const LABELS: &str = "```ask\ntitle The labels\nWhich paper? | *White, Cream, Kraft\nHow many? | 20 to 400, *150 | You used 140 last year\n```";

const LIBRARY: &str = "say The calendar uses a library that nobody works on any more.\nalso Which library? temporal (Recommended): Its types are those of the browser, date-fns: 13 KB and known to all, none: A page of our own code\nalso Who may change a day? Everybody, Only me\nfree From when on? Now, With the next release\nsay Good.\nhold";

fn line(words: &str) -> String {
    words.replace('\n', "\\n")
}

/// It is asked these, and does this. Nothing in it is called as in a test.
fn played(plays: &serde_json::Value) -> Screen {
    let mut s = Screen::with(|it| {
        std::fs::write(it.join("plays.json"), plays.to_string()).unwrap();
        std::fs::write(it.join("models"), "Large\nSmall").unwrap();
    });
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s
}

fn asks_for(words: &str, steps: &str, seen: &str) -> Screen {
    // What the two answers of the film come to.
    let gives = AGREES
        .replace("Small, Family | as you guessed", "Small | changed")
        .replace("2027-03-20 | as you guessed", "2027-03-16 | changed");
    let mut s = played(&serde_json::json!({
        words: steps,
        "Look at the prices too": "say They are the same as last year.",
        gives: "say Good: only the small box, and orders until Tuesday 16 March. I build the page now.",
    }));
    s.say(words);
    s.until("its work", |s| s.text().contains(seen));
    s.run(900.0);
    s
}

fn easter(steps: &str, seen: &str) -> Screen {
    asks_for(ASKS, &format!("say {}\n{steps}", line(&format!("{WORDS}\n\n{EASTER}"))), seen)
}

/// The plan of its agent is used up. What one says now is heard once it opens.
pub fn plan_waits() -> Screen {
    let mut s = easter("ran ls shop => 4 files\nlimit 209", "limit is reached");
    s.window.nova.focus_box();
    s.say("Look at the prices too");
    s.until("it waits for its plan", |s| s.says(".talk-now").contains("Plan resets"));
    s.run(900.0);
    s
}

/// A session on another computer of the person: it asked with a card and went on, and then its computer went.
pub fn away() -> Screen {
    use nova_model::{
        Body, Down, Host, HostId, Item, ItemId, Kind, Mark, PROTOCOL, Row, StartId, Thing, ThingId, Work,
    };
    use nova_model::{Workspace, WorkspaceId};
    const ROAD: &str = "desk";
    let mut s = Screen::new();
    s.until("agents", |s| s.all(".agents-come").is_empty());
    let (now, space) = (crate::nova::now(), WorkspaceId::new());
    let talk = Thing {
        mark: Mark::Working { work: Work::Run },
        ..Thing::new(ThingId::new(), space, Kind::Thread { pick: None }, ASKS.into(), now - 240_000)
    };
    let host = Host {
        id: HostId::new(),
        name: "Desk".into(),
        system: "windows".into(),
        laptop: false,
        made: None,
        version: "1".into(),
    };
    let ran = nova_model::Call {
        target: "ls shop".into(),
        tool: nova_model::Tool::Run,
        state: nova_model::CallState::Done,
        ..Default::default()
    };
    let said = Body::Said(nova_model::Said {
        by: nova_model::Who::Me,
        text: ASKS.into(),
        files: vec![],
        pick: None,
        sent: nova_model::Sent::Taken,
        answers: vec![],
        left_out: false,
        chosen: vec![],
    });
    let words = Body::Words { text: format!("{WORDS}\n\n{EASTER}"), done: true };
    let all = [said, words, Body::Call(ran)];
    let item = |(n, body)| Item {
        id: ItemId::new(),
        thing: talk.id,
        n,
        rev: 9,
        at: now - 200_000,
        run: None,
        stands: None,
        body,
    };
    let (id, items) = (talk.id, (1..).zip(all).map(item).collect());
    let rows = vec![Row::Workspace(Workspace::new(space, "Shop".into(), None, now)), Row::Thing(talk)];
    s.window.nova.act(|d| {
        d.link(ROAD);
        d.hear(ROAD, Down::Welcome { protocol: PROTOCOL, host, start: StartId::new(), nova: ThingId::new() });
        d.hear(ROAD, Down::Rows { rev: 9, rows, anew: true });
        d.go(nova_desk::View::Thing(id));
    });
    s.run(100.0);
    s.window.nova.act(|d| {
        d.hear(ROAD, Down::Items { thing: id, rev: 9, items, older: Some(false), anew: true });
        d.time(now - 120_000);
        d.hear(ROAD, Down::Bye { words: nova_model::AWAY.into() });
        d.time(now);
    });
    s.run(900.0);
    s
}

/// Two sessions stand beside each other, and each of their agents went on behind its card.
pub fn two_beside() -> Screen {
    let goes = |words: &str, card: &str, on: &str| format!("say {}\n{on}\nhold", line(&format!("{words}\n\n{card}")));
    let labels = "The sizes of the jars are known. Two things are open.";
    let mut s = played(&serde_json::json!({
        ASKS: goes(WORDS, EASTER, "ran ls shop => 4 files"),
        "Print the labels for it": goes(labels, LABELS, "ran ls labels => 3 files"),
    }));
    s.say(ASKS);
    s.until("its work", |s| s.text().contains("ls shop"));
    s.window.nova.act_then_type(|d| d.begin_beside(None));
    s.run(400.0);
    s.say("Print the labels for it");
    s.until("the other one", |s| s.text().contains("ls labels"));
    s.run(900.0);
    s
}

/// A session, and beside it the page of who helps it. That one asks several things at once.
pub fn helper_beside() -> Screen {
    let starts = r#"tool start {"words": "Cut the labels", "name": "Labels"}"#;
    let builds = "Labels cuts them. I build the page meanwhile. This is what comes on it:\n\n1. The boxes with their prices, and what is in each\n2. The day until which one can order\n3. How many are left\n4. A field for the address, or for the hour at which one fetches it\n5. What we did last year, with two pictures\n\nWhat I leave as it was:\n\n- The colors and the letters of the shop\n- How one pays\n- The letter that goes out after an order\n- The page for those who sell our boxes\n- The sizes of the jars\n\nWhat I look up while I am at it: how many of each box went out last year, and on which days most of them were ordered.\n\nThe page of last year stays where it is until this one is ready. Nobody sees the new one before you say so.";
    let mut s = played(&serde_json::json!({
        ASKS: format!("say {}\n{starts}\nsay {}\nran ls shop => 4 files\nhold", line(&format!("{WORDS}\n\n{EASTER}")), line(builds)),
        "Cut the labels": "say I looked at the four sizes.\nalso Which paper? White, Cream\nalso Who cuts them? The printer, We do\nsay The rest is ready.\nhold",
    }));
    s.say(ASKS);
    s.until("its work", |s| s.text().contains("ls shop"));
    let of = thing(&s);
    s.until("who helps asks", |s| s.window.nova.desk.helpers_of(of).iter().any(|it| it.asks));
    let helper = s.window.nova.desk.helpers_of(of)[0].thing.unwrap();
    crate::helpers::shows(&mut s.window.nova, of, helper);
    s.until("its questions", |s| s.text().contains("Which paper?"));
    s.run(900.0);
    s
}

fn sees(name: &str, s: &mut Screen) {
    for ground in [Ground::Night, Ground::Black] {
        s.window.nova.act(|d| d.set("frame", ground.key()));
        for (wide, high) in [(1440.0, 900.0), (480.0, 700.0)] {
            s.over_nothing();
            s.still_at(&format!("{name}-{}-{wide}", ground.key()), wide, high);
        }
    }
}

#[test]
#[ignore = "pictures to look at"]
fn pictures_of_a_card_while_its_agent_works() {
    let steps = "ran ls shop => 4 files\nread shop/orders.csv, shop/boxes.csv\nran npm test => 48 passed\nhold";
    sees("1-works-on", &mut easter(steps, "48 passed"));
}

#[test]
#[ignore = "pictures to look at"]
fn pictures_of_several_questions_and_words_in_the_box() {
    let mut s = asks_for("Replace the calendar", LIBRARY, "nobody works on");
    s.until("they are asked", |s| s.text().contains("From when on?") || s.text().contains("2 more"));
    sees("2-several", &mut s);
    s.window.nova.focus_box();
    s.types("Look at temporal once more");
    sees("3-words", &mut s);
}

#[test]
#[ignore = "pictures to look at"]
fn pictures_of_a_card_with_another_line() {
    sees("4-plan", &mut plan_waits());
    sees("5-away", &mut away());
}

#[test]
#[ignore = "pictures to look at"]
fn pictures_of_two_cards() {
    sees("6-sessions", &mut two_beside());
    sees("7-helper", &mut helper_beside());
}

/// Its agent goes on for three steps, the person answers two of the questions and sends.
fn film(look: Ground, wide: u16, high: u16) {
    let name = format!("8-film-{}-{wide}", look.key());
    let steps = "hold\nran ls shop => 4 files\nhold second\nread shop/orders.csv, shop/boxes.csv\nhold third\nran npm test => 48 passed\nhold fourth";
    let s = easter(steps, "I filled in");
    let mut film = Film::of(&name, s, look.key(), (wide, high), 2);
    film.rolls(1200.0);
    for next in ["go", "second", "third"] {
        film.s.goes_on(next);
        // By the clock of the film, and the engine has its own.
        std::thread::sleep(std::time::Duration::from_millis(500));
        film.rolls(1300.0);
    }
    // From here on nothing over the card moves until it is sent.
    let over = |s: &Screen| -> Vec<(NodeId, [f32; 4])> {
        let all = s.all(".talk-scroll .talk-row, .talk-now").into_iter();
        all.map(|it| (it, s.seen(it))).collect()
    };
    let had = over(&film.s);
    for says in [".over-card .ask-body.is-open .ask-one", ".over-card .ask-body.is-open .ask-day"] {
        let at = film.s.all(says)[1];
        film.taps(at);
        film.rolls(700.0);
        if says.ends_with("one") {
            let next = film.s.one(".over-card [data-does=next]");
            film.taps(next);
            film.rolls(900.0);
        }
        for (it, was) in &had {
            let is = film.s.seen(*it);
            assert!((is[1] - was[1]).abs() < 0.01 && (is[3] - was[3]).abs() < 0.01, "{name}: {was:?} is at {is:?}");
        }
    }
    let send = film.s.one(".over-card [data-does=send-card]");
    film.taps(send);
    film.rolls(1800.0);
    assert!(film.s.text().contains("only the small box"), "{}", film.s.text());
    film.is_whole();
}

#[test]
#[ignore = "a film to look at"]
fn film_of_a_card_in_a_wide_window() {
    film(Ground::Night, 1440, 900);
}

#[test]
#[ignore = "a film to look at"]
fn film_of_a_card_in_a_small_window() {
    film(Ground::Black, 480, 700);
}
