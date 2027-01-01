//! What one picture is made of, for what a person does most: how long the window works for it, for how many elements the styles
//! are asked, how many boxes are laid out and how many get a place, and whose they are. The counts are the same on each
//! computer, the time is not: `cargo nextest run --run-ignored only -E 'test(light_tests::)' --no-capture`. Above all that
//! only what comes into sight or changed is built, and that nothing is done for a picture in which nothing of it is new.
#![allow(clippy::unwrap_used, clippy::print_stdout)]

use std::collections::HashMap;

use nova_model::{
    Body, Call, CallState, Down, Ended, Item, ItemId, Kind, Mark, Row, Said, Sent, Thing, ThingId, Tool, Who, Why,
    Work, Workspace, WorkspaceId,
};
use stencil_ui::{InputEvent, Key, Modifiers, NodeId, ScrollBehavior, ScrollPhase};

use crate::tests::{Screen, asked};

/// What the pictures of one load were.
#[derive(Default)]
struct Pictures {
    works: Vec<f64>,
    lays: Vec<f64>,
    draws: Vec<f64>,
    styles: Vec<f64>,
    boxes: Vec<f64>,
    places: Vec<f64>,
    fits: Vec<f64>,
    turns: Vec<f64>,
    whose: [HashMap<String, usize>; 3],
}

fn middle(all: &[f64]) -> f64 {
    let mut all = all.to_vec();
    all.sort_by(f64::total_cmp);
    all.get(all.len() / 2).copied().unwrap_or_default()
}

/// The element by its first class, in the next thing above it that has one.
fn named(s: &Screen, node: NodeId) -> String {
    let ui = &s.window.ui;
    let class = |at: NodeId| ui.node(at).classes.first().map(|it| it.text().to_string());
    let (mut above, mut said) = (ui.node(node).parent, class(node).unwrap_or_else(|| "?".into()));
    while let Some(at) = above {
        if let Some(it) = class(at) {
            said = format!("{it}>{said}");
            break;
        }
        above = ui.node(at).parent;
    }
    said
}

impl Pictures {
    fn takes(&mut self, s: &mut Screen, does: impl FnOnce(&mut Screen)) {
        s.window.ui.set_work_trace(true);
        s.window.ui.take_work_trace();
        let from = (crate::start::FITS.get(), crate::nova::TURNS.get());
        let it = s.moment_of(does);
        self.fits.push((crate::start::FITS.get() - from.0) as f64);
        self.turns.push((crate::nova::TURNS.get() - from.1) as f64);
        let trace = s.window.ui.take_work_trace().unwrap_or_default();
        s.window.ui.set_work_trace(false);
        self.works.push(it.works);
        self.lays.push(it.lays);
        self.draws.push(it.draws);
        self.boxes.push(it.laid as f64);
        for (to, all) in [&mut self.styles, &mut self.places].into_iter().zip([&trace.restyled, &trace.emitted]) {
            to.push(all.len() as f64);
        }
        for (to, all) in self.whose.iter_mut().zip([&trace.restyled, &trace.laid_out, &trace.emitted]) {
            for &node in all {
                if s.window.ui.contains(node) {
                    *to.entry(named(s, node)).or_default() += 1;
                }
            }
        }
    }

    fn says(&self, what: &str) {
        let n = self.works.len();
        println!(
            "LIGHT {what}: works {:.2} (styles and places {:.2}), draws {:.2}, styles {:.0}, boxes {:.0}, places {:.0}, fits {:.2}, turns {:.2}, of {n}",
            middle(&self.works),
            middle(&self.lays),
            middle(&self.draws),
            middle(&self.styles),
            middle(&self.boxes),
            middle(&self.places),
            self.fits.iter().sum::<f64>() / n as f64,
            self.turns.iter().sum::<f64>() / n as f64,
        );
        for (what, whose) in ["styles", "boxes", "places"].iter().zip(&self.whose) {
            let mut all: Vec<_> = whose.iter().collect();
            all.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
            let all: Vec<_> =
                all.iter().take(14).map(|(name, many)| format!("{name} {:.1}", **many as f64 / n as f64)).collect();
            println!("   {what}: {}", all.join(", "));
        }
    }
}

/// So many sessions in the list at the left, every fiftieth of them at work, and a new tab beside it.
fn sessions(many: usize) -> Screen {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    s.until("agents", |s| s.all(".agents-come").is_empty());
    let now = s.window.nova.desk.now();
    let space = Workspace { rev: 1, ..Workspace::new(WorkspaceId::new(), "Shop".into(), None, now) };
    let all = (0..many).map(|n| {
        let mark = if n % 50 == 0 { Mark::Working { work: Work::Run } } else { Mark::Seen };
        let (kind, group) = (Kind::Thread { pick: None }, Some("All of them".into()));
        let made = now - n as i64 * 60_000;
        Row::Thing(Thing {
            rev: 1,
            mark,
            group,
            line: format!("Step {n} of the receipt"),
            ..Thing::new(ThingId::new(), space.id, kind, format!("Receipt {n}"), made)
        })
    });
    let rows = std::iter::once(Row::Workspace(space.clone())).chain(all).collect();
    s.window.nova.act(|d| d.hear(nova_desk::HERE, Down::Rows { rev: 1, rows, anew: false }));
    s.key(Key::Char('t'), Modifiers { primary: true, ..Modifiers::default() });
    s.over_nothing();
    s.run(400.0);
    if many > 0 && s.all(".list .session").len() < 5 {
        s.press(".head.group");
        s.press(".pane.on textarea");
        s.over_nothing();
    }
    // Some seconds after its start a window looks once how far the set up is, and draws for that.
    s.run(4_000.0);
    s
}

fn letter(s: &mut Screen, n: usize) {
    let letter = ["a", "b", " ", "c", "e"][n % 5];
    s.does(InputEvent::Text(letter.into()));
}

fn mine(text: String) -> Body {
    Body::Said(Said {
        by: Who::Me,
        text,
        files: vec![],
        pick: None,
        sent: Sent::Taken,
        answers: vec![],
        left_out: false,
        chosen: vec![],
    })
}

/// What an agent did in one turn: what was asked, two steps and an answer.
fn turn(n: usize) -> [Body; 5] {
    let step = |tool, target: String| {
        let (state, took) = (CallState::Done, Some(1_200));
        Body::Call(Call { tool, target, state, took, ..Call::default() })
    };
    let answer = format!(
        "Part **{n}** rounds once, in `total.ts`.\n\n- The till rounds first\n- The receipt takes its number\n\nThat is all of it."
    );
    [
        mine(format!("What does part {n} of the receipt say?")),
        step(Tool::Read, format!("src/part-{n}.ts")),
        step(Tool::Run, format!("npm test -- part-{n}")),
        Body::Words { text: answer, done: true },
        Body::Ended(Ended { why: Why::Done, took: 9_000, ..Ended::default() }),
    ]
}

/// A talk in which so many turns are over, and one whose agent works and writes.
struct Talk {
    s: Screen,
    thing: ThingId,
    item: ItemId,
    at: u64,
}

impl Talk {
    fn of(turns: usize) -> Self {
        let mut s = Screen::new();
        s.window.ui.set_viewport(1440.0, 900.0, 2.0);
        // It works on until somebody stops it: one that has ended has no light, and nothing to draw.
        s.say("say Hello.\nwait");
        s.until("an answer", |s| s.says(".answer").contains("Hello"));
        let thing = s.window.nova.here().unwrap();
        s.window.nova.by_itself();
        let head = "Here it is.\n\n";
        let mut bodies: Vec<Body> = (0..turns).flat_map(turn).collect();
        bodies.push(mine("And all of it once more?".into()));
        bodies.push(Body::Words { text: head.into(), done: false });
        let mut item = ItemId::new();
        let items = bodies.into_iter().zip(1..).map(|(body, n)| {
            let id = ItemId::new();
            item = id;
            Item { id, thing, n, rev: 50, at: n as i64 * 1_000, run: None, stands: None, body }
        });
        let down = Down::Items { thing, rev: 50, items: items.collect(), older: Some(false), anew: true };
        s.window.nova.hear(nova_desk::HERE, vec![down]);
        s.run(2_000.0);
        Self { s, thing, item, at: head.len() as u64 }
    }

    fn works(&self) -> bool {
        self.s.window.nova.desk.at_work(self.thing).is_some()
    }

    /// The agent writes on, as often as it does: in each twelfth picture.
    fn writes(&mut self, n: usize) -> Vec<Down> {
        if n % 12 != 0 {
            return vec![];
        }
        let text = format!("- **Line {n}** of `an answer`, long enough to break in its middle in a narrow window.\n");
        let (at, thing, item) = (self.at, self.thing, self.item);
        self.at += text.len() as u64;
        vec![Down::Grow { thing, item, at, text }]
    }

    /// One picture of it.
    fn streams(&mut self, n: usize) {
        let said = self.writes(n);
        hears(&mut self.s, said);
        self.s.frame();
    }
}

fn hears(s: &mut Screen, said: Vec<Down>) {
    if !said.is_empty() {
        s.window.nova.hear(nova_desk::HERE, said);
        s.pictures.invalidate();
    }
}

/// A letter in the box of a new tab.
fn letters(many: usize) {
    let (mut s, mut all) = (sessions(many), Pictures::default());
    (0..40).for_each(|n| all.takes(&mut s, |s| letter(s, n)));
    all.says(&format!("a letter in a new tab beside {many} sessions"));
}

#[test]
#[ignore = "a measure"]
fn a_letter_beside_no_session() {
    letters(0);
}

#[test]
#[ignore = "a measure"]
fn a_letter_beside_two_thousand_sessions() {
    letters(2_000);
}

/// A turn of the wheel over the list, beside a new tab.
fn wheel(what: &str, does: impl Fn(&mut Screen, NodeId, usize)) {
    let (mut s, mut all) = (sessions(2_000), Pictures::default());
    let list = s.one(".list");
    (0..60).for_each(|n| all.takes(&mut s, |s| does(s, list, n)));
    all.says(what);
}

#[test]
#[ignore = "a measure"]
fn the_list_of_two_thousand() {
    wheel("the list of 2000 scrolled beside a new tab", |s, list, n| {
        s.window.ui.scroll_to(list, 0.0, 400.0 + n as f32 * 90.0, ScrollBehavior::Instant);
    });
}

/// The same as a person does it: the pointer lies in the list.
#[test]
#[ignore = "a measure"]
fn the_list_of_two_thousand_under_the_pointer() {
    wheel("the list of 2000 under the wheel beside a new tab", |s, list, _| turns(s, list, 90.0));
}

/// The wheel where the pointer lies, and no picture yet.
fn turns(s: &mut Screen, list: NodeId, dy: f32) {
    let (x, y) = s.middle(list);
    let (phase, mods) = (ScrollPhase::default(), Modifiers::default());
    s.does(InputEvent::Wheel { x, y, dx: 0.0, dy, precise: true, phase, momentum: phase, mods });
}

fn letters_in_a_talk(turns: usize) {
    let (mut it, mut all) = (Talk::of(turns), Pictures::default());
    (0..40).for_each(|n| all.takes(&mut it.s, |s| letter(s, n)));
    all.says(&format!("a letter in a talk of {turns} turns"));
}

#[test]
#[ignore = "a measure"]
fn a_letter_in_a_short_talk() {
    letters_in_a_talk(1);
}

#[test]
#[ignore = "a measure"]
fn a_letter_in_a_long_talk() {
    letters_in_a_talk(60);
}

fn words_in_a_talk(turns: usize) {
    let (mut it, mut all) = (Talk::of(turns), Pictures::default());
    for n in 0..240 {
        let said = it.writes(n);
        all.takes(&mut it.s, |s| hears(s, said));
    }
    all.says(&format!("words that stream in a talk of {turns} turns"));
}

#[test]
#[ignore = "a measure"]
fn words_that_stream_in_a_short_talk() {
    words_in_a_talk(1);
}

#[test]
#[ignore = "a measure"]
fn words_that_stream_in_a_long_talk() {
    words_in_a_talk(60);
}

#[test]
#[ignore = "a measure"]
fn a_long_talk_under_the_wheel() {
    let (mut it, mut all) = (Talk::of(60), Pictures::default());
    let talk = it.s.one(".talk-scroll");
    (0..60).for_each(|_| all.takes(&mut it.s, |s| turns(s, talk, -90.0)));
    all.says("a talk of 60 turns under the wheel");
}

#[test]
#[ignore = "a measure"]
fn an_agent_at_work_in_a_long_talk() {
    let (mut it, mut all) = (Talk::of(60), Pictures::default());
    (0..120).for_each(|_| all.takes(&mut it.s, |_| ()));
    assert!(it.works(), "its agent has ended");
    all.says("a talk of 60 turns whose agent works");
}

/// It built every row in sight anew, with all that stands in it, and with two lines there are half as many again in sight.
#[test]
fn a_turn_of_the_wheel_builds_only_the_rows_that_come_into_sight() {
    let mut s = sessions(2_000);
    let list = s.one(".list");
    s.wheel(".list", 900.0);
    s.run(400.0);
    let (from, y) = (crate::left::BUILT.get(), s.window.ui.node(list).scroll.y);
    (0..30).for_each(|_| s.wheel(".list", 90.0));
    let went = s.window.ui.node(list).scroll.y - y;
    let (built, came) = (crate::left::BUILT.get() - from, (went / 38.0).ceil() as usize);
    assert!(went > 2_600.0, "the list went down by {went}");
    assert!(built <= came + 2, "{built} rows were built, and {came} came into sight");
}

/// The pointer came over the list, and for two seconds the window drew one picture after the other in which nothing was new.
#[test]
fn the_pointer_in_the_list_asks_for_no_more_pictures_than_elsewhere() {
    let mut s = sessions(60);
    // Nova's face blinks and looks about for half a minute after something happened.
    asked(&mut s, 35_000.0);
    let mut comes = |what: &str| {
        let it = s.one(what);
        s.over(it);
        // What is under it lights up.
        s.run(500.0);
        asked(&mut s, 1_000.0)
    };
    let (elsewhere, list) = (comes(".pane.on .box"), comes(".list"));
    assert!(list <= elsewhere + 3, "{list} pictures in a second over the list, and {elsewhere} over the box");
}

/// A new tab has no row in the list, and all of the list was drawn for each letter that one typed there.
#[test]
fn a_letter_in_a_new_tab_draws_nothing_of_the_list() {
    let mut s = sessions(60);
    letter(&mut s, 0);
    s.run(100.0);
    let from = (crate::left::DRAWS.get(), crate::left::BUILT.get());
    for n in 1..8 {
        letter(&mut s, n);
        s.frame();
    }
    assert_eq!(s.typed(".pane.on textarea").len(), 8);
    assert_eq!((crate::left::DRAWS.get() - from.0, crate::left::BUILT.get() - from.1), (0, 0));
}

/// Who works is a whole row of the list to the desk, with its name, its computer and its line. The talk asked for that before each
/// picture, for the room under a line of work, also where it ends in words.
#[test]
fn a_letter_under_an_answer_does_not_ask_who_works() {
    let mut it = Talk::of(20);
    letter(&mut it.s, 0);
    it.s.run(100.0);
    let talk = it.s.one(".talk-scroll");
    assert!(it.s.window.ui.max_scroll(talk).y > 100.0, "it is longer than its page");
    let from = crate::talk::ASKS.get();
    for n in 1..8 {
        letter(&mut it.s, n);
        it.s.frame();
    }
    assert_eq!(crate::talk::ASKS.get() - from, 0, "times for seven letters");
}

/// To find what a letter can mean goes through all sessions and all pages that one knows. Once it is handed on, and once it is
/// drawn. It was done in each picture too, as long as there were words in the box.
#[test]
fn what_a_letter_can_mean_is_looked_for_twice_and_not_in_every_picture() {
    let mut s = sessions(60);
    letter(&mut s, 0);
    s.run(100.0);
    let from = crate::fresh::FOUND.get();
    for n in 1..8 {
        letter(&mut s, n);
        s.frame();
    }
    assert!(crate::fresh::FOUND.get() - from <= 2 * 7, "{} times for seven letters", crate::fresh::FOUND.get() - from);
    let from = crate::fresh::FOUND.get();
    s.run(500.0);
    assert_eq!(crate::fresh::FOUND.get() - from, 0, "and nobody typed any more");
}

/// The window asked all of them in every picture what they have to tell. It asks those that have something.
#[test]
fn a_picture_goes_through_no_session_that_has_nothing_new() {
    let mut s = sessions(2_000);
    let list = s.one(".list");
    // The middle of them: now and then something is new, and then the list is made anew.
    let gone = |s: &mut Screen, does: &dyn Fn(&mut Screen)| {
        let mut all: Vec<_> = (0..21)
            .map(|_| {
                let from = s.window.nova.desk.rows_seen();
                does(s);
                s.frame();
                s.window.nova.desk.rows_seen() - from
            })
            .collect();
        all.sort_unstable();
        all[10]
    };
    let (rests, wheel) = (gone(&mut s, &|_| ()), gone(&mut s, &|s| turns(s, list, 90.0)));
    assert!(rests < 50 && wheel < 50, "{rests} sessions for a picture, {wheel} for a turn of the wheel");
}

/// Each look goes through all that is drawn of a talk, and an answer gets long. Every picture looked four times for what a
/// command prints and for thoughts, of which this talk has none.
#[test]
fn words_that_stream_are_drawn_without_a_look_through_the_talk() {
    let mut it = Talk::of(12);
    (0..24).for_each(|n| it.streams(n));
    crate::press::LOOKED.set(0);
    (24..84).for_each(|n| it.streams(n));
    assert_eq!(crate::press::LOOKED.get(), 0, "looks through all of it, for sixty pictures");
}

/// The box asked with every letter which question stands open over it, and looked for that through all of the window.
#[test]
fn a_letter_in_a_talk_looks_through_nothing_for_a_question_that_is_not_there() {
    let mut it = Talk::of(12);
    (0..4).for_each(|n| letter(&mut it.s, n));
    it.s.run(100.0);
    crate::press::LOOKED.set(0);
    for n in 4..16 {
        letter(&mut it.s, n);
        it.s.frame();
    }
    assert_eq!(it.s.typed(".pane.on textarea").len(), 16);
    assert_eq!(crate::press::LOOKED.get(), 0, "looks through all of it, for twelve letters");
}

/// Before each picture all thirty parts of the window were asked whether something is to be done, also while only a light goes
/// over the line of an agent at work. When nothing came they are asked ten times a second.
#[test]
fn nobody_is_asked_for_a_picture_in_which_nothing_came() {
    let mut it = Talk::of(12);
    let (from, drawn) = (crate::nova::TURNS.get(), crate::start::FITS.get());
    (0..120).for_each(|_| it.s.frame());
    let (rests, drawn) = (crate::nova::TURNS.get() - from, crate::start::FITS.get() - drawn);
    assert!(it.works() && drawn >= 80, "its light stood still: laid out {drawn} times in two seconds");
    assert!(rests <= 25, "asked {rests} times in two seconds of an agent at work");
    let from = crate::nova::TURNS.get();
    (0..120).for_each(|n| it.streams(n));
    let words = crate::nova::TURNS.get() - from;
    // Words leave at most thirty times a second.
    assert!(words <= 85, "asked {words} times in two seconds of words");
}

/// A talk that is read at its end glides there while words come. It went on from inside of its layout, and so each picture of
/// that was laid out twice, with all that is asked in there.
#[test]
fn a_talk_on_its_way_to_its_end_is_laid_out_once_in_a_picture() {
    let mut it = Talk::of(12);
    (0..24).for_each(|n| it.streams(n));
    let talk = it.s.one(".talk-scroll");
    let (mut came, mut alone, mut twice) = (0, 0, 0);
    for n in 24..144 {
        let was = (it.s.says(".answer").len(), it.s.window.ui.node(talk).scroll.y, crate::start::FITS.get());
        it.streams(n);
        // With new words the end is known only once their row is laid out.
        if it.s.says(".answer").len() != was.0 {
            came += 1;
        } else if it.s.window.ui.node(talk).scroll.y != was.1 {
            alone += 1;
            twice += usize::from(crate::start::FITS.get() - was.2 > 1);
        }
    }
    assert!(alone > 20, "on its way in {alone} pictures without new words");
    // What came can take one more picture to lie where it stays, on a busy computer each time. Else it is once for each.
    assert!(twice <= came, "{twice} of {alone} pictures were laid out more than once, and new words came {came} times");
}

/// Each turn of the wheel asked all parts of the window what there is to do, though it only moves the page.
#[test]
fn a_turn_of_the_wheel_asks_no_part_of_the_window() {
    let mut it = Talk::of(12);
    it.s.run(300.0);
    let talk = it.s.one(".talk-scroll");
    let (from, y) = (crate::nova::TURNS.get(), it.s.window.ui.node(talk).scroll.y);
    for _ in 0..60 {
        turns(&mut it.s, talk, -20.0);
        it.s.frame();
    }
    let asked = crate::nova::TURNS.get() - from;
    assert!(y - it.s.window.ui.node(talk).scroll.y > 1_000.0, "the talk did not go up");
    // Ten times a second they are asked in any case.
    assert!(asked <= 20, "asked {asked} times for sixty turns of the wheel");
}

/// A session more in a tab of its own, which says hello. Each picture until a moment after that is drawn, and then `saw` looks.
fn says_hello(s: &mut Screen, n: usize, saw: &mut dyn FnMut(&mut Screen)) {
    use std::time::{Duration, Instant};
    let mut draws = |s: &mut Screen, pictures: usize| {
        for _ in 0..pictures {
            s.moment_of(|_| ());
            saw(s);
        }
    };
    s.press("#new-tab");
    draws(s, 24);
    s.say(&format!("say Hello {n}."));
    let end = Instant::now() + Duration::from_secs(20);
    while !s.says(".answer").contains(&format!("Hello {n}.")) {
        assert!(Instant::now() < end, "never: Hello {n}.");
        draws(s, 1);
        std::thread::sleep(Duration::from_millis(5));
    }
    draws(s, 48);
}

/// What a light goes over is a layer of its own on the graphics card. It was kept for half a minute after the light had gone out:
/// the tab and the row of each session that had worked, 22 of them with ten sessions in tabs.
#[test]
fn what_a_light_went_over_leaves_the_card_soon_after() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1280.0, 800.0, 1.0);
    let mut most = 0;
    let mut saw = |s: &mut Screen| most = most.max(s.card().memory(0).hidden.count);
    (0..2).for_each(|n| says_hello(&mut s, n, &mut saw));
    for _ in 0..180 {
        s.moment_of(|_| ());
        saw(&mut s);
    }
    // Since a sign that turns is cut only where it reaches over its edge, a slow computer keeps one at a time.
    assert!(most >= 1, "no light made a layer");
    // Real time, for the card counts in it. A busy computer only waits longer.
    std::thread::sleep(std::time::Duration::from_millis(5_500));
    s.card().trim_fragments();
    assert_eq!(s.card().memory(0).hidden.count, 0, "of {most}");
}

/// The glasses of a talk and the soft ground round its box need more than fifteen pieces of the card for a moment, each a bit
/// smaller than a megabyte. They were kept for thirty pictures and then for five seconds more, so at each new tab the room of the
/// one before was still there.
#[test]
fn the_room_that_a_glass_needed_is_given_back_in_a_second() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1280.0, 800.0, 1.0);
    let free = |s: &mut Screen| {
        let it = s.card().memory(0);
        it.root.pool + it.recycler
    };
    let mut most = 0;
    says_hello(&mut s, 0, &mut |s| most = most.max(free(s)));
    assert!(most > 3_000_000, "no glass needed room, {most} bytes at the most");
    std::thread::sleep(std::time::Duration::from_millis(1_200));
    s.card().trim_fragments();
    let left = free(&mut s);
    // The small ones stay as before.
    assert!(left * 2 < most, "{left} bytes of {most} are still there");
}
