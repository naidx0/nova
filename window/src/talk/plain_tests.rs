//! Nova's own talk: what stands beside its words, where it begins, and where it leads.

use nova_desk::View;
use nova_model::tools::{Did, What};
use nova_model::{Body, Call, CallState, Down, Ended, Mark, Row, Said, Sent, Thing, ThingId, Tool, Who, Why, tools};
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
        url: None,
    })
}

pub(super) fn mine(text: &str) -> Body {
    let (text, files) = (text.into(), vec![]);
    Body::Said(Said {
        by: Who::Me,
        text,
        files,
        pick: None,
        sent: Sent::Taken,
        answers: vec![],
        left_out: false,
        chosen: vec![],
    })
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

/// Who works for it stands in its message from when it went out. A link under the words would be the same once more.
#[test]
fn a_session_that_nova_started_has_its_line_and_no_link_beside_it() {
    let (mut s, to) = with_a_session();
    let started = || did(What::Helper, to, "Taxes");
    let lines = |s: &mut Screen| (s.each(".row-job .helper-name > .fades"), s.all(".row-job .helper-sign").len());
    let one = (vec!["Taxes".to_owned()], 1);
    // No words yet.
    hears(&mut s, [mine("Look at the taxes"), started()]);
    assert_eq!((lines(&mut s), s.all(".session-link").len()), (one.clone(), 0));
    assert!(!s.text().contains("Started a helper"), "{}", s.text());
    // They name it.
    let named = format!("I am [looking at your taxes](nova:{}).", tools::short(to.0));
    hears(&mut s, [mine("Look at the taxes"), started(), words(named), end()]);
    assert_eq!((lines(&mut s), s.all(".session-link").len()), (one.clone(), 0));
    assert_eq!(s.each(".answer .helper-named"), ["looking at your taxes"]);
    // They do not.
    hears(&mut s, [mine("Look at the taxes"), started(), words("I am at it."), end()]);
    assert_eq!((lines(&mut s), s.all(".session-link").len()), (one, 0));
    let (line, bubble) = (s.one(".row-job .helper"), s.one(".row-answer .bubble"));
    let (line_at, bubble_at) = (s.rect(line), s.rect(bubble));
    assert!(line_at[1] + line_at[3] <= bubble_at[1] + 0.6, "where it went out: {line_at:?} over {bubble_at:?}");
    s.press_with(line, PointerButton::Primary);
    s.until("its page", |s| s.window.nova.here() == Some(to));
}

/// It helps nobody: the sign of the first helper stood before it, which was that of somebody else.
#[test]
fn a_session_that_nova_only_told_something_has_the_icon_of_its_provider_as_a_helper_has() {
    let (mut s, helps) = with_a_session();
    let it = s.window.nova.desk.thing(helps).unwrap().clone();
    let own = Thing::new(ThingId::new(), it.workspace, it.kind, "Garden".into(), crate::nova::now());
    let (to, rev) = (own.id, it.rev + 1000);
    let row = Row::Thing(Thing { rev, mark: Mark::Seen, ..own });
    s.window.nova.act(|d| d.hear(nova_desk::HERE, Down::Rows { rev, rows: vec![row], anew: false }));
    let gave = [did(What::Helper, helps, "Taxes"), did(What::Told, to, "Garden")];
    hears(&mut s, [mine("Tell the garden, too")].into_iter().chain(gave).chain([words("Done."), end()]));
    assert_eq!(s.each(".row-job .helper-name > .fades"), ["Taxes", "Garden"]);
    assert_eq!(s.all(".row-job .helper-sign .who[data-agent]").len(), 2, "both run in an agent");
    assert!(s.all(".row-job .helper-acts").is_empty(), "what to do with it is decided there");
    let line = s.all(".row-job .helper")[1];
    s.press_with(line, PointerButton::Primary);
    s.until("its page", |s| s.window.nova.here() == Some(to));
}

/// One reads under it and over it while they work. What they do, and that they are through, comes into the same lines.
#[test]
fn who_works_for_nova_gets_through_in_the_same_place() {
    let mut s = messenger();
    for name in ["Taxes", "Rent"] {
        s.say(&format!(
            "> Look after this: {name}\ncall start {{\"words\": \"> go on\\nhold\\nsay All is paid\", \"name\": \"{name}\"}}\nsay On it"
        ));
        s.until("it is at work, and Nova rests", |s| {
            s.window.nova.desk.errands().iter().any(|it| it.what == name && it.thing.is_some())
                && !s.window.nova.desk.paper(thing(s)).works
        });
    }
    s.run(600.0);
    let places = |s: &mut Screen| {
        let all = s.all(".row-job .helper, .row-answer .bubble, .row-mine .bubble");
        let all: Vec<_> = all.into_iter().map(|it| s.rect(it)).collect();
        // The talk goes along with its end, and all in it as one.
        all.iter().map(|it| [it[0], it[1] - all[0][1], it[2], it[3]]).collect::<Vec<_>>()
    };
    let before = places(&mut s);
    assert_eq!(s.each(".row-job .helper-name > .fades"), ["Taxes", "Rent"]);
    std::fs::write(s.folder().join("go"), "").unwrap();
    s.until("both are through", |s| s.all(".row-job .crew-over").len() == 2);
    s.run(600.0);
    let after = places(&mut s);
    assert_eq!(after[..before.len()], before[..], "nothing that stood there moved");
    assert_eq!(s.each(".row-job .helper-now"), ["All is paid", "All is paid"]);
}

/// "Hotel in Os": the end of a name stood in the soft edge, with room for it.
#[test]
fn a_name_under_the_words_of_nova_stands_there_whole() {
    let (mut s, to) = with_a_session();
    hears(&mut s, [did(What::Answers, to, "Hello"), words("Two are due."), end()]);
    for (wide, high) in [(1440.0, 900.0), (480.0, 800.0)] {
        s.window.ui.set_viewport(wide, high, 2.0);
        s.run(500.0);
        let (link, name) = (s.one(".session-link"), s.one(".session-link .fades"));
        let ([x, _, w, _], [at, _, long, _]) = (s.rect(link), s.rect(name));
        assert!(at + long <= x + w + 0.6, "{wide}: the name ends at {}, its room at {}", at + long, x + w);
        let (has, needs) = (s.window.ui.box_size(name).w, s.window.ui.scroll_size(name).w);
        assert!(needs <= has + 0.6, "{wide}: the name needs {needs} and has {has}");
    }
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
    s.asks_first();
    for asks in ["", "When?", "Build it"] {
        if !asks.is_empty() {
            s.say(asks);
            s.until("it asks", |s| !s.all(".question .pill").is_empty());
        }
        for frame in ["night", "black"] {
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
    for frame in ["night", "black"] {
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

#[test]
fn own_activity_has_the_light_of_a_talk() {
    let mut s = at_work();
    does(&mut s, Tool::Run, "npm test -- --verbose");
    s.run(600.0);
    assert_eq!(s.says(".typing"), "Running a command", "no raw command");
    let light = s.one(".typing .talk-says");
    assert!(crate::clock::runs(&s.window.ui).is_some(), "it is on the beat of all lights");
    assert_eq!(s.all(".talk-says"), [light], "one light in a talk");
}

#[test]
fn own_activity_changes_its_words_and_its_width_in_one_movement() {
    let mut s = at_work();
    for (from, to) in [(SHORT, LONG), (LONG, SHORT)] {
        does(&mut s, Tool::Read, from);
        s.run(700.0);
        let line = s.one(".typing");
        let (before, high) = (s.rect(line), s.window.ui.max_scroll(s.one(".talk-scroll")).y);
        does(&mut s, Tool::Read, to);
        let mut ways = vec![];
        for _ in 0..45 {
            let seen = crate::glide::shown(&s.window.ui, line, s.window.ui.box_size(line).w);
            let words = s.one(".typing :not(.bye) > .fades");
            ways.push((seen, s.window.ui.text_content(words).contains(to), painted(&s, words)[1]));
            assert_eq!(s.window.ui.max_scroll(s.one(".talk-scroll")).y, high, "nothing jumps in height");
            s.frame();
        }
        assert_eq!(s.one(".typing"), line, "it is the same bubble");
        let after = s.rect(line);
        assert!((before[2] - after[2]).abs() > 40.0 && before[1] == after[1], "{before:?}, {after:?}");
        let on_way = |it: f32| it > before[2].min(after[2]) + 1.0 && it < before[2].max(after[2]) - 1.0;
        let wide: Vec<_> = ways.iter().filter(|it| on_way(it.0)).collect();
        assert!((4..=11).contains(&wide.len()), "its edge is on its way for 160 ms: {ways:?}");
        assert!(wide.iter().all(|it| it.1), "with the words that belong to it: {ways:?}");
        let rests = painted(&s, s.one(".typing :not(.bye) > .fades"))[1];
        let moved = ways.iter().filter(|it| it.1 && (it.2 - rests).abs() > 0.2).count();
        assert!((2..=11).contains(&moved), "the words come with it: {ways:?}, then {rests}");
    }
}

#[test]
fn own_activity_leaves_out_what_is_over_at_once() {
    let mut s = at_work();
    does(&mut s, Tool::Read, SHORT);
    s.run(700.0);
    does(&mut s, Tool::Read, "fleeting.csv");
    for _ in 0..12 {
        s.frame();
        assert!(!s.says(".typing").contains("fleeting"), "{}", s.says(".typing"));
    }
    does(&mut s, Tool::Run, "npm test");
    s.run(700.0);
    assert_eq!(s.says(".typing"), "Running a command");
}

/// The second of two short ones is as short as the first, however long both take together.
#[test]
fn own_activity_never_puts_up_words_just_before_the_answer() {
    let mut s = at_work();
    does(&mut s, Tool::Read, SHORT);
    s.run(700.0);
    let mut seen = vec![];
    let mut goes = |s: &mut Screen, ms: f64| {
        let end = s.now + ms;
        while s.now < end {
            s.frame();
            seen.push(s.says(".typing"));
        }
    };
    does(&mut s, Tool::Read, "second.csv");
    goes(&mut s, 370.0);
    does(&mut s, Tool::Read, "third.csv");
    goes(&mut s, 60.0);
    answers(&mut s, "Two people paid twice.");
    goes(&mut s, 700.0);
    assert!(seen.iter().all(|it| !it.contains("second") && !it.contains("third")), "{seen:?}");
}

/// The times a reader named: the third step stands for 30 ms when the answer comes, and is never said.
#[test]
fn own_activity_counts_from_the_step_that_it_would_say() {
    let mut s = at_work();
    does(&mut s, Tool::Read, SHORT);
    s.run(700.0);
    let start = s.now;
    let mut seen = vec![];
    let mut goes_to = |s: &mut Screen, ms: f64| {
        while s.now + 10.0 < start + ms + 0.5 {
            s.pictures.invalidate();
            s.frame_at(s.now + 10.0);
            seen.push((s.now - start, s.says(".typing")));
        }
    };
    does(&mut s, Tool::Read, "second.csv");
    goes_to(&mut s, 390.0);
    does(&mut s, Tool::Read, "third.csv");
    goes_to(&mut s, 420.0);
    answers(&mut s, "Two people paid twice.");
    goes_to(&mut s, 1_100.0);
    assert!(seen.iter().all(|it| !it.1.contains("second") && !it.1.contains("third")), "{seen:?}");
}

/// Where short steps go on and on the newest one is said at some time. Not when it has only just begun: the answer can be next.
#[test]
fn own_activity_never_says_what_began_this_moment() {
    let mut s = at_work();
    does(&mut s, Tool::Read, SHORT);
    s.run(700.0);
    let mut seen = vec![];
    for n in 0..4 {
        does(&mut s, Tool::Read, &format!("part-{n}.csv"));
        let end = s.now + if n < 3 { 380.0 } else { 40.0 };
        while s.now < end {
            s.frame();
            seen.push(s.says(".typing"));
        }
    }
    answers(&mut s, "Two people paid twice.");
    s.run(300.0);
    assert!(seen.iter().all(|it| *it == format!("Reading {SHORT}")), "{seen:?}");
}

/// A first step that is over at once: nothing flashes before the answer, not even its sign.
#[test]
fn own_activity_does_not_come_for_a_first_step_that_is_over_at_once() {
    let mut s = at_work();
    answers(&mut s, "I look.");
    s.run(400.0);
    assert!(s.all(".typing").is_empty());
    does(&mut s, Tool::Read, "fleeting.csv");
    for _ in 0..6 {
        assert!(s.all(".typing").is_empty(), "it is there after {} ms", s.now);
        s.frame();
    }
    answers(&mut s, "Two people paid twice.");
    for _ in 0..45 {
        assert!(s.all(".typing").is_empty());
        s.frame();
    }
    does(&mut s, Tool::Read, SHORT);
    s.run(450.0);
    assert_eq!(s.all(".typing .glyph").len(), 1);
    assert_eq!(s.says(".typing"), format!("Reading {SHORT}"), "what lasts is said, with its sign");
}

/// It comes once, as it will stand: not as a sign first that grows by the words a moment later.
#[test]
fn own_activity_comes_whole() {
    let mut s = at_work();
    answers(&mut s, "I look.");
    s.run(400.0);
    // Steps that follow each other quickly do not put it off.
    for n in 0..3 {
        does(&mut s, Tool::Read, &format!("part-{n}.csv"));
        s.run(100.0);
    }
    does(&mut s, Tool::Read, SHORT);
    let mut seen = vec![];
    for _ in 0..60 {
        s.frame();
        if let [line] = s.all(".typing")[..] {
            seen.push((s.window.ui.box_size(line).w, s.says(".typing")));
        }
    }
    assert!(seen.len() > 45, "it comes 400 ms after the first of them: {}", seen.len());
    seen.dedup();
    assert_eq!(seen.len(), 1, "{seen:?}");
    assert_eq!(seen[0].1, format!("Reading {SHORT}"));
}

/// In a talk as long as the window all that stands there moved up when the bubble came, long after one had sent.
#[test]
fn own_activity_moves_nothing_when_it_comes() {
    let mut s = messenger();
    s.until("it rests", |s| !s.window.nova.desk.paper(thing(s)).works);
    s.say(&format!("say {}", "A line.\\n\\n".repeat(30)));
    s.until("a long answer", |s| {
        s.says(".row-answer").contains("A line.") && !s.window.nova.desk.paper(thing(s)).works
    });
    s.run(800.0);
    s.say("sleep 1500\nsay One.\nsleep 1200\nread orders.csv\nhold");
    let mine = *s.all(".row-mine .bubble").last().unwrap();
    let (from, start) = (std::time::Instant::now(), s.now);
    let (mut stood, mut came) = (vec![], vec![]);
    while came.len() < 2 || s.now - came[1] < 500.0 {
        assert!(s.now - start < 9000.0, "it came {} times", came.len());
        s.keeps_time(from, start);
        std::thread::sleep(std::time::Duration::from_millis(5));
        assert_eq!(s.all("[aria-label=Stop]").len(), 1, "one sees from the first moment that it works");
        let there = !s.all(".typing-row:not(.bye) .typing").is_empty();
        if there && came.len() == usize::from(s.says(".row-answer").contains("One.")) {
            came.push(s.now);
        }
        stood.push((s.now, painted(&s, mine)[1]));
    }
    // After sending nothing moves at all. Later the room is made while it waits.
    for (n, came) in came.into_iter().enumerate() {
        let since = if n == 0 { start } else { came - 20.0 };
        let moved: Vec<_> =
            stood.iter().filter(|(at, _)| (since..came + 500.0).contains(at)).map(|(_, y)| *y).collect();
        let (low, high) = moved.iter().fold((f32::MAX, f32::MIN), |(low, high), y| (low.min(*y), high.max(*y)));
        assert!(moved.len() > 4 && high - low <= 1.5, "time {n}: from {high} to {low}");
    }
}

/// Who comes back to its talk finds what it does there, and not half a second later.
#[test]
fn own_activity_is_there_when_one_opens_the_talk() {
    let mut s = messenger();
    s.until("it rests", |s| !s.window.nova.desk.paper(thing(s)).works);
    let nova = thing(&s);
    s.say("read orders.csv\nhold\nsay Done.");
    s.until("it reads", |s| s.says(".typing").contains(SHORT));
    s.window.nova.act(|d| d.go(View::Control));
    s.run(400.0);
    assert!(s.all(".typing").is_empty());
    s.window.nova.act(|d| d.go(View::Thing(nova)));
    s.until("its talk", |s| s.says(".messenger .row-mine").contains("orders.csv"));
    let came = s.now;
    s.until("what it does", |s| s.says(".typing").contains(SHORT));
    assert!(s.now - came < 50.0, "after {} ms", s.now - came);
}

/// Many short steps after each other: it does not stay behind for as long as they come.
#[test]
fn own_activity_keeps_up_with_many_short_steps() {
    let mut s = at_work();
    let (mut seen, mut last) = (vec![], String::new());
    for n in 0..45 {
        does(&mut s, Tool::Read, &format!("part-{n}.csv"));
        for _ in 0..6 {
            let words = s.says(".typing :not(.bye) > .fades");
            if words != last {
                seen.push(s.now);
                last = words;
            }
            s.frame();
        }
    }
    let apart: Vec<_> = seen.windows(2).map(|it| it[1] - it[0]).collect();
    assert!(apart.len() >= 3 && apart.iter().all(|it| (380.0..=1_320.0).contains(it)), "{apart:?}");
}

/// Ten steps a second, long and short ones: one bubble in one place, and one movement after the other.
#[test]
fn own_activity_stays_calm_with_many_steps() {
    for still in [false, true] {
        let mut s = at_work();
        s.window.ui.reduced_motion = still;
        does(&mut s, Tool::Read, SHORT);
        s.run(700.0);
        let line = s.one(".typing");
        let stood = s.rect(line);
        let mut wide = vec![];
        for n in 0..40 {
            does(&mut s, Tool::Read, &if n % 2 == 0 { format!("{n}-{LONG}") } else { format!("{n}.csv") });
            for _ in 0..6 {
                assert_eq!(s.all(".typing"), [line], "one bubble");
                let now = s.rect(line);
                assert_eq!([now[0], now[1], now[3]], [stood[0], stood[1], stood[3]], "in one place, as high");
                assert!(s.all(".typing-words").len() <= 2, "the words before are gone when others come");
                wide.push(crate::glide::shown(&s.window.ui, line, s.window.ui.box_size(line).w));
                s.frame();
            }
        }
        // Each way goes on in one direction, over several pictures, until it is there. With less motion it is there at once.
        let steps: Vec<f32> = wide.windows(2).map(|it| it[1] - it[0]).collect();
        let ways: Vec<_> = steps.split(|it| it.abs() < 0.01).filter(|it| !it.is_empty()).collect();
        assert!((2..=4).contains(&ways.len()), "it changes about once in 1200 ms: {ways:?}");
        for way in ways {
            assert!(way.iter().all(|it| it.signum() == way[0].signum()), "it goes to and fro: {way:?}");
            assert!(if still { way.len() == 1 } else { way.len() >= 5 }, "{way:?}");
        }
    }
}

/// Names that no window has room for, in the narrowest one: the bubble keeps its edge, and so do the words that go.
#[test]
fn own_activity_fits_a_very_long_name_into_a_narrow_window() {
    for wide in [400.0, 1000.0] {
        for still in [false, true] {
            let mut s = at_work();
            s.window.ui.set_viewport(wide, 600.0, 1.0);
            s.window.ui.reduced_motion = still;
            s.run(300.0);
            let long = |n: u32| format!("{n}-{}.csv", "outstanding-international-orders-of-last-year-".repeat(12));
            does(&mut s, Tool::Read, &long(1));
            s.run(900.0);
            let line = s.one(".typing");
            let (stood, list) = (s.rect(line), s.rect(s.one(".talk-scroll")));
            assert!(stood[0] >= list[0] && stood[0] + stood[2] <= list[0] + list[2], "{stood:?} in {list:?}");
            assert_eq!(stood[3], 40.0, "one line");
            let words = s.rect(s.one(".typing .fades"));
            does(&mut s, Tool::Read, &long(2));
            for _ in 0..45 {
                s.frame();
                assert_eq!(s.rect(line), stood, "nothing moves around it");
                for it in s.all(".typing .fades") {
                    assert_eq!(s.rect(it)[2], words[2], "those that go keep their end, at {wide}");
                }
                assert_eq!(s.window.ui.max_scroll(s.one(".talk-scroll")).x, 0.0);
            }
            assert!(s.says(".typing").starts_with("Reading 2-"), "{}", s.says(".typing"));
        }
    }
}

#[test]
fn own_activity_gives_its_place_to_the_answer() {
    let mut s = at_work();
    does(&mut s, Tool::Read, SHORT);
    s.run(700.0);
    let line = s.one(".typing");
    let before = s.rect(line);
    answers(&mut s, "Two people paid twice.");
    s.frame();
    assert_eq!(s.all(".typing"), [line], "it goes with a movement");
    let bubble = s.part(s.one(".row-answer:not(.typing-row)"), ".bubble");
    for _ in 0..4 {
        if s.window.ui.is_attached(line) {
            assert!((painted(&s, line)[1] - before[1]).abs() < 0.6, "it goes where it stood");
        }
        assert!((s.rect(bubble)[1] - before[1]).abs() < 0.6, "the answer stands there: {:?}", s.rect(bubble));
        s.frame();
    }
    s.run(300.0);
    assert!(s.all(".typing").is_empty());
    assert!((s.rect(bubble)[1] - before[1]).abs() < 0.6);
}

#[test]
fn own_activity_stands_still_for_whoever_wants_that() {
    let mut s = at_work();
    s.window.ui.reduced_motion = true;
    does(&mut s, Tool::Read, SHORT);
    s.run(700.0);
    let line = s.one(".typing");
    let stood = painted(&s, s.one(".typing .fades"))[1];
    does(&mut s, Tool::Read, LONG);
    for _ in 0..45 {
        s.frame();
        assert_eq!(painted(&s, s.one(".typing .fades"))[1], stood);
        let wide = s.window.ui.box_size(line).w;
        assert_eq!(crate::glide::shown(&s.window.ui, line, wide), wide);
    }
    assert!(s.says(".typing").contains(LONG));
    answers(&mut s, "Two people paid twice.");
    s.frame();
    assert!(s.all(".typing").is_empty());
}

/// `NOVA_PICTURES` and `NOVA_ACTIVITY_TAKE`: pictures in two looks, and a film with 120 of them a second.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_own_activity() {
    let take = std::env::var("NOVA_ACTIVITY_TAKE").unwrap_or("now".into());
    let mut s = at_work();
    s.window.ui.set_viewport(860.0, 600.0, 2.0);
    s.over_nothing();
    for (name, ground) in [("black", nova_desk::Ground::Ultra), ("night", nova_desk::Ground::Night)] {
        assert!(s.window.nova.act(|d| d.set("frame", ground.key())));
        does(&mut s, Tool::Read, SHORT);
        s.run(1_100.0);
        s.shot(&format!("{take}-{name}"));
    }
    let mut at = 0;
    let mut films = |s: &mut Screen, many: usize| {
        for _ in 0..many {
            s.shot(&format!("{take}-film-{at:04}"));
            at += 1;
            s.pictures.invalidate();
            s.frame_at(s.now + 1_000.0 / 120.0);
        }
    };
    films(&mut s, 12);
    does(&mut s, Tool::Read, LONG);
    films(&mut s, 90);
    does(&mut s, Tool::Run, "npm test");
    films(&mut s, 90);
    answers(&mut s, "Two people paid twice, both on Monday.");
    films(&mut s, 48);
}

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
    let [bubble, over, light] =
        [s.says(".typing"), s.says(".box-above"), format!("{:?}", crate::clock::runs(&s.window.ui).is_some())];
    assert!(bubble.is_empty(), "bubble {bubble:?}, over the box {over:?}, light {light}");
}

/// Of the second reader: one reads further up while steps, words and steps again come. Nothing under the eye moves.
#[test]
fn reader_own_activity_moves_nothing_for_whoever_reads_further_up() {
    let mut s = at_work();
    let long = "A line of the first answer.\n\n".repeat(40);
    let call =
        |target: &str, state| Body::Call(Call { tool: Tool::Read, target: target.into(), state, ..Call::default() });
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
        with(vec![
            call("one.csv", CallState::Done),
            say("I found one.", true),
            call("two.csv", CallState::Done),
            say("And two.", false),
        ]),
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

/// "Plan opens at 14:29" stood in a bubble that typed for hours, with the light of a talk over it, while the face of Nova rested
/// and the button beside it stopped it.
#[test]
fn at_the_limit_of_its_plan_nova_does_not_type() {
    let mut s = messenger();
    s.until("it rests", |s| !s.window.nova.desk.paper(thing(s)).works);
    s.say("limit 95");
    // Its limit is an hour and a half from now, which late in the day is tomorrow.
    let until = |says: &str| says.starts_with("Limit resets ") && says.contains(" at ");
    s.until("it waits for its plan", |s| until(&s.says(".typing .talk-says")));
    s.run(1_500.0);
    assert_eq!(s.all(".typing .held .ico").len(), 1, "the sign that it has in every other place");
    assert_eq!(s.all(".typing .glyph").len(), 0, "dots that move say that it writes");
    let at = s.one(".typing-row .bubbles");
    let named = s.window.ui.attr(at, "aria-label").and_then(|it| it.text()).unwrap_or_default().to_string();
    assert!(until(&named), "{named}");
    assert_eq!(s.all(".send.stops").len(), 1, "the button takes it back");
    // The light went over words with the name of a line that works.
    assert!(!crate::signs::at_work(&s.window.ui), "a sign says that somebody works");
    let words = s.one(".typing .talk-says");
    let stood = painted(&s, words);
    for _ in 0..120 {
        s.frame();
        assert!(!s.window.ui.animating(), "something moves at {}", s.now);
    }
    assert_eq!(painted(&s, words), stood);
    // Stopped, nothing of it is left.
    s.press(".send.stops");
    s.until("it is taken back", |s| s.all(".typing").is_empty());
}

/// What is on, in the words of an agent that leads with what counts.
const LISTED: &str = "You are in for **two** of five, and the first one starts on Friday.

**Confirmed**
- [Harbour Robotics Weekend](https://harbour.example/robots): Jan 8 to 10, in person. Your team of three is complete.
- [Town Data Jam](https://town.example/jam): Jan 23 to 24, online. The first call is on Jan 20.

**Applied, waiting to hear**
- [Boats and Bits](https://boats.example/apply): Jan 9 to 11. They answer by Jan 5.

**Worth applying to**
- [Open Sea Build](https://sea.example/build): Feb 6 to 8, closes on Jan 12. It fits the work you did on maps.
- [Night Shift](https://night.example/): Feb 20, closes on Feb 1.

**Boats and Bits is on the same weekend as Harbour Robotics.** If they take you, one of the two has to go.";

/// The same as an agent crammed it into `show`, with its advice starred.
const CRAMMED: &str = "**What is on**

| Event | When | Where it stands | What is left to do | * Begin |
|---|---|---|---|---|
| Harbour Robotics Weekend | Jan 8 to 10, in person | Confirmed, the team of three is complete | Pack the sensors and print the badges | * Team now, code at the venue |
| Boats and Bits | Jan 9 to 11, in person | Applied, they answer by Jan 5 | Nothing before they answer | * Jan 4, finish the sketch |
| Town Data Jam | Jan 23 to 24, online | Confirmed, the first call is on Jan 20 | Choose one of the three sets of data | * Today |
| Night Shift | Feb 20, online | Open until Feb 1 | Write two sentences about yourself | * Skip |";

/// Nova's own talk and a session, each with this as the last answer.
fn both_talks(text: &str) -> [(&'static str, Screen); 2] {
    let mut session = super::tests::talk("say Good");
    session.until("it rests", |s| s.says(".answer").contains("Good") && s.window.nova.desk.running().is_empty());
    let mut both = [("Nova", messenger()), ("a session", session)];
    both.iter_mut().for_each(|(_, s)| hears(s, [mine("What is on?"), words(text), end()]));
    both
}

/// The fifth column faded out at the right edge: "* Team now, c", and nobody saw that it goes on.
#[test]
fn every_column_of_a_table_is_whole_in_a_narrow_talk() {
    let mut faults = vec![];
    for (talk, mut s) in both_talks(CRAMMED) {
        for wide in [1440.0, 900.0, 480.0] {
            s.window.ui.set_viewport(wide, 900.0, 1.0);
            s.run(500.0);
            let table = s.one(".answer .tbl");
            let ([left, _, room, _], more) = (s.rect(table), s.window.ui.max_scroll(table).x);
            if more > 0.5 {
                faults.push(format!("{talk} at {wide}: {more} of it lie beside its {room}"));
            }
            let cells = s.all(".answer td");
            assert_eq!(cells.len(), 20);
            // Row by row each cell has the name of its column beside it, and the heads alone would say nothing.
            let [first, second] = [cells[0], cells[1]].map(|it| s.rect(it)[1]);
            let head = s.one(".answer thead");
            let high = s.rect(head)[3];
            let stacked = s.window.ui.has_class(table, "stacks");
            if (second > first + 1.0) != stacked || high <= 0.0 {
                faults.push(format!(
                    "{talk} at {wide}: its heads are {high} high, its first cells at {first} and {second}"
                ));
            }
            for cell in cells {
                let [x, _, w, _] = s.rect(cell);
                if x < left - 0.5 || x + w > left + room + 0.5 {
                    let says = s.window.ui.text_content(cell);
                    faults.push(format!(
                        "{talk} at {wide}: {says:?} from {x} to {} in {left} to {}",
                        x + w,
                        left + room
                    ));
                }
            }
        }
    }
    assert!(faults.is_empty(), "{faults:#?}");
}

/// A star says that it is advice or a guess, as in a choice and in a form. Nobody reads the star itself.
#[test]
fn a_star_in_a_table_is_a_look_and_no_letter() {
    for (talk, mut s) in both_talks(CRAMMED) {
        let says = s.says(".answer .tbl");
        assert!(!says.contains('*'), "{talk}: {says}");
        let advice = s.each(".answer .tbl :is(th, td) > em:only-child");
        assert_eq!(
            advice,
            ["Begin", "Team now, code at the venue", "Jan 4, finish the sketch", "Today", "Skip"],
            "{talk}"
        );
        // The arrow that sorts stands behind a word. Under it, it pushed the one starred head a line above all others.
        s.window.ui.set_viewport(1440.0, 900.0, 1.0);
        s.run(500.0);
        let heads: Vec<_> = s.all(".answer th").into_iter().map(|it| s.rect(it)[3]).collect();
        assert!(heads.iter().all(|it| (it - heads[0]).abs() < 0.6), "{talk}: {heads:?}");
        // A bold word is none, an example stays as it is written, and what has a word and a link in it is one piece.
        let other = "| What | * Take |\n|---|---|\n| **Total** | 5* |\n| `*.rs` | * [This one](https://sea.example/build) **now** |\n\n```\n| *a | b |\n```";
        hears(&mut s, [mine("And?"), words(other), end()]);
        assert_eq!(s.each(".answer .tbl em"), ["Take", "This one now"].map(String::from), "{talk}");
        assert_eq!(s.each(".answer td:is(:first-child)"), ["Total", "*.rs"], "{talk}");
        assert!(s.says(".answer .tbl").contains("5*") && s.says(".answer pre").contains("| *a | b |"), "{talk}");
    }
}

/// The sign of its site, when one was there, else a globe in the same place. What leads to a session or a file has none of it,
/// and nothing moves when the sign becomes known.
#[test]
fn a_link_that_leads_out_has_a_small_sign_and_moves_nothing() {
    const TEXT: &str = "### Confirmed\n- [Harbour](https://harbour.example/robots): Friday\n- [Town](https://town.example/jam): Monday\n- [Notes](notes.md) and [Taxes](nova:9f3ab2)";
    let out = ".answer li a[href^='https://'], .answer li [data-href^='https://']";
    for (talk, mut s) in both_talks(TEXT) {
        let links = s.all(out);
        assert_eq!(links.len(), 2, "{talk}");
        let signs: Vec<_> = links.iter().map(|it| s.part(*it, ".link-pic")).collect();
        for sign in &signs {
            let [_, _, w, h] = s.rect(*sign);
            assert_eq!((w, h, s.window.ui.children(*sign).len()), (14.0, 14.0, 1), "{talk}: a globe");
        }
        let stood: Vec<_> = links.iter().map(|it| s.rect(*it)).collect();
        super::sources_tests::signs(&mut s, &[("https://harbour.example/", [58, 134, 255])]);
        hears(&mut s, [mine("What is on?"), words(TEXT), end()]);
        let links = s.all(out);
        let bare: Vec<_> =
            links.iter().map(|it| s.part(*it, ".link-pic")).map(|it| s.window.ui.children(it).is_empty()).collect();
        assert_eq!(bare, [true, false], "{talk}: its own in place of the globe");
        let now: Vec<_> = links.iter().map(|it| s.rect(*it)).collect();
        assert_eq!(now, stood, "{talk}");
        let to_a_session = s.all(".answer li [data-href^='nova:'] .link-pic, .answer li a[href^='nova:'] .link-pic");
        assert!(to_a_session.is_empty(), "{talk}");
    }
}

/// `NOVA_PICTURES=<folder>`, run with `--ignored`: what is on as a list, and as a table with five columns and advice.
#[test]
#[ignore = "it makes pictures"]
fn pictures_of_what_is_on() {
    for (name, text) in [("list", LISTED), ("table", CRAMMED)] {
        for (talk, mut s) in both_talks("Good.") {
            let known = [
                ("https://harbour.example/", [58, 134, 255]),
                ("https://town.example/", [255, 159, 67]),
                ("https://boats.example/", [46, 196, 138]),
            ];
            super::sources_tests::signs(&mut s, &known);
            hears(&mut s, [mine("Break down what is on, please"), words(text), end()]);
            s.over_nothing();
            for look in ["dusk", "night", "black"] {
                s.window.nova.act(|d| d.set("frame", look));
                s.shots(
                    &format!("on-{name}-{}-{look}", talk.replace(' ', "-")),
                    &[(1440.0, 900.0), (480.0, 800.0)],
                    500.0,
                );
            }
        }
    }
}
