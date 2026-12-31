//! Chapters, and one line for what repeats (LEAD, 30 December, 23:01, #730): "what the agent says before it begins with something is
//! the head of a chapter", "what repeats is bunched", and "what failed, what asks and what waits is never bunched away".

use nova_model::{Body, Call, CallState, Changes, Tool};
use stencil_platform::PointerButton;
use stencil_ui::NodeId;
use stencil_ui::css::Property;

use super::stream_tests::{Told, call, ran, read, runs, words};

impl Told {
    fn high(&mut self, node: NodeId) -> f32 {
        self.s.window.ui.rect_now(node).raw().y
    }

    fn lines(&self) -> Vec<String> {
        self.s.each(".told-what")
    }

    fn write(&mut self, file: &str, added: u32, removed: u32) {
        let changes = Some(Changes { files: 1, added, removed });
        self.does(Call { changes, ..call(Tool::Write, file, CallState::Done, "") });
    }
}

/// "Head has the Comb while at work and a tick when over, at its right edge what came of it. Steps stand under the head, in by the
/// width of its sign. One press on a head folds that chapter, one more opens it."
#[test]
fn what_it_says_first_is_the_head_of_its_steps() {
    let mut t = Told::new();
    assert!(t.s.all(".told-chapter").is_empty(), "words with nothing under them are words");
    t.does(call(Tool::Search, "round(", CallState::Done, "3 matches"));
    let (id, n) = t.does(runs("npm test"));
    let head = t.s.one(".told-chapter");
    assert_eq!(t.part(head, ".told-name"), "I look.");
    assert_eq!((t.s.all(".told-sign .glyph").len(), t.s.all(".told-over").len()), (1, 0), "it is at work");
    let step = t.step("Running the tests");
    let icon = |t: &Told, it| t.s.window.ui.query_all_in(it, ".ico").unwrap()[0];
    let (name, icon) = (t.s.one(".told-name"), icon(&t, step));
    let (name, icon) = (t.s.rect(name)[0], t.s.rect(icon)[0]);
    assert!((name - icon).abs() < 0.6, "in by the width of its sign: {name} {icon}");
    t.says(id, n, Body::Call(ran("npm test", "46 passed")), 0);
    assert_eq!(t.s.all(".told-sign .glyph").len(), 1, "it goes on with it until it says something new");
    assert_eq!(t.part(head, ".told-figure"), "46 passed");
    // What stands over it does not move for the press.
    let y = t.high(head);
    t.s.press(".told-chapter .told-name");
    t.s.run(600.0);
    assert!(t.steps().is_empty(), "{}", t.s.text());
    assert_eq!(t.part(t.s.one(".told-chapter"), ".told-figure"), "46 passed");
    assert!((t.high(head) - y).abs() < 0.6);
    t.s.press(".told-chapter .told-name");
    t.s.run(600.0);
    // The line that counts, and the one under it (99, #743).
    assert_eq!((t.steps().len(), t.s.all(".told-quiet").len()), (1, 1));
    t.puts(words("Now the receipt."), 0);
    t.write("src/receipt.ts", 14, 9);
    assert_eq!(t.s.each(".told-name"), ["I look.", "Now the receipt."]);
    assert_eq!((t.s.all(".told-sign .glyph").len(), t.s.all(".told-over").len()), (1, 1), "the first one is over");
    let last = t.s.all(".told-chapter")[1];
    assert_eq!(t.part(last, ".told-figure"), "+14\u{2212}9");
}

/// "From the third on Read pay.rs, order.rs and 3 more. One press opens a bunch: each step with its line, its time and its output."
#[test]
fn forty_files_read_are_one_line_that_opens_into_each_of_them() {
    let mut t = Told::new();
    for n in 0..40 {
        t.does(Call { out: format!("what is in {n}"), ..read(&format!("src/part-{n}.ts")) });
        assert_eq!(t.steps().len(), 1, "{}", t.s.text());
    }
    assert_eq!(
        (t.lines(), t.s.each(".told-quiet")),
        (vec!["Read part-39.ts".to_owned()], vec!["Read 39 files".into()])
    );
    t.does(runs("npm test"));
    t.opens();
    assert_eq!(t.lines(), ["Read part-0.ts, part-1.ts and 38 more", "Running the tests"]);
    assert_eq!(t.part(t.s.one(".told-chapter"), ".told-figure"), "40 files read");
    let line = t.s.one(".told-does");
    let y = t.high(line);
    t.s.press(".told-does");
    t.s.run(600.0);
    assert!((t.high(line) - y).abs() < 0.6, "the line that was pressed stays under the pointer");
    let step = t.step("Read part-3.ts");
    assert_eq!(t.part(step, ".told-took"), "", "no clock for less than two seconds (99, #743)");
    let does = t.s.window.ui.query_all_in(step, ".told-does").unwrap()[0];
    t.s.press_with(does, PointerButton::Primary);
    t.s.run(600.0);
    let step = t.step("Read part-3.ts");
    assert_eq!(t.part(step, ".told-out"), "what is in 3");
    assert_eq!(t.s.each(".told-out").len(), 1, "of that one and no other");
}

/// "What failed and nobody put right is folded too, with its red sign and 1 failed in the line" (99, #743). Until then it stood for
/// itself, open and red.
#[test]
fn of_forty_mixed_steps_the_one_that_failed_is_always_said() {
    let mut t = Told::new();
    for n in 0..40 {
        match n % 4 {
            _ if n == 20 => {
                let out = "expected 10.00, got 9.99\n".into();
                t.puts(Body::Call(Call { out, ..call(Tool::Run, "npm test", CallState::Failed, "2 failed") }), 3_000);
            }
            0 => t.write(&format!("src/part-{n}.ts"), 2, 1),
            1 => _ = t.does(ran(&format!("make {n}"), "")),
            2 => _ = t.does(read(&format!("src/part-{n}.ts"))),
            _ => _ = t.does(read(&format!("src/more-{n}.ts"))),
        }
        if n >= 20 {
            // Only what is in sight is built.
            let desk = &t.s.window.nova.desk;
            let all = desk.talk(super::tests::thing(&t.s));
            let red = all.filter_map(|it| if let nova_desk::Is::Live { it, .. } = it.is { Some(it) } else { None });
            let red: Vec<_> = red.filter(|it| it.broken).map(|it| (it.did.clone(), it.many, it.last.len())).collect();
            // It has its own line until the next one is there, and after that the line over it says it (99, #743).
            let all = desk.talk(super::tests::thing(&t.s));
            let line = all.filter_map(|it| match it.is {
                nova_desk::Is::Quiet { wrong: true, figure, .. } => Some(figure.to_owned()),
                _ => None,
            });
            let (line, stands) = (line.collect::<Vec<_>>(), red.iter().map(|it| &*it.0).collect::<Vec<_>>());
            assert!(
                stands == ["Ran the tests"] && line.is_empty() || stands.is_empty() && line == ["1 failed"],
                "after step {n}: {red:?} {line:?}"
            );
        }
    }
}

/// "Row above changes its words, all under it comes up by one line, in one movement of 250 ms; nothing flies over anything." What it
/// said comes up with it, and what stands over it stays.
#[test]
fn a_step_that_is_over_goes_into_the_line_above_in_one_movement() {
    for less in [false, true] {
        let mut t = Told::new();
        t.s.window.rate.screen = 120.0;
        t.s.window.ui.set_reduced_motion(less);
        t.does(read("src/till.ts"));
        t.puts(Body::Call(Call { out: "ok 1\n".into(), ..ran("npm test", "1 passed") }), 9_000);
        let (id, n) = t.puts(Body::Call(Call { out: "ok 2\nok 3\n".into(), ..runs("npm test") }), 3_000);
        t.puts(Body::Call(runs("npm run build")), 2_000);
        let (above, goes, under) = (t.step("till.ts"), t.step("Ran the tests"), t.step("Building it"));
        let place = |t: &Told| t.s.all(".told-says").into_iter().next();
        assert_eq!(t.s.each(".told-says pre"), ["ok 2", "ok 3"], "{}", t.s.text());
        let says = place(&t).unwrap();
        let was = [above, goes, under, says].map(|it| t.high(it));
        t.hears(id, n, Body::Call(Call { out: "ok 2\nok 3\n".into(), ..ran("npm test", "3 passed") }), 3_000);
        let mut way = vec![];
        for picture in 0..48 {
            t.s.moment();
            let says = place(&t).unwrap_or_else(|| panic!("{picture}: what it said is gone: {}", t.s.text()));
            let now = [above, goes, under, says].map(|it| t.high(it));
            assert!((now[0] - was[0]).abs() < 0.6 && (now[1] - was[1]).abs() < 0.6, "{picture}: {was:?} {now:?}");
            let [line, place] = [goes, says].map(|it| t.s.window.ui.rect_now(it).raw());
            assert!(place.y >= line.y + 29.0, "{picture}: what it said lies over its line");
            assert!(now[2] + 0.6 >= place.y + place.h, "{picture}: the next step lies over what this one said");
            way.push((now[2], now[3]));
        }
        assert_eq!(t.lines(), ["Read till.ts", "Ran the tests, 2 times", "Building it"]);
        let last = way[way.len() - 1];
        assert!((last.0 - was[2] + 30.0).abs() < 0.6 && (last.1 - was[3] + 30.0).abs() < 0.6, "{was:?} {way:?}");
        let most =
            way.windows(2).map(|it| (it[1].0 - it[0].0).abs().max((it[1].1 - it[0].1).abs())).fold(0.0, f32::max);
        if less {
            assert!(most < 0.6, "with less movement it is there at once: {way:?}");
        } else {
            assert!((way[0].0 - was[2]).abs() < 8.0 && most < 8.0, "in one movement: {was:?} {way:?}");
            assert!(way.windows(2).all(|it| it[1].0 <= it[0].0 + 0.1), "and never back: {way:?}");
        }
    }
}

/// "In the row over the box quiet numbers count along while it works: files read, files changed with + and -, commands, tests
/// passed; only what is more than none, only what happened in this turn." However narrow the window is, none lies on another.
#[test]
fn what_came_of_the_turn_counts_along_over_the_box() {
    let mut t = Told::new();
    let came = |t: &Told| t.s.each(".talk-came > span");
    assert!(came(&t).is_empty(), "nothing yet");
    t.does(read("src/till.ts"));
    assert_eq!(came(&t), ["1read"]);
    t.does(read("src/tax.ts"));
    t.write("src/till.ts", 14, 9);
    t.write("src/till.ts", 5, 1);
    t.does(ran("npm test", "46 passed"));
    let all = ["2read", "1changed", "+19 \u{2212}10", "1command", "46passed"];
    assert_eq!(came(&t), all);
    t.puts(words("The whole shop has to agree with it, and so do the letters."), 0);
    t.does(runs("npm test"));
    for wide in [1440.0, 860.0, 620.0, 480.0, 400.0] {
        t.s.window.ui.set_viewport(wide, 860.0, 1.0);
        t.s.run(600.0);
        let line = t.s.one(".talk-now");
        let line = t.s.rect(line);
        let parts = t.s.all(".talk-now .talk-since, .talk-now .talk-says, .talk-came > span").into_iter();
        let mut at: Vec<_> = parts.map(|it| t.s.rect(it)).filter(|it| it[2] > 0.5).collect();
        at.sort_by(|a, b| a[0].total_cmp(&b[0]));
        assert!(at.windows(2).all(|two| two[0][0] + two[0][2] <= two[1][0] + 0.6), "{wide}: {at:?}");
        assert!(at[1][2] > 90.0, "{wide}: what it is at has its words: {at:?}");
        assert!(at.iter().all(|it| it[0] + it[2] <= line[0] + line[2] + 0.6), "{wide}: {at:?} in {line:?}");
    }
}

/// What came of a chapter ends where that of its steps does, in every width.
#[test]
fn a_head_ends_where_its_steps_end() {
    let mut t = Told::new();
    t.does(ran("npm test", "46 passed"));
    for wide in [1440.0, 620.0, 480.0] {
        t.s.window.ui.set_viewport(wide, 860.0, 1.0);
        t.s.run(600.0);
        let ends = [".told-chapter .told-figure", ".told-does .told-figure"].map(|it| {
            let it = t.s.one(it);
            let it = t.s.rect(it);
            it[0] + it[2]
        });
        assert!((ends[0] - ends[1]).abs() < 0.6, "{wide}: {ends:?}");
    }
}

/// "Under a step it is 42 points to the next head, under a thought 47. The same before every head" (LEAD, 31 December, #730).
#[test]
fn before_every_head_is_the_same_distance() {
    let mut t = Told::new();
    let steps = |t: &mut Told| {
        t.does(read("src/till.ts"));
        t.does(ran("npm test", "46 passed"));
    };
    steps(&mut t);
    t.puts(words("Under a step."), 0);
    steps(&mut t);
    t.puts(Body::Thought { text: "Both of them round.".into(), took: Some(2_000) }, 0);
    t.puts(words("Under a thought."), 0);
    steps(&mut t);
    t.does(ran("node scripts/list.mjs --all", ""));
    t.puts(words("Under a command."), 0);
    steps(&mut t);
    t.s.run(600.0);
    super::tests::opens_parts(&mut t.s);
    t.s.run(600.0);
    // From the middle of the line above it to the middle of its own: letters of another size have another box.
    let mut lines: Vec<(f32, bool)> = vec![];
    for (what, head) in [(".told-does .told-what", false), (".told-thinks", false), (".told-chapter .told-name", true)]
    {
        for node in t.s.all(what) {
            let it = t.s.window.ui.rect_now(node).raw();
            lines.push((it.y + it.h / 2.0, head));
        }
    }
    lines.sort_by(|a, b| a.0.total_cmp(&b.0));
    let far: Vec<_> = lines.windows(2).filter(|it| it[1].1).map(|it| it[1].0 - it[0].0).collect();
    assert_eq!(far.len(), 3, "{}", t.s.text());
    assert!(far.iter().all(|it| (it - far[0]).abs() < 0.6), "before each head: {far:?}");
}

/// "A command without words of its own shows itself, in the letters of code and on one line that fades at its end" (LEAD, 31
/// December, #730).
#[test]
fn a_command_without_words_stands_in_the_letters_of_code() {
    let mut t = Told::new();
    let long = format!("npx prettier --check {}", "src/prices/receipts ".repeat(12).trim_end());
    let (id, n) = t.does(runs(&long));
    let mono = |t: &Told, what: &str| {
        let node = t.s.all(what).pop().unwrap_or_else(|| panic!("no {what}: {}", t.s.text()));
        let family = t.s.window.ui.node(node).style().computed.get(Property::FontFamily).clone();
        format!("{family:?}").contains("Mono")
    };
    assert!(t.s.says(".told-what").starts_with("npx prettier --check"), "{}", t.s.text());
    assert!(mono(&t, ".told-what"), "while it runs");
    let high = |t: &mut Told| t.s.rect(t.s.one(".told-does"))[3];
    assert_eq!(high(&mut t), 30.0, "one line");
    t.says(id, n, Body::Call(ran(&long, "")), 0);
    assert!(mono(&t, ".told-what .told-command"), "and when it is over");
    assert_eq!(high(&mut t), 30.0);
    let (what, line) = (t.s.rect(t.s.one(".told-what")), t.s.rect(t.s.one(".told-does")));
    assert!(what[0] + what[2] <= line[0] + line[2] + 0.5, "{what:?} in {line:?}");
    t.does(ran("npm test", "46 passed"));
    assert!(!mono(&t, ".told-what"), "what is known by name has its words");
}

/// "The clock over the box jumps to 0 s. The time of the turn goes on until its end" (LEAD, 31 December, #730): whatever this line
/// says, for how long that goes on stands in its own row.
#[test]
fn the_time_over_the_box_is_that_of_the_turn_whatever_it_says() {
    let mut t = Told::new();
    // The turn began so long ago.
    t.says(nova_model::ItemId::new(), 1, words("I look."), 65_000);
    let stands = |t: &mut Told, says: &str| {
        t.s.run(300.0);
        let line = t.s.says(".talk-says");
        assert!(line.contains(says), "{line}, and not {says}");
        assert!(t.s.says(".talk-now").contains("1 min"), "{says}: {}", t.s.says(".talk-now"));
    };
    let (id, n) = t.puts(Body::Thought { text: "Both of them round.".into(), took: None }, 0);
    stands(&mut t, "Thinking");
    t.says(id, n, Body::Thought { text: "Both of them round.".into(), took: Some(2_000) }, 0);
    let both = [t.does(runs("npm test")), t.does(runs("npm run build"))];
    stands(&mut t, "Running 2 commands");
    for ((id, n), of) in both.into_iter().zip(["npm test", "npm run build"]) {
        t.says(id, n, Body::Call(ran(of, "")), 0);
    }
    let (id, n) = t.does(call(Tool::Agent, "Who else rounds", CallState::Running, ""));
    stands(&mut t, "Waits for Who else rounds");
    t.says(id, n, Body::Call(call(Tool::Agent, "Who else rounds", CallState::Done, "")), 0);
    t.puts(Body::Words { text: "It is".into(), done: false }, 0);
    stands(&mut t, "Writing the answer");
}

/// Beside each other: one that runs, a long one, one with a key in it, one that ran twice and a bunch. `NOVA_PICTURES=<folder>`.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_commands() {
    for look in ["night", "dusk", "black", "ultra"] {
        let mut t = Told::new();
        t.s.window.nova.act(|d| _ = d.set("frame", look));
        t.does(ran("npx prettier --check src/prices", ""));
        t.does(ran("npx prettier --check src/prices", "2 files"));
        t.puts(words("I ask the shop."), 0);
        let keys = "curl -H \"Authorization: Bearer abc\" \"https://shop.example/orders?from=2026-12-01&to=2026-12-31&with=receipts\"";
        t.does(ran(keys, "200"));
        t.puts(words("Now all of them."), 0);
        for part in ["till", "prices", "letters", "receipts", "baskets", "export"] {
            t.does(ran(&format!("node scripts/check.mjs src/{part} --all --with-names --in-order"), ""));
        }
        t.puts(words("And once more by hand."), 0);
        t.does(call(Tool::Run, "python3 tools/import.py orders.csv", CallState::Failed, "exit 2"));
        let lines = [
            "^2\u{2713}^0 src/till.test.ts ^8(12 tests) 34 ms",
            "^1\u{276f}^0 src/receipt.test.ts ^8(9 tests ^0| ^11 failed^8) 51 ms",
            "^1  \u{d7} ends as the till does",
            "^5 stdout^0 | ^6src/letters.test.ts",
            "^3 slow^0 src/orders.test.ts ^4http://localhost:3000",
        ]
        .map(|it| it.replace('^', "\u{1b}"));
        let bare = lines.each_ref().map(|it| nova_model::inks(it).iter().map(|it| it.1).collect::<String>());
        let inked = lines.into();
        let long = runs("node scripts/letters.mjs --all --with-names --to every-customer --since 2026-01-01 --dry-run");
        t.does(Call { out: bare.join("\n"), inked, ..long });
        t.s.shots(&format!("commands-{look}"), &[(480.0, 900.0), (860.0, 900.0), (1440.0, 900.0)], 700.0);
    }
}
