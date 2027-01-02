//! A long plan as one has it all day: sixty steps with long names, of which fifty are done. In its line over the box, under the
//! pointer, and opened.

use nova_desk::View;
use nova_model::{
    StepId, ThingId,
    plans::{DoPlan, Set, State},
};
use serde_json::{Value, json};
use stencil_ui::{InputEvent, Key, Modifiers, NodeId, PointerButton::Primary};

use crate::nova::box_id;
use crate::tests::Screen;

/// What an agent calls its steps: about 150 letters, and the first few words say which one it is.
const SAYS: [&str; 10] = [
    "Read how the till rounds each line and write down where the web orders and the harbour shop round another way than the printed receipt does it today",
    "Move the rounding into one place so that the till and the web orders and the vans call the same lines and nobody rounds a second time on the way",
    "Tell the kitchen about orders that were changed after they were printed and keep the old slip beside the new one until somebody has seen both of them",
    "Run the tests of the counter with the card terminal switched off and look at what the drawer says when the connection comes back in the middle of a sale",
    "Write the taxes of the three countries into one table with the day from which each counts and read them from there on the receipt and in the books",
    "Give the vans a list of orders that works without a connection and send what they sold as soon as they are back in reach of the harbour shop",
    "Look at the receipts of last week side by side with the new ones and write down every line on which they differ by more than a cent and why",
    "Draw the page of the opening hours anew with Sunday in it and check it on a small phone and on the large screen that hangs over the counter",
    "Take out the old drawer code that nobody calls any more and the two settings that belonged to it and say so in the notes for the next release",
    "Ask the bookkeeper whether the export has all that they need and add the number of the receipt and the name of the till to each line if they want it",
];

/// What one says to it, the step that fails and the one that runs. What the pretend agent does then stands in `plays.json`.
const ASKS: [&str; 2] = ["Mend the rounding at the till", "What is left before we open on Sundays?"];
const FAILS: &str = "Ask the tax office for the new table of taxes";
const RUNS: &str = "Print the new price tags for all three shops";

fn names(count: usize) -> Vec<String> {
    (0..count).map(|at| SAYS[at % SAYS.len()].to_owned()).collect()
}

fn begins(asks: &str, plays: String) -> (Screen, ThingId) {
    let mut s = crate::six::with("claude");
    let plays = json!({asks: plays, FAILS: "fail The table of taxes is locked", RUNS: "hold printed"});
    std::fs::write(s.folder().join("plays.json"), plays.to_string()).unwrap();
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.say(asks);
    s.until("it has begun", |s| s.window.nova.here().is_some());
    let home = s.window.nova.here().unwrap();
    (s, home)
}

/// The list that an agent keeps for itself, `done` of `all`, and it works at the next one.
fn own(done: usize, all: usize) -> (Screen, ThingId) {
    let steps: Vec<_> =
        names(all).into_iter().enumerate().map(|(at, it)| if at < done { format!("+{it}") } else { it }).collect();
    let says = "I go through the till from the front to the back.";
    let (mut s, home) = begins(ASKS[0], format!("say {says}\nplan {}\nwait", steps.join(", ")));
    s.until("its list", |s| !s.all(&format!("#doing-{home}")).is_empty());
    // Nobody writes any more.
    s.run(1_000.0);
    (s, home)
}

/// A plan of Nova's: `done` steps are done, then one that failed at a helper, one that a helper does, and those that wait for
/// them.
fn novas(done: usize, all: usize) -> (Screen, ThingId) {
    let steps: Vec<Value> = names(all)
        .into_iter()
        .enumerate()
        .map(|(at, it)| match at.checked_sub(done) {
            Some(0) => json!({"words": FAILS, "needs": [], "helper": true, "agent": "grok", "model": "Grok 4.7"}),
            Some(1) => json!({"words": RUNS, "needs": [], "helper": true, "agent": "codex", "model": "GPT-6.2 Sol"}),
            _ => json!({"words": it}),
        })
        .collect();
    let why = "People ask for it every week, and the bakery next door is open as well.";
    let plan = json!({"title": "Open the shop on Sundays too", "why": why, "steps": steps});
    let (mut s, home) = begins(ASKS[1], format!("call plan {plan}\nsay I wrote down what is left."));
    s.until("the plan", |s| s.window.nova.desk.plan(home).is_some());
    s.until("the agent is done", |s| s.window.nova.desk.running().is_empty());
    let ids: Vec<StepId> = s.window.nova.desk.plan(home).unwrap().steps.iter().map(|it| it.id).collect();
    for step in ids.into_iter().take(done) {
        s.window.nova.act(|d| d.do_plan(DoPlan::Step { thing: home, step, set: Set::Done }));
    }
    s.window.nova.act(|d| d.start_plan(home));
    s.until("one failed and one is at work", |s| {
        let steps = &s.window.nova.desk.plan(home).unwrap().steps;
        steps.iter().any(|it| matches!(it.state, State::Stopped(_))) && steps.iter().any(|it| it.state == State::Works)
    });
    s.run(1_000.0);
    (s, home)
}

const SIZES: [(f32, f32); 2] = [(1440.0, 900.0), (480.0, 800.0)];

const NEAR: &str = ".plan-near:not(.bye)";

fn rests_on(s: &mut Screen, what: &str, ms: f64) {
    s.over(s.one(what));
    s.run(ms);
}

/// On nothing that changes under it, also where a page stands at the side.
fn leaves(s: &mut Screen, ms: f64) {
    s.does(InputEvent::PointerMove { x: 2.0, y: 2.0, pointer: Default::default(), mods: Default::default() });
    s.run(ms);
}

/// The page of the plan, with all that is done in it.
fn opens_done(s: &mut Screen, home: ThingId) {
    s.press(&format!("#doing-{home}"));
    s.run(600.0);
    s.press(&format!("#done-{home}"));
    s.run(600.0);
}

/// The keyboard goes into the words of this step.
fn writes_in(s: &mut Screen, home: ThingId, at: usize) -> (StepId, NodeId) {
    let id = s.window.nova.desk.plan(home).unwrap().steps[at].id;
    let field = s.one(&format!(".plan .pl-step[data-step=\"{id}\"] .pl-field"));
    s.window.ui.focus(field);
    s.run(600.0);
    assert_eq!(s.window.ui.focused(), Some(field));
    (id, field)
}

/// The glass of this step. The press brings its page to the front as well.
fn opens_glass(s: &mut Screen, id: StepId) {
    s.over(s.one(&format!(".plan .pl-step[data-step=\"{id}\"]")));
    s.run(400.0);
    s.press(&format!("#who-{id}"));
    s.run(400.0);
    assert_eq!(s.all(".plan-glass").len(), 1);
}

fn rows(s: &Screen, within: &str) -> Vec<String> {
    s.each(&format!("{within} .plan-of-list"))
}

fn high(s: &mut Screen, what: &str) -> Vec<f32> {
    s.all(what).into_iter().map(|it| s.rect(it)[3]).collect()
}

/// "If you hover the plan thing, it shows you a small plan list" (1 January). It reads as time does: what is done in one line,
/// the step that runs, what comes. With sixty steps it has seven lines.
#[test]
fn a_pointer_that_rests_on_the_line_of_a_plan_gets_its_next_steps() {
    let (mut s, home) = own(50, 60);
    let line = format!("#doing-{home}");
    rests_on(&mut s, &line, 200.0);
    assert!(s.all(NEAR).is_empty(), "not while it only passes");
    s.run(200.0);
    let all = rows(&s, NEAR);
    assert_eq!(all.len(), 7, "{all:?}");
    assert_eq!([&*all[0], &*all[6]], ["50 done", "5 more"]);
    assert!(all[2].starts_with("52") && all[5].starts_with("55"), "{all:?}");
    let now = s.one(&format!("{NEAR} .plan-of-list.now"));
    assert!(s.window.ui.text_content(now) == all[1] && s.says(".step-now").contains(&all[1]), "{all:?}");
    // It lies over its line and ends where that does, and the box is free.
    for wide in [1440.0, 480.0] {
        s.window.ui.set_viewport(wide, 800.0, 1.0);
        s.run(400.0);
        rests_on(&mut s, &line, 400.0);
        let [card, line, page] = [NEAR, ".talk-now", ".box-above"].map(|it| s.rect(s.one(it)));
        assert!(card[1] + card[3] <= line[1] && card[1] > 0.0, "{card:?} over {line:?} at {wide}");
        assert!((card[0] + card[2] - line[0] - line[2]).abs() < 1.0 && card[0] >= page[0], "{card:?}, {line:?}");
        let high = high(&mut s, &format!("{NEAR} .plan-of-list"));
        assert!(high.iter().all(|it| (it - high[0]).abs() < 0.5 && *it <= 30.0), "one line each: {high:?}");
    }
    // The pointer goes into it and it stays. It goes when the pointer does.
    rests_on(&mut s, NEAR, 900.0);
    assert_eq!(s.all(NEAR).len(), 1);
    leaves(&mut s, 500.0);
    assert!(s.all(NEAR).is_empty());
}

#[test]
fn a_plan_of_six_steps_stands_whole_in_the_small_list() {
    let (mut s, home) = own(2, 6);
    rests_on(&mut s, &format!("#doing-{home}"), 500.0);
    let all = rows(&s, NEAR);
    assert_eq!(all.len(), 5, "{all:?}");
    assert!(all[0] == "2 done" && all[4].starts_with('6'), "{all:?}");
}

#[test]
fn the_small_list_takes_no_key_and_comes_to_nobody_who_writes_or_scrolls() {
    let (mut s, home) = own(50, 60);
    let (line, field) = (format!("#doing-{home}"), format!("#{}", box_id(home)));
    s.press(&field);
    rests_on(&mut s, &line, 500.0);
    assert_eq!(s.all(NEAR).len(), 1);
    assert_eq!(s.window.ui.focused(), Some(s.one(&field)));
    assert!(s.window.ui.tab_stops(s.one(NEAR)).is_empty(), "Tab does not stop in it");
    // What one types goes into the box, and then nobody reads the list.
    s.types("Look at the vans");
    s.run(300.0);
    assert_eq!(s.window.nova.desk.paper(home).text, "Look at the vans");
    assert!(s.all(NEAR).is_empty(), "it goes");
    leaves(&mut s, 500.0);
    // The pointer is moved while one writes.
    for letter in ["a", "b", "c", "d", "e"] {
        s.types(letter);
        rests_on(&mut s, &line, 400.0);
        assert!(s.all(NEAR).is_empty(), "at {letter}");
    }
    leaves(&mut s, 1_500.0);
    rests_on(&mut s, &line, 150.0);
    s.wheel(&line, -40.0);
    s.run(900.0);
    assert!(s.all(NEAR).is_empty(), "one scrolls there");
    // It only went over it.
    leaves(&mut s, 500.0);
    rests_on(&mut s, &line, 100.0);
    leaves(&mut s, 900.0);
    assert!(s.all(NEAR).is_empty());
}

/// The pointer came to rest and lies still, and one types on. It waits for that, and is there then.
#[test]
fn who_stops_typing_gets_the_small_list_and_it_stays() {
    let (mut s, home) = own(50, 60);
    s.press(&format!("#{}", box_id(home)));
    rests_on(&mut s, &format!("#doing-{home}"), 100.0);
    for letter in ["a", "b", "c", "d", "e"] {
        s.types(letter);
        s.run(100.0);
    }
    assert!(s.all(NEAR).is_empty(), "not while one writes");
    s.until("it comes", |s| !s.all(NEAR).is_empty());
    for _ in 0..30 {
        s.run(32.0);
        assert_eq!(s.all(NEAR).len(), 1, "it stays");
    }
    s.types("f");
    s.run(300.0);
    assert!(s.all(NEAR).is_empty(), "who writes on is done with it");
}

/// One goes elsewhere by key while the pointer lies there. Who comes back did not point at anything.
#[test]
fn the_small_list_is_gone_when_one_comes_back_to_its_talk() {
    let (mut s, home) = own(50, 60);
    rests_on(&mut s, &format!("#doing-{home}"), 500.0);
    assert_eq!(s.all(NEAR).len(), 1);
    s.window.nova.act(|d| d.go(View::Control));
    s.run(600.0);
    assert!(s.all(".talk-scroll").is_empty(), "the talk is not there");
    s.window.nova.act(|d| d.go(View::Thing(home)));
    s.run(600.0);
    assert!(!s.all(&format!("#doing-{home}")).is_empty(), "its line is there again");
    assert!(s.all(NEAR).is_empty(), "nobody points at it");
}

#[test]
fn a_press_on_the_line_or_on_the_small_list_opens_the_whole_plan() {
    for on_list in [false, true] {
        let (mut s, home) = own(50, 60);
        s.no_side();
        let line = format!("#doing-{home}");
        rests_on(&mut s, &line, 500.0);
        s.press(if on_list { NEAR } else { &line });
        s.run(900.0);
        assert!(s.all(NEAR).is_empty() && s.all(".plan-glass .plan-list").len() == 1, "{}", s.text());
    }
}

/// Fifty ticks stood over the step that runs, each with a name of two lines.
#[test]
fn of_sixty_steps_the_opened_list_has_one_line_for_the_fifty_that_are_done() {
    for side in [true, false] {
        let (mut s, home) = own(50, 60);
        if !side {
            s.no_side();
        }
        s.press(&format!("#doing-{home}"));
        leaves(&mut s, 600.0);
        let at = if side { ".plan" } else { ".plan-glass" };
        let all = rows(&s, at);
        assert_eq!(all.len(), 11, "what is done, and ten steps");
        assert!(all[0] == "50 done" && all[2].starts_with("52") && all[10].starts_with("60"), "{all:?}");
        let rows_high = high(&mut s, &format!("{at} .plan-of-list"));
        assert!(rows_high.iter().all(|it| (it - rows_high[0]).abs() < 0.5), "one line each: {rows_high:?}");
        assert!(!s.says(at).contains('\u{2026}'), "a long name fades: {}", s.says(at));
        // All of it is in sight, also what makes it a plan, so nothing scrolls.
        let scrolls = s.one(if side { ".plan .pl-page" } else { ".plan-glass .plan-items" });
        assert!(s.window.ui.max_scroll(scrolls).y < 1.0, "{}", s.window.ui.max_scroll(scrolls).y);
        let [room, makes] = [at, "#make-plan"].map(|it| s.rect(s.one(it)));
        assert!(makes[1] >= room[1] && makes[1] + makes[3] <= room[1] + room[3], "{makes:?} in {room:?}");
        // A press shows all words of a step.
        let now = format!("{at} .plan-of-list.now");
        s.press(&now);
        s.run(300.0);
        assert!(s.says(&now).ends_with("than the printed receipt does it today"), "{}", s.says(&now));
        s.press(&now);
        // And one all that is done, under its line. What lies over the box grows upwards, and the line stays in sight.
        let line = s.one(&format!("#done-{home}"));
        let top = s.rect(line)[1];
        s.press(&format!("#done-{home}"));
        s.run(500.0);
        let [room, [_, now, ..]] = [s.one(at), line].map(|it| s.rect(it));
        assert_eq!(rows(&s, at).len(), 61);
        assert!(if side { now == top } else { now <= top && now >= room[1] }, "{now}, {top} in {room:?}");
        s.press(&format!("#done-{home}"));
        s.run(500.0);
        assert_eq!(rows(&s, at).len(), 11);
    }
}

#[test]
fn the_small_list_of_a_plan_of_novas_says_what_failed_and_who_helps() {
    let (mut s, home) = novas(50, 60);
    rests_on(&mut s, &format!("#doing-{home}"), 500.0);
    let near = rows(&s, NEAR);
    assert_eq!(near.len(), 7, "{near:?}");
    assert_eq!([&*near[0], &*near[1], &*near[2], &*near[6]], ["50 done", FAILS, RUNS, "5 more"]);
    for sign in ["failed", "works"] {
        assert_eq!(s.all(&format!("{NEAR} .helper-is.{sign}")).len(), 1, "{sign}");
    }
    // The logo that says how far it is says who does it too. It stands once in a row.
    let signs = s.all(&format!("{NEAR} .plan-of-list .ico"));
    let again: Vec<_> = signs.iter().filter(|&&it| s.window.ui.closest(it, ".plan-tick").is_none()).collect();
    assert!(again.is_empty(), "{} more at the end of a row", again.len());
}

/// The page of a plan of Nova's has the same order, and says each thing once.
#[test]
fn the_page_of_a_plan_has_one_line_for_what_is_done_and_one_for_each_step() {
    let (mut s, home) = novas(50, 60);
    s.press(&format!("#doing-{home}"));
    leaves(&mut s, 600.0);
    let steps = |s: &Screen| s.all(".plan .pl-step");
    assert_eq!(steps(&s).len(), 10, "those that are not done");
    assert_eq!(s.says(".plan .plan-done"), "50 done");
    assert!(!s.says(".plan .pl-foot").contains("50"), "said once: {}", s.says(".plan .pl-foot"));
    let names = high(&mut s, ".plan .pl-step .pl-words");
    assert!(names.len() == 10 && names.iter().all(|it| *it < 30.0), "one line each: {names:?}");
    // One that is short enough to be written in where it stands has all of its words while one does.
    let field = s.all(".plan .pl-step .pl-field")[0];
    s.window.ui.focus(field);
    s.run(100.0);
    assert!(s.rect(field)[3] > 40.0, "{:?}", s.rect(field));
    s.window.nova.focus_box();
    s.run(100.0);
    assert!(!s.sees(".plan .pl-name").concat().contains('\u{2026}'), "{:?}", s.sees(".plan .pl-name"));
    // Nobody's pointer is there, so no arrow is. The whole row opens the step, also where its number is.
    let seen = |s: &Screen| {
        let of = |it: NodeId| s.window.ui.node(it).style().computed.number(stencil_ui::css::Property::Opacity);
        s.all(".plan .pl-fold").into_iter().filter(|it| of(*it) != Some(0.0)).count()
    };
    assert_eq!(seen(&s), 0);
    let row = steps(&s)[2];
    let [x, y, ..] = s.rect(row);
    s.press_at(x + 5.0, y + 16.0, Primary);
    leaves(&mut s, 600.0);
    assert_eq!((s.all(".plan .pl-step.open").len(), seen(&s)), (1, 1));
    assert!(s.window.ui.text_content(row).contains("until somebody has seen both of them"), "all of its words");
    s.press(&format!("#done-{home}"));
    s.run(600.0);
    assert_eq!(steps(&s).len(), 60);
    // The keys go through it in the order in which one reads it.
    let id = |it: NodeId| s.window.ui.attr(it, "data-step").and_then(|it| it.text()?.parse().ok());
    let read: Vec<StepId> = steps(&s).into_iter().filter_map(id).collect();
    let keys = super::fields(&s.window.nova, home);
    let keys: Vec<_> =
        keys.into_iter().filter_map(|it| if let super::Field::Step(id) = it { Some(id) } else { None }).collect();
    assert_eq!(keys, read);
}

/// Above the first that one sees stands a folded one. What is dropped there lands behind it.
#[test]
fn a_step_is_moved_among_those_that_one_sees() {
    let (mut s, home) = novas(3, 8);
    let ids = |s: &Screen| s.window.nova.desk.plan(home).unwrap().steps.iter().map(|it| it.id).collect::<Vec<_>>();
    let was = ids(&s);
    s.press(&format!("#doing-{home}"));
    s.run(600.0);
    let row = |s: &mut Screen, id: StepId| {
        let it = s.one(&format!(".pl-step[data-step=\"{id}\"]"));
        s.rect(it)
    };
    let ([x, y, ..], [_, top, ..]) = (row(&mut s, was[6]), row(&mut s, was[3]));
    s.carries((x + 7.0, y + 16.0), (x + 90.0, top + 3.0));
    assert_eq!(s.all(".pl-lands.pl-top").len(), 1, "a line says where it lands");
    s.does(InputEvent::PointerUp {
        x: x + 90.0,
        y: top + 3.0,
        button: Primary,
        pointer: Default::default(),
        mods: Default::default(),
    });
    s.run(100.0);
    let order = |at: [usize; 8]| at.map(|at| was[at]).to_vec();
    assert_eq!(ids(&s), order([0, 1, 2, 6, 3, 4, 5, 7]));
    assert!(s.all(".pl-step.open").is_empty(), "to let go is no press");
    super::moved(&mut s.window.nova, home, was[6], false);
    assert_eq!(ids(&s), order([0, 1, 2, 6, 3, 4, 5, 7]), "it is the first that one sees");
}

/// The step ends while one writes in it and what is done is open. It goes to the others that are done when one leaves it.
#[test]
fn a_step_that_ends_under_the_keys_keeps_them() {
    let (mut s, home) = novas(3, 8);
    opens_done(&mut s, home);
    let (id, field) = writes_in(&mut s, home, 4);
    std::fs::write(s.folder().join("printed"), "").unwrap();
    s.until("it is done", |s| s.window.nova.desk.plan(home).unwrap().step(id).unwrap().state == State::Done);
    s.run(600.0);
    assert_eq!(s.window.ui.focused(), Some(field));
    assert_eq!(s.all(".plan .rolled .pl-step").len(), 3, "its row stays where it is");
    s.window.nova.focus_box();
    s.run(600.0);
    assert_eq!(s.all(".plan .rolled .pl-step").len(), 4);
}

/// Its new words are something to tell it, so its place is with what is left, but not while one still writes them.
#[test]
fn a_step_that_was_done_keeps_the_keys_while_one_writes_in_it() {
    let (mut s, home) = novas(3, 8);
    opens_done(&mut s, home);
    let (id, field) = writes_in(&mut s, home, 1);
    assert_eq!(s.all(".plan .rolled .pl-step").len(), 3, "a press into it moves nothing");
    s.types("Soon ");
    s.until("they are handed on", |s| s.window.nova.desk.plan(home).unwrap().step(id).unwrap().old.is_some());
    s.run(600.0);
    assert_eq!(s.window.ui.focused(), Some(field));
    assert_eq!(s.all(".plan .rolled .pl-step").len(), 3);
    s.window.nova.focus_box();
    s.run(600.0);
    assert_eq!(s.all(".plan .rolled .pl-step").len(), 2);
}

/// An agent's list of four, opened. Once `looked` is there it is this one.
fn changes(side: bool, then: &str) -> (Screen, ThingId) {
    let (mut s, home) = begins(ASKS[0], format!("plan {}\nhold looked\nplan {then}\nwait", names(4).join(", ")));
    s.until("its list", |s| !s.all(&format!("#doing-{home}")).is_empty());
    if !side {
        s.no_side();
    }
    s.press(&format!("#doing-{home}"));
    leaves(&mut s, 600.0);
    (s, home)
}

/// It puts one before them, and is no further than it was.
fn grows(side: bool) -> (Screen, ThingId) {
    changes(side, &format!("Look first, {}", names(4).join(", ")))
}

fn has_grown(s: &mut Screen, home: ThingId) {
    std::fs::write(s.folder().join("looked"), "").unwrap();
    s.until("one more", |s| s.window.nova.desk.list_of(home).is_some_and(|it| it.steps.len() == 5));
    s.run(300.0);
}

#[test]
fn an_opened_list_shows_at_once_what_the_agent_changed_in_it() {
    for (side, at) in [(true, ".plan"), (false, ".plan-glass")] {
        let (mut s, home) = grows(side);
        assert_eq!(rows(&s, at).len(), 4, "what is done, and three steps");
        has_grown(&mut s, home);
        let all = rows(&s, at);
        assert!(all.len() == 5 && all[1].starts_with("Read how the till"), "{all:?}");
    }
}

/// Then no other step stands open in the place of the one that one read.
#[test]
fn a_step_that_shows_its_words_is_still_that_one_when_the_list_changes() {
    let (mut s, home) = grows(true);
    let (second, whole) = (s.all(".plan .plan-of-list")[1], ".plan .plan-of-list.whole");
    s.press_with(second, Primary);
    s.run(300.0);
    assert!(s.says(whole).ends_with("a second time on the way"), "{}", s.says(whole));
    has_grown(&mut s, home);
    s.window.nova.my::<super::Plans>();
    s.run(100.0);
    assert!(s.all(whole).is_empty(), "{:?}", s.each(whole));
}

/// One goes through the list by key, and the step that one is at ends: its row goes to the others, or under the line that says
/// how many they are.
#[test]
fn a_row_that_goes_to_what_is_done_keeps_the_keyboard() {
    for (side, open) in [(true, false), (true, true), (false, false), (false, true)] {
        let at = if side { ".plan" } else { ".plan-glass" };
        let [a, b, c, d] = <[String; 4]>::try_from(names(4)).unwrap();
        let (mut s, home) = changes(side, &format!("+{a}, +{b}, {c}, {d}"));
        let done = format!("#done-{home}");
        if open {
            s.press(&done);
            s.run(500.0);
        }
        s.window.ui.focus(s.one(&format!("{at} .plan-of-list.now")));
        std::fs::write(s.folder().join("looked"), "").unwrap();
        s.until("it goes on", |s| s.window.nova.desk.list_of(home).is_some_and(|it| it.done() == 2));
        s.run(600.0);
        let has = s.window.ui.focused().map(|it| s.window.ui.text_content(it)).unwrap_or_default();
        let now = if open { "Move the rounding" } else { "2 done" };
        assert!(has.starts_with(now), "{has:?} at {at}, {open}");
        if !side {
            s.key(Key::Down, Modifiers::default());
            let next = s.window.ui.focused().map(|it| s.window.ui.text_content(it)).unwrap_or_default();
            assert!(next.contains("Tell the kitchen"), "the next one: {next:?}");
        }
    }
}

/// What is done is folded, and the step ends whose glass is open: the glass stays. Once it closes, the keyboard is at the line in
/// which the step stands now.
#[test]
fn the_glass_of_a_step_stays_when_that_step_ends() {
    let (mut s, home) = novas(3, 8);
    s.press(&format!("#doing-{home}"));
    leaves(&mut s, 600.0);
    let id = s.window.nova.desk.plan(home).unwrap().steps[4].id;
    opens_glass(&mut s, id);
    std::fs::write(s.folder().join("printed"), "").unwrap();
    s.until("it is done", |s| s.window.nova.desk.plan(home).unwrap().step(id).unwrap().state == State::Done);
    s.run(600.0);
    assert_eq!((s.all(".plan-glass").len(), s.all(".plan .pl-step").len()), (1, 5), "it stays, and so does its row");
    s.key(Key::Escape, Modifiers::default());
    s.run(600.0);
    assert_eq!((s.all(".plan-glass").len(), s.all(".plan .pl-step").len()), (0, 4));
    let done = s.one(&format!("#done-{home}"));
    assert_eq!(s.window.ui.focused(), Some(done));
}

#[test]
fn a_step_that_one_marks_as_done_by_key_leaves_the_keyboard_at_what_is_done() {
    let (mut s, home) = novas(3, 8);
    s.press(&format!("#doing-{home}"));
    leaves(&mut s, 600.0);
    let id = s.window.nova.desk.plan(home).unwrap().steps[6].id;
    opens_glass(&mut s, id);
    s.window.ui.focus(s.one("#mark-done"));
    s.key(Key::Enter, Modifiers::default());
    s.run(600.0);
    assert_eq!((s.all(".plan-glass").len(), s.all(".plan .pl-step").len()), (0, 4));
    let done = s.one(&format!("#done-{home}"));
    assert_eq!(s.window.ui.focused(), Some(done));
}

/// No glass is open: the keyboard is at a button in the row that goes.
#[test]
fn a_button_of_a_step_that_ends_leaves_the_keyboard_at_what_is_done() {
    let (mut s, home) = novas(3, 8);
    s.press(&format!("#doing-{home}"));
    leaves(&mut s, 600.0);
    let id = s.window.nova.desk.plan(home).unwrap().steps[4].id;
    s.window.ui.focus(s.one(&format!("#who-{id}")));
    std::fs::write(s.folder().join("printed"), "").unwrap();
    s.until("it is done", |s| s.window.nova.desk.plan(home).unwrap().step(id).unwrap().state == State::Done);
    s.run(600.0);
    let done = s.one(&format!("#done-{home}"));
    assert_eq!(s.window.ui.focused(), Some(done));
}

/// The line with nobody there, the small list, and the opened plan, in each of these looks. A test may take five minutes, so
/// each of them has one plan.
fn shoots(name: &str, makes: impl Fn() -> (Screen, ThingId)) {
    for (wide, high) in SIZES {
        let (mut s, home) = makes();
        s.window.ui.set_viewport(wide, high, 2.0);
        let all = |s: &mut Screen, what: &str| {
            for look in ["dusk", "black"] {
                s.window.nova.act(|d| _ = d.set("frame", look));
                s.still(&format!("{name}-{what}-{look}-{wide}"));
            }
        };
        leaves(&mut s, 600.0);
        all(&mut s, "line");
        rests_on(&mut s, &format!("#doing-{home}"), 700.0);
        all(&mut s, "near");
        s.press(&format!("#doing-{home}"));
        leaves(&mut s, 600.0);
        all(&mut s, "opened");
    }
}

/// `NOVA_PICTURES=<folder>`, as the three below.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_a_list_of_five() {
    shoots("own-5", || own(2, 5));
}

#[test]
#[ignore = "pictures to look at"]
fn pictures_of_a_list_of_sixty() {
    shoots("own-60", || own(50, 60));
}

#[test]
#[ignore = "pictures to look at"]
fn pictures_of_a_plan_of_five() {
    shoots("nova-5", || novas(2, 5));
}

#[test]
#[ignore = "pictures to look at"]
fn pictures_of_a_plan_of_sixty() {
    shoots("nova-60", || novas(50, 60));
}
