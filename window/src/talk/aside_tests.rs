//! What waits for a person over the box is put aside with one press: it waits as one quiet line until they want it, with all that
//! they picked, and nobody hears of it.

use nova_desk::{Is, View};
use nova_model::{Mark, ThingId};
use serde_json::json;
use stencil_ui::{InputEvent, Key, Modifiers, NodeId, PointerButton};

use super::tests::{helpers_asking, messenger, thing};
use crate::nova::box_id;
use crate::shown::card_tests::{EASTER, SEND, hit, lines, on, open};
use crate::tests::Screen;

const NO: Modifiers = Modifiers { primary: false, secondary: false, alt: false, shift: false, alt_right: false };
const MINIMIZE: &str = "[data-does=minimize]";
const LINE: &str = ".aside-line";
/// What stands whole over the box.
const WHOLE: &str = ":is(.question:not(.question-goes), .over-card:not(.card-goes))";

const ONE: &str = "choose Which paper? White, Cream";
const FOUR: &str = "say Four things are open.\nalso Which paper? White, Cream\nalso Who cuts them? The printer, We do\nalso How many? 100, 200\nfree By when? Friday, Monday";
const MANY: &str = "picks Which pages? Prices, Opening hours, Contact";
const LEAVE: &str = "ask rm -r old";

fn plan() -> String {
    let steps = [json!({"words": "say Open from 11 to 16"}), json!({"words": "say The page shows Sunday"})];
    format!("tool plan {}", json!({"title": "Open on Sundays", "steps": steps}))
}

/// Its agent said this and went on with work.
fn card() -> String {
    format!("say {}\nran ls shop => 4 files\nhold\nsay Done.", EASTER.replace('\n', "\\n"))
}

/// An agent does this, and it stands over the box.
fn waits(steps: &str) -> Screen {
    let mut s = Screen::with(|it| {
        let plays =
            json!({"Labels": steps, "And the prices?": "say They are there.", "yes": "say Heard.", "1": "say Heard."});
        std::fs::write(it.join("plays.json"), plays.to_string()).unwrap();
    });
    s.asks_first();
    s.say("Labels");
    stands(&mut s);
    if steps.contains("tool plan ") {
        // It stands there before its agent is done, and then what that said on the way folds.
        let it = thing(&s);
        s.until("its agent is done", |s| !matches!(mark(s, it), Mark::Working { .. }));
        s.run(600.0);
    }
    s
}

fn stands(s: &mut Screen) {
    s.until("it stands over the box", |s| s.all(WHOLE).len() == 1);
    s.run(600.0);
}

fn aside(s: &mut Screen) {
    s.press(MINIMIZE);
    s.run(400.0);
    is_line(s);
}

fn is_line(s: &Screen) {
    assert_eq!((s.all(WHOLE).len(), s.all(LINE).len()), (0, 1), "{}", s.text());
}

fn back(s: &mut Screen) {
    s.press(LINE);
    s.run(600.0);
    is_whole(s);
}

fn is_whole(s: &Screen) {
    assert_eq!((s.all(WHOLE).len(), s.all(LINE).len()), (1, 0), "{}", s.text());
}

fn is_in(s: &Screen, what: &str) -> bool {
    s.window.ui.focused().is_some_and(|it| s.window.ui.closest(it, what).is_some())
}

fn is_in_box(s: &Screen) -> bool {
    s.window.ui.focused() == s.window.ui.get_element_by_id(&box_id(thing(s)))
}

fn named(s: &Screen, node: NodeId, what: &str) -> String {
    s.window.ui.attr(node, what).and_then(|it| it.text()).map(|it| it.into_owned()).unwrap_or_default()
}

/// All that its agent was told, in words or as an answer.
fn heard(s: &Screen) -> Vec<String> {
    let (desk, it) = (&s.window.nova.desk, thing(s));
    let all = (0..desk.rows(it)).filter_map(|i| desk.row(it, i));
    let says = all.filter_map(|it| match it.is {
        Is::Said(it) => Some(it.text.to_owned()),
        Is::Ask(it) => Some(format!("{}: {:?}", it.text, it.says())),
        _ => None,
    });
    says.collect()
}

fn mark(s: &Screen, it: ThingId) -> Mark {
    s.window.nova.desk.thing(it).unwrap().mark
}

/// All of them fold in the same way, and a press on the line brings all of it back.
#[test]
fn whatever_waits_over_the_box_becomes_one_line_and_nobody_hears_of_it() {
    let kinds = [
        (ONE.to_owned(), "Which paper?"),
        (FOUR.to_owned(), "4 questions"),
        (MANY.to_owned(), "Which pages?"),
        (LEAVE.to_owned(), "rm -r old"),
        (plan(), "Open on Sundays"),
        (card(), "Before I begin"),
    ];
    for (steps, says) in kinds {
        let mut s = waits(&steps);
        let it = thing(&s);
        let was = (heard(&s), mark(&s, it), s.window.nova.desk.questions(it).len());
        let whole = s.says(WHOLE);
        let button = s.one(MINIMIZE);
        assert_eq!([named(&s, button, "title"), named(&s, button, "aria-label")], ["Minimize"; 2], "{says}");
        // It stands at the right end of the head.
        let ([x, y, w, _], [hx, hy, hw, _]) = (s.rect(button), s.rect(s.all(WHOLE)[0]));
        assert!(x + w > hx + hw - 40.0 && x + w <= hx + hw && y - hy < 24.0, "{says}: {x} {y} in {hx} {hy} {hw}");
        aside(&mut s);
        let line = s.one(LINE);
        assert!(s.says(LINE).contains(says), "{says}: {}", s.says(LINE));
        assert!(!s.says(LINE).contains("answered"), "nothing of it is yet: {}", s.says(LINE));
        assert!(!s.window.ui.query_all_in(line, "svg, .ico").unwrap().is_empty(), "the sign of its agent");
        let high = s.rect(line)[3];
        assert!((28.0..=40.0).contains(&high), "one line: {high}");
        assert!(is_in_box(&s), "{says}: what is typed next goes into the box");
        let now = (heard(&s), mark(&s, it), s.window.nova.desk.questions(it).len());
        assert_eq!(now, was, "{says}: nobody hears of it, and its session still needs somebody");
        s.press_with(line, PointerButton::Primary);
        s.run(600.0);
        is_whole(&s);
        assert_eq!(s.says(WHOLE), whole, "{says}");
    }
}

/// A click beside it is none at it.
#[test]
fn a_click_beside_it_does_nothing() {
    for steps in [ONE.to_owned(), FOUR.to_owned(), plan()] {
        let mut s = waits(&steps);
        for beside in [".talk-scroll", ".box"] {
            let [x, y, w, _] = s.rect(s.all(beside)[0]);
            s.press_at(x + w / 2.0, y + 12.0, PointerButton::Primary);
            s.run(300.0);
            is_whole(&s);
        }
    }
}

/// Where the keyboard is in it. Out of the box Escape is for the agent, as always.
#[test]
fn escape_in_it_puts_it_aside_and_held_on_it_stops_nobody() {
    for steps in [FOUR.to_owned(), card(), format!("hold first\n{}", plan()), ONE.to_owned(), LEAVE.to_owned()] {
        let s = &mut if steps.starts_with("hold first") {
            let mut s = Screen::new();
            s.say(&format!("{}\nhold", plan()));
            stands(&mut s);
            s
        } else {
            waits(&steps)
        };
        s.window.nova.focus_box();
        s.run(100.0);
        s.key(Key::Tab, NO);
        assert!(is_in(s, WHOLE), "{steps}");
        s.holds(Key::Escape, NO, false);
        for _ in 0..8 {
            s.holds(Key::Escape, NO, true);
        }
        s.lets_go(Key::Escape, NO);
        s.run(300.0);
        is_line(s);
        assert!(is_in_box(s), "{steps}");
        let it = thing(s);
        assert!(!s.window.nova.desk.asks_stop(it), "{steps}: held it says no word to its agent");
        // And back with the keys alone: it stands before the box.
        s.key(Key::Tab, NO);
        assert!(
            is_in(s, LINE),
            "{steps}: {:?}",
            s.window.ui.focused().map(|it| s.window.ui.attr(it, "class").cloned())
        );
        s.key(Key::Enter, NO);
        s.run(600.0);
        is_whole(s);
        assert!(is_in(s, WHOLE), "{steps}: the keyboard is in it again");
    }
}

#[test]
fn how_far_one_got_stands_in_the_line_and_comes_back_with_it() {
    let mut s = waits(FOUR);
    hit(&mut s, ".ask-body.is-open .ask-one", 1);
    s.run(300.0);
    assert_eq!(open(&s), "Who cuts them?");
    aside(&mut s);
    assert_eq!(s.says(LINE), "4 questions1 of 4 answered");
    back(&mut s);
    assert_eq!((open(&s), lines(&s)[0].as_str()), ("Who cuts them?".into(), "Which paper?: Cream"));
    // Several of one question.
    let mut s = waits(MANY);
    hit(&mut s, ".question .answers .pill", 1);
    hit(&mut s, ".question .answers .pill", 2);
    aside(&mut s);
    assert_eq!(s.says(LINE), "Which pages?2 picked");
    back(&mut s);
    assert_eq!(s.each(".question .pill.on"), ["Opening hours", "Contact"]);
}

/// A long question scrolls, and its bar came over the button. It stays at its place, and a press on it is one.
#[test]
fn a_long_question_has_it_in_reach() {
    let long = format!("ask {}", "rm -r a-folder-with-a-long-name && ".repeat(40));
    let mut s = waits(&long);
    let [all, button] = [".question", MINIMIZE].map(|it| s.rect(s.one(it)));
    assert!(button[0] + button[2] <= all[0] + all[2] && button[1] >= all[1], "{all:?} {button:?}");
    s.wheel(".question-words", 200.0);
    s.run(200.0);
    assert_eq!(s.rect(s.one(MINIMIZE)), button);
    aside(&mut s);
}

/// What one wrote in a field of it, and where the caret stood.
#[test]
fn the_keyboard_is_where_it_was() {
    let mut s = waits("say Two things.\nalso Which word stands on it? Easter, Spring\nfree How many? 100, 200");
    let field = s.all(".ask-body.is-open .ask-own")[0];
    s.press_with(field, PointerButton::Primary);
    s.types("Hello");
    s.window.ui.select_input_range(field, 3, 3);
    s.key(Key::Escape, NO);
    s.run(400.0);
    is_line(&s);
    back(&mut s);
    assert!(is_in(&s, ".ask-own"));
    s.types("X");
    assert_eq!(s.typed(".ask-body.is-open .ask-own"), "HelXlo");
}

/// One sees no answer to it, so no word is one. That holds for a permission above all.
#[test]
fn words_in_the_box_answer_nothing_that_was_put_aside() {
    for (steps, words) in [(LEAVE, "yes"), (ONE, "1"), (FOUR, "1"), (LEAVE, "And the prices?")] {
        let mut s = waits(steps);
        let (it, open) = (thing(&s), s.window.nova.desk.questions(thing(&s)).len());
        aside(&mut s);
        s.types(words);
        s.run(100.0);
        assert!(s.all(".answers-to, .is-answer, .lit-one").is_empty(), "{words}: {}", s.says(".with"));
        s.key(Key::Enter, NO);
        s.run(400.0);
        assert!(s.typed(".box .field").is_empty(), "{words} went to the agent");
        assert_eq!(s.window.nova.desk.questions(it).len(), open, "{words} is no answer");
        assert_eq!(s.all(LINE).len(), 1, "{words}: and it waits on");
        assert!(s.text().contains(words), "{words} stands in the talk or waits for its agent");
    }
}

/// The second click of two, and an Enter that is held, were for the line.
#[test]
fn what_opens_it_answers_nothing() {
    for steps in [LEAVE, ONE, FOUR] {
        let mut s = waits(steps);
        let (it, open) = (thing(&s), s.window.nova.desk.questions(thing(&s)).len());
        for (x, y) in [0.1, 0.3, 0.5, 0.7, 0.9].map(|part| (part, 0.5)) {
            aside(&mut s);
            let [lx, ly, w, h] = s.rect(s.one(LINE));
            let (x, y) = (lx + w * x, ly + h * y);
            s.press_at(x, y, PointerButton::Primary);
            s.press_at(x, y, PointerButton::Primary);
            s.run(600.0);
            assert_eq!(s.window.nova.desk.questions(it).len(), open, "{steps}: at {x} {y}");
            is_whole(&s);
        }
        aside(&mut s);
        s.key(Key::Tab, NO);
        assert!(is_in(&s, LINE), "{steps}");
        s.holds(Key::Enter, NO, false);
        for _ in 0..30 {
            s.holds(Key::Enter, NO, true);
        }
        s.lets_go(Key::Enter, NO);
        s.run(600.0);
        assert_eq!(s.window.nova.desk.questions(it).len(), open, "{steps}: an Enter that is held allows nothing");
        is_whole(&s);
    }
}

#[test]
fn it_waits_as_it_was_on_another_tab_and_after_the_window_starts_again() {
    let mut s = waits(FOUR);
    hit(&mut s, ".ask-body.is-open .ask-one", 1);
    aside(&mut s);
    let it = thing(&s);
    s.window.nova.act(|d| d.new_tab(nova_desk::Strip::Agent));
    s.run(300.0);
    assert!(s.all(LINE).is_empty());
    s.window.nova.act(|d| d.go(View::Thing(it)));
    s.run(400.0);
    assert_eq!(s.says(LINE), "4 questions1 of 4 answered");
    let mut s = s.again();
    s.until("the line", |s| !s.all(LINE).is_empty());
    s.run(400.0);
    is_line(&s);
    assert_eq!(s.says(LINE), "4 questions1 of 4 answered");
    back(&mut s);
    assert_eq!(s.each(".ask-line b").len(), 3);
    assert!(lines(&s).contains(&"Which paper?: Cream".into()) || on(&s) == ["Cream"], "{:?} {:?}", lines(&s), on(&s));
}

/// One that comes meanwhile was not put aside by anybody. It shows itself, and the keyboard stays where it is.
#[test]
fn another_one_shows_itself_and_says_that_one_waits() {
    let mut s = waits("say First.\nalso Which paper? White, Cream\nhold\nask rm -r old");
    aside(&mut s);
    s.types("And the");
    s.goes_on("go");
    s.until("the other one", |s| s.says(WHOLE).contains("rm -r old"));
    s.run(600.0);
    assert_eq!((s.all(WHOLE).len(), s.all(LINE).len()), (1, 0));
    assert!(s.says(WHOLE).contains("1 more"), "{}", s.says(WHOLE));
    assert!(is_in_box(&s) && s.typed(".box .field") == "And the", "nobody who writes is led away");
    s.press(MINIMIZE);
    s.run(400.0);
    assert!(s.says(LINE).contains("2 questions"), "{}", s.says(LINE));
}

/// The row that is left of a card in the talk and the line over the box lead to the same one.
#[test]
fn its_row_in_the_talk_opens_the_same_card() {
    const ROW: &str = ".talk-scroll .ask-away";
    let mut s = waits(&card());
    hit(&mut s, ".over-card .ask-one", 1);
    aside(&mut s);
    assert!(s.says(ROW).starts_with("Before I begin"), "{}", s.says(ROW));
    s.press(ROW);
    s.run(600.0);
    is_whole(&s);
    assert!(is_in(&s, ".over-card"));
    assert_eq!(on(&s), ["Small"]);
    // It waits behind the next message and after its agent is through as well.
    aside(&mut s);
    s.say("And the prices?");
    s.goes_on("go");
    s.until("its answer", |s| s.window.nova.desk.running().is_empty());
    // A card that is not the last word of its turn folds with the steps of that, and then the line alone leads to it.
    s.until("its turn folded", |s| s.all(ROW).is_empty());
    s.run(600.0);
    is_line(&s);
    s.press(LINE);
    s.run(600.0);
    is_whole(&s);
    s.press(SEND);
    s.until("it was sent", |s| s.all(WHOLE).is_empty());
    s.run(600.0);
    assert!(s.all(LINE).is_empty() && s.all(MINIMIZE).is_empty());
}

/// Its agent is through, so it stands in the talk and folds there.
#[test]
fn a_card_in_the_talk_folds_where_it_stands_and_says_nothing() {
    let mut s = waits_in_talk();
    let was = heard(&s);
    hit(&mut s, ".ask-body.is-open .ask-one", 1);
    s.press(MINIMIZE);
    s.run(500.0);
    assert_eq!((s.says(".ask-away"), heard(&s)), ("Before I begin1 of 5 answered".into(), was.clone()));
    assert!(is_in_box(&s) && s.all("[data-does=not-now]").is_empty());
    let mut s = s.again();
    s.until("the talk", |s| !s.all(".ask-away").is_empty());
    s.run(400.0);
    assert_eq!(s.says(".ask-away"), "Before I begin1 of 5 answered", "also after a new start");
    s.press(".ask-away");
    s.run(500.0);
    assert_eq!((on(&s), heard(&s)), (vec!["Small".into()], was));
}

fn waits_in_talk() -> Screen {
    let mut s = Screen::new();
    s.say(&format!("say {}", EASTER.replace('\n', "\\n")));
    s.until("it asks", |s| !s.all(SEND).is_empty() && s.window.nova.desk.running().is_empty());
    s.run(300.0);
    s
}

/// What is answered elsewhere, or stopped, leaves no line.
#[test]
fn when_its_question_is_over_the_line_goes() {
    for steps in [FOUR, LEAVE, ONE] {
        let mut s = waits(steps);
        aside(&mut s);
        let it = thing(&s);
        s.window.nova.act(|d| d.stop(it));
        s.until("the line goes", |s| s.all(LINE).is_empty());
        s.run(400.0);
        assert!(s.all(WHOLE).is_empty(), "{steps}");
    }
}

/// Who reads further up sees nothing move, and who reads the end no more than by the line.
#[test]
fn nobody_who_reads_is_moved_by_it() {
    let before =
        format!("say {}\n", (0..60).map(|n| format!("Line {n} of what it found.")).collect::<Vec<_>>().join("\\n\\n"));
    // Where one sees it, with all that it was scrolled.
    let stands = |s: &Screen, it| s.window.ui.rect_now(it).raw().y;
    // What its agent says on the way to a plan folds when it is done, and a talk that fits on its page has nothing further up.
    let all = [ONE, FOUR, LEAVE].map(|it| format!("{before}{it}"));
    for steps in all.into_iter().chain([format!("{}\n{before}", plan())]) {
        for up in [true, false] {
            let mut s = waits(&steps);
            // Whoever is done folds what they said on the way, and that is nothing of this.
            s.run(3000.0);
            // What waits is high and lies over the middle of it. A message of one's own stands at the top, so the end is not there yet.
            let [x, y, wide, _] = s.rect(s.one(".talk-scroll"));
            for dy in if up { vec![9000.0, -900.0] } else { vec![9000.0] } {
                let (x, y, mods) = (x + wide / 2.0, y + 60.0, NO);
                let (phase, momentum) = Default::default();
                s.does(InputEvent::Wheel { x, y, dx: 0.0, dy, precise: true, phase, momentum, mods });
                s.run(900.0);
            }
            let [_, top, _, high] = s.rect(s.one(".talk-scroll"));
            let rows = s.all(".answer p").into_iter().map(|it| (s.window.ui.text_content(it), stands(&s, it)));
            let rows: Vec<_> = rows.filter(|it| (top + 40.0..top + high / 2.0).contains(&it.1)).collect();
            let in_sight = |what: &str| rows.iter().any(|it| it.0.starts_with(what));
            assert!(!rows.is_empty() && !in_sight("Line 1 "), "{steps} {up}: one is in the middle of it or at its end");
            let (row, was) = rows.last().cloned().unwrap();
            // Its row can be drawn anew, so it is found by its words.
            let at = |s: &Screen| {
                let it = s.all(".answer p").into_iter().find(|it| s.window.ui.text_content(*it) == row);
                stands(s, it.expect("its row"))
            };
            for (press, most) in [(MINIMIZE, if up { 0.5 } else { 44.0 }), (LINE, 0.5)] {
                let was = if press == LINE { at(&s) } else { was };
                s.press(press);
                for _ in 0..60 {
                    s.frame();
                    let by = (at(&s) - was).abs();
                    assert!(by <= most, "{steps} {up} {press}: {by}");
                }
            }
            is_whole(&s);
        }
    }
}

/// In Nova's own talk a question is a bubble. It waits there in the same way.
#[test]
fn a_question_of_nova_waits_as_a_line_too() {
    let mut s = messenger();
    s.say(ONE);
    stands(&mut s);
    aside(&mut s);
    assert_eq!(s.says(LINE), "Which paper?");
    back(&mut s);
}

/// A helper asks at the box of the one whom it helps. The line has the sign of who waits, and the helper hears nothing.
#[test]
fn a_question_of_a_helper_waits_at_the_box_of_its_session() {
    let mut s = helpers_asking(1);
    let (to, by) = (thing(&s), s.window.nova.desk.who_asks(thing(&s)));
    assert_ne!(to, by);
    aside(&mut s);
    assert_eq!((s.window.nova.desk.questions(by).len(), mark(&s, by)), (1, Mark::Asks));
    back(&mut s);
    assert_eq!(s.each(".question .answers .pill").len(), 3);
}

/// With less motion it is there and gone at once, and nothing slides.
#[test]
fn with_less_motion_it_is_there_at_once() {
    for steps in [ONE.to_owned(), FOUR.to_owned(), plan()] {
        let mut s = waits(&steps);
        s.window.ui.set_reduced_motion(true);
        for (press, comes) in [(MINIMIZE, LINE), (LINE, WHOLE)] {
            s.press(press);
            s.moment();
            let it = s.one(comes);
            let first = s.window.ui.rect_now(it).raw();
            s.run(600.0);
            let last = s.window.ui.rect_now(it).raw();
            assert!(
                (first.y - last.y).abs() < 0.5 && (first.h - last.h).abs() < 0.5,
                "{steps}: {comes}: {first:?} {last:?}"
            );
        }
    }
}
