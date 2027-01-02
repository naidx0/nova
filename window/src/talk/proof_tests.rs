//! At the end of work on code stands what proves it, and one press opens each part of it in place.

use nova_desk::View;
use nova_model::{Body, Call, CallState, Changes, Down, Ended, Item, ItemId, RunId, Said, Sent, ThingId, Tool, Who};
use stencil_ui::{Key, Modifiers};

use super::tests::{talk, thing};
use crate::tests::Screen;

#[derive(Clone, Copy, PartialEq)]
pub enum Last {
    Passed,
    Failed,
    Before,
    Never,
}

/// A turn on code as an agent does it: the tests fail, it measures, changes three files, measures again, and the tests pass.
/// The `last` run of the tests comes before one more change, or says something else, or never.
pub fn hears_work(s: &mut Screen, of: ThingId, last: Last) {
    let rev = s.window.nova.desk.thing(of).unwrap().rev + 10;
    let run = Some(RunId::new());
    let ran = |target: &str, result: &str, out: &str, took| {
        let state = if result.contains("failed") { CallState::Failed } else { CallState::Done };
        let (target, result, out) = (target.into(), result.into(), out.into());
        Body::Call(Call { tool: Tool::Run, target, result, out, state, took: Some(took), ..Call::default() })
    };
    let wrote = |target: &str, out: &str, added, removed| {
        let changes = Some(Changes { files: 1, added, removed });
        let (target, out, took) = (target.into(), out.into(), Some(40));
        Body::Call(Call { tool: Tool::Write, target, out, changes, took, state: CallState::Done, ..Call::default() })
    };
    let bad = "✕ a basket of three breads adds up like the till (4 ms)\n✕ a whole week adds up like the till (9 ms)\n\nTests: 2 failed, 46 passed, 48 total";
    let good = "Tests: 48 passed, 48 total";
    let bench = |week, memory| format!("Print a week: {week} ms\nMemory: {memory} MB\n");
    let said = Said {
        by: Who::Me,
        text: "Can you let both round in one place, and look that it gets no slower?".into(),
        files: vec![],
        pick: None,
        sent: Sent::Taken,
        answers: vec![],
        left_out: false,
        chosen: vec![],
    };
    let receipt = "@@ +12\n export function total(lines: Line[]) {\n-  return lines.map(l => round(l.price * l.count)).reduce(add);\n+  const cents = lines.reduce((sum, it) => sum + it.price * it.count, 0);\n+  return roundCents(cents);\n }";
    let money = "+export const roundCents = (it: number) => Math.round(it * 100) / 100;\n+\n+export function cents(it: number) {\n+  return Math.round(it * 100);\n+}\n+";
    let mut all = vec![
        Body::Said(said),
        Body::Words { text: "I run the tests and measure once before I change something.".into(), done: true },
        ran("npm test", "2 failed, 46 passed", bad, 3_400),
        ran("npm run bench", "2 lines", &bench(612, 48), 5_100),
        wrote("src/money.ts", money, 6, 0),
        wrote("src/receipt.ts", receipt, 4, 3),
        ran("npm run bench", "2 lines", &bench(214, 46), 4_200),
    ];
    let test = wrote("test/receipt.test.ts", "@@ +40\n+  expect(total(week)).toBe(till(week));\n+", 2, 0);
    // Numbers count only from after the last change, and tests only when nothing but looking came after them.
    let measured = ran("npm run bench", "2 lines", &bench(214, 46), 4_200);
    match last {
        Last::Passed => all.extend([test, measured.clone(), ran("npm test", "48 passed", good, 3_200)]),
        Last::Failed => all.extend([test, ran("npm test", "2 failed, 46 passed", bad, 3_200)]),
        Last::Before => all.extend([ran("npm test", "48 passed", good, 3_200), test]),
        Last::Never => {
            all.retain(|it| !matches!(it, Body::Call(call) if call.target == "npm test"));
            all.push(test);
        }
    }
    if !matches!(last, Last::Never | Last::Passed) {
        all.push(measured);
    }
    let answer = "The receipt and the till round in one place now. Both call `roundCents`, and nobody else does.";
    all.push(Body::Words { text: answer.into(), done: true });
    all.push(Body::Ended(Ended { took: 27_000, ..Ended::default() }));
    let now = crate::nova::now();
    let items = all.into_iter().zip(1..).map(|(body, n)| {
        // Each begins when the one before it is over.
        let at = now - 90_000 + n as i64 * 6_000;
        Item { id: ItemId::new(), thing: of, n, rev, at, run, stands: None, body }
    });
    let mut items = items.collect::<Vec<_>>();
    // As the engine does it at the end of a turn.
    items.reverse();
    nova_model::proof::fill(&mut items);
    items.reverse();
    s.window
        .nova
        .act(|d| d.hear(nova_desk::HERE, Down::Items { thing: of, rev, items, older: Some(false), anew: true }));
    s.run(500.0);
}

fn worked(last: Last) -> Screen {
    let mut s = talk("say Good");
    s.until("it rests", |s| s.says(".answer").contains("Good") && !s.window.nova.desk.paper(thing(s)).works);
    let of = thing(&s);
    hears_work(&mut s, of, last);
    s
}

fn attr(s: &Screen, of: &str, name: &str) -> String {
    s.window.ui.attr(s.one(of), name).and_then(|it| it.text().map(|it| it.into_owned())).unwrap_or_default()
}

/// "Three things at most, each with one press that opens it in place", at the left edge of the answer, with Copy and the time at
/// the right one, and nothing of it a second time.
#[test]
fn at_the_end_of_work_on_code_stands_what_proves_it() {
    let mut s = worked(Last::Passed);
    s.over_nothing();
    s.run(400.0);
    assert_eq!(s.each(".proof-one"), ["48 tests passed", "612 to 214 ms", "+12\u{2212}3in 3 files"]);
    assert!(s.all(".changed").is_empty() && s.all(".told-tests").is_empty() && s.all(".ended-how").is_empty());
    let [first, answer] = [".proof-three", ".answer .md p"].map(|it| s.rect(*s.all(it).last().unwrap()));
    assert!((first[0] - answer[0]).abs() < 0.5, "{first:?} begins where {answer:?} does");
    let [copy, line] = [".told.beside .told-copy", ".proof-line"].map(|it| s.rect(s.one(it)));
    assert!(copy[1] >= line[1] && copy[1] + copy[3] <= line[1] + line[3], "Copy stands in the same line");
    let ago = s.rect(s.one(".told.beside .told-ago"));
    assert!((ago[0] + ago[2] - line[0] - line[2]).abs() < 0.5, "{ago:?} ends where {line:?} does");
    // How long it took and who did it are for who points at it: all of it stands where there is room, and where there is little
    // each of them stands whole or not at all.
    let took = s.one(".told.beside .told-took");
    let seen =
        |s: &Screen| s.window.ui.node(took).style().computed.number(stencil_ui::css::Property::Opacity).unwrap_or(1.0);
    assert_eq!(seen(&s), 0.0);
    s.over(s.one(".proof-line"));
    s.run(400.0);
    let [it, told] = [took, s.one(".told.beside")].map(|it| s.rect(it));
    assert!(
        seen(&s) == 1.0 && it[1] < told[1] + told[3] && s.window.ui.text_content(took) == "27 s",
        "{it:?} in {told:?}"
    );
    // What each of them is, for who does not see it.
    assert_eq!(
        attr(&s, ".proof-numbers", "aria-label"),
        "Measured. Print a week: 612 ms before, 214 ms after. Memory: 48 MB before, 46 MB after"
    );
    assert_eq!(attr(&s, ".proof-lines", "aria-label"), "12 lines added, 3 lines removed in 3 files");
    assert!(s.all(".proof-one").iter().all(|it| s.window.ui.attr(*it, "aria-expanded").is_some()));
}

#[test]
fn one_press_opens_each_of_the_three_in_place_and_one_more_closes_it() {
    let mut s = worked(Last::Passed);
    s.press(".proof-tests");
    s.run(400.0);
    assert_eq!(s.says(".proof-ran"), "npm test3.2 s");
    let mended = [
        "a basket of three breads adds up like the tillfailed before",
        "a whole week adds up like the tillfailed before",
    ];
    assert_eq!(s.each(".proof-test"), mended);
    assert_eq!(s.says(".proof-rest"), "46 more, all passed before too");
    assert_eq!(attr(&s, ".proof-tests", "aria-expanded"), "true");
    // One is open at a time.
    s.press(".proof-numbers");
    s.run(400.0);
    assert!(s.all(".proof-test").is_empty());
    assert_eq!(s.each(".proof-bar"), ["Before612 ms", "After214 ms", "Before48 MB", "After46 MB"]);
    let bars: Vec<_> = s.all(".proof-room i").into_iter().map(|it| s.rect(it)).collect();
    assert!(bars.iter().all(|it| it[0] == bars[0][0]), "all begin at zero: {bars:?}");
    let part = |n: usize| bars[n + 1][2] / bars[n][2];
    assert!((part(0) - 214.0 / 612.0).abs() < 0.01 && (part(2) - 46.0 / 48.0).abs() < 0.01, "{bars:?}");
    s.press(".proof-lines");
    s.run(400.0);
    assert_eq!(s.each(".proof-file"), ["receipt.ts+4\u{2212}3", "money.ts+6", "receipt.test.ts+2"]);
    assert!(s.says(".proof-code").starts_with("- return lines.map(") && s.all(".proof-code").len() == 3);
    s.press(".proof-lines");
    s.run(400.0);
    assert!(s.all(".proof-box").is_empty());
    assert_eq!(attr(&s, ".proof-lines", "aria-expanded"), "false");
}

/// At the end of a talk the box stands right under it. What one opens there comes up over it, as a whole where there is room.
#[test]
fn what_opens_at_the_end_of_a_talk_is_not_under_the_box() {
    for (wide, high) in [(1440.0, 900.0), (480.0, 800.0)] {
        let mut s = worked(Last::Passed);
        s.window.ui.set_viewport(wide, high, 1.0);
        s.run(400.0);
        for it in [".proof-tests", ".proof-numbers", ".proof-lines"] {
            s.press(it);
            s.run(600.0);
            let [open, line, paper] = [".proof-box", ".proof-line", ".box"].map(|it| s.rect(s.one(it)));
            let whole = open[1] + open[3] <= paper[1];
            assert!(whole || line[1] < 100.0, "{it} at {wide}: {open:?} under {paper:?}, its line at {line:?}");
        }
    }
}

/// "Opens as other parts of a talk unroll, by key too": and with a key it is there at once.
#[test]
fn a_key_opens_each_of_the_three_at_once() {
    let mut s = worked(Last::Passed);
    for (it, inside) in
        [(".proof-tests", ".proof-test"), (".proof-numbers", ".proof-bar"), (".proof-lines", ".proof-file")]
    {
        let node = s.one(it);
        s.window.ui.focus(node);
        s.key(Key::Enter, Modifiers::default());
        s.frame();
        s.frame();
        let (inside, all) = (s.rect(s.all(inside)[0]), s.rect(s.one(".proof")));
        assert!(inside[3] > 0.0 && inside[1] + inside[3] <= all[1] + all[3], "{it}: {inside:?} in {all:?}");
    }
}

#[test]
fn a_press_on_a_file_opens_the_page_of_changes() {
    let mut s = worked(Last::Passed);
    let of = thing(&s);
    s.to_changes("money.ts");
    s.run(200.0);
    assert_eq!(s.window.nova.desk.front(), View::Changes(of));
}

/// "What failed and was not put right stands first and red", and what says less than one would think is grey.
#[test]
fn what_is_not_right_is_said_first_and_what_nobody_knows_is_grey() {
    for (last, says, classes) in [
        (Last::Failed, "2 tests failed", ["wrong", "proof-tests"]),
        (Last::Before, "Changed since the tests ran", ["quiet", "proof-tests"]),
        (Last::Never, "No tests ran", ["quiet", "proof-never"]),
    ] {
        let mut s = worked(last);
        let first = s.all(".proof-one")[0];
        assert_eq!(s.window.ui.text_content(first), says);
        assert!(classes.iter().all(|it| s.window.ui.has_class(first, it)), "{says}");
        assert_eq!(
            (s.window.ui.node(first).tag() == Some(stencil_ui::Tag::Button)),
            last != Last::Never,
            "a button that opens nothing is none"
        );
        if last == Last::Failed {
            s.press(".proof-tests");
            s.run(400.0);
            assert_eq!(s.all(".proof-test .proof-bad").len(), 2);
            assert_eq!(s.says(".proof-rest"), "46 passed");
        }
    }
}

/// "At 480 the line breaks between two things and never inside one."
#[test]
fn in_a_narrow_window_the_line_breaks_between_two_things() {
    let mut s = worked(Last::Passed);
    s.window.ui.set_viewport(480.0, 900.0, 1.0);
    s.run(400.0);
    let line = s.rect(s.one(".proof-line"));
    let all: Vec<_> = s.all(".proof-one").into_iter().map(|it| s.rect(it)).collect();
    assert!(all.iter().all(|it| it[3] == 28.0 && it[0] + it[2] <= line[0] + line[2]), "{all:?} in {line:?}");
    assert!(all[2][1] > all[0][1], "there is no room for three beside each other: {all:?}");
    let ago = s.rect(s.one(".told.beside .told-ago"));
    assert!(ago[0] + ago[2] <= line[0] + line[2] + 0.5 && ago[1] < all[2][1], "{ago:?}");
}

/// A letter is no work on code: its line stays as it is.
#[test]
fn a_turn_that_wrote_no_code_keeps_its_quiet_line() {
    let mut s = talk("edit letter.md Dear all\nsay Done.");
    s.until("its line", |s| !s.all(".changed").is_empty());
    s.run(300.0);
    assert!(s.all(".proof").is_empty() && s.all(".told.beside").is_empty());
}
