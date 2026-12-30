//! The stream of work: what stands in the talk while an agent does something, what came of each step, and the end.

use nova_model::{Body, Call, CallState, Changes, Down, Ended, Item, ItemId, Mark, Row, RunId, Tool, Why, Work};
use stencil_ui::NodeId;
use stencil_ui::css::Property;

use super::tests::thing;
use crate::tests::Screen;

/// A talk whose engine rests, so that only what is said here comes. Its agent is at work.
struct Told {
    s: Screen,
    n: u64,
    rev: u64,
    run: Option<RunId>,
}

fn words(text: &str) -> Body {
    Body::Words { text: text.into(), done: true }
}

fn call(tool: Tool, target: &str, state: CallState, result: &str) -> Call {
    let took = (state != CallState::Running).then_some(1_200);
    Call { tool, target: target.into(), state, result: result.into(), took, ..Call::default() }
}

fn runs(target: &str) -> Call {
    call(Tool::Run, target, CallState::Running, "")
}

fn ran(target: &str, result: &str) -> Call {
    call(Tool::Run, target, CallState::Done, result)
}

fn read(file: &str) -> Call {
    call(Tool::Read, file, CallState::Done, "9 lines")
}

impl Told {
    fn new() -> Self {
        let mut s = Screen::new();
        s.window.ui.set_viewport(860.0, 900.0, 1.0);
        s.say("say Good");
        s.until("it rests", |s| s.says(".answer").contains("Good") && !s.window.nova.desk.paper(thing(s)).works);
        // Its engine said the last of it with this one.
        let rev = s.window.nova.desk.thing(thing(&s)).unwrap().rev + 1_000;
        let mut it = Self { s, n: 0, rev, run: Some(RunId::new()) };
        it.works(true);
        it.puts(words("I look."), 0);
        it
    }

    fn works(&mut self, works: bool) {
        let mut row = self.s.window.nova.desk.thing(thing(&self.s)).unwrap().clone();
        row.mark = if works { Mark::Working { work: Work::Run } } else { Mark::Seen };
        self.rev += 1;
        row.rev = self.rev;
        let down = Down::Rows { rev: self.rev, rows: vec![Row::Thing(row)], anew: false };
        self.s.window.nova.act(|d| d.hear(nova_desk::HERE, down));
    }

    fn hears(&mut self, id: ItemId, n: u64, body: Body, ago: i64) {
        let (thing, at) = (thing(&self.s), crate::nova::now() - ago);
        self.rev += 1;
        let item = Item { id, thing, n, rev: self.rev, at, run: self.run, stands: None, body };
        let anew = n == 1;
        let down = Down::Items { thing, rev: item.rev, items: vec![item], older: anew.then_some(false), anew };
        self.s.window.nova.act(|d| d.hear(nova_desk::HERE, down));
    }

    fn says(&mut self, id: ItemId, n: u64, body: Body, ago: i64) {
        self.hears(id, n, body, ago);
        self.s.run(600.0);
    }

    /// Something comes that began so long ago.
    fn puts(&mut self, body: Body, ago: i64) -> (ItemId, u64) {
        self.n += 1;
        let (id, n) = (ItemId::new(), self.n);
        self.says(id, n, body, ago);
        (id, n)
    }

    fn does(&mut self, call: Call) -> (ItemId, u64) {
        self.puts(Body::Call(call), 0)
    }

    fn steps(&self) -> Vec<NodeId> {
        self.s.all(".told-now:not(.bye)")
    }

    fn step(&self, says: &str) -> NodeId {
        let all = self.steps().into_iter();
        let mut all = all.filter(|it| self.s.window.ui.text_content(*it).contains(says));
        all.next().unwrap_or_else(|| panic!("no {says}: {}", self.s.text()))
    }

    fn part(&self, step: NodeId, what: &str) -> String {
        let all = self.s.window.ui.query_all_in(step, what).unwrap();
        all.iter().map(|it| self.s.window.ui.text_content(*it)).collect::<Vec<_>>().join(" ")
    }
}

/// "46 passed" and "5 lines" stood nowhere while the turn went on.
#[test]
fn what_came_of_a_step_stands_at_its_end_as_soon_as_it_is_there() {
    let mut t = Told::new();
    t.does(call(Tool::Search, "roundCents", CallState::Done, "3 matches"));
    t.does(read("src/till.ts"));
    let changes = Some(Changes { files: 1, added: 14, removed: 9 });
    t.does(Call { changes, ..call(Tool::Write, "src/receipt.ts", CallState::Done, "") });
    let (id, n) = t.does(runs("npm test"));
    let of = |t: &Told, says: &str| t.part(t.step(says), ".told-figure");
    assert_eq!(of(&t, "roundCents"), "3 matches");
    assert_eq!(of(&t, "till.ts"), "", "what was read says nothing more");
    assert_eq!(of(&t, "receipt.ts"), "+14\u{2212}9");
    assert_eq!(t.part(t.step("Running the tests"), ".told-result"), "", "nothing came of it yet");
    t.says(id, n, Body::Call(ran("npm test", "46 passed")), 0);
    let step = t.step("Ran the tests");
    assert_eq!(t.part(step, ".told-figure"), "46 passed");
    let right = |t: &mut Told, says: &str| {
        let step = t.step(says);
        let figure = t.s.window.ui.query_all_in(step, ".told-figure > *").unwrap().pop().unwrap();
        let it = t.s.rect(figure);
        it[0] + it[2]
    };
    assert!((right(&mut t, "Ran the tests") - right(&mut t, "receipt.ts")).abs() < 0.6, "they end at one edge");
}

/// What failed is red until the same goes well.
#[test]
fn a_step_that_failed_is_red_at_its_end_until_the_same_goes_well() {
    let mut t = Told::new();
    t.does(read("src/till.ts"));
    // The next one begins once this one is over.
    t.puts(Body::Call(call(Tool::Run, "npm test", CallState::Failed, "2 failed")), 3_000);
    let step = t.step("Ran the tests");
    assert_eq!(t.part(step, ".told-figure"), "2 failed");
    let red = |t: &Told, it: &str| t.s.window.ui.node(t.s.one(it)).style().computed.color(Property::Color);
    assert_ne!(red(&t, ".told-wrong"), red(&t, ".told-now.newest .told-what"));
    t.does(ran("npm test", "48 passed"));
    assert!(t.s.all(".told-wrong").is_empty(), "{}", t.s.text());
    assert_eq!(t.part(t.step("Ran the tests"), ".told-figure > .told-result"), "48 passed");
}

/// How long one runs is said from its first half second on, and what is quick says no time.
#[test]
fn a_step_that_runs_says_how_long_it_does() {
    let mut t = Told::new();
    t.puts(Body::Call(runs("npm test")), 5_000);
    let says = t.part(t.step("Running the tests"), ".clock");
    assert!(says == "5 s" || says == "6 s", "{says:?}");
    t.n += 1;
    let (id, n) = (ItemId::new(), t.n);
    let (thing, at) = (thing(&t.s), crate::nova::now());
    let body = Body::Call(runs("npm run build"));
    t.rev += 1;
    let item = Item { id, thing, n, rev: t.rev, at, run: t.run, stands: None, body };
    let down = Down::Items { thing, rev: item.rev, items: vec![item], older: None, anew: false };
    t.s.window.nova.act(|d| d.hear(nova_desk::HERE, down));
    t.s.run(30.0);
    let quick = t.s.window.ui.query_all_in(t.step("Building it"), ".clock").unwrap();
    let seen = |s: &Screen, it: NodeId| s.window.ui.node(it).style().computed.number(Property::Opacity).unwrap_or(1.0);
    assert!(quick.iter().all(|it| seen(&t.s, *it) < 0.05), "it only just began");
}

/// "What a step puts out while it runs is much of what one sees": the last three lines stand under one that runs longer than
/// 0.3 s, and go shortly after it went well. What failed keeps them until the same goes well.
#[test]
fn what_a_step_prints_stands_under_it_while_it_runs_and_stays_when_it_failed() {
    let mut t = Told::new();
    t.does(read("src/till.ts"));
    let prints = |lines: usize| (1..=lines).map(|n| format!("ok {n}\n\n")).collect::<String>();
    let says = |t: &Told| t.s.each(".told-says pre");
    let (id, n) = t.puts(Body::Call(Call { out: prints(5), ..runs("npm test") }), 0);
    assert_eq!(says(&t), ["ok 3", "ok 4", "ok 5"]);
    let step = t.step("Running the tests");
    assert_eq!(t.s.window.ui.query_all_in(step, ".told-says").unwrap().len(), 1, "under its own line");
    t.says(id, n, Body::Call(Call { out: prints(7), ..runs("npm test") }), 600);
    t.s.run(1_000.0);
    assert_eq!(says(&t), ["ok 5", "ok 6", "ok 7"], "it goes on with the clock");
    t.says(
        id,
        n,
        Body::Call(Call { out: prints(8), ..call(Tool::Run, "npm test", CallState::Failed, "1 failed") }),
        3_000,
    );
    t.s.run(2_000.0);
    assert_eq!(says(&t), ["ok 6", "ok 7", "ok 8"], "what failed keeps them");
    t.does(Call { out: prints(3), ..ran("npm test", "8 passed") });
    t.s.run(1_000.0);
    assert!(says(&t).is_empty(), "the same went well: {:?}", says(&t));
}

/// One that is over at once would only flicker.
#[test]
fn a_quick_step_shows_nothing_of_what_it_printed() {
    let mut t = Told::new();
    let (id, n) = (ItemId::new(), t.n + 1);
    t.n += 1;
    let out = "one\ntwo\n".to_owned();
    t.hears(id, n, Body::Call(Call { out: out.clone(), ..runs("npm test") }), 0);
    let mut most = 0;
    for tenth in 0..12 {
        if tenth == 2 {
            t.hears(id, n, Body::Call(Call { out: out.clone(), ..ran("npm test", "2 passed") }), 200);
        }
        t.s.run(100.0);
        most = most.max(t.s.all(".told-says").len());
    }
    assert_eq!(most, 0);
}

/// One that somebody opened goes on under them, at its end as in a terminal. Who went up in it stays where they read.
#[test]
fn what_an_opened_step_prints_goes_on_at_its_end_until_somebody_goes_up_in_it() {
    let mut t = Told::new();
    let prints =
        |lines: usize| Body::Call(Call { out: (1..=lines).map(|n| format!("ok {n}\n")).collect(), ..runs("npm test") });
    let (id, n) = t.puts(prints(60), 0);
    let step = t.step("Running the tests");
    let button = t.s.window.ui.query_all_in(step, "button").unwrap()[0];
    t.s.press_with(button, stencil_ui::PointerButton::Primary);
    t.s.run(1_200.0);
    let out = |t: &Told| t.s.one(".told-out pre");
    let stands = |t: &Told| (t.s.window.ui.node(out(t)).scroll.y, t.s.window.ui.max_scroll(out(t)).y);
    let (at, most) = stands(&t);
    assert!(most > 500.0 && (at - most).abs() < 1.0, "it opens at its end: {at} of {most}");
    t.says(id, n, prints(80), 5_000);
    t.s.run(1_200.0);
    let (at, now) = stands(&t);
    assert!(now > most + 100.0 && (at - now).abs() < 1.0, "it goes on: {at} of {now}");
    assert!(t.s.window.ui.text_content(out(&t)).ends_with("ok 80"));
    let node = out(&t);
    t.s.window.ui.set_scroll(node, 0.0, 200.0);
    t.s.run(100.0);
    t.says(id, n, prints(120), 5_000);
    t.s.run(1_200.0);
    assert_eq!(stands(&t).0, 200.0, "who reads further up stays there");
}

/// "A change shows the lines it changes, three at most and then how many more", long enough to read them and no longer.
#[test]
fn a_change_shows_the_lines_that_it_changes_for_a_moment() {
    let mut t = Told::new();
    let changes = Some(Changes { files: 1, added: 3, removed: 2 });
    let out = "@@ Line 24\n for\n-old one\n-old two\n+new one\n+new two\n+new three\n".to_owned();
    let (id, n) = (ItemId::new(), t.n + 1);
    t.n += 1;
    t.hears(id, n, Body::Call(Call { changes, out, ..call(Tool::Write, "src/till.ts", CallState::Done, "") }), 0);
    t.s.run(200.0);
    assert_eq!(
        (t.s.each(".told-says pre"), t.s.says(".told-says p")),
        (["old one", "old two", "new one"].map(String::from).to_vec(), "2 more lines".into(),)
    );
    assert_eq!((t.s.all(".told-says .told-less").len(), t.s.all(".told-says .told-more").len()), (2, 1));
    t.s.run(1_000.0);
    assert!(t.s.all(".told-says").is_empty());
}

/// "No step opens while it runs."
#[test]
fn a_step_opens_while_it_runs_and_stays_open_whatever_comes() {
    let mut t = Told::new();
    t.does(read("src/till.ts"));
    let (id, n) = t.does(Call { out: "one 1 passed\n".into(), ..runs("npm test") });
    let open = |t: &Told| t.s.each(".told-live .told-came");
    assert!(open(&t).is_empty());
    let line = t.s.window.ui.query_all_in(t.step("Running the tests"), "button").unwrap()[0];
    t.s.press_with(line, stencil_ui::PointerButton::Primary);
    t.s.run(400.0);
    let says = open(&t).join("");
    assert!(says.contains("npm test") && says.contains("one 1 passed"), "the command and what it printed: {says:?}");
    t.says(id, n, Body::Call(Call { out: "one 1 passed\ntwo 1 passed\n".into(), ..runs("npm test") }), 0);
    // It comes with the clock beside it, once a second.
    t.s.run(1_000.0);
    assert!(open(&t).join("").contains("two 1 passed"), "it goes on under it: {:?}", open(&t));
    t.says(
        id,
        n,
        Body::Call(Call { out: "one 1 passed\ntwo 1 passed\nall\n".into(), ..ran("npm test", "2 passed") }),
        0,
    );
    assert!(open(&t).join("").contains("all"), "{:?}", open(&t));
    for n in 0..9 {
        t.does(read(&format!("src/part-{n}.ts")));
    }
    assert!(open(&t).join("").contains("two 1 passed"), "nine more came: {}", t.s.text());
    t.puts(words("They pass."), 0);
    assert!(open(&t).join("").contains("two 1 passed"), "it spoke: {}", t.s.text());
}

/// "An empty place of 84 points stands under the first step until there are three."
#[test]
fn no_place_waits_for_steps_that_have_not_come() {
    let mut t = Told::new();
    for n in 1..=3 {
        t.does(read(&format!("src/part-{n}.ts")));
        t.s.run(600.0);
        let high = t.s.rect(t.s.one(".told-live"))[3];
        assert!((high - 28.0 * n as f32).abs() < 0.6, "{n} steps are {high} high");
    }
}

/// Of a turn with many steps the newest stand there, and one line has all before them.
#[test]
fn the_newest_five_steps_stand_there_and_one_line_has_the_rest() {
    let mut t = Told::new();
    for n in 1..=9 {
        t.does(read(&format!("src/part-{n}.ts")));
    }
    t.s.run(600.0);
    assert_eq!((t.steps().len(), t.s.says(".told-quiet")), (5, "Read 4 files".into()), "{}", t.s.text());
}

/// "At work" stood over the box, and not what it did.
#[test]
fn the_row_over_the_box_says_what_it_does_in_the_words_of_the_step() {
    let mut t = Told::new();
    let row = |t: &Told| t.s.says(".talk-says");
    let (id, n) = t.does(runs("npm test"));
    assert_eq!(row(&t), "Running the tests");
    t.says(id, n, Body::Call(ran("npm test", "46 passed")), 0);
    assert_eq!(row(&t), "Running the tests", "between two steps it keeps the last words");
    t.does(call(Tool::Read, "src/till.ts", CallState::Running, ""));
    assert_eq!(row(&t), "Reading till.ts");
    t.puts(Body::Thought { text: "Hm.".into(), took: None }, 0);
    assert_eq!(row(&t), "Thinking");
    t.puts(Body::Words { text: "They".into(), done: false }, 0);
    assert_eq!(row(&t), "Writing the answer");
}

/// The end is beyond doubt: what became of the turn, how long it took and a sign of its own, under its last words, however
/// it ended.
#[test]
fn how_a_turn_ended_stands_under_it_with_a_sign() {
    let mut signs = vec![];
    for (why, says) in [
        (Why::Done, "Done in 2 min 10 s"),
        (Why::Stopped, "Stopped after 2 min 10 s"),
        (Why::Failed("The model did not answer.".into()), "Failed after 2 min 10 s"),
    ] {
        let mut t = Told::new();
        t.does(ran("npm test", "46 passed"));
        t.puts(words("They pass."), 0);
        t.works(false);
        t.puts(Body::Ended(Ended { why, took: 130_000, ..Ended::default() }), 0);
        t.s.run(600.0);
        assert_eq!(t.s.says(".told-end"), says, "{}", t.s.text());
        assert_eq!(t.s.text().matches("2 min 10 s").count(), 1, "it is said once: {}", t.s.text());
        let end = t.s.one(".told-end");
        assert_eq!(t.s.window.ui.query_all_in(end, ".ico").unwrap().len(), 1);
        assert!(
            t.s.window.ui.node(t.s.one(".told")).style().computed.number(Property::Opacity).unwrap_or(1.0) > 0.9,
            "one sees it"
        );
        signs.extend([".end-done", ".end-stopped", ".end-failed"].into_iter().filter(|it| !t.s.all(it).is_empty()));
    }
    signs.dedup();
    assert_eq!(signs.len(), 3, "each has a sign of its own: {signs:?}");
}
