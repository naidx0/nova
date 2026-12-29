//! Nova's own talk: what stands beside its words, where it begins, and where it leads.

use nova_desk::View;
use nova_model::tools::{Did, What};
use nova_model::{Body, Call, CallState, Ended, Said, Sent, ThingId, Tool, Who, Why, tools};
use stencil_ui::{NodeId, PointerButton};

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
        let copy = s.one(".told-copy .ico");
        let at = s.rect(copy)[0];
        assert!((at - text).abs() < 2.0, "{wide}: under the answer it begins at {at}, the words at {text}");
        assert!(s.all(".session-link .who, .answers-to .ico").len() == 2);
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
    // The session is one press away at the answer.
    s.window.nova.act(|d| d.go(View::Thing(nova)));
    let last = s.window.nova.desk.rows(nova) - 1;
    let id = s.window.nova.desk.row(nova, last).unwrap().id.item;
    s.window.nova.act(|d| d.go_to(nova, Some(id)));
    s.until("the answer", |s| !s.all(".bubbles .session-link").is_empty());
    s.press(".bubbles .session-link");
    s.until("its page", |s| s.window.nova.here() == Some(to));
    // What the session was called is no message of the person.
    s.window.nova.act(|d| d.go(View::Thing(nova)));
    hears(&mut s, [mine("Hello"), end(), did(What::Answers, to, "Taxes"), words("Two are due."), end()]);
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
