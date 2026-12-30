//! Nova's own talk: what stands beside its words, where it begins, and where it leads.

use nova_desk::View;
use nova_model::tools::{Did, What};
use nova_model::{Body, Call, CallState, Ended, Said, Sent, ThingId, Tool, Who, Why, tools};
use stencil_ui::{Key, Modifiers, NodeId, PointerButton};

use super::tests::{hears, messenger, thing};
use crate::tests::Screen;

const WISH: &str = "Look at the taxes of last year and find me what is still due, with the days and where each of them is paid, please";

/// Nova's talk with a session that it put on something.
fn with_a_session() -> (Screen, ThingId) {
    let mut s = messenger();
    s.say("> Look after this: Taxes\ntool start {\"words\": \"wait\", \"name\": \"Taxes\"}\nsay On it");
    s.until("it is at work, and Nova rests", |s| {
        s.window.nova.desk.errands().iter().any(|it| it.what == "Taxes" && it.thing.is_some())
            && !s.window.nova.desk.paper(thing(s)).works
    });
    let to = s.window.nova.desk.errands().iter().find_map(|it| it.thing).unwrap();
    (s, to)
}

fn did(what: What, thing: ThingId, name: &str) -> Body {
    Body::Did(Did {
        what,
        thing: Some(thing),
        name: name.into(),
        no: None,
        picture: None,
        sign_in: None,
        set: None,
        drew: None,
        said: None,
        sorted: None,
        leads: None,
        shown: false,
    })
}

fn mine(text: &str) -> Body {
    let (text, files) = (text.into(), vec![]);
    Body::Said(Said { by: Who::Me, text, files, pick: None, sent: Sent::Taken, answers: vec![], left_out: false })
}

fn words(text: impl Into<String>) -> Body {
    Body::Words { text: text.into(), done: true }
}

fn end() -> Body {
    Body::Ended(Ended { why: Why::Done, took: 13_000, ..Ended::default() })
}

fn step() -> Body {
    Body::Call(Call { tool: Tool::Run, target: "cargo test".into(), state: CallState::Done, ..Call::default() })
}

/// Where the first sign or word in here begins.
fn begins(s: &mut Screen, node: NodeId) -> Option<f32> {
    let all = s.window.ui.query_all_in(node, ".ico, .who, .swap-sign, p, .fades, .verb, td").unwrap();
    all.into_iter().map(|it| s.rect(it)).filter(|it| it[2] > 0.0 && it[3] > 0.0).map(|it| it[0]).reduce(f32::min)
}

/// A sign stood at 31, its bubble at 30, a line at 44, a name at 55 and the quoted wish at 48.
#[test]
fn an_answer_of_nova_has_the_edge_of_its_bubble_and_that_of_its_words_and_no_other() {
    let (mut s, to) = with_a_session();
    let failed = Ended { why: Why::Failed("It is out of reach.".into()), took: 2_000, ..Ended::default() };
    hears(
        &mut s,
        [
            mine(WISH),
            did(What::Helper, to, "Taxes"),
            end(),
            did(What::Answers, to, WISH),
            step(),
            words(format!("Two are due. {WISH}. {WISH}\n\n| What | When |\n|---|---|\n| Rent | May |")),
            end(),
            mine("And now?"),
            Body::Ended(failed),
        ],
    );
    for (wide, high) in [(1440.0, 900.0), (900.0, 900.0), (480.0, 800.0)] {
        s.window.ui.set_viewport(wide, high, 2.0);
        s.run(500.0);
        let bubble = s.one(".row-answer .bubble");
        let edge = s.rect(bubble)[0];
        let first = s.part(bubble, "p");
        let text = s.rect(first)[0];
        assert!((text - edge - 14.0).abs() < 0.6, "{wide}: the words of a bubble at {text}, itself at {edge}");
        let mut seen = vec![];
        for row in s.all(".messenger .talk-rows .talk-row:not(.row-mine)") {
            let kind = s.window.ui.attr(row, "class").and_then(|it| Some(it.text()?.into_owned())).unwrap_or_default();
            if let Some(at) = begins(&mut s, row) {
                assert!(
                    (at - text).abs() < 1.0,
                    "{wide}: {kind:?} begins at {at}, the words at {text}: {}",
                    s.window.ui.text_content(row)
                );
                seen.push(kind);
            }
        }
        // Its words fill the bubble, so it is as wide as one may be, and the wish ends there at the latest.
        let ([_, _, w, _], quote) = (s.rect(bubble), s.one(".answers-to"));
        let most = edge + w;
        let [at, _, long, _] = s.rect(quote);
        assert!(at + long <= most + 0.6, "{wide}: the wish ends at {}, a bubble at {most} at most", at + long);
        assert!(at + long > most - 8.0, "{wide}: it is long enough to say so: {} of {most}", at + long);
        assert!(seen.len() >= 4, "{wide}: the link, the wish, the answer and what went wrong: {seen:?}");
        let copy = s.part(s.window.ui.closest(bubble, ".talk-row").unwrap(), ".told-copy .ico");
        let at = s.rect(copy)[0];
        assert!((at - text).abs() < 2.0, "{wide}: under the answer it begins at {at}, the words at {text}");
        let (links, signs) = (s.all(".session-link").len(), s.all(".session-link .who").len());
        assert_eq!((links, s.all(".answers-to .ico").len()), (signs, 1), "{wide}: each has its sign");
    }
}

#[test]
fn a_session_that_nova_started_is_named_once_by_its_words_or_by_a_link() {
    let (mut s, to) = with_a_session();
    let started = || did(What::Helper, to, "Taxes");
    // No words yet.
    hears(&mut s, [mine("Look at the taxes"), started()]);
    assert_eq!((s.each(".session-link"), s.all(".session-link .who").len()), (vec!["Taxes".to_owned()], 1));
    assert!(!s.text().contains("Started a helper"), "{}", s.text());
    // They name it.
    let named = format!("I am [looking at your taxes](nova:{}).", tools::short(to.0));
    hears(&mut s, [mine("Look at the taxes"), started(), words(named), end()]);
    assert_eq!(
        (s.all(".session-link").len(), s.each(".answer .helper-named")),
        (0, vec!["looking at your taxes".to_owned()])
    );
    // They do not: it stands under them, once.
    hears(&mut s, [mine("Look at the taxes"), started(), words("I am at it."), end()]);
    assert_eq!(s.each(".session-link"), ["Taxes"]);
    let (link, bubble) = (s.one(".bubbles .session-link"), s.one(".row-answer .bubble"));
    let (link_at, bubble_at) = (s.rect(link), s.rect(bubble));
    assert!(link_at[1] >= bubble_at[1] + bubble_at[3], "{link_at:?} under {bubble_at:?}");
    s.press_with(link, PointerButton::Primary);
    s.until("its page", |s| s.window.nova.here() == Some(to));
}

/// It led to the session, which nobody expects of their own words.
#[test]
fn a_press_on_the_quoted_wish_shows_it_where_it_was_said() {
    let (mut s, to) = with_a_session();
    let nova = thing(&s);
    let quoted = nova_model::clip(WISH, 60);
    let long = || words((1..60).map(|n| format!("- Line {n} of something else")).collect::<Vec<_>>().join("\n"));
    hears(
        &mut s,
        [
            mine(WISH),
            words("On it."),
            end(),
            mine("And the rest?"),
            long(),
            end(),
            did(What::Answers, to, &quoted),
            words("Two are due."),
            end(),
        ],
    );
    s.run(300.0);
    let quote = s.one(".answers-to");
    assert!(s.window.ui.query_all_in(quote, ".ico").unwrap().len() == 1, "it says that this is a reply");
    s.press_with(quote, PointerButton::Primary);
    s.until("the wish is lit", |s| s.says(".is-meant").contains("find me what is still due"));
    assert_eq!(s.window.nova.here(), Some(nova));
    let lit = s.one(".is-meant");
    let at = s.rect(lit);
    assert!(at[1] > 0.0 && at[1] + at[3] < 900.0, "it is in sight: {at:?}");
    s.run(2_000.0);
    assert!(s.all(".is-meant").is_empty(), "for a moment");
    // The session is one press away at the answer, which is brought into sight with the next pictures.
    let last = s.window.nova.desk.rows(nova) - 1;
    let id = s.window.nova.desk.row(nova, last).unwrap().id.item;
    s.window.nova.act(|d| d.go_to(nova, Some(id)));
    s.until("the answer", |s| !s.all(".bubbles .session-link").is_empty());
    s.run(600.0);
    s.press(".bubbles .session-link");
    s.until("its page", |s| s.window.nova.here() == Some(to));
}

/// The person did not say it: it is only what the session is called.
#[test]
fn a_press_on_a_quoted_name_that_is_no_message_opens_its_session() {
    let (mut s, to) = with_a_session();
    hears(&mut s, [mine("Hello"), end(), did(What::Answers, to, "Taxes"), words("Two are due."), end()]);
    s.run(300.0);
    s.press(".answers-to");
    s.until("its page", |s| s.window.nova.here() == Some(to));
}

#[test]
fn a_link_in_a_table_is_one_piece_with_its_sign_and_says_its_site() {
    let mut s = messenger();
    let whole = "https://x.com/somebody/status/2005731187453210000";
    let table = format!(
        "| Event | Dates and deadline | Prize and theme | Link |\n|---|---|---|---|\n| A race of robots with a long name | Starts today, due on the 4th of January | A theme, prizes by somebody | {whole} |\n| The sky is the limit, with a longer name still | Due on the 12th of January at 2 PM | $25K, sports and tools | https://sky.races.example/ |"
    );
    hears(&mut s, [mine("Which?"), words(table), end()]);
    for wide in [1440.0, 900.0, 480.0] {
        s.window.ui.set_viewport(wide, 900.0, 2.0);
        s.run(500.0);
        let links = s.all(".answer td .link-to");
        let says: Vec<_> = links.iter().map(|it| s.window.ui.text_content(*it).trim().to_owned()).collect();
        assert_eq!(says, ["x.com/somebody", "sky.races.example"], "{wide}");
        for link in links {
            let sign = s.part(link, ".link-pic");
            let (sign, all) = (s.rect(sign), s.rect(link));
            assert!(all[3] < 34.0, "{wide}: the sign at {sign:?} and its words stand in one line of {all:?}");
        }
    }
    let link = s.all(".answer td .link-to")[0];
    let tip = s.window.ui.attr(link, "title").and_then(|it| Some(it.text()?.into_owned()));
    assert!(tip.is_some_and(|it| it.contains(whole)));
    let nova = thing(&s);
    let last = s.window.nova.desk.rows(nova) - 1;
    let ends = s.window.nova.desk.row(nova, last).unwrap().id.item;
    assert!(s.window.nova.desk.whole_answer(nova, ends).unwrap().contains(whole), "copied it is all there");
}

/// Every card there with the edge of its words, by what it is.
const CARDS: [(&str, &str, &str); 4] = [
    ("a routine", ".nova-piece:has(.does-one)", ".entry-title"),
    ("a setting", ".set-piece", ".entry-title, .settings-says, b"),
    ("a question", ".question .asked", "span"),
    ("what is to be allowed", ".question .output", "no words of its own"),
];

/// A card began 14 further in than the bubble under it, and was as wide as the talk with its switch far from its name.
fn cards_have_the_edges_of_a_bubble(s: &mut Screen, here: &str, seen: &mut std::collections::BTreeSet<&'static str>) {
    for wide in [1440.0, 900.0, 480.0] {
        s.window.ui.set_viewport(wide, 1400.0, 2.0);
        s.run(500.0);
        let bubble = *s.all(&format!("{here} .row-answer .bubble")).last().unwrap();
        let row = s.window.ui.closest(bubble, ".talk-row").unwrap();
        let glass = s.window.ui.closest(bubble, ".talk-on-glass").is_some();
        let ([x, _, w, _], edge) = (s.rect(row), s.rect(bubble)[0]);
        let most = (w - 2.0 * (edge - x)) * if glass { 0.88 } else { 0.78 };
        for (what, card, words) in CARDS {
            for card in s.all(&format!("{here} {card}")) {
                let [left, _, long, _] = s.rect(card);
                assert!((left - edge).abs() < 0.6, "{wide}: {what} begins at {left}, a bubble at {edge}");
                assert!(long <= most + 0.6, "{wide}: {what} is {long} wide, a bubble {most} at most");
                let words = s.window.ui.query_all_in(card, words).unwrap();
                if let Some(first) = words.first() {
                    let at = s.rect(*first)[0];
                    assert!(
                        (at - edge - 14.0).abs() < 0.6,
                        "{wide}: the words of {what} begin at {at}, not {}",
                        edge + 14.0
                    );
                }
                seen.insert(what);
            }
        }
        for card in s.all(&format!("{here} .does-one")) {
            let whole = s.rect(card);
            let [name, time, switch] = [".entry-title", ".entry-about", ".entry-acts"].map(|it| s.part(card, it));
            let [name, time, switch] = [name, time, switch].map(|it| s.rect(it));
            // The last 14 of the name are only there to fade in.
            assert!(time[0] - (name[0] + name[2] - 14.0) >= 23.4, "{wide}: {name:?} runs into {time:?}");
            assert!(time[0] + time[2] <= switch[0] + 0.6, "{wide}: {time:?} runs into {switch:?}");
            assert!(switch[0] + switch[2] <= whole[0] + whole[2] + 0.6, "{wide}: {switch:?} leaves {whole:?}");
        }
        for piece in s.all(&format!("{here} .nova-piece")) {
            let [_, y, long, high] = s.rect(piece);
            assert!(long >= most.min(320.0) - 0.6, "{wide}: {long}");
            let row = s.window.ui.closest(piece, ".talk-row").unwrap();
            let around = s.window.ui.parent(row).unwrap();
            let next = s.window.ui.children(around).iter().copied().skip_while(|it| *it != row).nth(1);
            let next = next.filter(|it| s.window.ui.matches(*it, ".row-answer"));
            if let Some(next) = next {
                let under = s.part(next, ".bubble");
                let gap = s.rect(under)[1] - y - high;
                assert!((gap - 8.0).abs() < 0.6, "{wide}: {gap} between a card and its bubble");
            }
        }
    }
}

const LOOK: &str = "Look at the shop";

/// Nova's talk after it made two routines and changed a setting.
fn with_cards() -> Screen {
    let mut s = messenger();
    let routine = |name: &str| {
        format!(r#"call routine {{"name": "{name}", "what": "Look what is new", "when": "every day at 9"}}"#)
    };
    let plays = serde_json::json!({
        "Look at it each day": format!("{}\nsay I look at it each day at nine.", routine(LOOK)),
        "And at all the others": format!("{}\nsay I do.", routine("Look at each of the other shops in the whole town and by the sea")),
        "Hide that line": "call settings {\"what\": \"line-context\", \"to\": \"off\"}\nsay It is hidden.",
        "When?": "free 19:30, 21:00",
        "Build it": "ask npm run build",
    });
    std::fs::write(s.folder().join("plays.json"), plays.to_string()).unwrap();
    for (says, answer) in
        [("Look at it each day", "at nine"), ("And at all the others", "I do."), ("Hide that line", "It is hidden")]
    {
        s.say(says);
        s.until(says, |s| s.says(".answer").contains(answer) && !s.window.nova.desk.paper(thing(s)).works);
    }
    s
}

#[test]
fn every_card_in_novas_talk_has_the_edges_of_a_bubble() {
    let (mut s, mut seen) = (with_cards(), std::collections::BTreeSet::new());
    cards_have_the_edges_of_a_bubble(&mut s, ".pane.on", &mut seen);
    s.say("When?");
    s.until("it asks", |s| !s.all(".question .pill").is_empty());
    cards_have_the_edges_of_a_bubble(&mut s, ".pane.on", &mut seen);
    s.types("2");
    s.key(Key::Enter, Modifiers::default());
    s.until("it is answered", |s| s.all(".question .pill").is_empty() && !s.window.nova.desk.paper(thing(s)).works);
    s.asks_first();
    s.say("Build it");
    s.until("it asks again", |s| !s.all(".question .output").is_empty());
    cards_have_the_edges_of_a_bubble(&mut s, ".pane.on", &mut seen);
    assert_eq!(seen.len(), CARDS.len(), "{seen:?}");
    // The same talk on the glass over another page.
    s.window.nova.act(|d| d.new_tab(nova_desk::Strip::Agent));
    s.run(300.0);
    s.key(Key::Char('j'), Modifiers { primary: true, ..Modifiers::default() });
    s.until("its talk", |s| !s.all(".from-nova .question .output").is_empty());
    seen.clear();
    cards_have_the_edges_of_a_bubble(&mut s, ".from-nova", &mut seen);
    assert!(seen.len() >= 3, "{seen:?}");
}

#[test]
#[ignore = "pictures to look at"]
fn pictures_of_the_cards_in_novas_talk() {
    let mut s = with_cards();
    for asks in ["", "When?", "Build it"] {
        if !asks.is_empty() {
            s.say(asks);
            s.until("it asks", |s| !s.all(".question .pill").is_empty());
        }
        for frame in ["gray", "black"] {
            assert!(s.window.nova.act(|d| d.set("frame", frame)), "{frame}");
            for (wide, high) in [(1280.0, 900.0), (480.0, 900.0)] {
                s.window.ui.set_viewport(wide, high, 2.0);
                s.run(700.0);
                s.shot(&format!(
                    "cards-{}-{frame}-{wide}",
                    asks.split([' ', '?']).next().filter(|it| !it.is_empty()).unwrap_or("does")
                ));
            }
        }
        if asks == "When?" {
            s.types("2");
            s.key(Key::Enter, Modifiers::default());
            s.until("it is answered", |s| {
                s.all(".question .pill").is_empty() && !s.window.nova.desk.paper(thing(s)).works
            });
        }
    }
}

#[test]
#[ignore = "needs a graphics card, and somebody who looks"]
fn pictures_of_an_answer_of_nova() {
    let (mut s, to) = with_a_session();
    let table = "**Two are still open**\n\n| Event | Dates | Prize | Link |\n|---|---|---|---|\n| The race of the winter | Starts today, due Jan 4 | A theme, prizes by the host | https://x.com/somebody/status/2005731187453210000 |\n| The sky is the limit | Due Jan 12 at 2 PM | $25K, sports and tools | https://sky.races.example/ |\n| Robots on the moon | Launches in January | Up to $5M | https://moon.races.example/2027 |\n\nThe first one began this morning.";
    let named = format!(
        "I'm [looking through your notes](nova:{}) for the races that are still open and will bring back what I find.",
        tools::short(to.0)
    );
    let talks: [(&str, Vec<Body>); 3] = [
        ("named", vec![mine(WISH), did(What::Helper, to, "Open races"), words(named), end()]),
        ("starts", vec![mine(WISH), did(What::Helper, to, "Open races")]),
        ("answer", vec![mine(WISH), words("On it."), end(), did(What::Answers, to, WISH), step(), words(table), end()]),
    ];
    for frame in ["gray", "black"] {
        s.window.nova.act(|d| d.set("frame", frame));
        for (name, bodies) in &talks {
            hears(&mut s, bodies.clone());
            for (wide, high) in [(1440.0, 900.0), (480.0, 800.0)] {
                s.window.ui.set_viewport(wide, high, 2.0);
                s.run(700.0);
                s.shot(&format!("{name}-{frame}-{wide}"));
            }
        }
    }
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    s.run(500.0);
    if !s.all(".answers-to .ico").is_empty() {
        s.press(".answers-to");
        s.run(400.0);
        s.shot("meant");
    }
}

/// Nova's talk while it is at work, with nothing in it yet but what `does` puts there.
fn at_work() -> Screen {
    let mut s = messenger();
    s.until("it rests", |s| !s.window.nova.desk.paper(thing(s)).works);
    s.say("say Settled.\nhold");
    // These words stand there as what it says now, and after them nothing more comes from the engine.
    s.until("it is at work", |s| s.says(".answer").contains("Settled.") && s.window.nova.desk.paper(thing(s)).works);
    s.run(600.0);
    assert!(s.all(".typing").is_empty(), "it speaks");
    s
}

fn holds(s: &mut Screen, bodies: impl IntoIterator<Item = Body>) {
    let (thing, rev) = (thing(s), 7_000 + s.now as u64);
    let items = bodies.into_iter().zip(1..).map(|(body, n)| nova_model::Item {
        id: nova_model::ItemId(uuid::Uuid::from_u128(n)),
        thing,
        n: n as u64,
        rev,
        at: n as i64,
        run: None,
        stands: None,
        body,
    });
    let items = items.collect();
    s.window.nova.act(|d| {
        d.hear(nova_desk::HERE, nova_model::Down::Items { thing, rev, items, older: Some(false), anew: true });
    });
    s.frame();
}

fn does(s: &mut Screen, tool: Tool, target: &str) {
    let call = Call { tool, target: target.into(), state: CallState::Running, ..Call::default() };
    holds(s, [mine("Check the orders"), Body::Call(call)]);
}

fn answers(s: &mut Screen, text: &str) {
    let call = Call { tool: Tool::Read, target: "orders.csv".into(), state: CallState::Done, ..Call::default() };
    holds(s, [mine("Check the orders"), Body::Call(call), Body::Words { text: text.into(), done: false }]);
}

/// Where it is painted now, on its way too.
fn painted(s: &Screen, node: NodeId) -> [f32; 4] {
    let it = s.window.ui.rect_now(node).raw();
    [it.x, it.y, it.w, it.h]
}

const SHORT: &str = "orders.csv";
const LONG: &str = "outstanding-international-orders.csv";

/// Of the second reader: steps that each stand for less than 80 ms, for five seconds. It must not say all the while what is long over.
#[test]
fn reader_own_activity_does_not_stay_behind_steps_of_a_twentieth_of_a_second() {
    let mut s = at_work();
    does(&mut s, Tool::Read, SHORT);
    s.run(700.0);
    let (start, mut old) = (s.now, 0.0);
    for n in 0..100 {
        does(&mut s, Tool::Read, &format!("part-{n}.csv"));
        while s.now < start + 50.0 * f64::from(n + 1) {
            s.frame();
        }
        if s.says(".typing").contains(SHORT) {
            old = s.now - start;
        }
    }
    println!("READER the first words stood for {old} ms after they were over");
    assert!(old < 1_500.0, "{old} ms");
}

/// Of the second reader: what is left in the page after Stop, soon and late.
#[test]
fn reader_own_activity_leaves_nothing_behind_after_stop() {
    for waits in [100.0, 1_500.0] {
        let mut s = messenger();
        s.until("it rests", |s| !s.window.nova.desk.paper(thing(s)).works);
        s.say("read orders.csv\nwait");
        s.until("it works", |s| s.window.nova.desk.paper(thing(s)).works);
        s.run(waits);
        println!("READER after {waits}: bubble {} room {}", s.all(".typing").len(), s.all(".typing-room").len());
        s.press("[aria-label=Stop]");
        s.until("it rests again", |s| !s.window.nova.desk.paper(thing(s)).works);
        s.run(900.0);
        assert!(s.all(".typing-row, .typing-room").is_empty(), "after {waits}: {:?}", s.sees(".talk-end"));
    }
}

/// Of the second reader: the engine is gone while it reads. Nothing says that it goes on, and after it is back neither.
#[test]
fn reader_own_activity_ends_with_its_engine() {
    let mut s = messenger();
    s.until("it rests", |s| !s.window.nova.desk.paper(thing(s)).works);
    s.say("read orders.csv\nwait");
    s.until("it reads", |s| s.says(".typing").contains(SHORT));
    s.window.nova.act(|d| d.hear(nova_desk::HERE, nova_model::Down::Bye { words: "It ended".into() }));
    s.run(900.0);
    let [bubble, over, light] = [s.says(".typing"), s.says(".box-above"), format!("{:?}", crate::clock::runs(&s.window.ui).is_some())];
    assert!(bubble.is_empty(), "bubble {bubble:?}, over the box {over:?}, light {light}");
}

/// Of the second reader: one reads further up while steps, words and steps again come. Nothing under the eye moves.
#[test]
fn reader_own_activity_moves_nothing_for_whoever_reads_further_up() {
    let mut s = at_work();
    let long = "A line of the first answer.\n\n".repeat(40);
    let call = |target: &str, state| Body::Call(Call { tool: Tool::Read, target: target.into(), state, ..Call::default() });
    let before = || vec![mine("Look"), words(long.clone()), end(), mine("Check the orders")];
    let with = |more: Vec<Body>| before().into_iter().chain(more).collect::<Vec<_>>();
    holds(&mut s, with(vec![]));
    s.run(700.0);
    s.wheel(".talk-scroll", -500.0);
    s.run(700.0);
    let row = s.all(".answer p").into_iter().find(|it| s.window.ui.rect_now(*it).raw().y > 200.0).unwrap();
    let stood = painted(&s, row)[1];
    let say = |text: &str, done| Body::Words { text: text.into(), done };
    let all = [
        with(vec![call("one.csv", CallState::Running)]),
        with(vec![call("one.csv", CallState::Done), say("I found one.", false)]),
        with(vec![call("one.csv", CallState::Done), say("I found one.", true)]),
        with(vec![call("one.csv", CallState::Done), say("I found one.", true), call("two.csv", CallState::Running)]),
        with(vec![call("one.csv", CallState::Done), say("I found one.", true), call("two.csv", CallState::Done), say("And two.", false)]),
    ];
    let mut moved = vec![];
    for (n, bodies) in all.into_iter().enumerate() {
        holds(&mut s, bodies);
        for _ in 0..45 {
            s.frame();
            let now = painted(&s, row)[1];
            if (now - stood).abs() > 0.6 {
                moved.push((n, now - stood));
            }
        }
    }
    assert!(moved.is_empty(), "{moved:?}");
}

/// Of the second reader: its words are done and 200 ms later the turn is over, as most turns end. What one reads at the end
/// of the talk stays where it is.
#[test]
fn reader_own_activity_makes_no_room_between_the_last_words_and_the_end() {
    let mut s = at_work();
    let long = "A line of the answer.\n\n".repeat(40);
    holds(&mut s, [mine("Look"), Body::Words { text: long.clone(), done: false }]);
    s.run(900.0);
    let last = |s: &Screen| s.all(".answer p").pop().unwrap();
    let stood = painted(&s, last(&s))[1];
    holds(&mut s, [mine("Look"), words(long.clone())]);
    let mut ways = vec![];
    for _ in 0..12 {
        s.frame();
        ways.push(painted(&s, last(&s))[1] - stood);
    }
    holds(&mut s, [mine("Look"), Body::Words { text: long.clone(), done: false }]);
    for _ in 0..30 {
        s.frame();
        ways.push(painted(&s, last(&s))[1] - stood);
    }
    println!("READER room {} bubble {} ways {ways:?}", s.all(".typing-room").len(), s.all(".typing").len());
    assert!(ways.iter().all(|it| it.abs() < 1.0), "{ways:?}");
}
