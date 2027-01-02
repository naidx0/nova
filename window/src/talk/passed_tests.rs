//! What sessions write to each other does not break up a talk: one row for each other one, and the work goes on as one.

use nova_model::tools::{Did, What};
use nova_model::{Body, Call, CallState, Ended, ItemId, Said, Sending, Sent, ThingId, Tool, Who, Why};
use stencil_ui::PointerButton;

use super::opened_tests::{a_turn, failed, puts, whole};
use super::tests::{hears_in, thing};
use crate::tests::Screen;

const SHORTENED: &str = "The agent has shortened its memory. Of what stands above it knows only a summary now.";
const PATTERNS: [&str; 3] = [r"apiKey\.resolve|getApiKey|resolveAuth", "getApiKey", r"modelOf\(|\.own\b"];

const LOOKS: [&str; 4] = ["black", "ultra", "night", "dusk"];

fn words(text: &str) -> Body {
    Body::Words { text: text.into(), done: true }
}

fn thought(text: &str) -> Body {
    Body::Thought { text: text.into(), took: Some(4_000) }
}

fn call(tool: Tool, target: &str, result: &str) -> Body {
    let (target, result, took) = (target.into(), result.into(), Some(400));
    Body::Call(Call { tool, target, result, state: CallState::Done, took, ..Call::default() })
}

fn from(by: ThingId, text: &str) -> Body {
    let (by, sent) = (Who::Agent(by), Sent::Taken);
    Body::Said(Said {
        by,
        text: text.into(),
        files: vec![],
        pick: None,
        sent,
        answers: vec![],
        left_out: false,
        chosen: vec![],
    })
}

fn step(what: What, thing: ThingId, name: &str, line: &str) -> Body {
    Body::Did(Did {
        what,
        thing: Some(thing),
        name: name.into(),
        no: None,
        picture: None,
        sign_in: None,
        set: None,
        drew: None,
        said: Some(Sending { id: ItemId::new(), line: line.into(), waits: false }),
        sorted: None,
        leads: None,
        shown: false,
        url: None,
    })
}

const SAYS: [&str; 7] = [
    "Two things stop the voice: server/src/chat.rs publishes the words before they are checked, and nobody waits for it.\n\nBoth are in the way of the first test.",
    "The small model is enough for now, and it answers in half the time.",
    "Hands: prune once, on the raw talk, and not again for each page.",
    "The quick path is right. It leaves out what the page has already.",
    "I tried the voice rules, and they hold for all seven sentences.",
    "The talk can open twice, in chat/index.ts, when two of them ask at once.",
    "All of it is written down now, and the tests are green.",
];

/// 60 steps, 14 messages of two others, one of which was put on it here, and twice a shorter memory.
fn busy_turn(helper: ThingId, other: ThingId) -> Vec<Body> {
    let mut all = vec![
        words("Do the voice."),
        step(What::Helper, helper, "Soundings voice", "Look at the voice and say what stops it."),
        words("I read how the voice is made while it looks."),
    ];
    for n in 0..60 {
        all.push(match n % 6 {
            0 => call(Tool::Search, PATTERNS[n / 6 % 3], "4 files"),
            1 | 3 => call(Tool::Read, &format!("src/voice/part{n}.rs"), "30 lines"),
            2 if n % 12 == 2 => thought("Compiling the server tests before I change anything."),
            4 => call(Tool::Run, &format!("cargo test voice_{n}"), "3 lines"),
            _ => call(Tool::Read, &format!("web/talk{n}.svelte"), "80 lines"),
        });
        if n % 8 == 5 {
            all.push(from(helper, SAYS[n / 8 % 7]));
        }
        if n % 8 == 1 && n > 8 {
            all.push(from(other, SAYS[(n / 8 + 2) % 7]));
        }
        if n == 20 || n == 44 {
            all.push(Body::Note(SHORTENED.into()));
        }
    }
    all
}

/// A talk, and two other sessions of this computer.
fn three() -> (Screen, ThingId, ThingId) {
    let mut s = Screen::new();
    let mut all = vec![];
    for name in ["Soundings voice", "Old receipts", "Voice and harness"] {
        s.press("#new-tab");
        s.say("say Good");
        s.until("an answer", |s| s.says(".answer").contains("Good") && !s.window.nova.desk.paper(thing(s)).works);
        let it = thing(&s);
        s.window.nova.act(|d| d.rename(it, name));
        all.push(it);
    }
    (s, all[0], all[1])
}

fn rows(s: &Screen) -> usize {
    s.window.nova.desk.rows(thing(s))
}

#[test]
fn many_messages_of_others_are_one_row_each_and_the_work_goes_on_as_one() {
    let (mut s, helper, other) = three();
    let here = thing(&s);
    let all = busy_turn(helper, other);
    let (quiet, _): (Vec<_>, Vec<_>) =
        all.clone().into_iter().partition(|it| !matches!(it, Body::Said(_) | Body::Note(_)));
    hears_in(&mut s, here, quiet);
    let had = rows(&s);
    hears_in(&mut s, here, all.clone());
    assert_eq!(rows(&s), had + 1, "one row for the one that has none yet: {}", s.text());
    let says = s.text();
    assert!(!says.contains("shortened its memory"), "{says}");
    assert!(!says.contains("resolveAuth") && !says.contains(r"\b"), "a raw pattern: {says}");
    let row = s.says(".row-hops");
    assert!(row.contains("Old receipts") && row.contains("7 messages"), "{row}");
    assert!(!says.contains("From "), "{says}");
    // The next one takes the place of the last, and nothing else moves.
    let place = s.one(".row-hops .hop");
    let was = s.rect(place);
    let more = all.into_iter().chain([from(other, "And one more word about the receipts")]).collect::<Vec<_>>();
    hears_in(&mut s, here, more);
    let place = s.one(".row-hops .hop");
    assert_eq!((s.rect(place)[3], rows(&s)), (was[3], had + 1));
    assert!(s.says(".row-hops").contains("And one more word") && s.says(".row-hops").contains("8 messages"));
}

/// All of them with all their words, on one press, and another press goes to the one that said it.
#[test]
fn a_press_shows_all_messages_and_another_goes_to_that_talk() {
    let (mut s, helper, other) = three();
    let here = thing(&s);
    s.window.ui.set_viewport(1440.0, 4_000.0, 1.0);
    hears_in(&mut s, here, busy_turn(helper, other));
    let many = s.one(".row-hops .hop-many");
    s.press_with(many, PointerButton::Primary);
    s.run(400.0);
    assert_eq!(s.all(".row-hops .hop-one").len(), 7);
    assert!(s.says(".row-hops .gave").contains("Both are in the way of the first test."), "{}", s.says(".row-hops"));
    let line = s.one(".row-hops .work-line");
    s.press_with(line, PointerButton::Primary);
    s.run(300.0);
    assert_eq!(thing(&s), other);
}

/// Two that nobody put on anything for each other have a way to all that they wrote, and of two messages that wait each can be
/// cancelled by itself.
#[test]
fn all_of_theirs_are_one_press_away_and_each_that_waits_can_be_cancelled() {
    let (mut s, helper, other) = three();
    let here = thing(&s);
    let mut all = busy_turn(helper, other);
    for text in ["Wait with the receipts.", "No, go on with them."] {
        let mut one = from(other, text);
        if let Body::Said(it) = &mut one {
            it.sent = Sent::Waiting;
        }
        all.push(one);
    }
    s.window.ui.set_viewport(1440.0, 4_000.0, 1.0);
    hears_in(&mut s, here, all);
    assert!(s.all(".row-hops .hop-all").is_empty(), "which of them it would cancel nobody could tell");
    s.press(".row-hops .hop-many");
    s.run(400.0);
    let whose: Vec<_> = s
        .all(".row-hops .hop-one .hop-all")
        .into_iter()
        .map(|it| s.window.ui.attr(it, "aria-label").and_then(|it| it.text()).unwrap_or_default().to_string())
        .collect();
    assert_eq!(whose, ["Cancel: Wait with the receipts.", "Cancel: No, go on with them."]);
    s.press(".row-hops .hop-every");
    s.run(400.0);
    assert_eq!(s.all(".trace-rows").len(), 1, "{}", s.text());
}

/// `NOVA_PICTURES=<folder> cargo test -- --ignored --exact talk::passed_tests::pictures_of_messages_between_sessions`
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_messages_between_sessions() {
    let (mut s, helper, other) = three();
    let here = thing(&s);
    let live = busy_turn(helper, other);
    let mut over = live.clone();
    over.push(words("The voice works now. Two things stopped it, and both are mended."));
    over.push(Body::Ended(Ended { why: Why::Done, took: 248_000, ..Ended::default() }));
    let asks = step(What::Asked, other, "Old receipts", SAYS[0]);
    let ends = Body::Ended(Ended { why: Why::Done, took: 248_000, ..Ended::default() });
    let first = vec![asks, from(other, SAYS[0]), words(SAYS[3]), ends];
    for (name, all) in [("live", live), ("over", over), ("first", first)] {
        hears_in(&mut s, here, all);
        if name != "live" {
            s.window.nova.act(|d| d.stand(here, u64::MAX));
        }
        for look in LOOKS {
            s.window.nova.act(|d| _ = d.set("frame", look));
            for wide in [1440.0, 900.0, 480.0] {
                s.window.ui.set_viewport(wide, 900.0, 2.0);
                s.run(500.0);
                s.wheel(".talk-scroll", 100_000.0);
                s.run(300.0);
                s.still(&format!("messages-{name}-{look}-{wide}"));
                s.wheel(".talk-scroll", -700.0);
                s.run(500.0);
                s.still(&format!("messages-{name}-{look}-{wide}-up"));
            }
        }
    }
}

/// The turn that a person opens, with what two others wrote in the middle of its steps. One of those waits, and one failed
/// beside tests that did.
fn turn_with_messages(s: &Screen, helper: ThingId, other: ThingId) -> Vec<Body> {
    let mut all = a_turn(s);
    let mut late = from(other, "Leave the letters as they are, they go out tonight.");
    if let Body::Said(it) = &mut late {
        it.sent = Sent::Waiting;
    }
    let asks = step(What::Asked, other, "Old receipts", "Which receipts are a cent short?");
    let put = [
        (6, asks),
        (12, from(other, SAYS[0])),
        (15, from(helper, SAYS[1])),
        (22, from(other, SAYS[2])),
        (24, from(helper, "It went wrong: the voice has no key.")),
        (27, late),
    ];
    for (at, body) in put.into_iter().rev() {
        all.insert(at, body);
    }
    all.push(failed("npm test -- export", "2 failed, 9 passed", "expected 10.00, got 9.99"));
    let (by, text) = (Who::Me, "The receipt and the till differ by a cent. Find out why.".into());
    let mine = Said {
        by,
        text,
        files: vec![],
        pick: None,
        sent: Sent::Taken,
        answers: vec![],
        left_out: false,
        chosen: vec![],
    };
    all.insert(0, Body::Said(mine));
    all
}

fn ends(mut all: Vec<Body>) -> Vec<Body> {
    all.push(words("Both show the same total now. The export still differs by a cent."));
    all.push(Body::Ended(Ended { why: Why::Done, took: 248_000, ..Ended::default() }));
    all
}

/// The sentence over the work keeps its look when a message comes between, and the work under it comes no higher or lower
/// after the picture in which the row is there.
#[test]
fn a_message_in_the_middle_of_steps_moves_what_is_under_it_once() {
    let (mut s, helper, other) = three();
    s.window.ui.set_viewport(860.0, 4_000.0, 1.0);
    let all = a_turn(&s)[..12].to_vec();
    puts(&mut s, all.clone(), 60);
    s.run(900.0);
    assert_eq!(s.all(".told-chapter").len(), 1);
    let steps = s.all(".row-live").len();
    let last = |s: &mut Screen| s.rect(*s.all(".row-live").last().unwrap())[1];
    let had = last(&mut s);
    let mut more = all;
    more.push(from(other, SAYS[1]));
    more.push(from(helper, SAYS[2]));
    puts(&mut s, more, 61);
    s.until("both rows", |s| s.all(".row-hops").len() == 2);
    assert_eq!(s.all(".told-chapter").len(), 1, "its sentence is the head of all of them");
    assert_eq!(s.all(".row-live").len(), steps);
    let first = last(&mut s);
    s.run(900.0);
    let then = last(&mut s);
    assert!(then > had && (then - first).abs() < 0.6, "from {had} to {first} and then to {then}");
}

/// Signs and words begin at the edge of the talk, and what stands at the right ends at one, in each width, shut and opened.
#[test]
fn messages_and_the_work_around_them_have_the_same_two_edges() {
    let (mut s, helper, other) = three();
    let all = turn_with_messages(&s, helper, other);
    for over in [false, true] {
        puts(&mut s, if over { ends(all.clone()) } else { all.clone() }, 60 + u64::from(over));
        if over {
            let it = thing(&s);
            s.window.nova.act(|d| d.stand(it, u64::MAX));
            s.run(400.0);
            s.press(".took");
            s.run(400.0);
            super::tests::opens_parts(&mut s);
        }
        for wide in [1440.0, 860.0, 480.0] {
            s.window.ui.set_viewport(wide, 4_000.0, 1.0);
            s.run(600.0);
            let of = |s: &mut Screen, what: &str| {
                s.all(what).into_iter().map(|it| s.rect(it)).filter(|it| it[2] > 0.5).collect::<Vec<_>>()
            };
            let (hops, work) =
                (of(&mut s, ".row-hops .work-head"), of(&mut s, if over { ".told-quiet" } else { ".told-does" }));
            assert!(hops.len() == 2 && !work.is_empty(), "{wide}: {}", s.text());
            let (left, right) = (hops[0][0], hops[0][0] + hops[0][2]);
            // The part that they came into is folded, and they stay (99, #743): at the edge of the words, over the steps of the next.
            let same = |it: &[f32; 4]| {
                ((it[0] - left).abs() < 0.6 || !over && (it[0] - left - 25.0).abs() < 0.6)
                    && (it[0] + it[2] - right).abs() < 0.6
            };
            assert!(hops.iter().chain(&work).all(same), "{wide}: {hops:?} and {work:?}");
            // Its words end there, and not the room around them that is lit under the hand.
            let many = of(&mut s, ".row-hops .hop-many > *");
            assert!(
                many.len() == 2 && many.iter().all(|it| (it[0] + it[2] - right).abs() < 0.6),
                "{wide}: {many:?} and {right}"
            );
            let failed = of(&mut s, ".told-now .told-wrong");
            assert_eq!(failed.is_empty(), over, "the step that failed says so in its line");
            assert!(failed.iter().all(|it| (it[0] + it[2] - right).abs() < 0.6), "{wide}: {failed:?} and {right}");
            let says = of(&mut s, ".row-hops .hop-line");
            assert!(says.iter().all(|it| it[2] > 60.0), "{wide}: nothing of its words is left: {says:?}");
            // Nothing in a row lies on something else there.
            for row in s.all(".row-hops .work-head") {
                let ids: Vec<_> = [".hop-names", ".hop-line", ".hop-when", ".hop-all", ".hop-many"]
                    .iter()
                    .flat_map(|what| s.window.ui.query_all_in(row, what).unwrap())
                    .collect();
                let parts: Vec<_> =
                    ids.into_iter().map(|it| s.window.ui.rect(it).raw()).filter(|it| it.w > 0.5).collect();
                let apart = parts.windows(2).all(|it| it[0].x + it[0].w <= it[1].x + 0.6);
                assert!(apart, "{wide}: {parts:?}");
            }
            s.press_with(s.all(".hop-many")[1], PointerButton::Primary);
            s.run(400.0);
            let (every, one) = (of(&mut s, ".hop-every"), of(&mut s, ".hop-one"));
            assert!(
                (every[0][0] + 10.0 - one[0][0]).abs() < 0.6 && every[0][2] < 160.0,
                "{wide}: {every:?} under {one:?}"
            );
            s.press_with(s.all(".hop-many")[1], PointerButton::Primary);
            s.run(400.0);
        }
    }
}

/// The way to the messages of one that helps ends where the numbers of the rows around it do. At 480 it is only its sign.
#[test]
fn the_way_to_the_messages_of_a_helper_ends_with_the_numbers() {
    let (mut s, helper, other) = three();
    let here = thing(&s);
    // What stands first ends before the buttons in the corner, so something else does.
    let mut all = vec![words("Good morning."), Body::Ended(Ended { why: Why::Done, ..Ended::default() })];
    all.extend(busy_turn(helper, other));
    all.push(words("The voice works now."));
    all.push(Body::Ended(Ended { why: Why::Done, took: 248_000, ..Ended::default() }));
    hears_in(&mut s, here, all);
    s.window.nova.act(|d| d.stand(here, u64::MAX));
    for wide in [1440.0, 900.0, 480.0] {
        s.window.ui.set_viewport(wide, 4_000.0, 1.0);
        s.run(600.0);
        let ends = |s: &mut Screen, what: &str| {
            let all = s.all(what).into_iter().map(|it| s.rect(it)).filter(|it| it[2] > 0.5);
            all.map(|it| it[0] + it[2]).collect::<Vec<_>>()
        };
        let (way, many) = (ends(&mut s, ".job-one > .hop-all > *"), ends(&mut s, ".row-hops .hop-many > *"));
        assert!(!way.is_empty() && !many.is_empty(), "{wide}: {}", s.text());
        assert!((way[way.len() - 1] - many[0]).abs() < 0.6, "{wide}: {way:?} and {many:?}");
    }
}

/// When it is the very first thing in a talk, the buttons in the corner do not lie on its count.
#[test]
fn messages_that_stand_first_leave_the_buttons_their_room() {
    let (mut s, _, other) = three();
    let here = thing(&s);
    let ends = Body::Ended(Ended { why: Why::Done, took: 248_000, ..Ended::default() });
    let asks = step(What::Asked, other, "Old receipts", SAYS[0]);
    let looks = call(Tool::Read, "src/voice/part1.rs", "30 lines");
    let all = [looks.clone(), asks, looks, from(other, SAYS[0]), words("That is all."), ends];
    hears_in(&mut s, here, all);
    s.window.nova.act(|d| d.stand(here, u64::MAX));
    for wide in [1440.0, 900.0, 480.0] {
        s.window.ui.set_viewport(wide, 900.0, 1.0);
        s.run(600.0);
        let first = s.all(".talk-row")[0];
        assert!(s.window.ui.has_class(first, "row-hops"), "{wide}: {}", s.text());
        let ([x, _, w, _], [left, ..]) =
            (s.rect(s.one(".row-hops .hop-many")), s.rect(s.one(".pane.on .head-floats > .pane-head")));
        assert!(x + w <= left + 0.6, "{wide}: it ends at {} and the buttons begin at {left}", x + w);
    }
}

/// Shut, the turn has its messages and, in red, what failed at the end of it.
#[test]
fn what_failed_is_red_beside_the_messages_of_a_turn_that_is_shut() {
    let (mut s, helper, other) = three();
    let all = ends(turn_with_messages(&s, helper, other));
    puts(&mut s, all, 60);
    let it = thing(&s);
    s.window.nova.act(|d| d.stand(it, u64::MAX));
    s.run(600.0);
    assert_eq!((s.all(".hops .hop-line").len(), s.each(".row-fold .told-wrong")), (2, vec!["2 failed".to_owned()]));
    assert!(s.each(".hop-line")[1].starts_with("It went wrong"), "{:?}", s.each(".hop-line"));
}

/// `NOVA_PICTURES=<folder>`: messages in a turn that works, that is shut and that is opened, and all of theirs.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_messages_in_the_work_of_a_turn() {
    let (mut s, helper, other) = three();
    let all = turn_with_messages(&s, helper, other);
    for name in ["works", "works-messages", "shut", "opened", "opened-messages"] {
        match name {
            "works" => puts(&mut s, all[..30].to_vec(), 60),
            "shut" => {
                s.press_with(s.all(".hop-many")[0], PointerButton::Primary);
                puts(&mut s, ends(all.clone()), 61);
                let it = thing(&s);
                s.window.nova.act(|d| d.stand(it, u64::MAX));
            }
            "opened" => s.press(".took"),
            _ => {
                s.wheel(".talk-scroll", -100_000.0);
                s.run(500.0);
                s.press_with(s.all(".hop-many")[0], PointerButton::Primary);
            }
        }
        s.run(900.0);
        for look in LOOKS {
            assert!(s.window.nova.act(|d| d.set("frame", look)));
            for wide in [1440.0, 900.0, 480.0] {
                s.window.ui.set_viewport(wide, 900.0, 2.0);
                s.run(500.0);
                if name.starts_with("opened") {
                    whole(&mut s, &format!("{name}-{look}-{wide}"));
                } else {
                    s.wheel(".talk-scroll", 100_000.0);
                    s.run(300.0);
                    s.still(&format!("{name}-{look}-{wide}"));
                }
            }
        }
    }
}
