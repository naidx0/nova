//! What sessions write to each other does not break up a talk: one row for each other one, and the work goes on as one.

use nova_model::tools::{Did, What};
use nova_model::{Body, Call, CallState, Down, Ended, Item, ItemId, Said, Sending, Sent, ThingId, Tool, Who, Why};
use stencil_ui::PointerButton;

use super::opened_tests::{a_turn, failed, puts, whole};
use super::tests::{hears_in, thing};
use crate::tests::Screen;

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

pub(super) fn from(by: ThingId, text: &str) -> Body {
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
            all.push(Body::Compacted(Default::default()));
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
fn messages_right_behind_each_other_are_one_line_and_the_work_goes_on_as_one() {
    let (mut s, helper, other) = three();
    let here = thing(&s);
    let all = busy_turn(helper, other);
    let (quiet, _): (Vec<_>, Vec<_>) =
        all.clone().into_iter().partition(|it| !matches!(it, Body::Said(_) | Body::Compacted(_)));
    hears_in(&mut s, here, quiet);
    let had = rows(&s);
    hears_in(&mut s, here, all.clone());
    assert_eq!(rows(&s), had + 1, "one row for the one that has none yet: {}", s.text());
    let says = s.text();
    assert!(!says.contains("shortened its memory") && !says.contains("Memory compacted"), "{says}");
    assert!(!says.contains("resolveAuth") && !says.contains(r"\b"), "a raw pattern: {says}");
    let row = s.says(".row-hops");
    assert!(row.contains("Old receipts") && row.contains("7 messages"), "nothing but steps between them: {row}");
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
    s.press(".row-hops .work-line");
    s.run(400.0);
    assert_eq!(s.all(".row-hops .hop-one").len(), 7);
    assert!(s.says(".row-hops .gave").contains("Both are in the way of the first test."), "{}", s.says(".row-hops"));
    s.press(".hop-there");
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
    s.press(".row-hops .work-line");
    s.run(400.0);
    let whose: Vec<_> = s
        .all(".row-hops .hop-one .hop-all")
        .into_iter()
        .map(|it| s.window.ui.attr(it, "aria-label").and_then(|it| it.text()).unwrap_or_default().to_string())
        .collect();
    assert_eq!(whose, ["Cancel: No, go on with them.", "Cancel: Wait with the receipts."], "the newest first");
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
            let (hops, work) = (of(&mut s, ".row-hops .work-head"), of(&mut s, ".told-does"));
            assert!(hops.len() == 6 && !work.is_empty(), "{wide}: {} {}", hops.len(), s.text());
            let (left, right) = (hops[0][0], hops[0][0] + hops[0][2]);
            // The part that they came into is folded, and they stay (99, #743): at the edge of the words, over the steps of the next.
            let same = |it: &[f32; 4]| {
                ((it[0] - left).abs() < 0.6 || !over && (it[0] - left - 25.0).abs() < 0.6)
                    && (it[0] + it[2] - right).abs() < 0.6
            };
            assert!(hops.iter().chain(&work).all(same), "{wide}: {hops:?} and {work:?}");
            // Its words end there, and not the room around them that is lit under the hand.
            let ends = of(&mut s, ".row-hops .hop-at");
            let waits = s.all(".row-hops .work-head > .hop-all").len();
            let at = |it: &&[f32; 4]| (it[0] + it[2] - right).abs() < 0.6;
            assert!(ends.iter().filter(at).count() == 6 - waits && waits == 1, "{wide}: {ends:?} and {right}");
            let failed = of(&mut s, ".told-now .told-wrong");
            assert!(!failed.is_empty(), "the step that failed says so in its line, also when the turn is opened");
            assert!(failed.iter().all(|it| (it[0] + it[2] - right).abs() < 0.6), "{wide}: {failed:?} and {right}");
            let says = of(&mut s, ".row-hops .hop-line");
            assert!(says.iter().all(|it| it[2] > 60.0), "{wide}: nothing of its words is left: {says:?}");
            // Nothing in a row lies on something else there.
            for row in s.all(".row-hops .work-head") {
                let ids: Vec<_> = [".hop-names", ".hop-line", ".hop-many", ".hop-when", ".hop-at", ".hop-all"]
                    .iter()
                    .flat_map(|what| s.window.ui.query_all_in(row, what).unwrap())
                    .collect();
                let parts: Vec<_> =
                    ids.into_iter().map(|it| s.window.ui.rect(it).raw()).filter(|it| it.w > 0.5).collect();
                let apart = parts.windows(2).all(|it| it[0].x + it[0].w <= it[1].x + 0.6);
                assert!(apart, "{wide}: {parts:?}");
            }
            s.press_with(s.all(".row-hops .work-line")[1], PointerButton::Primary);
            s.run(400.0);
            let (every, one) = (of(&mut s, ".hop-there"), of(&mut s, ".hop-one"));
            assert!(
                (every[0][0] + 10.0 - one[0][0]).abs() < 0.6 && every[0][2] < 160.0,
                "{wide}: {every:?} under {one:?}"
            );
            s.press_with(s.all(".row-hops .work-line")[1], PointerButton::Primary);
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
        let (way, many) = (ends(&mut s, ".job-one > .hop-all > *"), ends(&mut s, ".row-hops .hop-at"));
        assert!(!way.is_empty() && !many.is_empty(), "{wide}: {}", s.text());
        assert!((way[way.len() - 1] - many[0]).abs() < 0.6, "{wide}: {way:?} and {many:?}");
    }
}

/// When it is the very first thing in a talk, the buttons in the corner do not lie on its hour.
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
            (s.rect(s.all(".row-hops .hop-at")[0]), s.rect(s.one(".pane.on .head-floats > .pane-head")));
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
    assert_eq!((s.all(".hops .hop-line").len(), s.each(".row-fold .told-wrong")), (6, vec!["2 failed".to_owned()]));
    assert!(s.each(".hop-line")[4].starts_with("It went wrong"), "{:?}", s.each(".hop-line"));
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

/// So long is a turn in which one waits for the word of another session.
fn long_turn(other: ThingId) -> Vec<Body> {
    let mut all = vec![words("I start."), from(other, SAYS[0])];
    for n in 0..120 {
        all.push(call(Tool::Read, &format!("src/part{n}.rs"), "30 lines"));
        if n % 10 == 5 {
            all.push(words(&format!("Part {n} is read, and I go on with the next one.")));
        }
    }
    all
}

/// One more of these comes into the talk, as the engine tells it.
fn comes(s: &mut Screen, n: u64, body: Body) {
    let (thing, rev) = (thing(s), 9_000 + n);
    let item = Item { id: ItemId::new(), thing, n, rev, at: crate::nova::now(), run: None, stands: None, body };
    let down = Down::Items { thing, rev, items: vec![item], older: None, anew: false };
    s.window.nova.act(|d| d.hear(nova_desk::HERE, down));
}

/// Who waits at the end of a talk sees what comes from another session, as they see their own words. It changed a line far up,
/// and nobody saw it.
#[test]
fn what_comes_from_another_session_is_in_sight_at_once() {
    for of_agent in [true, false] {
        let (mut s, _, other) = three();
        let all = long_turn(other);
        let n = all.len() as u64 + 1;
        puts(&mut s, all, 60);
        s.run(1_500.0);
        s.wheel(".talk-scroll", 1_000_000.0);
        s.run(600.0);
        comes(
            &mut s,
            n,
            if of_agent { from(other, "The newest word of it") } else { from_me("The newest word of it") },
        );
        s.run(500.0);
        let page = s.one(".talk-scroll");
        let page = s.rect(page);
        let all = s.all(if of_agent { ".hop-says" } else { ".row-mine" });
        let last = all.into_iter().rfind(|it| s.window.ui.text_content(*it).contains("The newest word of it")).unwrap();
        let [_, y, _, h] = s.rect(last);
        assert!(y > page[1] && y + h < page[1] + page[3], "of an agent {of_agent}: {y} in {page:?}");
    }
}

const REPORT: &str = "The till is right, and the receipt is not.\n\n## What I found\n\n- It rounds twice\n- The export has the same fault\n\n```ts\nround(total)\n```\n\nI changed nothing.";

/// A press on its line shows all of a message where it stands, drawn like an answer, and another one shuts it. The way to the
/// other session stands under it.
#[test]
fn a_message_opens_in_its_place_and_shuts_again() {
    let (mut s, _, other) = three();
    let here = thing(&s);
    hears_in(&mut s, here, [words("I wait for it."), from(other, REPORT), words("Then I go on.")]);
    let row = s.says(".row-hops");
    assert!(row.contains("Old receipts") && row.contains("The till is right, and the receipt is not."), "{row}");
    assert!(!row.contains("What I found") && !row.contains("1 message"), "{row}");
    let line = s.one(".row-hops .work-line");
    let was = s.rect(line);
    assert_eq!(was[3], 28.0);
    s.press_with(line, PointerButton::Primary);
    s.run(400.0);
    assert_eq!((thing(&s), s.rect(s.one(".row-hops .work-line"))), (here, was), "one stays, and so does its line");
    let says = s.says(".row-hops");
    for once in ["The till is right, and the receipt is not.", "Old receipts"] {
        assert_eq!(says.matches(once).count(), 1, "{once}: {says}");
    }
    let parts =
        [".md h2, .md .titled", ".md li", "pre"].map(|it| s.all(&format!(".row-hops .gave .answer {it}")).len());
    assert!(parts[0] == 1 && parts[1] == 2 && parts[2] >= 1, "{parts:?}: {}", s.says(".row-hops"));
    s.press(".row-hops .work-line");
    s.run(600.0);
    assert!(s.all(".row-hops .gave").is_empty(), "{}", s.says(".row-hops"));
    s.press(".row-hops .work-line");
    s.run(400.0);
    s.press(".hop-there");
    s.run(300.0);
    assert_eq!(thing(&s), other);
}

/// Several that came one behind the other: the line says the newest, and who opens it finds that one first. One that comes while they
/// read there goes under the others, and no line moves.
#[test]
fn who_opens_several_finds_the_newest_first_and_reads_on_when_one_more_comes() {
    let (mut s, _, other) = three();
    let here = thing(&s);
    let all = ["The first.", "The second.", "The third."].map(|it| from(other, it));
    hears_in(&mut s, here, [words("I wait.")].into_iter().chain(all));
    let row = s.says(".row-hops");
    assert!(row.contains("The third.") && row.contains("3 messages") && !row.contains("The first."), "{row}");
    s.press(".row-hops .work-line");
    s.run(600.0);
    let each = |s: &Screen| s.each(".hop-one .answer");
    assert_eq!(each(&s), ["The third.", "The second.", "The first."]);
    let first = s.all(".hop-one")[0];
    let was = s.rect(first);
    comes(&mut s, 5, from(other, "The fourth."));
    s.run(600.0);
    assert_eq!(each(&s), ["The third.", "The second.", "The first.", "The fourth."]);
    assert_eq!((s.all(".hop-one")[0], s.rect(first)), (first, was), "what one reads stays");
    assert!(s.says(".row-hops .work-line").contains("4 messages"));
    for _ in 0..2 {
        s.press(".row-hops .work-line");
        s.run(600.0);
    }
    assert_eq!(each(&s), ["The fourth.", "The third.", "The second.", "The first."]);
}

/// No way to a session that is not there for the one who looks: it was deleted, or its computer does not answer. It comes back with
/// that computer.
#[test]
fn what_cannot_be_opened_has_no_button_for_it() {
    let mut s = Screen::new();
    s.say("say Good");
    s.until("an answer", |s| s.says(".answer").contains("Good") && !s.window.nova.desk.paper(thing(s)).works);
    let (here, now) = (thing(&s), crate::nova::now());
    let space = nova_model::Workspace::new(nova_model::WorkspaceId::new(), "Shop".into(), None, now);
    let far = nova_model::Thing::new(
        ThingId::new(),
        space.id,
        nova_model::Kind::Thread { pick: None },
        "Old receipts".into(),
        now,
    );
    let other = far.id;
    const ROAD: &str = "ssh:desktop";
    let comes = |s: &mut Screen, nova: ThingId| {
        let rows = vec![nova_model::Row::Workspace(space.clone()), nova_model::Row::Thing(far.clone())];
        let host = nova_model::Host {
            id: nova_model::HostId(uuid::Uuid::from_u128(7)),
            name: "Desktop".into(),
            system: "windows".into(),
            laptop: false,
            made: None,
            version: "1".into(),
        };
        s.window.nova.act(|d| {
            d.link(ROAD);
            let start = nova_model::StartId::new();
            d.hear(ROAD, Down::Welcome { protocol: nova_model::PROTOCOL, host, start, nova });
            d.hear(ROAD, Down::Rows { rev: 1, rows, anew: true });
        });
        s.run(300.0);
    };
    comes(&mut s, ThingId::new());
    hears_in(&mut s, here, [words("I wait."), from(other, "Those of June."), from(ThingId::new(), "Those of May.")]);
    for n in 0..s.all(".row-hops .work-line").len() {
        let line = s.all(".row-hops .work-line")[n];
        s.press_with(line, PointerButton::Primary);
        s.run(600.0);
    }
    let ways = |s: &Screen| s.all(".hop-there").len();
    assert_eq!(
        (s.all(".hop-one").len(), ways(&s)),
        (2, 1),
        "one leads to the far one, and none to the deleted one: {}",
        s.says(".row-hops")
    );
    s.window.nova.act(|d| d.hear(ROAD, Down::Bye { words: nova_model::AWAY.into() }));
    s.run(300.0);
    assert!(s.says(".row-hops").contains("Those of June."), "it is still open");
    assert_eq!(ways(&s), 0, "{}", s.says(".row-hops"));
    // The same session in the room of somebody else: who is a guest there reads the message, and goes nowhere.
    comes(&mut s, ThingId(uuid::Uuid::nil()));
    s.window.nova.act(|d| d.go(nova_desk::View::Thing(other)));
    s.run(300.0);
    assert!(s.window.nova.desk.is_guest(other));
    let item = |n, body| Item { id: ItemId::new(), thing: other, n, rev: 9, at: 0, run: None, stands: None, body };
    let items = vec![item(1, words("I wait.")), item(2, from(here, "Those of July."))];
    let down = Down::Items { thing: other, rev: 9, items, older: Some(false), anew: true };
    s.window.nova.act(|d| d.hear(ROAD, down));
    s.run(300.0);
    s.press(".row-hops .work-line");
    s.run(600.0);
    assert_eq!((s.all(".hop-one").len(), ways(&s)), (1, 0), "{}", s.says(".row-hops"));
}

/// What was sent says to whom and how it stands, and what comes back stands under it, in one line until one opens it.
#[test]
fn what_was_sent_has_its_answer_under_it() {
    let (mut s, _, other) = three();
    let (here, id) = (thing(&s), ItemId::new());
    let asks = |waits| {
        let mut it = step(What::Asked, other, "Old receipts", "Which receipts are a cent short?");
        if let Body::Did(did) = &mut it {
            did.said = Some(Sending { id, line: "Which receipts are a cent short?".into(), waits });
        }
        it
    };
    hears_in(&mut s, here, [words("I ask."), asks(true), words("Meanwhile I read.")]);
    let row = s.says(".row-hops");
    assert!(row.contains("To Old receipts") && row.contains("Which receipts are a cent short?"), "{row}");
    assert!(row.contains("No answer yet"), "{row}");
    assert!(s.all(".hop-back").is_empty());
    let mut back = from(here, "ab12 \"Old receipts\" is done. It says:\n\nThose of June.\n\nAll twelve of them.");
    if let Body::Said(said) = &mut back {
        let (last, why, line) = (None, Some(Why::Done), "Those of June.".into());
        said.answers = vec![nova_model::Answered { to: id, from: other, last, why, line }];
    }
    hears_in(&mut s, here, [words("I ask."), asks(false), words("Meanwhile I read."), back]);
    assert_eq!(s.all(".row-hops").len(), 1, "no second row: {}", s.text());
    let (sent, came) = (s.one(".row-hops .work-head"), s.one(".row-hops .hop-back"));
    let (sent, place) = (s.rect(sent), s.rect(came));
    assert!(place[1] >= sent[1] + sent[3] - 0.6, "{place:?} under {sent:?}");
    let says = s.window.ui.text_content(came);
    assert!(says.contains("Those of June.") && !says.contains("All twelve"), "{says}");
    assert!(!s.says(".row-hops").contains("No answer yet"));
    s.press_with(came, PointerButton::Primary);
    s.run(400.0);
    assert!(s.says(".row-hops .gave").contains("All twelve of them."), "{}", s.says(".row-hops"));
    assert!(s.all(".hop-back").is_empty(), "it is not said twice");
}

/// `NOVA_PICTURES=<folder>`: one that came, shut and open, one that was sent, and the same with its answer.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_a_message_that_came_and_of_one_that_was_sent() {
    let mut s = crate::six::with("codex");
    let mut other = thing(&s);
    for (agent, name) in [("codex", "Old receipts"), ("claude", "Receipt one cent off")] {
        s.window.nova.act(|d| d.begin_with(0, agent));
        s.press("#new-tab");
        s.say("say Good");
        s.until("an answer", |s| s.says(".answer").contains("Good") && !s.window.nova.desk.paper(thing(s)).works);
        let it = thing(&s);
        s.window.nova.act(|d| d.rename(it, name));
        if agent == "codex" {
            other = it;
        }
    }
    let (here, id) = (thing(&s), ItemId::new());
    let reads = |n: usize| call(Tool::Read, ["src/receipt.ts", "src/till.ts", "src/tax.ts"][n], "80 lines");
    let mine = from_me("The total on the receipt is one cent less than at the till. Can you find out why?");
    let asks = |waits| {
        let mut it = step(What::Asked, other, "Old receipts", "Which receipts are a cent short?");
        if let Body::Did(did) = &mut it {
            did.said = Some(Sending { id, line: "Which receipts are a cent short?".into(), waits });
        }
        it
    };
    let mut back = from(
        here,
        "ab12 \"Old receipts\" is done. It says:\n\nThose of June.\n\nAll twelve of them, and only where two things have a discount.",
    );
    if let Body::Said(said) = &mut back {
        let (last, why, line) = (None, Some(Why::Done), "Those of June.".into());
        said.answers = vec![nova_model::Answered { to: id, from: other, last, why, line }];
    }
    let begins = |more: Vec<Body>| {
        [vec![mine.clone(), words("I look where the two totals part."), reads(0), reads(1)], more].concat()
    };
    let goes_on = words("I round once at the end now, and run the tests.");
    let came = begins(vec![words("I wait for what the others know."), from(other, REPORT), goes_on.clone(), reads(2)]);
    let sent = begins(vec![words("I ask who made the old ones."), asks(true), reads(2)]);
    let answered = begins(vec![words("I ask who made the old ones."), asks(false), reads(2), back, goes_on]);
    s.window.nova.act(|d| _ = d.set("frame", "black"));
    for (n, (name, all)) in
        [("came", came.clone()), ("open", came), ("sent", sent), ("answered", answered)].into_iter().enumerate()
    {
        puts(&mut s, all, 60 + n as u64);
        for wide in [1440.0, 480.0] {
            s.window.ui.set_viewport(wide, 900.0, 2.0);
            s.run(1_500.0);
            if name == "open" {
                s.press(".row-hops .work-line");
                s.run(600.0);
            }
            s.over_nothing();
            s.run(300.0);
            s.still(&format!("message-{name}-{wide}"));
            if name == "open" {
                s.press(".row-hops .work-line");
                s.run(600.0);
            }
        }
    }
}

/// Two others answer each other as fast as they can, and one looks at a third. Their rows at the left stand where they stood, and say
/// at the end that there is something new. How often their second line changes meanwhile is a matter of the list (#756).
#[test]
fn two_that_answer_each_other_quickly_leave_the_list_as_it_stands() {
    let (mut s, helper, other) = three();
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.window.nova.act(|d| d.show_lines(nova_desk::Lines::Two));
    s.run(600.0);
    let [a, b] = [helper, other].map(|it| nova_model::tools::short(it.0));
    const NAMES: [&str; 2] = ["Soundings voice", "Old receipts"];
    let of = |s: &mut Screen, name| s.rect(crate::calm_tests::row(s, name));
    let say = serde_json::json!({"to": a, "words": format!("echo {b} {a}")});
    s.say(&format!("tool say {say}"));
    s.until("they begin", |s| s.window.nova.desk.thing(other).is_some_and(|it| it.busy()));
    // Until the ten rounds that they may have are long over.
    let (stood, begun) = (NAMES.map(|it| of(&mut s, it)), std::time::Instant::now());
    while begun.elapsed().as_secs_f64() < 3.0 {
        std::thread::sleep(std::time::Duration::from_millis(16));
        s.run(16.0);
        assert_eq!(NAMES.map(|it| of(&mut s, it)), stood, "moved after {:?}", begun.elapsed());
    }
    for name in NAMES {
        let row = crate::calm_tests::row(&s, name);
        let (says, class) = (|it: &str| s.window.ui.has_class(row, it), ["read", "busy"]);
        assert_eq!(class.map(says), [false, false], "{name} rests, and has something new");
    }
}

/// Over the box stands what this session does, and never what another one is called (204).
#[test]
fn over_the_box_stands_no_name_of_another_session() {
    let (mut s, helper, other) = three();
    let mut all = vec![words("I begin.")];
    for n in 0..4 {
        all.push(from([helper, other][n % 2], SAYS[n]));
        all.push(step(What::Asked, [helper, other][n % 2], ["Soundings voice", "Old receipts"][n % 2], SAYS[n + 1]));
        puts(&mut s, all.clone(), 60 + n as u64);
        s.run(1_200.0);
        let over = s.says(".talk-does");
        assert!(!["Soundings", "receipts"].iter().any(|it| over.contains(it)), "{over}");
    }
}

fn from_me(text: &str) -> Body {
    let Body::Said(said) = from(ThingId::new(), text) else { unreachable!() };
    Body::Said(Said { by: Who::Me, ..said })
}
