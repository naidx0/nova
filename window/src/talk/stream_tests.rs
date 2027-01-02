//! The stream of work: what stands in the talk while an agent does something, what came of each step, and the end.

use nova_model::{Body, Call, CallState, Changes, Down, Ended, Item, ItemId, Mark, Row, RunId, Tool, Why, Work};
use stencil_ui::NodeId;
use stencil_ui::css::Property;
use stencil_ui::{Key, Modifiers};

use super::tests::thing;
use crate::tests::Screen;

/// A talk whose engine rests, so that only what is said here comes. Its agent is at work.
pub(super) struct Told {
    pub(super) s: Screen,
    pub(super) n: u64,
    pub(super) rev: u64,
    pub(super) run: Option<RunId>,
}

pub(super) fn words(text: &str) -> Body {
    Body::Words { text: text.into(), done: true }
}

pub(super) fn call(tool: Tool, target: &str, state: CallState, result: &str) -> Call {
    let took = (state != CallState::Running).then_some(1_200);
    Call { tool, target: target.into(), state, result: result.into(), took, ..Call::default() }
}

pub(super) fn runs(target: &str) -> Call {
    call(Tool::Run, target, CallState::Running, "")
}

pub(super) fn ran(target: &str, result: &str) -> Call {
    call(Tool::Run, target, CallState::Done, result)
}

pub(super) fn read(file: &str) -> Call {
    call(Tool::Read, file, CallState::Done, "9 lines")
}

impl Told {
    pub(super) fn new() -> Self {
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

    pub(super) fn works(&mut self, works: bool) {
        let mut row = self.s.window.nova.desk.thing(thing(&self.s)).unwrap().clone();
        row.mark = if works { Mark::Working { work: Work::Run } } else { Mark::Seen };
        self.rev += 1;
        row.rev = self.rev;
        let down = Down::Rows { rev: self.rev, rows: vec![Row::Thing(row)], anew: false };
        self.s.window.nova.act(|d| d.hear(nova_desk::HERE, down));
    }

    pub(super) fn hears(&mut self, id: ItemId, n: u64, body: Body, ago: i64) {
        let (thing, at) = (thing(&self.s), crate::nova::now() - ago);
        self.rev += 1;
        let item = Item { id, thing, n, rev: self.rev, at, run: self.run, stands: None, body };
        let anew = n == 1;
        let down = Down::Items { thing, rev: item.rev, items: vec![item], older: anew.then_some(false), anew };
        self.s.window.nova.act(|d| d.hear(nova_desk::HERE, down));
    }

    pub(super) fn says(&mut self, id: ItemId, n: u64, body: Body, ago: i64) {
        self.hears(id, n, body, ago);
        self.s.run(600.0);
        // Each step stands a second before it makes way for the next, so the clock at the wall goes on with what comes.
        crate::nova::WALL.set(Some(crate::nova::now() + 1_000));
    }

    /// Something comes that began so long ago.
    pub(super) fn puts(&mut self, body: Body, ago: i64) -> (ItemId, u64) {
        self.n += 1;
        let (id, n) = (ItemId::new(), self.n);
        self.says(id, n, body, ago);
        (id, n)
    }

    pub(super) fn does(&mut self, call: Call) -> (ItemId, u64) {
        self.puts(Body::Call(call), 0)
    }

    /// Opens the line that counts what is done, and all of it stands there with a line for each (99, #743).
    pub(super) fn opens(&mut self) {
        self.s.press(".told-quiet[aria-expanded=false]");
        self.s.run(600.0);
    }

    pub(super) fn steps(&self) -> Vec<NodeId> {
        self.s.all(".told-now")
    }

    pub(super) fn step(&self, says: &str) -> NodeId {
        let all = self.steps().into_iter();
        let mut all = all.filter(|it| self.s.window.ui.text_content(*it).contains(says));
        all.next().unwrap_or_else(|| panic!("no {says}: {}", self.s.text()))
    }

    pub(super) fn part(&self, step: NodeId, what: &str) -> String {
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
    t.opens();
    let of = |t: &Told, says: &str| t.part(t.step(says), ".told-figure");
    assert_eq!(of(&t, "roundCents"), "", "nor what was found (#755, number 182)");
    assert_eq!(of(&t, "till.ts"), "", "what was read says nothing more");
    assert_eq!(of(&t, "receipt.ts"), "+14\u{2212}9");
    assert_eq!(t.part(t.step("Run tests"), ".told-result"), "", "nothing came of it yet");
    t.says(id, n, Body::Call(ran("npm test", "46 passed")), 0);
    let step = t.step("Run tests");
    assert_eq!(t.part(step, ".told-figure"), "46 passed");
    let right = |t: &mut Told, says: &str| {
        let step = t.step(says);
        let figure = t.s.window.ui.query_all_in(step, ".told-figure > *").unwrap().pop().unwrap();
        let it = t.s.rect(figure);
        it[0] + it[2]
    };
    assert!((right(&mut t, "Run tests") - right(&mut t, "receipt.ts")).abs() < 0.6, "they end at one edge");
}

/// "What failed is red in its line for good" (#730). What it said is there until the same goes well.
#[test]
fn a_step_that_failed_is_red_at_its_end_for_good() {
    let mut t = Told::new();
    t.does(read("src/till.ts"));
    // The next one begins once this one is over.
    let failed = Call { out: "two fail".into(), ..call(Tool::Run, "npm test", CallState::Failed, "2 failed") };
    t.puts(Body::Call(failed), 3_000);
    let step = t.step("Run tests");
    assert_eq!(t.part(step, ".told-figure"), "2 failed");
    let red = |t: &Told, it: &str| t.s.window.ui.node(t.s.one(it)).style().computed.color(Property::Color);
    assert_ne!(
        red(&t, ".told-now .told-wrong"),
        t.s.window.ui.node(t.s.all(".told-what")[0]).style().computed.color(Property::Color)
    );
    assert_eq!(red(&t, ".told-cross .ico"), red(&t, ".told-cross"), "and so is the sign before it");
    t.does(read("src/till.ts"));
    t.puts(words("I look why."), 0);
    // It is one of the last three, so it stands there with its reason (#755, number 182).
    assert_eq!(
        (t.s.each(".told-now .told-wrong"), t.s.each(".told-says pre")),
        (vec!["2 failed".to_owned()], vec!["two fail".to_owned()]),
        "{}",
        t.s.text()
    );
    t.does(ran("npm test", "48 passed"));
    assert_eq!(
        (t.s.all(".told-now .told-wrong").len(), t.s.all(".told-chapter.wrong").len()),
        (0, 0),
        "{}",
        t.s.text()
    );
    let last = t.steps().pop().unwrap();
    assert_eq!(t.part(last, ".told-figure > .told-result"), "48 passed");
}

/// How long it goes on is said once, over the box, and that is the time of the turn. A clock in the step itself changed what one reads
/// with every second (#755, number 182). Until 0.0.14 it stood there from the first half second on.
#[test]
fn how_long_it_goes_on_stands_over_the_box_and_in_no_step() {
    let mut t = Told::new();
    t.says(ItemId::new(), 1, words("I look."), 65_000);
    t.puts(Body::Call(runs("npm test")), 5_000);
    for says in ["Run tests", "Build the project"] {
        let step = t.step(says);
        assert_eq!(t.s.window.ui.text_content(step), says);
        assert!(t.s.says(".talk-now").contains("1 min"), "{}", t.s.says(".talk-now"));
        t.puts(Body::Call(runs("npm run build")), 0);
    }
}

/// "A command that runs on shows one line of its output under it, the newest, in place, not five" (#755, number 182), from two seconds on,
/// and each of them for a second. When it prints nothing more the last one stays, and nothing blinks. What failed shows why for as
/// long as its line stands there.
#[test]
fn what_a_step_prints_stands_under_it_while_it_runs_and_stays_when_it_failed() {
    let mut t = Told::new();
    t.does(read("src/till.ts"));
    let prints = |lines: usize| (1..=lines).map(|n| format!("ok {n}\n\n")).collect::<String>();
    let says = |t: &Told| t.s.each(".told-says pre");
    let (id, n) = t.puts(Body::Call(Call { out: prints(5), ..runs("npm test") }), 0);
    // "A step opens its card only when it runs longer than about a second" (99, #743).
    assert_eq!(says(&t), [""; 0], "not after 600 ms");
    t.s.run(1_600.0);
    assert_eq!(says(&t), ["ok 5"]);
    let step = t.step("Run tests");
    assert_eq!(t.s.window.ui.query_all_in(step, ".told-says").unwrap().len(), 1, "under its own line");
    t.says(id, n, Body::Call(Call { out: prints(7), ..runs("npm test") }), 600);
    t.s.run(2_000.0);
    assert_eq!(says(&t), ["ok 7"], "it goes on with the clock");
    let stood = t.s.rect(t.s.one(".told-says"));
    for picture in 0..40 {
        t.s.run(100.0);
        let line = t.s.one(".told-says");
        let seen = t.s.window.ui.node(line).style().computed.number(Property::Opacity).unwrap_or(1.0);
        assert!(says(&t) == ["ok 7"] && t.s.rect(line) == stood && seen == 1.0, "it is silent, picture {picture}");
    }
    t.says(
        id,
        n,
        Body::Call(Call { out: prints(8), ..call(Tool::Run, "npm test", CallState::Failed, "1 failed") }),
        3_000,
    );
    t.s.run(2_000.0);
    assert_eq!(says(&t), ["ok 5", "ok 6", "ok 7", "ok 8"], "what failed keeps them");
    assert!(t.s.copies_all().contains("Run tests 1 failed\nok 5\nok 6\nok 7\nok 8"), "{}", t.s.copies_all());
    t.does(Call { out: prints(3), ..ran("npm test", "8 passed") });
    t.s.run(1_000.0);
    assert_eq!(says(&t).len(), 4, "why it failed goes with its line");
    let last = t.steps().pop().unwrap();
    assert_eq!((t.part(last, ".told-says"), t.part(last, ".told-figure")), (String::new(), "8 passed".into()));
}

/// Steps that come faster than one can look would only flicker: none of them opens, and one place at the most is open.
/// The clock at the wall goes with the pictures here. By its own a machine with too much to do was slow where these are quick.
#[test]
fn of_quick_steps_none_shows_what_it_said() {
    // One that runs for less than `nova_desk::CARD` passes through its line and shows nothing (99, #743).
    for (long, shown) in [(200.0, vec![]), (600.0, vec![]), (1_400.0, vec![]), (2_600.0, (0..8).collect())] {
        let (mut t, mut seen) = (Told::new(), std::collections::BTreeSet::new());
        let (wall, begun) = (crate::nova::now(), t.s.now);
        let goes = |t: &mut Told| {
            t.s.frame();
            crate::nova::WALL.set(Some(wall + (t.s.now - begun) as i64));
        };
        for step in 0..8 {
            t.n += 1;
            let (id, n, out) = (ItemId::new(), t.n, format!("out of {step}\n"));
            t.hears(id, n, Body::Call(Call { out: out.clone(), ..runs(&format!("make {step}")) }), 0);
            let next = t.s.now + long;
            while t.s.now < next {
                goes(&mut t);
                // One that closes is still there while the next one opens.
                assert!(t.s.all(".told-place > .rolls.opens").len() < 2, "{}", t.s.text());
                seen.extend(t.s.each(".told-says pre"));
            }
            let done = Call { out, took: Some(long as i64), ..ran(&format!("make {step}"), "") };
            t.hears(id, n, Body::Call(done), long as i64);
        }
        (0..40).for_each(|_| goes(&mut t));
        seen.extend(t.s.each(".told-says pre"));
        let shown: Vec<_> = shown.into_iter().map(|step| format!("out of {step}")).collect();
        assert_eq!(seen.into_iter().collect::<Vec<_>>(), shown, "each for {long} ms");
        crate::nova::WALL.set(None);
    }
}

/// "The open place goes on to the next step: it closes under the one before in the same 250 ms in which it opens under the next.
/// The height stays, and the lines above do not move" (#730).
#[test]
fn the_open_place_goes_on_to_the_next_step_and_nothing_above_moves() {
    let mut t = Told::new();
    let out = |of: &str| (1..=5).map(|n| format!("{of} {n}\n")).collect::<String>();
    let build = |call: Call| Body::Call(Call { out: out("first"), ..call });
    let (one, at) = t.puts(build(runs("npm run build")), 3_000);
    assert_eq!(t.s.each(".told-says pre"), ["first 5"]);
    let first = t.step("Build the project");
    let ends = |t: &mut Told, says: &str| {
        let last = t.step(says);
        let it = t.s.rect(last);
        it[1] + it[3]
    };
    let was = ends(&mut t, "Build the project");
    assert!(t.s.window.ui.is_attached(first));
    let (id, n) = (ItemId::new(), t.n + 1);
    t.n += 1;
    let runs = |ago| (Body::Call(Call { out: out("second"), ..runs("npm test") }), ago);
    let (body, ago) = runs(0);
    t.hears(one, at, build(ran("npm run build", "")), 3_000);
    t.hears(id, n, body, ago);
    let page = t.s.one(".dock");
    let page = t.s.rect(page)[1];
    for _ in 0..80 {
        t.s.run(8.0);
        // "The card keeps its height until the next one is there, so the page moves once and not twice" (99, #743).
        let end = ends(&mut t, "Run tests");
        assert!(end <= page + 0.6, "the end went from {was} to {end}, under the box at {page}");
    }
    t.s.run(2_000.0);
    // What the first one said stands for a second after its end, by the clock at the wall, and then this is the only place.
    crate::nova::WALL.set(Some(crate::nova::now() + 2_000));
    t.s.run(600.0);
    assert_eq!(t.s.each(".told-says pre"), ["second 5"]);
    // It is over, and what came of it is said in its line.
    t.says(id, n, Body::Call(Call { out: out("second"), ..ran("npm test", "") }), 3_000);
    t.puts(words("It is built."), 0);
    assert!(t.s.all(".told-says").is_empty(), "{}", t.s.text());
    assert_eq!(
        (t.s.each(".told-what"), t.s.all(".told-quiet").len()),
        (vec!["Build the project".to_owned(), "Run tests".to_owned()], 0),
        "the work stays as it stood"
    );
}

/// One that somebody opened goes on under them, at its end as in a terminal. Who went up in it stays where they read.
#[test]
fn what_an_opened_step_prints_goes_on_at_its_end_until_somebody_goes_up_in_it() {
    let mut t = Told::new();
    let prints =
        |lines: usize| Body::Call(Call { out: (1..=lines).map(|n| format!("ok {n}\n")).collect(), ..runs("npm test") });
    let (id, n) = t.puts(prints(60), 0);
    let step = t.step("Run tests");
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

/// A change says in its line how much it changed, and a search nothing. What they changed and found is there with a press (#755, number
/// 182). Until 0.0.14 five lines of each stood under it, which went before one could read them.
#[test]
fn a_change_and_a_search_show_their_lines_to_who_opens_them() {
    let mut t = Told::new();
    let changes = Some(Changes { files: 1, added: 5, removed: 2 });
    let new = ["one", "two", "three", "four", "five"].map(|it| format!("+new {it}\n")).concat();
    let out = format!("@@ Line 24\n for\n-old one\n-old two\n{new}");
    t.puts(Body::Call(Call { changes, out, ..call(Tool::Write, "src/till.ts", CallState::Done, "") }), 1_500);
    let out = (1..=9).map(|n| format!("src/part-{n}.ts:12: round\n")).collect();
    t.puts(Body::Call(Call { out, ..call(Tool::Search, "round", CallState::Done, "9 matches") }), 2_000);
    t.s.run(2_500.0);
    assert!(t.s.all(".told-says").is_empty(), "{}", t.s.text());
    assert_eq!(["till.ts", "round"].map(|it| t.part(t.step(it), ".told-figure")), ["+5\u{2212}2", ""]);
    for says in ["till.ts", "round"] {
        let line = t.s.window.ui.query_all_in(t.step(says), "button").unwrap()[0];
        t.s.press_with(line, stencil_ui::PointerButton::Primary);
        t.s.run(600.0);
    }
    assert_eq!((t.s.all(".told-came .told-less").len(), t.s.all(".told-came .told-more").len()), (2, 5));
    let hits = t.part(t.step("round"), ".told-out");
    assert!((1..=9).all(|n| hits.contains(&format!("src/part-{n}.ts:12: round"))), "{hits:?}");
}

/// "No step opens while it runs."
#[test]
fn a_step_opens_while_it_runs_and_stays_open_whatever_comes() {
    let mut t = Told::new();
    t.does(read("src/till.ts"));
    let (id, n) = t.does(Call { out: "one 1 passed\n".into(), ..runs("npm test") });
    let open = |t: &Told| t.s.each(".told-now .told-came");
    assert!(open(&t).is_empty());
    let line = t.s.window.ui.query_all_in(t.step("Run tests"), "button").unwrap()[0];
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

/// "An empty place of 84 points stands under the first step until there are three." Each of the three has its own line (#755, number 182).
#[test]
fn no_place_waits_for_steps_that_have_not_come() {
    let mut t = Told::new();
    for n in 1..=3 {
        t.does(call(Tool::Write, &format!("src/part-{n}.ts"), CallState::Done, ""));
        t.s.run(600.0);
        let (first, last) = (t.s.all(":is(.told-quiet, .told-now)")[0], t.steps().pop().unwrap());
        let (from, to) = (t.s.rect(first), t.s.rect(last));
        let high = to[1] + to[3] - from[1];
        assert!((high - 30.0 * n as f32).abs() < 0.6, "{n} steps are {high} high");
    }
}

/// "Nothing folds while the turn runs. Forty steps are forty lines" (#730), and what is not in sight costs nothing: of four hundred
/// only those near what one sees are built.
#[test]
fn every_step_stands_there_and_only_those_in_sight_are_built() {
    let mut t = Told::new();
    for n in 1..=9 {
        t.does(call(Tool::Write, &format!("src/part-{n}.ts"), CallState::Done, ""));
    }
    // The last three stand under the line that counts the others (#755, number 182).
    assert_eq!((t.steps().len(), t.s.each(".told-quiet")), (3, vec!["Changed 6 files".to_owned()]), "{}", t.s.text());
    let had = t.s.window.nova.desk.rows(thing(&t.s));
    for n in 10..=400 {
        t.n += 1;
        t.hears(
            ItemId::new(),
            t.n,
            Body::Call(call(Tool::Write, &format!("src/part-{n}.ts"), CallState::Done, "")),
            5_000,
        );
    }
    t.s.run(1_200.0);
    // Each stands for a second, also when hundreds come at once.
    crate::nova::WALL.set(Some(crate::nova::now() + 1_000));
    t.s.run(1_200.0);
    assert_eq!(t.s.window.nova.desk.rows(thing(&t.s)), had);
    assert!(t.s.text().contains("part-400.ts") && t.s.text().contains("Changed 397 files"), "{}", t.s.text());
    t.s.press(".told-quiet");
    t.s.run(1_200.0);
    assert_eq!(t.s.window.nova.desk.rows(thing(&t.s)), had + 397, "a press shows each of them");
    assert!(t.steps().len() < 90, "{} are built", t.steps().len());
}

/// "Thoughts stream whole, quiet and grey, in their place between the steps" (#730). One that is over stays to the dot until the next
/// step takes its place (99, #743). In the line that counts a long one has six lines and "more".
#[test]
fn a_thought_streams_in_its_place_and_stays_there() {
    for long in [false, true] {
        let mut t = Told::new();
        for n in 0..30 {
            t.puts(words(&format!("Part {n} is right.")), 9_000);
        }
        t.does(read("src/till.ts"));
        let text =
            if long { "The rows come twice, so somebody asks twice. ".repeat(30) } else { "Who asks twice?".into() };
        t.n += 1;
        let (id, n) = (ItemId::new(), t.n);
        for part in 1..=5 {
            let some = text[..text.len() * part / 5].to_owned();
            t.says(id, n, Body::Thought { text: some, took: None }, 0);
        }
        // Its words come at the pace of one who reads along.
        t.s.run(4_000.0);
        let node = t.s.one(".told-thought");
        let was = t.s.rect(node);
        assert!(!long || was[3] > 7.0 * 22.0, "all of it while it comes: {was:?}");
        let step = t.s.one(".told-now");
        let mut above = t.s.rect(step)[1];
        t.hears(id, n, Body::Thought { text: text.clone(), took: Some(4_000) }, 0);
        for _ in 0..80 {
            t.s.run(8.0);
            let now = t.s.rect(step)[1];
            assert!(now <= above + 0.6, "long {long}: what stands above came down from {above} to {now}");
            above = now;
            let now = t.s.rect(t.s.one(".told-thought"));
            assert!(was.iter().zip(now).all(|(a, b)| (a - b).abs() < 0.6), "{was:?} {now:?}");
        }
        t.does(runs("npm test"));
        t.s.run(600.0);
        assert!(t.s.all(".told-thought:not(.bye)").is_empty(), "the step has its place: {}", t.s.text());
        // It is in the line that counts, and that comes with the fourth step.
        (0..3).for_each(|n| _ = t.does(read(&format!("src/more-{n}.ts"))));
        t.opens();
        let high = t.s.rect(t.s.one(".told-thinks"))[3];
        assert_eq!(t.s.all(".told-thought.long").len(), usize::from(long));
        if !long {
            continue;
        }
        assert!((high - 132.0).abs() < 1.0, "six lines: {high}");
        t.s.press(".told-thought");
        t.s.run(600.0);
        let open = t.s.rect(t.s.one(".told-thinks"))[3];
        assert!(open > 7.0 * 22.0, "a press shows all of it: {open}");
        // The way to the end lies over its middle now.
        let open = t.s.rect(t.s.one(".told-thought"));
        t.s.press_at(open[0] + 30.0, open[1] + 30.0, stencil_ui::PointerButton::Primary);
        t.s.run(600.0);
        assert!((t.s.rect(t.s.one(".told-thinks"))[3] - 132.0).abs() < 1.0);
    }
}

/// "In the line stands what runs at this moment, never the heading that stands over it in the talk" (LEAD, 31 December, #747). The step
/// has its own line in the talk, so this one names it only for who reads further up and does not see that (#755, number 182).
#[test]
fn the_row_over_the_box_says_what_runs_now_and_never_the_heading() {
    let mut t = Told::new();
    t.s.window.ui.set_viewport(860.0, 520.0, 1.0);
    let row = |t: &Told| t.s.says(".talk-says");
    for n in 0..12 {
        t.puts(Body::Words { text: format!("Part {n} of the shop is right."), done: true }, 9_000);
    }
    let (id, n) = t.puts(Body::Call(runs("npm test")), 5_000);
    assert_eq!((row(&t), t.s.says(".told-now:not(.bye) .told-what")), ("Working".into(), "Run tests".into()));
    t.says(id, n, Body::Call(ran("npm test", "46 passed")), 5_000);
    assert_ne!(row(&t), "I look", "nor between two steps");
    for n in 0..12 {
        // Two of a kind would be one line.
        t.does(call(Tool::Write, &format!("src/part-{n}.ts"), CallState::Done, ""));
        t.does(ran(&format!("make {n}"), ""));
    }
    t.does(call(Tool::Read, "src/till.ts", CallState::Running, ""));
    assert_eq!(row(&t), "Working");
    t.s.wheel(".talk-scroll", -300.0);
    t.s.run(900.0);
    assert_eq!(row(&t), "Read till.ts", "in the words of its line");
    t.puts(Body::Words { text: "They".into(), done: false }, 0);
    assert_eq!(row(&t), "Writing");
}

/// The end is beyond doubt: what became of the turn and a sign of its own, under its last words, however it ended. The line over them
/// says how long it took (#755, number 182).
#[test]
fn how_a_turn_ended_stands_under_it_with_a_sign() {
    let mut signs = vec![];
    for (why, says) in
        [(Why::Done, "Done"), (Why::Stopped, "Stopped"), (Why::Failed("The model didn't respond.".into()), "Failed")]
    {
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

/// "The green 'Done in 1 s' does not stand under a plain answer: that keeps the grey line of 0.0.10. 'Done in 27 s' comes only at
/// the end of work with steps" (the owner, 30 December). The time stands in the line over that answer (#755, number 182). What it thought is no step. All of one line stands at one height.
#[test]
fn done_stands_under_work_and_a_plain_answer_keeps_its_quiet_line() {
    for steps in [false, true] {
        let mut t = Told::new();
        t.puts(Body::Thought { text: "It is on the desk.".into(), took: Some(2_000) }, 0);
        if steps {
            t.does(ran("npm test", "46 passed"));
        }
        t.puts(words("There it is."), 0);
        t.works(false);
        t.puts(Body::Ended(Ended { why: Why::Done, took: 27_000, ..Ended::default() }), 0);
        t.s.run(600.0);
        assert_eq!(t.s.each(".told-end"), if steps { vec!["Done"] } else { vec![] }, "{}", t.s.text());
        assert_eq!(t.s.text().matches("27 s").count(), 1, "how long it took stands there once: {}", t.s.text());
        let told = t.s.one(".row-newest .told");
        let parts = if steps { [".told-end > .fades", "span[title]"] } else { ["span[title]", "span:last-of-type"] };
        let [one, other] = parts.map(|it| {
            let mut node = t.s.window.ui.query_all_in(told, it).unwrap()[0];
            while let Some(inner) = t.s.window.ui.children(node).first() {
                node = *inner;
            }
            let end = stencil_ui::TextPos::new(&t.s.window.ui, node, 1);
            t.s.window.ui.text_rects(stencil_ui::TextPos::new(&t.s.window.ui, node, 0), end)[0]
        });
        assert!((one.y - other.y).abs() < 0.1 && (one.h - other.h).abs() < 0.1, "{one:?} beside {other:?}");
    }
}

/// "Each line gets a sign (open, at work, done), the card is only as wide as it needs" (the owner, 30 December). While it works
/// this list stands over the box, so what is not done here is open.
#[test]
fn each_line_of_the_agents_list_has_a_sign_and_its_card_is_as_wide_as_its_words() {
    use nova_model::{Phase, Plan, Step, StepState};
    let list = |all: &[(&str, StepState)]| {
        let steps = all.iter().map(|(text, state)| Step { text: (*text).into(), state: *state, at: None }).collect();
        Body::Plan(Plan { phases: vec![Phase { name: String::new(), steps }] })
    };
    let short = [("Ambach", StepState::Done), ("Feldberg", StepState::Now), ("Gartenweg", StepState::Todo)];
    let long =
        "Ask at every door of the street whether the parcel of last week was left there by somebody else ".repeat(3);
    for (wide, high) in [(480.0, 900.0), (1440.0, 900.0)] {
        for all in [&short[..], &[("Ambach", StepState::Done), (&*long, StepState::Todo)]] {
            let mut t = Told::new();
            t.s.window.ui.set_viewport(wide, high, 1.0);
            t.puts(list(all), 0);
            t.puts(words("Two are left."), 0);
            t.works(false);
            t.puts(Body::Ended(Ended { why: Why::Done, took: 9_000, ..Ended::default() }), 0);
            // The person goes on: it is a list of before.
            t.puts(super::plain_tests::mine("Good"), 0);
            t.s.run(900.0);
            assert_eq!(t.s.each(".todo").len(), all.len(), "{}", t.s.text());
            for (n, line) in t.s.all(".todo").into_iter().enumerate() {
                let signs = t.s.window.ui.query_all_in(line, ".sign svg").unwrap();
                assert_eq!(signs.len(), 1, "{:?} has no sign", all[n].0);
                let [_, _, w, h] = t.s.rect(signs[0]);
                assert!((12.0..=16.0).contains(&w) && (12.0..=16.0).contains(&h), "{w} {h}");
            }
            assert_eq!(t.s.all(".todo .to-come").len(), all.iter().filter(|it| it.1 != StepState::Done).count());
            let [card, page] = [".card", ".row-plan"].map(|it| {
                let it = t.s.one(it);
                t.s.rect(it)
            });
            let needs = if all.len() == 3 { card[2] < 220.0 } else { card[2] <= page[2] + 0.5 };
            assert!(needs && card[0] >= page[0], "{wide}: {card:?} in {page:?}");
        }
    }
}

/// A plain answer, work with steps, and the agent's list under them (#730). `NOVA_PICTURES=<folder>`.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_the_end_of_a_turn_and_of_a_list() {
    use nova_model::{Phase, Plan, Step, StepState};
    let step = |text: &str, state| Step { text: text.into(), state, at: None };
    let steps = vec![
        step("Ambach", StepState::Done),
        step("Birkenau", StepState::Done),
        step("Feldberg", StepState::Now),
        step("Gartenweg", StepState::Todo),
    ];
    for look in ["night", "dusk", "black", "ultra"] {
        let mut t = Told::new();
        t.s.window.nova.act(|d| _ = d.set("frame", look));
        t.puts(words("We are open until eight on Sundays."), 0);
        t.puts(Body::Ended(Ended { why: Why::Done, took: 1_000, ..Ended::default() }), 200_000);
        t.puts(super::plain_tests::mine("Ask in every street."), 100_000);
        t.does(ran("npm test", "46 passed"));
        t.puts(Body::Plan(Plan { phases: vec![Phase { name: String::new(), steps: steps.clone() }] }), 0);
        t.puts(words("Two streets are left."), 0);
        t.puts(Body::Ended(Ended { why: Why::Done, took: 27_000, ..Ended::default() }), 60_000);
        t.puts(super::plain_tests::mine("And tomorrow?"), 0);
        t.puts(words("The same, from nine."), 0);
        t.works(false);
        t.puts(Body::Ended(Ended { why: Why::Done, took: 2_000, ..Ended::default() }), 0);
        t.s.shots(&format!("ends-{look}"), &[(480.0, 900.0), (860.0, 900.0), (1440.0, 900.0)], 900.0);
    }
}

/// "The live place shows the output as it comes, in the colours that the program gives it" (LEAD, 30 December, 23:01, #730).
#[test]
fn what_a_program_prints_has_its_colours() {
    let mut t = Told::new();
    let (id, n) = t.does(runs("npm test"));
    let says = |out: &str, inked: &[&str]| {
        let inked = inked.iter().map(|it| it.replace('^', "\u{1b}")).collect();
        Body::Call(Call { out: out.into(), inked, ..runs("npm test") })
    };
    t.says(id, n, says("till\n\u{2713} adds up", &["till", "^2\u{2713}^0 adds up"]), 0);
    t.s.run(2_100.0);
    assert_eq!(t.s.each(".told-says pre"), ["\u{2713} adds up"]);
    assert_eq!((t.s.each(".ink-green"), t.s.all(".ink-red").len()), (vec!["\u{2713}".into()], 0));
    // The next one comes once that could be read.
    let more = says("\u{2713} adds up\nFAIL b.ts", &["^2\u{2713}^0 adds up", "^1FAIL^0 b.ts"]);
    t.says(id, n, more, 0);
    t.s.run(2_100.0);
    assert_eq!(t.s.each(".told-says pre"), ["FAIL b.ts"]);
    assert_eq!((t.s.all(".ink-green").len(), t.s.each(".ink-red")), (0, vec!["FAIL".to_owned()]));
    // Other colours than lines are none, and what has none stands there as before.
    t.says(id, n, says("one\ntwo", &["^1three"]), 0);
    t.s.run(2_100.0);
    assert_eq!((t.s.each(".told-says pre"), t.s.all(".ink-red").len()), (vec!["two".to_owned()], 0));
    t.says(id, n, says("one\ntwo", &["one", "^3tw^0o"]), 0);
    t.s.run(2_100.0);
    assert_eq!((t.s.each(".told-says pre"), t.s.each(".ink-yellow")), (vec!["two".to_owned()], vec!["tw".to_owned()]));
}

/// What a reader of the screen hears of the cross holds no key either.
#[test]
fn the_cross_of_a_command_says_no_key() {
    let mut s = super::tests::talk("run deploy --token made-up-9f8e7d => On its way\nhold\nsay Done.");
    s.until("it runs", |s| s.all(".talk-does .line-stop").len() == 1);
    let says = |s: &Screen, at: &str| {
        s.window.ui.attr(s.one(at), "aria-label").and_then(|it| it.text()).unwrap_or_default().to_string()
    };
    assert_eq!(says(&s, ".talk-does .line-stop"), "Stop deploy --token ***");
    s.press(".talk-runs");
    s.until("what it says", |s| s.all(".prints-head .line-stop").len() == 1);
    assert_eq!(says(&s, ".prints-head .line-stop"), "Stop deploy --token ***");
}

/// The card of the step before stands there with its own colours, and the next one brings its own with its words.
#[test]
fn a_step_that_takes_the_place_brings_its_colours_with_its_words() {
    let mut t = Told::new();
    let says = |out: &str, ink: &str| Call { out: out.into(), inked: vec![ink.replace('^', "\u{1b}")], ..runs("make") };
    let (id, n) = t.puts(Body::Call(says("old 1", "^2old 1^0")), 3_000);
    t.s.run(1_000.0);
    assert_eq!((t.s.each(".told-says pre"), t.s.each(".ink-green")), (vec!["old 1".to_owned()], vec!["old 1".into()]));
    t.hears(id, n, Body::Call(Call { state: CallState::Done, ..says("old 1", "^2old 1^0") }), 3_000);
    t.n += 1;
    t.hears(ItemId::new(), t.n, Body::Call(says("new", "^1new^0")), 2_000);
    for _ in 0..40 {
        t.s.run(16.0);
        // Never the words of one in the colours of the other, also while one closes and the other opens.
        for card in t.s.all(".told-says") {
            let it = ["pre", ".ink-green", ".ink-red"].map(|it| t.part(card, it));
            let whole = [["old 1", "old 1", ""], ["new", "", "new"]];
            assert!(whole.iter().any(|all| *all == it), "{it:?}");
        }
    }
    assert_eq!((t.s.each(".told-says pre"), t.s.each(".ink-red")), (vec!["new".to_owned()], vec!["new".into()]));
}

/// Two talks beside each other can both work. Each knows which of its lines holds the room of its part: with one place for both the
/// other one took its next step for higher than it is, and its page went up and came back (LEAD, 2 January, #755).
#[test]
fn two_talks_beside_each_other_that_both_work_have_each_their_own_room() {
    let mut t = Told::new();
    let one = thing(&t.s);
    t.s.window.ui.set_viewport(1_440.0, 900.0, 1.0);
    t.s.window.nova.act(|d| d.split(nova_desk::Side::Right)).unwrap();
    t.s.run(400.0);
    t.s.window.nova.focus_box();
    t.s.run(100.0);
    t.s.types("say Good");
    t.s.key(Key::Enter, Modifiers::default());
    t.s.until("it rests", |s| {
        s.window.nova.here().is_some_and(|it| it != one)
            && s.says(".pane.on .answer").contains("Good")
            && !s.window.nova.desk.paper(s.window.nova.here().unwrap()).works
    });
    let two = t.s.window.nova.here().unwrap();
    let mut all = [(one, t.n, t.run), (two, 0, Some(RunId::new()))];
    let mut rev = t.rev + 1_000_000;
    let mut hears = |s: &mut Screen, at: usize, body: Body| {
        let (thing, n, run) = &mut all[at];
        *n += 1;
        rev += 1;
        let mut row = s.window.nova.desk.thing(*thing).unwrap().clone();
        (row.mark, row.rev) = (Mark::Working { work: Work::Run }, rev);
        s.window.nova.act(|d| d.hear(nova_desk::HERE, Down::Rows { rev, rows: vec![Row::Thing(row)], anew: false }));
        rev += 1;
        let item = Item {
            id: ItemId::new(),
            thing: *thing,
            n: *n,
            rev,
            at: crate::nova::now(),
            run: *run,
            stands: None,
            body,
        };
        let anew = *n == 1;
        let down = Down::Items { thing: *thing, rev, items: vec![item], older: anew.then_some(false), anew };
        s.window.nova.act(|d| d.hear(nova_desk::HERE, down));
    };
    hears(&mut t.s, 1, words("I look too."));
    t.s.run(400.0);
    let mut guesses = [vec![], vec![]];
    for n in 0..6 {
        for at in [0, 1] {
            hears(&mut t.s, at, Body::Call(read(&format!("{at}{n}.ts"))));
            // So much more than its line the list takes for it in the picture in which it comes.
            let (nova, thing) = (&t.s.window.nova, [one, two][at]);
            let last = nova.desk.rows(thing) - 1;
            guesses[at].push(super::rows::room(nova, &super::rows::Around::of(nova, thing), last));
            t.s.run(600.0);
            crate::nova::WALL.set(Some(crate::nova::now() + 1_000));
        }
    }
    // The first step brings the room of a part with it. Each after that goes up into what is free there.
    assert!(guesses.iter().all(|it| it[1..].iter().all(|more| more.abs() <= 0.6)), "{guesses:?}");
}
