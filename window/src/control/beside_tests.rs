//! The Inbox beside a session: over its box or at its side, and one Inbox in both places.

use nova_brain::Brain;
use nova_desk::{HERE, View};
use nova_model::{Decided, Decision, DecisionId, Down, Row, ThingId};
use stencil_ui::{Key, Modifiers, NodeId, PointerButton};

use super::came::tests::letters;
use super::came::tests::pulled::Film;
use crate::nova::box_id;
use crate::tests::Screen;

const FOUR: [(&str, &str, bool); 4] = [
    ("Ada", "Paper for the spring list", true),
    ("Bo", "Plums", true),
    ("Cleo", "The lease", true),
    ("Dan", "Paid twice", true),
];

/// It may have had an answer there, or have been cleared.
const ELSEWHERE: &str = "This was answered or cleared on another device.";

fn plain(s: &mut Screen, key: Key) {
    s.key(key, Modifiers::default());
    s.run(300.0);
}

/// The key that opens and closes it.
fn asks(s: &mut Screen) {
    s.key(Key::Char('i'), Modifiers { primary: true, ..Modifiers::default() });
    s.run(400.0);
}

fn sized(s: &mut Screen, wide: f32) {
    s.window.ui.set_viewport(wide, 900.0, 1.0);
    s.run(500.0);
}

/// With the room for both it stands at the side, and with less over the box.
fn stands(s: &mut Screen, side: bool) {
    sized(s, if side { 1440.0 } else { 900.0 });
}

fn at(side: bool) -> (usize, usize) {
    if side { (0, 1) } else { (1, 0) }
}

/// Only this pane, and all back.
fn alone(s: &mut Screen) {
    s.key(Key::Enter, Modifiers { primary: true, shift: true, ..Modifiers::default() });
    s.run(600.0);
}

/// Four letters, and a session that has answered.
fn session() -> (Screen, ThingId) {
    session_of(|data| letters(data, &FOUR))
}

fn session_of(before: impl FnOnce(&std::path::Path)) -> (Screen, ThingId) {
    let mut s = Screen::with(before);
    sized(&mut s, 1440.0);
    let of = says(&mut s);
    (s, of)
}

/// One session asks, and another one is in front.
fn asked_by_another() -> (Screen, ThingId, ThingId) {
    asked("free Left, Right")
}

fn asked(what: &str) -> (Screen, ThingId, ThingId) {
    let mut s = Screen::with(|data| letters(data, &FOUR));
    sized(&mut s, 1440.0);
    s.say(what);
    // Several at once stand on a card.
    s.until("a question", |s| [".question", ".over-card"].iter().any(|it| !s.all(it).is_empty()));
    let one = s.window.nova.here().unwrap();
    s.press("#new-tab");
    let other = says(&mut s);
    (s, one, other)
}

/// Own words to its question, with the caret after the first of them.
fn begins(s: &mut Screen, one: ThingId) {
    s.until("its lines", |s| s.all(".small .mail-one").len() == 5);
    s.press_with(s.one(&format!("[id=\"mail-need-{one}\"]")), PointerButton::Primary);
    s.until("the question", |s| !s.all(".small #own-words").is_empty());
    s.press(".small #own-words");
    s.types("Neither of them");
    let words = s.one(".small #own-words");
    s.window.ui.select_input_range(words, 7, 7);
}

fn says(s: &mut Screen) -> ThingId {
    s.say("say Good");
    s.until("an answer", |s| s.says(".answer").contains("Good"));
    let of = s.window.nova.here().unwrap();
    s.until("it rests", |s| !s.window.nova.desk.paper(of).works);
    s.run(300.0);
    of
}

/// Where it stands. One that fades is none.
fn over(s: &Screen) -> Vec<NodeId> {
    s.all(".over-inbox:not(.bye) .small")
}

fn aside(s: &Screen) -> Vec<NodeId> {
    s.all(".pane .inside > .small")
}

fn places(s: &Screen) -> (usize, usize) {
    (over(s).len(), aside(s).len())
}

fn field(s: &Screen, of: ThingId) -> NodeId {
    s.window.ui.get_element_by_id(&box_id(of)).unwrap()
}

fn has_keys(s: &Screen, what: &str) -> bool {
    s.window.ui.focused().is_some_and(|it| s.window.ui.closest(it, what).is_some())
}

/// A letter for which an answer was begun, so that one can write it here.
fn asks_for_an_answer(s: &mut Screen) -> DecisionId {
    let id = DecisionId::new();
    let mut card = Decision::new(id, "mail", "Which day suits you?", "They want an answer.", s.window.nova.desk.now());
    (card.from, card.replies, card.rev) = ("Elif".into(), true, 10);
    card.whole = "We could do Monday or Tuesday.\n\n".repeat(40);
    let rows = vec![Row::Decision(card)];
    s.window.nova.act(|d| d.hear(HERE, Down::Rows { rev: 10, rows, anew: false }));
    s.run(200.0);
    id
}

/// Where two have no room the key opens it over the box, as high as what is in it, and neither the box nor the talk moves.
#[test]
fn the_key_opens_it_over_the_box_and_the_box_stays_where_it_is() {
    let (mut s, of) = session();
    stands(&mut s, false);
    let paper = s.one(&format!("[id=\"paper-{of}\"]"));
    let before = s.rect(paper);
    asks(&mut s);
    s.until("its lines", |s| s.all(".small .mail-one").len() == 4);
    s.run(400.0);
    assert_eq!(places(&s), (1, 0));
    assert_eq!(s.window.nova.desk.front(), View::Thing(of), "the session stays in front");
    assert_eq!(s.rect(paper), before);
    let it = s.rect(over(&s)[0]);
    assert!(
        it[1] + it[3] <= before[1] + 1.0 && [it[0], it[2]] == [before[0], before[2]],
        "it ends at the box: {it:?} over {before:?}"
    );
    let last = s.rect(s.all(".small .mail-one")[3]);
    assert!(last[1] + last[3] <= it[1] + it[3] + 0.5, "all four are in sight: {last:?} in {it:?}");
    let under = it[1] + it[3] - last[1] - last[3];
    assert!(under < 40.0, "and no more room than they need: {it:?}, {last:?}");
    // What the whole Inbox has around its lines is not here, and the sign that leads to it is.
    assert!(s.all(".small .rail, .small #find-came, .small .table-head").is_empty());
    assert_eq!(s.all("#inbox-whole").len(), 1);
    asks(&mut s);
    s.run(400.0);
    assert_eq!(places(&s), (0, 0));
    assert_eq!(s.window.ui.focused(), Some(field(&s, of)));
}

/// Escape goes back one step, and then it closes. The caret is in the box where it was.
#[test]
fn escape_goes_back_one_step_then_closes_and_the_caret_is_where_it_was() {
    for side in [false, true] {
        let (mut s, of) = session();
        stands(&mut s, side);
        s.types("one two three");
        let at = field(&s, of);
        s.window.ui.select_input_range(at, 7, 7);
        let caret = |s: &Screen| s.window.ui.node(field(s, of)).input().caret();
        assert_eq!(caret(&s), "one two".len());
        asks(&mut s);
        s.until("its lines", |s| s.all(".small .mail-one").len() == 4);
        assert_eq!(places(&s), if side { (0, 1) } else { (1, 0) });
        assert!(has_keys(&s, ".small"), "the keys are for it");
        plain(&mut s, Key::Down);
        plain(&mut s, Key::Enter);
        s.until("a letter", |s| !s.all(".small .mail-open").is_empty());
        plain(&mut s, Key::Escape);
        s.run(400.0);
        assert!(s.all(".small .mail-open").is_empty() && places(&s) != (0, 0), "back at its lines");
        plain(&mut s, Key::Escape);
        s.run(400.0);
        assert_eq!(places(&s), (0, 0), "side {side}");
        assert_eq!(s.window.ui.focused(), Some(field(&s, of)));
        assert_eq!(caret(&s), "one two".len());
        s.types("!");
        assert_eq!(s.typed(&format!("[id=\"{}\"]", box_id(of))), "one two! three");
    }
}

/// Out of the field of an answer Escape leads to the letter, then to the lines, and the keys are for them all the time. What
/// sends the words stands in sight under them.
#[test]
fn out_of_an_answer_escape_goes_back_one_step_at_a_time() {
    for side in [false, true] {
        let (mut s, _) = session();
        stands(&mut s, side);
        asks_for_an_answer(&mut s);
        asks(&mut s);
        s.until("its lines", |s| s.all(".small .mail-one").len() == 5);
        plain(&mut s, Key::Char('a'));
        s.until("a field", |s| has_keys(s, "#centre-words"));
        s.run(300.0);
        let sends = s.rect(s.one(".small [data-does=\"send\"]"));
        let open = s.rect(s.one(".small .mail-open"));
        assert!(sends[1] + sends[3] <= open[1] + open[3] + 0.5, "side {side}: {sends:?} in {open:?}");
        plain(&mut s, Key::Escape);
        assert!(s.all("#centre-words").is_empty() && !s.all(".small .mail-open").is_empty(), "the letter");
        assert!(has_keys(&s, ".small"), "side {side}: the keys are for it still");
        plain(&mut s, Key::Escape);
        s.run(300.0);
        assert!(s.all(".small .mail-open").is_empty() && places(&s) != (0, 0), "its lines");
        plain(&mut s, Key::Escape);
        s.run(300.0);
        assert_eq!(places(&s), (0, 0));
    }
}

/// The words of an answer that one began, with the caret in them.
fn writes_an_answer(s: &mut Screen, side: bool, words: &str) -> DecisionId {
    let id = asks_for_an_answer(s);
    stands(s, side);
    asks(s);
    s.until("its lines", |s| s.all(".small .mail-one").len() == 5);
    plain(s, Key::Char('a'));
    s.until("a field", |s| has_keys(s, "#centre-words"));
    s.types(words);
    id
}

/// It was answered on the phone, or where it came from.
fn answered_elsewhere(s: &mut Screen, id: DecisionId, state: Decided) {
    let mut card = s.window.nova.desk.decision(id).unwrap().clone();
    (card.state, card.rev) = (state, 11);
    s.window.nova.act(|d| d.hear(HERE, Down::Rows { rev: 11, rows: vec![Row::Decision(card)], anew: false }));
    s.run(400.0);
}

/// Closed in the middle of an answer the caret is in the box where it was, as it is with a letter that is only read.
#[test]
fn closed_in_the_middle_of_an_answer_the_caret_is_where_it_was() {
    for (side, key) in [(false, true), (false, false), (true, true)] {
        let (mut s, of) = session();
        s.types("one two three");
        let at = field(&s, of);
        s.window.ui.select_input_range(at, 7, 7);
        writes_an_answer(&mut s, side, "Tuesday");
        if key {
            asks(&mut s)
        } else {
            s.press("#inbox-shut")
        }
        s.run(400.0);
        assert_eq!(places(&s), (0, 0), "side {side}, key {key}");
        assert_eq!(s.window.ui.focused(), Some(field(&s, of)), "side {side}, key {key}");
        s.types("!");
        assert_eq!(s.typed(&format!("[id=\"{}\"]", box_id(of))), "one two! three", "side {side}, key {key}");
    }
}

/// While one writes an answer the letter is answered elsewhere: the field stays with the words and the caret, one line says
/// so, and nothing lands in the box of the session. There is nothing left to send, and what is offered closes it.
#[test]
fn words_to_a_letter_that_is_answered_elsewhere_stay_where_they_are() {
    for (side, state) in [
        (false, Decided::Chosen { choice: 0, at: 1 }),
        (true, Decided::Chosen { choice: 0, at: 1 }),
        (false, Decided::Passed { at: 1 }),
    ] {
        let (mut s, of) = session();
        let id = writes_an_answer(&mut s, side, "Tuesday");
        s.run(300.0);
        let words = s.rect(s.one(".small #centre-words"));
        answered_elsewhere(&mut s, id, state.clone());
        s.types(" is good");
        let talk = format!("[id=\"{}\"]", box_id(of));
        assert_eq!(s.typed(&talk), "", "side {side}, {state:?}");
        assert_eq!(s.typed(".small #centre-words"), "Tuesday is good", "side {side}, {state:?}");
        assert_eq!(s.rect(s.one(".small #centre-words")), words, "nor does the letter over them go");
        assert_eq!(s.says(".small .need-over"), ELSEWHERE);
        assert!(s.all(".small [data-does=\"send\"]").is_empty(), "no button that does nothing");
        let (over, open) = (s.rect(s.one(".small [data-does=\"leave\"]")), s.rect(s.one(".small .mail-open")));
        assert!(over[1] + over[3] <= open[1] + open[3] + 0.5, "side {side}: {over:?} in {open:?}");
        s.shot(&format!("answered-elsewhere-{}", if side { "side" } else { "over" }));
        s.key(Key::Enter, Modifiers { primary: true, ..Modifiers::default() });
        s.run(300.0);
        assert_eq!((&*s.typed(".small #centre-words"), &*s.typed(&talk)), ("Tuesday is good", ""));
        stands(&mut s, !side);
        s.run(600.0);
        let there = (places(&s), s.typed(".small #centre-words"), s.says(".small .need-over"));
        assert_eq!(
            there,
            (at(side), "Tuesday is good".into(), ELSEWHERE.into()),
            "while one writes nothing jumps over"
        );
        plain(&mut s, Key::Escape);
        s.run(300.0);
        assert!(s.all("#centre-words").is_empty(), "side {side}: it is over");
        assert_eq!(s.all(".small .mail-one").len(), 4, "and its line went");
        assert!(has_keys(&s, ".small"), "side {side}: the keys are for the lines, and not for the box");
    }
}

/// The same with a letter of a mailbox, which stands there as a talk and goes from the lines when it is answered.
#[test]
fn words_to_a_letter_of_a_mailbox_that_is_answered_elsewhere_stay_where_they_are() {
    let post = tempfile::tempdir().unwrap();
    let (mut s, of) = session_of(|_| {});
    let letter = serde_json::json!([
        {"id": "2", "from": "The printer <p@example.com>", "subject": "Paper", "text": "Is 300 g right?"},
    ]);
    std::fs::write(post.path().join("mail.json"), letter.to_string()).unwrap();
    let server = crate::tests::server("post", post.path(), true);
    s.window.nova.act(|d| d.add_server(&server, true));
    s.until("the letter", |s| s.window.nova.desk.came_in().len() == 1);
    let id = s.window.nova.desk.came_in()[0].id;
    asks(&mut s);
    // It asks for nothing, so it is only among everything.
    s.window.nova.act(|d| d.look_for(|it| it.worth = false));
    s.until("its line", |s| s.all(".small .mail-one").len() == 1 && s.window.nova.desk.letters_as_talks() == [id]);
    s.press(".small .mail-title");
    s.until("the letter", |s| s.says(".small .mail-open").contains("300 g"));
    s.press(".small .mail-open [data-does=\"reply\"]");
    s.until("a field", |s| has_keys(s, "#centre-words"));
    s.types("Yes");
    // Not by its row here, as from the phone.
    s.window.nova.act(|d| d.decide(id, 0));
    s.until("its talk is done", |s| s.window.nova.desk.came().many() == 0);
    s.run(600.0);
    s.types(", it is");
    assert_eq!(s.typed(&format!("[id=\"{}\"]", box_id(of))), "");
    assert_eq!((&*s.typed(".small #centre-words"), &*s.says(".small .need-over")), ("Yes, it is", ELSEWHERE));
    plain(&mut s, Key::Escape);
    s.run(300.0);
    assert!(s.all("#centre-words, .small .mail-open").is_empty() && places(&s) != (0, 0), "back at the lines");
    assert!(has_keys(&s, ".small"));
}

/// With the keys in the box Escape closes it too, before it is for the agent.
#[test]
fn escape_in_the_box_closes_what_is_open_over_it() {
    let (mut s, of) = session();
    stands(&mut s, false);
    asks(&mut s);
    s.until("its lines", |s| s.all(".small .mail-one").len() == 4);
    s.press_with(field(&s, of), PointerButton::Primary);
    s.run(200.0);
    assert_eq!((s.window.ui.focused(), places(&s)), (Some(field(&s, of)), (1, 0)), "it stays while one writes");
    plain(&mut s, Key::Escape);
    s.run(400.0);
    assert_eq!(places(&s), (0, 0));
}

/// Beside the talk and back: the same letter, as far down in it, and the words of an answer with the place of the caret in them.
#[test]
fn the_other_place_keeps_the_letter_how_far_one_was_and_the_words_begun() {
    let (mut s, of) = session();
    let id = asks_for_an_answer(&mut s);
    asks(&mut s);
    s.until("its lines", |s| s.all(".small .mail-one").len() == 5);
    let one = s.one(&format!("[id=\"mail-need-{id}\"]"));
    s.press_with(one, PointerButton::Primary);
    s.until("the letter", |s| s.says(".small .mail-open").contains("Monday or Tuesday"));
    plain(&mut s, Key::Char('a'));
    s.until("a field", |s| !s.all(".small #centre-words").is_empty());
    s.run(200.0);
    s.types("Tuesday is good");
    let words = s.one(".small #centre-words");
    s.window.ui.select_input_range(words, 10, 10);
    let down = |s: &Screen| s.window.ui.node(s.one(".small .mail-open")).scroll.y;
    let (caret, was) = ("Tuesday is".len(), down(&s));
    assert!(was > 40.0, "one had to scroll to the field: {was}");
    // Nothing jumps while one writes there.
    s.press_with(field(&s, of), PointerButton::Primary);
    for side in [false, true, false] {
        stands(&mut s, side);
        assert_eq!(places(&s), at(side));
        assert_eq!(s.typed(".small #centre-words"), "Tuesday is good");
        let words = s.one(".small #centre-words");
        assert_eq!(s.window.ui.node(words).input().caret(), caret);
        assert!(down(&s) > 0.0, "it does not begin at its top again: {}", down(&s));
    }
}

/// A letter that is only read stays as far down as it was, to the point.
#[test]
fn the_place_in_a_letter_that_one_reads_goes_along() {
    let (mut s, _) = session();
    stands(&mut s, false);
    let id = asks_for_an_answer(&mut s);
    asks(&mut s);
    s.until("its lines", |s| s.all(".small .mail-one").len() == 5);
    s.press_with(s.one(&format!("[id=\"mail-need-{id}\"]")), PointerButton::Primary);
    s.until("the letter", |s| s.says(".small .mail-open").contains("Monday or Tuesday"));
    s.run(300.0);
    let open = s.one(".small .mail-open");
    s.window.ui.set_scroll(open, 0.0, 120.0);
    s.run(100.0);
    // From the edge over it to its first line.
    let down = |s: &mut Screen| {
        let [from, open] = [".small .need-from", ".small .mail-open"].map(|it| {
            let it = s.one(it);
            s.rect(it)[1]
        });
        open - from
    };
    let was = down(&mut s);
    assert!(was > 40.0, "{was}");
    stands(&mut s, true);
    assert_eq!((places(&s), down(&mut s)), ((0, 1), was));
    assert!(has_keys(&s, ".small"));
}

/// The key opens it at the side, where one reads with the talk before the eyes, and nothing has to be chosen for that. After a
/// restart nothing of it opens by itself.
#[test]
fn the_key_opens_it_at_the_side_where_there_is_room() {
    let (mut s, of) = session();
    asks(&mut s);
    assert_eq!(places(&s), (0, 1));
    assert!(s.all("#inbox-place").is_empty(), "there is one place for each room, and nothing to choose");
    // Its tab stands in the side like that of the changes, and has the keys.
    assert_eq!((s.all(".pane.on .inbox.small").len(), has_keys(&s, ".small")), (1, true));
    asks(&mut s);
    assert_eq!(places(&s), (0, 0));
    s.run(1_000.0);
    let mut s = s.again();
    sized(&mut s, 1440.0);
    assert_eq!(places(&s), (0, 0), "nothing of it opens by itself");
    s.window.nova.act(|d| d.go(View::Thing(of)));
    s.run(400.0);
    asks(&mut s);
    assert_eq!(places(&s), (0, 1));
}

/// What one reads has all of the side, and the arrows go from letter to letter.
#[test]
fn at_the_side_one_goes_letter_by_letter() {
    let (mut s, _) = session();
    asks(&mut s);
    s.until("its lines", |s| s.all(".small .mail-one").len() == 4);
    let names = s.each(".small .mail-title");
    plain(&mut s, Key::Enter);
    s.until("a letter", |s| !s.all(".small .mail-head").is_empty());
    for (n, key) in [(0, None), (1, Some(Key::Down)), (2, Some(Key::Down)), (1, Some(Key::Up))] {
        if let Some(key) = key {
            plain(&mut s, key);
        }
        s.run(300.0);
        assert_eq!(s.says(".small .mail-head"), names[n]);
        let (open, side) = (s.rect(s.one(".small .mail-open")), s.rect(aside(&s)[0]));
        assert!(open[2] > side[2] - 2.0 && open[3] > side[3] - 60.0, "{n}: {open:?} in {side:?}");
    }
    // With more room it is the same.
    sized(&mut s, 1440.0);
    alone(&mut s);
    let (open, side) = (s.rect(s.one(".small .mail-open")), s.rect(aside(&s)[0]));
    assert!(open[2] > side[2] - 2.0 && side[2] > 900.0, "{open:?} in {side:?}");
    plain(&mut s, Key::Escape);
    s.run(400.0);
    assert!(s.all(".small .mail-open").is_empty() && places(&s) == (0, 1));
}

/// One looks for something there too: the arrows go from one that was found to the next with the caret in the field, and
/// Enter twice opens it. Escape leads out of the field to all lines.
#[test]
fn one_looks_for_letters_beside_the_session_and_goes_through_them() {
    for side in [false, true] {
        let (mut s, _) = session();
        stands(&mut s, side);
        asks(&mut s);
        s.until("its lines", |s| s.all(".small .mail-one").len() == 4);
        plain(&mut s, Key::Char('/'));
        let caret = |s: &Screen| s.window.ui.focused() == Some(s.one(".small #find-came"));
        assert!(caret(&s), "side {side}");
        s.types("pl");
        s.until("one is left", |s| s.all(".small .mail-one").len() < 4);
        let names = s.each(".small .mail-title");
        plain(&mut s, Key::Down);
        s.run(300.0);
        assert!(caret(&s), "one writes on");
        assert!(s.all(".small .mail-open").is_empty(), "it would lie over what was found");
        plain(&mut s, Key::Enter);
        plain(&mut s, Key::Enter);
        assert_eq!(Some(&s.says(".small .mail-head")), names.last(), "side {side}");
        // From what one reads too the key leads to the field, where one writes on.
        if !side {
            plain(&mut s, Key::Escape);
        }
        plain(&mut s, Key::Char('/'));
        assert!(s.all(".small .mail-open").is_empty() && s.all(".small .mail-one").len() == names.len());
        assert!(caret(&s), "side {side}");
        s.types("ums");
        s.until("that one", |s| s.each(".small .mail-title") == ["Plums"]);
        plain(&mut s, Key::Escape);
        s.until("all of them", |s| s.all(".small .mail-one").len() == 4);
        assert!(s.all(".small #find-came").is_empty() && has_keys(&s, ".small"), "side {side}");
        assert_ne!(places(&s), (0, 0));
    }
}

/// What one looks for is no answer that one writes: with the width it goes to the place that fits, as all of the Inbox, with
/// its word, its caret and what was found.
#[test]
fn while_one_looks_for_letters_the_width_says_where_the_inbox_is_too() {
    let (mut s, _) = session();
    asks(&mut s);
    s.until("its lines", |s| s.all(".small .mail-one").len() == 4);
    plain(&mut s, Key::Char('/'));
    s.types("p");
    s.until("those that fit", |s| s.all(".small .mail-one").len() < 4);
    let caret = |s: &Screen| s.window.ui.focused() == Some(s.one(".small #find-came"));
    for (wide, is) in [(900.0, (1, 0)), (1440.0, (0, 1)), (900.0, (1, 0))] {
        sized(&mut s, wide);
        assert_eq!((places(&s), s.typed(".small #find-came")), (is, "p".into()), "at {wide}");
        assert!(caret(&s), "at {wide}");
    }
    // A letter that one reads there goes on with the line, or the one would not be the other.
    plain(&mut s, Key::Down);
    sized(&mut s, 1440.0);
    plain(&mut s, Key::Enter);
    plain(&mut s, Key::Enter);
    let read = s.says(".small .mail-head");
    sized(&mut s, 900.0);
    plain(&mut s, Key::Down);
    s.run(300.0);
    assert!(
        !read.is_empty() && !s.says(".small .mail-head").is_empty() && s.says(".small .mail-head") != read,
        "{read}"
    );
    plain(&mut s, Key::Char('/'));
    s.types("lums");
    s.until("that one", |s| s.each(".small .mail-title") == ["Plums"]);
    // Asked for there it is there too.
    plain(&mut s, Key::Escape);
    plain(&mut s, Key::Char('/'));
    assert!(caret(&s) && places(&s) == (1, 0));
}

/// Where the side does not fit it is over the box, and at the side again with the room.
#[test]
fn with_too_little_room_it_is_over_the_box_and_at_the_side_again_with_more() {
    let (mut s, of) = session();
    asks(&mut s);
    assert_eq!(places(&s), (0, 1));
    sized(&mut s, 900.0);
    assert_eq!(places(&s), (1, 0), "at 900");
    assert!(s.rect(s.one(".left"))[2] > 100.0, "the list is open");
    sized(&mut s, 1440.0);
    assert_eq!(places(&s), (0, 1), "at 1440");
    // Opened where there is no room for the side.
    asks(&mut s);
    sized(&mut s, 900.0);
    asks(&mut s);
    assert_eq!(places(&s), (1, 0));
    // Who writes in the box goes on writing there.
    s.press_with(field(&s, of), PointerButton::Primary);
    s.run(100.0);
    sized(&mut s, 1440.0);
    assert_eq!((places(&s), s.window.ui.focused()), ((0, 1), Some(field(&s, of))));
}

/// Nothing jumps over while one writes in it.
#[test]
fn while_one_writes_in_it_a_narrower_window_does_not_move_it() {
    let (mut s, _) = session();
    let id = asks_for_an_answer(&mut s);
    asks(&mut s);
    s.until("its lines", |s| s.all(".small .mail-one").len() == 5);
    s.press_with(s.one(&format!("[id=\"mail-need-{id}\"]")), PointerButton::Primary);
    s.until("the letter", |s| !s.all(".small .mail-open").is_empty());
    plain(&mut s, Key::Char('a'));
    s.until("a field", |s| !s.all(".small #centre-words").is_empty());
    s.run(200.0);
    s.types("Tues");
    sized(&mut s, 900.0);
    assert_eq!(places(&s), (0, 1));
    s.types("day");
    assert_eq!(s.typed(".small #centre-words"), "Tuesday");
    // The caret goes out of it.
    plain(&mut s, Key::Escape);
    s.run(600.0);
    assert_eq!(places(&s), (1, 0));
}

/// Who listens hears one Inbox, in both places. At the side a tab leads to it, as to the changes.
#[test]
fn one_listens_and_hears_one_inbox() {
    let (mut s, _) = session();
    let heard = |s: &Screen| {
        let all = s.all(".panes [aria-label=\"Inbox\"]:not([role=\"tab\"])");
        all.into_iter().filter(|it| s.window.ui.closest(*it, ".bye").is_none()).count()
    };
    stands(&mut s, false);
    asks(&mut s);
    assert_eq!((places(&s), heard(&s)), ((1, 0), 1));
    stands(&mut s, true);
    assert_eq!((places(&s), heard(&s)), ((0, 1), 1));
    // In another session it is that one Inbox, too.
    s.press("#new-tab");
    let other = says(&mut s);
    asks(&mut s);
    assert_eq!((places(&s), heard(&s)), ((0, 1), 1));
    assert!(s.window.nova.desk.session_here() == Some(other) && s.all(".pane.on .inbox.small").len() == 1);
    let tabs = s.window.nova.desk.tabs().len();
    let every: usize = (0..tabs)
        .map(|n| {
            s.window.nova.act(|d| d.run(nova_desk::Command::Tab(n as u8 + 1)));
            s.run(300.0);
            places(&s).0 + places(&s).1
        })
        .sum();
    assert_eq!(every, 1);
}

/// G puts it into the box of the talk beside it, from both places. Nothing is sent, and what went with it says so after.
#[test]
fn a_letter_is_given_to_the_session_beside_it() {
    for side in [false, true] {
        let (mut s, of) = session();
        stands(&mut s, side);
        asks(&mut s);
        s.until("its lines", |s| s.all(".small .mail-one").len() == 4);
        let sessions = s.window.nova.desk.tabs().len();
        let about = s.says(".small .mail-row.here .mail-title");
        assert!(
            s.says(".small .mail-row.here").contains("Send to this session"),
            "{}",
            s.says(".small .mail-row.here")
        );
        plain(&mut s, Key::Char('g'));
        s.run(300.0);
        let paper = format!("[id=\"paper-{of}\"]");
        assert!(s.says(&paper).contains(&about), "{about} in {}", s.says(&paper));
        assert_eq!((s.window.nova.desk.paper(of).files.len(), s.window.ui.focused()), (1, Some(field(&s, of))));
        assert_eq!(s.window.nova.desk.tabs().len(), sessions, "no other session");
        assert!(!s.says(".small").contains("In this session"), "it is not sent yet");
        s.types("say Thanks");
        plain(&mut s, Key::Enter);
        s.until("its line says it", |s| s.says(".small").contains("In this session"));
    }
}

/// Pulled into the box it is as with G: the caret is there for the words that go with it, from both places.
#[test]
fn a_letter_that_is_pulled_into_the_box_has_the_caret_beside_it() {
    for side in [false, true] {
        let (mut s, of) = session();
        stands(&mut s, side);
        asks(&mut s);
        s.until("its lines", |s| s.all(".small .mail-one").len() == 4);
        s.run(200.0);
        let (line, paper) = (s.all(".small .mail-one .mail-who")[1], s.one(&format!("[id=\"paper-{of}\"]")));
        let (from, to) = (s.middle(line), s.middle(paper));
        s.pulls(from, to);
        s.run(400.0);
        assert_eq!((places(&s), s.window.nova.desk.paper(of).files.len()), (if side { (0, 1) } else { (1, 0) }, 1));
        assert_eq!(s.window.ui.focused(), Some(field(&s, of)), "side {side}");
    }
}

/// From its four lines into the box. Something new waits from then on, but not before all of the mail was looked at, and a
/// slow computer needs a moment for that.
fn goes_to_the_box(s: &mut Screen, of: ThingId) {
    s.until("its lines", |s| s.all(".small .mail-one").len() == 4);
    s.press_with(field(s, of), PointerButton::Primary);
    s.until("all of it was looked at", |s| s.window.nova.desk.is_all_looked());
    s.run(100.0);
}

/// While one writes no line comes in, and one word at the head says how many wait.
#[test]
fn while_one_writes_nothing_moves_and_its_head_says_what_is_new() {
    let (mut s, of) = session();
    asks(&mut s);
    goes_to_the_box(&mut s, of);
    s.types("I am");
    s.run(100.0);
    let before = s.each(".small .mail-title");
    asks_for_an_answer(&mut s);
    s.until("one is new", |s| s.each("#came-new") == ["1 new"]);
    assert_eq!(s.each(".small .mail-title"), before);
    s.press("#came-new");
    s.until("it came in", |s| s.all(".small .mail-one").len() == 5);
    assert!(s.all("#came-new").is_empty());
    // And by itself, once the caret is out of the box.
    asks(&mut s);
    asks(&mut s);
    assert_eq!(s.all(".small .mail-one").len(), 5);
}

/// "Clear all" is for what one sees, and not for what waits behind "1 new".
#[test]
fn clear_all_leaves_what_is_only_said_to_be_new() {
    let mut folder = None;
    let (mut s, of) = session_of(|data| {
        letters(data, &FOUR);
        folder = Some(data.join("brain.db"));
    });
    asks(&mut s);
    goes_to_the_box(&mut s, of);
    s.types("I am");
    s.run(400.0);
    let now = crate::nova::now();
    let one = nova_brain::Came {
        ext: "new".into(),
        talk: "new".into(),
        title: "Plums".into(),
        handle: "bo@example.com".into(),
        name: "Bo".into(),
        at: now,
        text: "It was so.".into(),
        important: Some(true),
        ..Default::default()
    };
    nova_brain::Brain::open(&folder.unwrap()).unwrap().put("ada", &[one], None, now).unwrap();
    s.window.nova.act(|d| d.look_at_came());
    s.until("one is new", |s| s.each("#came-new") == ["1 new"]);
    s.press(".small #clear-all");
    // The press takes the caret out of the box, so it comes in by itself.
    s.until("what one saw is cleared", |s| s.each(".small .mail-title") == ["Plums"]);
    s.run(1_000.0);
    assert_eq!(s.each(".small .mail-title"), ["Plums"]);
}

/// What waited while one wrote is there in the whole Inbox.
#[test]
fn the_whole_inbox_holds_nothing_back() {
    let (mut s, of) = session();
    asks(&mut s);
    goes_to_the_box(&mut s, of);
    asks_for_an_answer(&mut s);
    s.until("one is new", |s| s.each("#came-new") == ["1 new"]);
    s.press("#inbox-whole");
    s.until("all of them", |s| s.all(".mail-one").len() == 5);
}

/// What the agent asks stays where it is under it, and with the Inbox away one answers it as before.
#[test]
fn a_question_of_the_agent_stands_under_it_and_is_answered_after() {
    let (mut s, of) = session();
    stands(&mut s, false);
    asks(&mut s);
    s.until("its lines", |s| s.all(".small .mail-one").len() == 4);
    s.press_with(field(&s, of), PointerButton::Primary);
    s.types("free Left, Right");
    plain(&mut s, Key::Enter);
    s.until("a question", |s| !s.all(".question").is_empty());
    s.run(600.0);
    assert_eq!(places(&s), (1, 0));
    let [inbox, question] = [over(&s)[0], s.one(".question")].map(|it| s.rect(it));
    assert!(inbox[1] >= 0.0 && inbox[1] + inbox[3] <= question[1] + 1.0, "{inbox:?} over {question:?}");
    plain(&mut s, Key::Escape);
    s.run(400.0);
    assert_eq!((places(&s), s.all(".question").len()), ((0, 0), 1), "only the Inbox went");
    s.press_with(field(&s, of), PointerButton::Primary);
    s.types("Left");
    plain(&mut s, Key::Enter);
    s.until("it is answered", |s| s.all(".question").is_empty());
}

/// The sign at its head opens the whole Inbox, with the letter that one read.
#[test]
fn the_whole_inbox_is_one_press_away_with_the_same_letter() {
    let (mut s, _) = session();
    asks(&mut s);
    s.until("its lines", |s| s.all(".small .mail-one").len() == 4);
    plain(&mut s, Key::Enter);
    s.until("a letter", |s| !s.all(".small .mail-head").is_empty());
    let head = s.says(".small .mail-head");
    s.press("#inbox-whole");
    s.run(500.0);
    assert_eq!((s.window.nova.desk.front(), places(&s)), (View::Control, (0, 0)));
    assert_eq!(s.says(".mail-head"), head);
    assert_eq!(s.all(".rail").len(), 1);
    // The key opens the small one only beside a session.
    asks(&mut s);
    assert_eq!((s.window.nova.desk.front(), places(&s)), (View::Control, (0, 0)));
}

/// A letter that was cleared stands at its foot for a moment, with the way back. Escape has nothing to leave there. What is
/// chosen goes first, as in the whole Inbox.
#[test]
fn escape_closes_it_also_right_after_a_letter_was_cleared() {
    for side in [false, true] {
        let (mut s, of) = session();
        stands(&mut s, side);
        asks(&mut s);
        s.until("its lines", |s| s.all(".small .mail-one").len() == 4);
        plain(&mut s, Key::Char('e'));
        s.until("one is cleared", |s| s.all(".small .mail-one").len() == 3);
        plain(&mut s, Key::Char('x'));
        assert_eq!(s.all(".small .mail-taken").len(), 1);
        plain(&mut s, Key::Escape);
        assert!(s.all(".small .mail-taken").is_empty() && places(&s) != (0, 0), "side {side}: none is chosen");
        s.until("the way back", |s| s.says(".small .inbox-bar").contains("Undo"));
        plain(&mut s, Key::Escape);
        s.run(300.0);
        assert_eq!((places(&s), s.window.ui.focused()), ((0, 0), Some(field(&s, of))), "side {side}");
    }
}

/// The menu behind the dots stays until one chose from it or closed it, and then the keys are for the Inbox again.
#[test]
fn the_menu_of_a_line_and_of_a_letter_stays_open_until_one_chose() {
    for (side, reads) in [(false, false), (false, true), (true, false), (true, true)] {
        let (mut s, _) = session();
        stands(&mut s, side);
        asks(&mut s);
        s.until("its lines", |s| s.all(".small .mail-one").len() == 4);
        let mut dots = ".small .mail-row.here [data-does=\"more\"]";
        if reads {
            plain(&mut s, Key::Enter);
            dots = ".small .mail-bar [data-does=\"more\"]";
            s.until("a letter", |s| !s.all(dots).is_empty());
            s.run(300.0);
        }
        let place = places(&s);
        s.press(dots);
        s.run(600.0);
        assert!(has_keys(&s, ".pop"), "side {side}, reads {reads}: it closed by itself");
        plain(&mut s, Key::Escape);
        s.run(400.0);
        assert_eq!((places(&s), has_keys(&s, ".small")), (place, true), "Escape closes the menu alone");
        s.press(dots);
        s.run(600.0);
        s.choose("Tomorrow");
        s.until("it is put off", |s| s.all(".small .mail-one").len() == 3);
        s.run(400.0);
        assert_eq!((places(&s), has_keys(&s, ".small")), (place, true), "side {side}, reads {reads}");
        s.press(dots);
        s.run(600.0);
        s.choose("Mark this as not important");
        s.until("it is no line here", |s| s.all(".small .mail-one").len() == 2);
        s.run(400.0);
        assert_eq!((places(&s), has_keys(&s, ".small")), (place, true), "side {side}, reads {reads}");
    }
}

/// The right button on a line opens the same menu: also over the box, which has one of its own for that button, and also
/// while one writes in the box of the talk.
#[test]
fn the_right_button_opens_the_menu_of_a_line_in_both_places() {
    let mut closed = vec![];
    for (side, writes) in [(false, false), (false, true), (true, false), (true, true)] {
        let (mut s, of) = session();
        stands(&mut s, side);
        asks(&mut s);
        s.until("its lines", |s| s.all(".small .mail-one").len() == 4);
        if writes {
            s.press_with(field(&s, of), PointerButton::Primary);
            s.run(300.0);
            assert!(!has_keys(&s, ".small"));
        }
        s.press_with(s.one(".small .mail-one.on .mail-who"), PointerButton::Secondary);
        s.run(600.0);
        if !has_keys(&s, ".pop") || !s.each(".pop:not(.closing) .mi").iter().any(|it| it == "Tomorrow") {
            closed.push((side, writes));
        }
    }
    assert!(closed.is_empty(), "at the side, and writing in the box: {closed:?}");
}

/// Opened by its name it has the keys, as when it is opened by its key.
#[test]
fn found_by_its_name_it_has_the_keys_too() {
    let (mut s, _) = session();
    s.key(Key::Char('k'), Modifiers { primary: true, ..Modifiers::default() });
    s.types("inbox beside");
    s.until("its name", |s| s.says(".hit.on").contains("Show Inbox to the side"));
    plain(&mut s, Key::Enter);
    s.until("its lines", |s| s.all(".small .mail-one").len() == 4);
    s.run(300.0);
    assert!(has_keys(&s, ".small"));
}

/// Own words to a question of an agent go along as those to a letter do, and are sent from there.
#[test]
fn own_words_to_a_question_go_along_to_the_other_place() {
    let (mut s, one, other) = asked_by_another();
    asks(&mut s);
    begins(&mut s, one);
    s.press_with(field(&s, other), PointerButton::Primary);
    for side in [false, true, false] {
        stands(&mut s, side);
        assert_eq!((places(&s), s.typed(".small #own-words")), (at(side), "Neither of them"));
    }
    let words = s.one(".small #own-words");
    s.window.ui.focus(words);
    s.types(" one");
    plain(&mut s, Key::Enter);
    s.until("the agent heard them", |s| s.log().contains("Neither of them one"));
}

/// Words that one began stand there again, wherever one was meanwhile.
#[test]
fn own_words_are_there_again_after_all_that_takes_their_field_away() {
    type Goes = fn(&mut Screen, [ThingId; 2]);
    let ways: [(&str, bool, Goes); 6] = [
        ("a window that gets narrower", true, |s, _| sized(s, 900.0)),
        ("the changes in its place", true, |s, [_, other]| {
            for view in [View::Changes(other), View::Inbox(other)] {
                s.window.nova.act(|d| d.go(view));
                s.run(400.0);
            }
        }),
        ("another session, at the side", true, goes_and_comes),
        ("another session, over the box", false, goes_and_comes),
        ("something else over the box", false, |s, [_, other]| {
            crate::plans::list(&mut s.window.nova, other, String::new());
            s.run(600.0);
            assert_eq!(places(s), (0, 0));
            s.window.nova.shut();
        }),
        ("the whole Inbox", false, |s, _| s.press("#inbox-whole")),
    ];
    let mut lost = vec![];
    for (way, side, goes) in ways {
        let (mut s, one, other) = asked_by_another();
        stands(&mut s, side);
        asks(&mut s);
        begins(&mut s, one);
        s.press_with(field(&s, other), PointerButton::Primary);
        goes(&mut s, [one, other]);
        s.run(600.0);
        if s.typed("#own-words") != "Neither of them" {
            lost.push(way);
        }
    }
    assert!(lost.is_empty(), "lost by {lost:?}");
}

fn goes_and_comes(s: &mut Screen, both: [ThingId; 2]) {
    for of in both {
        s.window.nova.act(|d| d.go(View::Thing(of)));
        s.run(400.0);
    }
}

/// What one asks Nova about a letter goes along, too, and Escape leads from there to the letter, not out of all of it.
#[test]
fn what_one_asks_nova_goes_along_and_escape_leads_back_to_the_letter() {
    let (mut s, of) = session_of(|data| {
        letters(data, &FOUR);
        Brain::open(&data.join("brain.db")).unwrap().lets_agents("ada", true).unwrap();
    });
    s.until("Nova is there", |s| s.window.nova.desk.nova().is_some());
    asks(&mut s);
    s.until("its lines", |s| s.all(".small .mail-one").len() == 4);
    plain(&mut s, Key::Enter);
    s.until("where one asks", |s| !s.all(".small #ask-came").is_empty());
    s.press(".small #ask-came");
    s.types("What does");
    s.press_with(field(&s, of), PointerButton::Primary);
    for side in [false, true] {
        stands(&mut s, side);
        assert_eq!((places(&s), s.typed(".small #ask-came")), (at(side), "What does"));
    }
    s.press(".small #ask-came");
    plain(&mut s, Key::Escape);
    s.run(300.0);
    assert_eq!((places(&s), s.all(".small .mail-open").len()), ((0, 1), 1), "the letter is open still");
    assert!(!has_keys(&s, "#ask-came") && has_keys(&s, ".small"));
    assert_eq!(s.typed(".small #ask-came"), "What does");
}

/// The whole Inbox: the list stays in sight, and one goes from letter to letter in it.
fn reads(s: &mut Screen, line: &str) {
    s.press_with(s.one(line), PointerButton::Primary);
    s.run(400.0);
}

/// One began to ask about a letter, looked at another one and came back: the words are in the field, and typing goes on
/// behind them. They were kept, but the field stood empty, and the next letter wrote over them.
#[test]
fn what_one_asks_about_a_letter_is_there_again_after_another_letter() {
    let mut s = Screen::with(|data| {
        letters(data, &FOUR);
        Brain::open(&data.join("brain.db")).unwrap().lets_agents("ada", true).unwrap();
    });
    sized(&mut s, 1440.0);
    s.until("Nova is there", |s| s.window.nova.desk.nova().is_some());
    s.window.nova.act(|d| d.go(View::Control));
    s.until("its lines", |s| s.all(".mail-list .mail-one").len() == 4);
    let line = |s: &Screen, who: &str| {
        let all = s.all(".mail-list .mail-one").into_iter();
        let id = all.map(|it| (it, s.window.ui.text_content(it))).find(|it| it.1.contains(who)).unwrap().0;
        format!("[id=\"{}\"]", s.window.ui.attr(id, "id").and_then(|it| it.text()).unwrap())
    };
    let (one, two) = (line(&s, "Ada"), line(&s, "Bo"));
    reads(&mut s, &one);
    s.press("#ask-came");
    s.types("What does");
    reads(&mut s, &two);
    assert_eq!(s.typed("#ask-came"), "", "nothing of it stands under another letter");
    s.press("#ask-came");
    s.types("Which plums");
    reads(&mut s, &one);
    assert_eq!(s.typed("#ask-came"), "What does");
    s.press("#ask-came");
    s.key(Key::End, Modifiers::default());
    s.types(" she want");
    reads(&mut s, &two);
    assert_eq!(s.typed("#ask-came"), "Which plums");
    reads(&mut s, &one);
    assert_eq!(s.typed("#ask-came"), "What does she want");
}

/// The same of own words to the questions of two agents.
#[test]
fn own_words_to_a_question_are_there_again_after_another_question() {
    let mut s = Screen::new();
    sized(&mut s, 1440.0);
    let asks = |s: &mut Screen, what: &str| {
        s.say(what);
        s.until("a question", |s| !s.all(".question").is_empty());
        let it = s.window.nova.here().unwrap();
        s.press("#new-tab");
        format!("[id=\"mail-need-{it}\"]")
    };
    let (one, two) = (asks(&mut s, "free Left, Right"), asks(&mut s, "free Up, Down"));
    s.window.nova.act(|d| d.go(View::Control));
    s.until("both", |s| s.all(".mail-list .mail-one").len() == 2);
    for (line, words) in [(&one, "Neither"), (&two, "Sideways")] {
        reads(&mut s, line);
        assert_eq!(s.typed("#own-words"), "");
        s.press("#own-words");
        s.types(words);
    }
    for (line, words) in [(&one, "Neither"), (&two, "Sideways")] {
        reads(&mut s, line);
        assert_eq!(s.typed("#own-words"), words);
    }
}

/// An answer that opens while one writes another one has its own words, and the first one keeps those that one typed.
#[test]
fn an_answer_that_opens_beside_another_one_has_its_own_words() {
    let (mut s, _) = session();
    let one = asks_for_an_answer(&mut s);
    let two = asks_for_an_answer(&mut s);
    s.window.nova.act(|d| d.go(View::Control));
    s.run(400.0);
    let writes = |s: &mut Screen, id: DecisionId| {
        let is = super::table::Is::Asks(nova_desk::through::At::Need(nova_desk::Need::Decision(id)));
        super::beside::answers(&mut s.window.nova, is);
        s.run(400.0);
        s.until("a field", |s| s.all("#centre-words").len() == 1);
    };
    for (id, had, words) in [(one, "", "Tuesday"), (two, "", "Monday"), (one, "Tuesday", ""), (two, "Monday", "")] {
        writes(&mut s, id);
        assert_eq!(s.typed("#centre-words"), had);
        s.press("#centre-words");
        s.types(words);
    }
}

/// An agent asked two things at once. One began own words to the first, and then pressed one of its answers: the other
/// question is there to be read. The pane said that it was answered elsewhere, and had the other one only behind "Close".
#[test]
fn after_an_answer_the_next_question_stands_there_also_when_one_had_begun_own_words() {
    for side in [false, true] {
        let (mut s, one, _) = asked("also How many? Three, Four\nfree From when on? May, June");
        s.until("both", |s| s.window.nova.desk.questions(one).len() == 2);
        stands(&mut s, side);
        asks(&mut s);
        begins(&mut s, one);
        s.press(".small .need-answers [data-does=\"choice-0\"]");
        // It is there once the engine has the answer to the first.
        s.until("the next", |s| s.each(".small .mail-whole").iter().any(|it| it.contains("From when on?")));
        s.run(1000.0);
        assert!(s.all(".small .need-over").is_empty(), "side {side}, it was answered here: {}", s.says(".small"));
        assert_eq!(s.typed(".small #own-words"), "", "side {side}");
        assert!(s.says(".small .mail-whole").contains("From when on?"), "side {side}: {}", s.says(".small"));
        s.shot(&format!("next-question-{side}"));
    }
}

/// It asked two things at once. Until its engine had heard the answer to the first, the small Inbox showed its whole list, which was
/// gone again in the next moment.
#[test]
fn between_two_questions_the_small_inbox_does_not_show_its_list() {
    for side in [false, true] {
        let (mut s, one, _) = asked("also How many? Three, Four\nfree From when on? May, June");
        stands(&mut s, side);
        asks(&mut s);
        begins(&mut s, one);
        s.until("both are known", |s| s.window.nova.desk.questions(one).len() == 2);
        s.run(400.0);
        s.tap(".small .need-answers [data-does=\"choice-0\"]");
        // From the first picture after the press on, before the engine can have said anything.
        for picture in 0..30 {
            s.frame();
            let reads = s.says(".small .mail-reads .mail-whole");
            assert!(reads.contains("From when on?"), "side {side}, picture {picture}: {}", s.says(".small"));
        }
    }
}

/// The caret and what is marked are counted in letters. In most languages some of them are more than one byte.
#[test]
fn what_is_marked_in_an_answer_is_marked_there_too_in_any_language() {
    let (mut s, of) = session();
    asks_for_an_answer(&mut s);
    asks(&mut s);
    s.until("its lines", |s| s.all(".small .mail-one").len() == 5);
    plain(&mut s, Key::Char('a'));
    s.until("a field", |s| has_keys(s, "#centre-words"));
    s.types("Für Вторник passt es");
    let words = s.one("#centre-words");
    s.window.ui.select_input_range(words, 4, 11);
    let talk = field(&s, of);
    s.window.ui.focus(talk);
    stands(&mut s, false);
    let words = s.one("#centre-words");
    s.window.ui.focus(words);
    s.types("Dienstag");
    assert_eq!((places(&s), s.typed("#centre-words")), ((1, 0), "Für Dienstag passt es"));
}

/// It has no sign for what one looked for in the whole Inbox, nor for its other parts. Who comes back from there finds its
/// lines beside the session, all of them, also with the caret in the box again.
#[test]
fn back_from_the_whole_inbox_its_own_lines_stand_beside_the_session() {
    for (side, part) in [(false, "#came-memory"), (true, "#came-library"), (false, "#find-came")] {
        let (mut s, of) = session();
        stands(&mut s, side);
        asks(&mut s);
        s.until("its lines", |s| s.all(".small .mail-one").len() == 4);
        s.key(Key::Char('0'), Modifiers { primary: true, ..Modifiers::default() });
        s.run(400.0);
        s.press(part);
        s.types("Plums");
        s.run(400.0);
        s.key(Key::Char('1'), Modifiers { primary: true, ..Modifiers::default() });
        s.until("the session", |s| s.window.nova.desk.front().thing() == Some(of) && places(s) != (0, 0));
        s.run(600.0);
        assert_eq!(s.all(".small .mail-one").len(), 4, "{part}: {}", s.says(".small"));
        assert_eq!((places(&s), s.all("#came-new").len()), (if side { (0, 1) } else { (1, 0) }, 0));
    }
}

/// The letters come a moment after it opens. Who writes in the box by then finds them there, and not "4 new" over nothing.
#[test]
fn letters_that_are_on_their_way_come_in_also_while_one_writes() {
    let (mut s, of) = session();
    stands(&mut s, false);
    super::beside::come(&mut s.window.nova);
    s.window.nova.focus_box();
    s.until("its lines", |s| s.all(".small .mail-one").len() == 4);
    assert_eq!((s.window.ui.focused(), s.all("#came-new").len()), (Some(field(&s, of)), 0));
}

/// Of the sessions that stand beside each other it sends none out of sight: where it does not fit it is over the box.
#[test]
fn beside_several_sessions_it_takes_none_of_them_away() {
    let (mut s, _) = session();
    asks(&mut s);
    asks(&mut s);
    let talks = |s: &Screen| s.all(".pane .dock-in").len();
    let mut gone = vec![];
    for many in 2..=3 {
        sized(&mut s, 2100.0);
        s.key(Key::Char('d'), Modifiers { primary: true, ..Modifiers::default() });
        s.run(400.0);
        says(&mut s);
        for wide in (1300..=2100).step_by(40) {
            sized(&mut s, wide as f32);
            let before = talks(&s);
            asks(&mut s);
            s.run(300.0);
            if talks(&s) < before {
                gone.push((many, wide));
            }
            assert_ne!(places(&s), (0, 0));
            asks(&mut s);
        }
        sized(&mut s, 2100.0);
        asks(&mut s);
        assert_eq!((places(&s), talks(&s)), ((0, 1), many), "with room for all it is at the side");
        asks(&mut s);
    }
    assert!(gone.is_empty(), "so many sessions, and a window this wide: {gone:?}");
}

/// Nor Nova's own talk, where its details take room, too.
#[test]
fn beside_nova_and_its_details_it_takes_nothing_away() {
    let mut s = Screen::with(|data| letters(data, &FOUR));
    sized(&mut s, 1800.0);
    s.until("Nova is there", |s| s.window.nova.desk.nova().is_some());
    s.press("#nova-tile");
    s.run(400.0);
    s.key(Key::Char('d'), Modifiers { primary: true, ..Modifiers::default() });
    s.run(400.0);
    says(&mut s);
    for (wide, place) in [(1500.0, (1, 0)), (1800.0, (0, 1))] {
        sized(&mut s, wide);
        asks(&mut s);
        s.run(300.0);
        assert_eq!((places(&s), s.all(".pane .dock-in").len()), (place, 2), "{wide}");
        asks(&mut s);
    }
}

/// At the side it can fill the room as the changes do, by the menu of its pane and by the key that stands there. The keys stay
/// with it, and no letter opens.
#[test]
fn it_fills_the_room_and_goes_back_to_its_place() {
    let (mut s, _) = session();
    asks(&mut s);
    s.until("its lines", |s| s.all(".small .mail-one").len() == 4);
    s.run(300.0);
    let wide = |s: &mut Screen| aside(s).first().map_or(0.0, |it| s.rect(*it)[2]);
    let at_its_place = wide(&mut s);
    s.press(&format!("#more-{}", s.window.nova.desk.tab().unwrap().at));
    s.run(300.0);
    s.choose("Maximize pane");
    s.run(600.0);
    for fills in [true, false, true] {
        let now = wide(&mut s);
        let is = (places(&s), now > at_its_place + 100.0, has_keys(&s, ".small"), s.all(".small .mail-open").len());
        assert_eq!(is, ((0, 1), fills, true, 0), "{at_its_place} and now {now}");
        alone(&mut s);
    }
}

/// The key for more room is no Enter: it sends nothing that one still writes, neither to who wrote nor to an agent.
#[test]
fn more_room_for_what_one_writes_does_not_send_it() {
    let (mut s, _) = session();
    asks_for_an_answer(&mut s);
    asks(&mut s);
    s.until("its lines", |s| s.all(".small .mail-one").len() == 5);
    plain(&mut s, Key::Char('a'));
    s.until("a field", |s| has_keys(s, "#centre-words"));
    s.types("Tues");
    alone(&mut s);
    assert_eq!(s.all(".small #centre-words").len(), 1, "a letter that is sent has no field any more");
    s.types("day");
    assert_eq!((s.typed(".small #centre-words"), s.window.nova.large()), ("Tuesday", true));

    let (mut s, one, _) = asked_by_another();
    asks(&mut s);
    begins(&mut s, one);
    alone(&mut s);
    assert_eq!(s.all(".small #own-words").len(), 1, "a question that is answered has none either");
    s.types("!");
    assert_eq!((s.typed(".small #own-words"), s.window.nova.large()), ("Neither! of them", true));
}

/// A key of the window that lets all stand where it is, as the one for larger letters, takes nobody out of what they write.
#[test]
fn after_a_key_of_the_window_one_writes_on_in_the_same_words() {
    let (mut s, of) = session();
    stands(&mut s, false);
    asks_for_an_answer(&mut s);
    asks(&mut s);
    s.until("its lines", |s| s.all(".small .mail-one").len() == 5);
    plain(&mut s, Key::Char('a'));
    s.until("a field", |s| has_keys(s, "#centre-words"));
    for (key, shift, letter) in
        [('=', false, "T"), ('-', false, "u"), ('b', false, "e"), ('a', true, "s"), ('1', false, "!")]
    {
        s.key(Key::Char(key), Modifiers { primary: true, shift, ..Modifiers::default() });
        s.run(300.0);
        s.types(letter);
    }
    let talk = s.window.ui.input_value(field(&s, of)).to_owned();
    assert_eq!((places(&s), s.typed(".small #centre-words"), &*talk), ((1, 0), "Tues!", ""));
}

/// While the talk fills the room there is none at its side, so the key opens it over the box, also when it stood there. It is
/// there again with all the others.
#[test]
fn while_the_talk_fills_the_room_it_is_over_the_box() {
    let (mut s, of) = session();
    asks(&mut s);
    s.until("its lines", |s| s.all(".small .mail-one").len() == 4);
    s.press_with(field(&s, of), PointerButton::Primary);
    alone(&mut s);
    assert_eq!((places(&s), s.window.nova.large()), ((0, 0), true));
    asks(&mut s);
    assert_eq!((places(&s), s.window.nova.large(), has_keys(&s, ".small")), ((1, 0), true, true));
    alone(&mut s);
    assert_eq!((places(&s), s.window.nova.large(), has_keys(&s, ".small")), ((0, 1), false, true));
}

/// When the room changes it changes its place by itself. In front stays the session in which one is: what one says there, the
/// next words and Ctrl+W are for the same one.
#[test]
fn it_takes_the_front_from_no_other_session_when_the_room_changes() {
    let (mut s, of) = session();
    asks(&mut s);
    s.until("its lines", |s| s.all(".small .mail-one").len() == 4);
    sized(&mut s, 1300.0);
    s.key(Key::Char('d'), Modifiers { primary: true, ..Modifiers::default() });
    s.run(600.0);
    assert_eq!(places(&s), (1, 0), "beside two there is no room for a side");
    s.types("say Other");
    plain(&mut s, Key::Enter);
    s.until("an answer", |s| s.each(".answer").iter().any(|it| it.contains("Other")));
    let front = |s: &Screen| s.window.nova.desk.front().thing();
    let other = front(&s).filter(|it| *it != of).expect("the new one is in front");
    for (wide, place) in [(1300.0, (1, 0)), (1500.0, (0, 1)), (1300.0, (1, 0))] {
        sized(&mut s, wide);
        assert_eq!((places(&s), front(&s)), (place, Some(other)), "{wide}");
        assert_eq!(s.window.ui.focused(), Some(field(&s, other)), "{wide}");
    }
}

/// What lies over the window is not shut by it when the room changes, so it waits until that is away.
#[test]
fn it_shuts_nothing_that_lies_over_it_when_the_room_changes() {
    for key in [',', 'k'] {
        let (mut s, _) = session();
        asks(&mut s);
        s.until("its lines", |s| s.all(".small .mail-one").len() == 4);
        s.key(Key::Char(key), Modifiers { primary: true, ..Modifiers::default() });
        s.run(300.0);
        let over = s.window.nova.desk.over();
        assert_ne!(over, nova_desk::Over::Nothing);
        sized(&mut s, 900.0);
        assert_eq!(s.window.nova.desk.over(), over);
        plain(&mut s, Key::Escape);
        s.run(600.0);
        assert_eq!((places(&s), has_keys(&s, ".small")), ((1, 0), true), "after {over:?}");
    }
}

/// In the whole Inbox too: with the room the letter shows beside the list, and with less only the line moves.
#[test]
fn in_the_whole_inbox_the_arrows_go_through_what_was_found() {
    for wide in [1440.0, 900.0] {
        let (mut s, _) = session();
        sized(&mut s, wide);
        s.key(Key::Char('0'), Modifiers { primary: true, ..Modifiers::default() });
        s.until("its lines", |s| s.all(".mail-one").len() == 4);
        plain(&mut s, Key::Char('/'));
        s.types("words");
        s.run(600.0);
        let names = s.each(".mail-title");
        assert!(names.len() > 2, "{names:?}");
        for n in 0..2 {
            plain(&mut s, Key::Down);
            s.run(300.0);
            assert_eq!(s.window.ui.focused(), Some(s.one("#find-came")), "{wide}");
            if wide > 1000.0 {
                assert_eq!(s.says(".mail-head"), names[n]);
                assert!(s.rect(s.one(".mail-list"))[2] > 200.0, "the list is in sight");
            } else {
                assert!(s.all(".mail-open").is_empty(), "it would lie over the list");
            }
        }
    }
}

/// `NOVA_PICTURES=<folder>`: single pictures for a film.
#[test]
#[ignore = "pictures to look at"]
fn film_of_the_inbox_beside_a_session() {
    film((1440.0, 900.0));
}

#[test]
#[ignore = "pictures to look at"]
fn film_of_the_inbox_beside_a_session_at_480() {
    film((480.0, 900.0));
}

fn film(size: (f32, f32)) {
    let Some(mut film) = Film::new(&format!("27-inbox-beside-{}-", size.0), size, 2) else { return };
    let mut s = Screen::with(|data| letters(data, &FOUR));
    sized(&mut s, 1440.0);
    let first = crate::table::tests::begins(&mut s, "Receipt one cent off");
    crate::table::tests::begins(&mut s, "Berth in May");
    s.window.nova.act(|d| _ = d.set("frame", "black"));
    let narrow = size.0 < 640.0;
    film.begins(&mut s, "The Inbox beside a session");
    let key = |s: &mut Screen, key: Key, primary: bool| s.key(key, Modifiers { primary, ..Modifiers::default() });
    key(&mut s, Key::Char('i'), true);
    film.runs(&mut s, 70);
    if !narrow {
        key(&mut s, Key::Enter, false);
        film.runs(&mut s, 60);
        for _ in 0..3 {
            key(&mut s, Key::Down, false);
            film.runs(&mut s, 45);
        }
        key(&mut s, Key::Escape, false);
        film.runs(&mut s, 50);
    }
    let line = s.all(".small .mail-one .mail-who")[1];
    film.takes(&mut s, line);
    if narrow {
        film.moves(&mut s, (5.0, 420.0), 80);
        film.runs(&mut s, 100);
    }
    let to = s.middle(crate::table::tests::row_of(&s, first));
    film.moves(&mut s, to, 90);
    film.runs(&mut s, 44);
    film.lets_go(&mut s, 90);
    film.moves(&mut s, (size.0 * 0.5, size.1 * 0.6), 50);
    film.runs(&mut s, 40);
    assert_eq!(s.window.nova.desk.paper(first).files.len(), 1);
}

/// Both places in all four looks: `NOVA_PICTURES=<folder>`.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_the_inbox_beside_a_session() {
    let (mut s, of) = session();
    let id = asks_for_an_answer(&mut s);
    let each = |s: &mut Screen, name: &str| {
        for (wide, look) in [(1440.0, "night"), (1440.0, "dusk"), (1440.0, "ultra"), (1440.0, "black")]
            .into_iter()
            .chain([(2200.0, "black"), (900.0, "black"), (480.0, "black"), (480.0, "night")])
        {
            s.window.nova.act(|d| _ = d.set("frame", look));
            s.still_at(&format!("beside-{name}-{look}-{wide}"), wide, 900.0);
        }
        sized(s, 1440.0);
    };
    asks(&mut s);
    s.until("its lines", |s| s.all(".small .mail-one").len() == 5);
    each(&mut s, "list");
    s.over(s.one(&format!("[id=\"mail-need-{id}\"]")));
    s.run(600.0);
    for look in ["night", "dusk", "ultra", "black"] {
        s.window.nova.act(|d| _ = d.set("frame", look));
        s.run(200.0);
        assert_eq!(s.all("#letter-about").len(), 1, "{look}");
        s.shot(&format!("beside-about-{look}-1440"));
    }
    s.over_nothing();
    s.run(300.0);
    s.press_with(s.one(&format!("[id=\"mail-need-{id}\"]")), PointerButton::Primary);
    s.run(500.0);
    each(&mut s, "letter");
    plain(&mut s, Key::Char('a'));
    s.run(300.0);
    s.types("Tuesday is good");
    s.window.nova.act(|d| _ = d.set("frame", "black"));
    s.still_at("beside-answer-black-1440", 1440.0, 900.0);
    plain(&mut s, Key::Escape);
    plain(&mut s, Key::Escape);
    plain(&mut s, Key::Char('/'));
    s.types("p");
    s.run(600.0);
    plain(&mut s, Key::Down);
    each(&mut s, "search");
    plain(&mut s, Key::Escape);
    plain(&mut s, Key::Char('g'));
    s.window.nova.act(|d| d.go(View::Thing(of)));
    s.still_at("beside-given-black-1440", 1440.0, 900.0);
}

/// The question of an agent is answered on the phone while one writes own words to it: they went with it, and what one typed
/// next was for the session behind. When the agent had one more question, they stood under that one.
#[test]
fn own_words_to_a_question_that_is_answered_elsewhere_stay_where_they_are() {
    for (side, more) in [(false, false), (true, false), (false, true)] {
        let (mut s, one, other) = asked(if more { "free Left, Right\nfree Up, Down" } else { "free Left, Right" });
        stands(&mut s, false);
        asks(&mut s);
        begins(&mut s, one);
        stands(&mut s, side);
        s.run(300.0);
        let was = s.rect(s.one(".small #own-words"));
        let ask = s.window.nova.desk.questions(one)[0].id;
        s.window.nova.act(|d| d.answer(one, ask, nova_model::Answer::Picked(vec![0])));
        s.until("the agent heard it", |s| s.window.nova.desk.questions(one).iter().all(|it| it.id != ask));
        if more {
            s.until("its next one", |s| !s.window.nova.desk.questions(one).is_empty());
        }
        s.run(400.0);
        s.types(" one");
        let talk = format!("[id=\"{}\"]", box_id(other));
        assert_eq!(s.typed(&talk), "", "side {side}");
        assert_eq!(s.typed(".small #own-words"), "Neither one of them", "side {side}");
        assert_eq!(s.rect(s.one(".small #own-words"))[0], was[0]);
        assert_eq!(s.says(".small .need-over"), ELSEWHERE);
        assert!(s.all(".small .need-acts").is_empty(), "no button that does nothing");
        s.shot(&format!("question-answered-elsewhere-{side}-{more}"));
        plain(&mut s, Key::Enter);
        assert_eq!((&*s.typed(".small #own-words"), &*s.typed(&talk)), ("Neither one of them", ""));
        stands(&mut s, !side);
        s.run(600.0);
        assert_eq!(
            (s.typed(".small #own-words"), s.says(".small .need-over")),
            ("Neither one of them".into(), ELSEWHERE.into())
        );
        plain(&mut s, Key::Escape);
        s.run(300.0);
        // It is over, and a field that stands there now is that of its next question.
        let fields: Vec<_> =
            s.all(".small #own-words").iter().map(|at| s.window.ui.input_value(*at).to_owned()).collect();
        assert_eq!(
            (fields, s.all(".small .need-over").len()),
            (vec![String::new(); usize::from(more)], 0),
            "side {side}"
        );
        assert!(has_keys(&s, ".small"), "side {side}: the keys are for the lines, and not for the box");
    }
}

/// Sixteen letters, so that the list goes on under the edge. The newest stands on top.
fn many() -> (Screen, ThingId) {
    let names: Vec<(String, String)> = (0..16).map(|n| (format!("Writer {n}"), format!("Letter {n}"))).collect();
    session_of(move |data| {
        let all: Vec<_> = names.iter().map(|(who, title)| (&**who, &**title, true)).collect();
        letters(data, &all)
    })
}

/// How far down its list is.
fn down(s: &Screen) -> f32 {
    s.window.ui.node(s.one(".small .mail-list")).scroll.y
}

/// A press on the line with this title, where the pointer is now.
fn opens(s: &mut Screen, title: &str) {
    let line = s.all(".small .mail-one").into_iter().find(|it| s.window.ui.text_content(*it).contains(title)).unwrap();
    s.press_with(line, PointerButton::Primary);
    s.run(400.0);
}

/// Only the feed stands there, under one line with its name, the search and the filter. One press, and the letter has the whole
/// side with the way back at its top left. Back, Escape, the button for it at the mouse and two fingers lead to the feed where
/// it stood.
#[test]
fn at_the_side_stands_the_feed_and_one_press_gives_a_letter_all_of_it() {
    use stencil_ui::{InputEvent, Pointer, ScrollPhase};
    let (mut s, _) = many();
    asks(&mut s);
    s.until("its lines", |s| s.all(".small .mail-one").len() > 8);
    assert_eq!(s.each(".small .mail-title")[0], "Letter 15", "the newest is on top");
    let [head, name, find, sift] =
        [".small-head", ".small-name", "#inbox-find", ".small-head #filter-by"].map(|it| s.rect(s.one(it)));
    for it in [name, find, sift] {
        assert!(it[1] >= head[1] && it[1] + it[3] <= head[1] + head[3], "all in one line: {it:?} {head:?}");
    }
    let list = s.one(".small .mail-list");
    s.window.ui.set_scroll(list, 0.0, 180.0);
    s.run(100.0);
    let (stood, side) = (down(&s), s.rect(aside(&s)[0]));
    assert!(stood > 100.0, "{stood}");
    for way in ["back", "escape", "mouse", "fingers"] {
        opens(&mut s, "Letter 9");
        assert_eq!(s.says(".small .mail-head"), "Letter 9", "{way}");
        let (open, back) = (s.rect(s.one(".small .mail-side")), s.rect(s.one("#inbox-back")));
        assert!(
            open[2] > side[2] - 2.0 && open[3] > side[3] - 60.0,
            "{way}: it has all of the side: {open:?} {side:?}"
        );
        assert!(back[0] - side[0] < 20.0 && back[1] - side[1] < 12.0, "{way}: at the top left: {back:?} {side:?}");
        assert_eq!(s.says("#inbox-back"), "Back");
        assert!(s.all(".small .mail-back").iter().all(|it| s.rect(*it)[2] == 0.0), "{way}: one way back is enough");
        let (x, y) = s.middle(s.one(".small .mail-open"));
        match way {
            "back" => s.press("#inbox-back"),
            "escape" => plain(&mut s, Key::Escape),
            "mouse" => s.press_at(x, y, PointerButton::Back),
            _ => {
                let (pointer, mods) = (Pointer::default(), Modifiers::default());
                s.does(InputEvent::PointerMove { x, y, pointer, mods });
                for (dx, phase) in [
                    (0.0, ScrollPhase::Began),
                    (90.0, ScrollPhase::Changed),
                    (90.0, ScrollPhase::Changed),
                    (0.0, ScrollPhase::Ended),
                ] {
                    s.does(InputEvent::FingerSwipe { x, y, dx, dy: 0.0, phase });
                    s.frame();
                }
            }
        }
        s.run(500.0);
        assert!(s.all(".small .mail-side").is_empty(), "{way}: only the feed again");
        assert_eq!((down(&s), places(&s)), (stood, (0, 1)), "{way}: it stands where it stood");
        assert!(has_keys(&s, ".small"), "{way}");
    }
}

/// What a letter is about stands in a card beside its line while the pointer rests there, and at once for who comes by key. It
/// lies over no line, does not grow, and goes with the pointer and with a press.
#[test]
fn a_letter_says_what_it_is_about_beside_its_line() {
    const CARD: &str = "#letter-about";
    let (mut s, _) = session_of(|data| {
        letters(data, &FOUR);
        asks_for_a_day(data);
    });
    asks(&mut s);
    s.until("its lines", |s| s.all(".small .mail-one").len() == 5);
    let line = |s: &Screen, title: &str| {
        let all = s.all(".small .mail-one");
        all.into_iter().find(|it| s.window.ui.text_content(*it).contains(title)).unwrap()
    };
    let one = line(&s, "The visit");
    s.over(one);
    s.run(150.0);
    assert!(s.all(CARD).is_empty(), "not while the pointer only passes");
    s.run(400.0);
    let says = s.says(CARD);
    for it in ["Elif", "The visit", "Can you come on Thursday?", "ada@example.com"] {
        assert!(says.contains(it), "{it}: {says}");
    }
    let (card, row, side) = (s.rect(s.one(CARD)), s.rect(one), s.rect(aside(&s)[0]));
    assert!(card[0] + card[2] <= side[0] && card[0] >= 0.0, "beside the side: {card:?} {side:?}");
    assert!((card[1] - row[1]).abs() < 2.0, "as high as its line: {card:?} {row:?}");
    s.run(2_000.0);
    assert_eq!(s.rect(s.one(CARD)), card, "nothing comes in late");
    // The next one has its own at once.
    let next = line(&s, "Plums");
    s.over(next);
    s.run(60.0);
    assert!(s.says(CARD).contains("Plums"), "{}", s.says(CARD));
    s.press_with(next, PointerButton::Primary);
    s.run(400.0);
    assert!(s.all(CARD).is_empty(), "it is read now");
    plain(&mut s, Key::Escape);
    s.run(600.0);
    assert!(s.all(CARD).is_empty(), "one knows what was just read");
    plain(&mut s, Key::Down);
    assert!(!s.all(CARD).is_empty(), "by key each says it");
    s.over_nothing();
    plain(&mut s, Key::Escape);
    s.run(400.0);
    assert!(s.all(CARD).is_empty() && places(&s) == (0, 0));
}

/// A sixth letter that wants something.
fn asks_for_a_day(data: &std::path::Path) {
    use nova_brain::Came;
    let mut it = Brain::open(&data.join("brain.db")).unwrap();
    let now = crate::nova::now();
    let one = Came {
        ext: "day".into(),
        talk: "day".into(),
        title: "The visit".into(),
        handle: "elif@example.com".into(),
        name: "Elif".into(),
        at: now - 1_000,
        text: "Hello Ada,\n\nthe rooms are ready and the key is at the door. Can you come on Thursday?".into(),
        important: Some(true),
        ..Came::default()
    };
    it.put("ada", &[one], None, now).unwrap();
}

/// A row that an agent left in the talk opens its letter at the side of that session. Without the session in front it is the
/// whole Inbox, as before.
#[test]
fn a_row_of_an_agent_opens_its_letter_at_the_side_of_its_session() {
    use nova_model::tools::Lead;
    let (mut s, of) = session();
    asks(&mut s);
    s.until("its lines", |s| s.all(".small .mail-one").len() == 4);
    let id = s.window.nova.desk.came().talks().find(|it| it.title == "Plums").unwrap().id;
    plain(&mut s, Key::Escape);
    assert_eq!(places(&s), (0, 0));
    super::came::leads(&mut s.window.nova, Some(id.on), Some(Lead::Letter(id.n, "Plums".into())));
    s.until("the letter", |s| s.says(".small .mail-head") == "Plums");
    assert_eq!((places(&s), s.window.nova.desk.session_here()), ((0, 1), Some(of)), "the session is still there");
    super::came::leads(&mut s.window.nova, Some(id.on), Some(Lead::Inbox("lease".into())));
    s.until("what is found", |s| s.each(".small .mail-title") == ["The lease"]);
    assert_eq!(places(&s), (0, 1));
    s.window.nova.act(|d| d.go(View::Control));
    super::came::leads(&mut s.window.nova, Some(id.on), Some(Lead::Letter(id.n, "Plums".into())));
    s.until("the letter in the whole Inbox", |s| s.says(".inbox:not(.small) .mail-head") == "Plums");
}

/// Connections can stand in the other half of a tab. What was cleared beside the session goes at its time there too: the page
/// looks at the letters for its own rows, and that look is later.
#[test]
fn with_connections_in_the_other_half_the_way_back_goes_at_its_time() {
    let (mut s, of) = session();
    sized(&mut s, 2000.0);
    super::open(&mut s.window.nova, super::List::Connected);
    s.run(400.0);
    s.window.nova.act(|d| d.go(View::Thing(of)));
    s.run(300.0);
    s.key(Key::Char('d'), Modifiers { primary: true, ..Modifiers::default() });
    s.run(600.0);
    let half = s.all(".pane.on .open-here .goes");
    let it = half.into_iter().find(|it| s.window.ui.text_content(*it).contains("Connections")).unwrap();
    s.press_with(it, PointerButton::Primary);
    s.run(600.0);
    s.window.nova.act(|d| d.go(View::Thing(of)));
    asks(&mut s);
    let all: Vec<_> = s.window.nova.desk.tab().unwrap().panes().iter().map(|it| it.view).collect();
    assert!(all.contains(&View::Connections) && super::beside::session(&s.window.nova) == Some(of), "{all:?}");
    plain(&mut s, Key::Char('e'));
    s.until("the way back", |s| s.window.nova.desk.came().just.is_some());
    let until = s.window.nova.desk.came().just.as_ref().unwrap().until;
    s.until("the next look at the letters is later", |s| {
        s.window.nova.desk.came_due().is_some_and(|at| at > until + 500)
    });
    let wakes = super::turn(&mut s.window.nova).unwrap();
    let left = (until - crate::nova::now()) as f64 / 1000.0;
    assert!(
        wakes <= s.window.nova.clock + left + 0.1,
        "it wakes in {} s, and the line has {left} s",
        wakes - s.window.nova.clock
    );
}

/// Used as one does, by who did not build it: the pointer lies still and the world goes on.
mod reading {
    use super::*;
    use stencil_ui::{InputEvent, Pointer, ScrollPhase};

    const CARD: &str = "#letter-about";

    fn lines(s: &Screen) -> Vec<(NodeId, String)> {
        let all = s.all(".small .mail-row");
        all.into_iter().map(|it| (it, s.window.ui.text_content(it))).collect()
    }

    /// The title of the line that lies under this point.
    fn under(s: &mut Screen, (x, y): (f32, f32)) -> Option<String> {
        let list = s.rect(s.one(".small .mail-list"));
        if y < list[1] || y > list[1] + list[3] {
            return None;
        }
        let all = s.all(".small .mail-row");
        let one = all.into_iter().find(|it| {
            let r = s.rect(*it);
            x >= r[0] && x < r[0] + r[2] && y >= r[1] && y < r[1] + r[3]
        })?;
        let title = s.part(one, ".mail-title");
        Some(s.window.ui.text_content(title))
    }

    fn rests(s: &mut Screen, title: &str) -> (f32, f32) {
        let it = lines(s).into_iter().find(|it| it.1.contains(title)).unwrap().0;
        let one = s.part(it, ".mail-one");
        s.over(one);
        s.run(600.0);
        assert!(s.says(CARD).contains(title), "{}", s.says(CARD));
        s.middle(one)
    }

    fn comes(s: &mut Screen, n: u64) {
        let id = DecisionId::new();
        let mut card = Decision::new(id, "mail", "Brand new", "They want it.", s.window.nova.desk.now());
        (card.from, card.replies, card.rev) = (format!("Fay {n}"), true, 10 + n);
        let rows = vec![Row::Decision(card)];
        s.window.nova.act(|d| d.hear(HERE, Down::Rows { rev: 10 + n, rows, anew: false }));
        s.run(600.0);
    }

    #[test]
    fn while_letters_come_in_the_card_is_that_of_the_line_under_the_pointer() {
        let (mut s, _) = many();
        asks(&mut s);
        s.until("its lines", |s| s.all(".small .mail-one").len() > 8);
        s.until("all of it was looked at", |s| s.window.nova.desk.is_all_looked());
        let at = rests(&mut s, "Letter 12");
        for n in 1..5 {
            comes(&mut s, n);
            let (card, line, new) = (s.says(CARD), under(&mut s, at), s.each("#came-new"));
            println!("{n}: {card:?} over {line:?} {new:?}");
            let line = line.unwrap_or_default();
            assert!(
                !line.is_empty() && card.contains(&line),
                "{n}: the card is of the line there: {card:?} over {line}"
            );
        }
        let said = s.says(CARD);
        s.press_at(at.0, at.1, PointerButton::Primary);
        s.run(400.0);
        let opened = s.says(".small .mail-head");
        println!("pressed: {opened}");
        assert!(said.is_empty() || said.contains(&opened), "{said} and then {opened}");
    }

    #[test]
    fn two_fingers_take_the_card_along_or_away() {
        let (mut s, _) = many();
        asks(&mut s);
        s.until("its lines", |s| s.all(".small .mail-one").len() > 8);
        let at = rests(&mut s, "Letter 12");
        for dy in [30.0, 60.0, 120.0, 300.0, -500.0] {
            let wheel = InputEvent::Wheel {
                x: at.0,
                y: at.1,
                dx: 0.0,
                dy,
                precise: true,
                phase: ScrollPhase::default(),
                momentum: ScrollPhase::default(),
                mods: Modifiers::default(),
            };
            s.does(wheel);
            s.run(900.0);
            let (card, line) = (s.says(CARD), under(&mut s, at).unwrap_or_default());
            println!("{dy}: {card:?} over {line:?}, {}", down(&s));
            assert!(!line.is_empty() && card.contains(&line), "{dy}: {card:?} over {line}");
        }
    }

    #[test]
    fn a_menu_and_a_letter_in_the_hand_have_no_card_beside_them() {
        let (mut s, of) = many();
        asks(&mut s);
        s.until("its lines", |s| s.all(".small .mail-one").len() > 8);
        let at = rests(&mut s, "Letter 12");
        let to = s.middle(s.one(&format!("[id=\"paper-{of}\"]")));
        s.carries(at, to);
        s.run(200.0);
        let held = s.all(CARD).len();
        let (pointer, mods) = (Pointer::default(), Modifiers::default());
        s.does(InputEvent::PointerUp { x: to.0, y: to.1, button: PointerButton::Primary, pointer, mods });
        s.run(300.0);
        s.over_nothing();
        let at = rests(&mut s, "Letter 11");
        s.press_at(at.0, at.1, PointerButton::Secondary);
        s.run(300.0);
        let (menu, card) = (s.all("[role=\"menu\"]").len(), s.all(CARD).len());
        println!("in the hand {held}, menu {menu} with card {card}");
        assert!(menu > 0);
        assert_eq!((held, card), (0, 0));
    }

    #[test]
    fn the_card_is_whole_and_over_no_line_at_every_width() {
        let (mut s, _) = many();
        asks(&mut s);
        s.until("its lines", |s| s.all(".small .mail-one").len() > 8);
        let mut wrong = vec![];
        for wide in [1000.0, 1060.0, 1120.0, 1200.0, 1300.0, 1440.0, 2200.0] {
            for size in [1.0, 1.25] {
                s.window.ui.set_viewport(wide, 700.0, size);
                s.run(500.0);
                let side = s.all(".pane .inside > .small");
                let Some(side) = side.first().copied() else {
                    println!("{wide} {size}: over the box");
                    continue;
                };
                let side = s.rect(side);
                let list = s.rect(s.one(".small .mail-list"));
                let all = s.all(".small .mail-row");
                let last = all
                    .into_iter()
                    .filter(|it| {
                        let r = s.rect(*it);
                        r[1] + r[3] <= list[1] + list[3]
                    })
                    .last()
                    .unwrap();
                let last = s.part(last, ".mail-one");
                s.over_nothing();
                s.over(last);
                s.run(600.0);
                let card = s.all(CARD).first().map(|it| s.rect(*it));
                println!("{wide} {size}: {card:?} beside {side:?}");
                match card {
                    Some(it) if it[2] > 0.0 => {
                        if it[0] < 0.0 || it[0] + it[2] > side[0] || it[1] + it[3] > 700.0 {
                            wrong.push((wide, size, it));
                        }
                    }
                    _ => wrong.push((wide, size, [0.0; 4])),
                }
            }
        }
        assert!(wrong.is_empty(), "{wrong:?}");
    }

    #[test]
    fn who_goes_back_in_the_middle_of_an_answer_finds_the_words_again() {
        for way in ["mouse", "fingers", "back"] {
            let (mut s, _) = session();
            asks(&mut s);
            s.until("its lines", |s| s.all(".small .mail-one").len() == 4);
            let id = asks_for_an_answer(&mut s);
            s.until("the fifth", |s| s.all(".small .mail-one").len() == 5);
            let line = format!("[id=\"mail-need-{id}\"]");
            s.press_with(s.one(&line), PointerButton::Primary);
            s.run(400.0);
            plain(&mut s, Key::Char('a'));
            s.types("Tuesday is good");
            s.run(200.0);
            let (x, y) = s.middle(s.one(".small .mail-open"));
            match way {
                "mouse" => s.press_at(x, y, PointerButton::Back),
                "back" => s.press("#inbox-back"),
                _ => {
                    let (pointer, mods) = (Pointer::default(), Modifiers::default());
                    s.does(InputEvent::PointerMove { x, y, pointer, mods });
                    for (dx, phase) in [
                        (0.0, ScrollPhase::Began),
                        (90.0, ScrollPhase::Changed),
                        (90.0, ScrollPhase::Changed),
                        (0.0, ScrollPhase::Ended),
                    ] {
                        s.does(InputEvent::FingerSwipe { x, y, dx, dy: 0.0, phase });
                        s.frame();
                    }
                }
            }
            s.run(500.0);
            println!("{way}: {:?}, keys {}", s.each(".small .mail-title"), has_keys(&s, ".small"));
            assert!(s.all(".small .mail-side").is_empty(), "{way}");
            s.press_with(s.one(&line), PointerButton::Primary);
            s.run(400.0);
            if s.all(".small textarea").is_empty() {
                plain(&mut s, Key::Char('a'));
            }
            let words: Vec<_> =
                s.all(".small textarea").into_iter().map(|it| s.window.ui.input_value(it).to_owned()).collect();
            println!("{way}: {words:?}");
            assert!(words.iter().any(|it| it == "Tuesday is good"), "{way}: {words:?}");
        }
    }

    #[test]
    fn letters_that_come_while_one_reads_move_neither_the_letter_nor_the_feed() {
        let (mut s, _) = many();
        asks(&mut s);
        s.until("its lines", |s| s.all(".small .mail-one").len() > 8);
        s.until("all of it was looked at", |s| s.window.nova.desk.is_all_looked());
        let list = s.one(".small .mail-list");
        s.window.ui.set_scroll(list, 0.0, 180.0);
        s.run(100.0);
        opens(&mut s, "Letter 9");
        for n in 1..4 {
            comes(&mut s, n);
        }
        assert_eq!(s.says(".small .mail-head"), "Letter 9");
        plain(&mut s, Key::Escape);
        s.run(400.0);
        let here = s.says(".small .mail-row.here .mail-title");
        let (row, list) = (s.rect(s.one(".small .mail-row.here")), s.rect(s.one(".small .mail-list")));
        println!("{here}, {row:?} in {list:?}, {} {:?}", down(&s), s.each("#came-new"));
        assert_eq!(here, "Letter 9");
        assert!(row[1] >= list[1] && row[1] + row[3] <= list[1] + list[3], "it is in sight");
        plain(&mut s, Key::Down);
        assert!(s.says(CARD).contains("Letter 8"), "{}", s.says(CARD));
        plain(&mut s, Key::Enter);
        s.run(300.0);
        assert_eq!((s.says(".small .mail-head"), s.all(CARD).len()), ("Letter 8".into(), 0));
    }

    #[test]
    fn a_key_of_the_window_takes_the_card_away() {
        let (mut s, _) = many();
        asks(&mut s);
        s.until("its lines", |s| s.all(".small .mail-one").len() > 8);
        for key in ['k', ','] {
            rests(&mut s, "Letter 12");
            s.key(Key::Char(key), Modifiers { primary: true, ..Modifiers::default() });
            s.run(500.0);
            let lies = format!("{:?}", s.window.nova.desk.over());
            println!("{key}: {lies}, card {}", s.all(CARD).len());
            let shown = s.all(CARD).into_iter().any(|it| s.rect(it)[2] > 0.0);
            assert!(!shown, "{key}: over {lies}");
            plain(&mut s, Key::Escape);
            s.run(300.0);
            s.over_nothing();
        }
    }

    /// Several of one sender are one line, and that one says what it is about too.
    #[test]
    fn a_line_of_several_letters_has_a_card_too() {
        let all: Vec<(&str, String)> = (0..6).map(|n| ("Shop", format!("Offer {n}"))).collect();
        let (mut s, _) = session_of(move |data| {
            let all: Vec<_> = all.iter().map(|(who, title)| (*who, &**title, true)).collect();
            letters(data, &all);
        });
        asks(&mut s);
        s.until("one line of several", |s| !s.all(".small .mail-same").is_empty());
        let one = s.one(".small .mail-same");
        s.over(one);
        s.run(600.0);
        let says = s.says(CARD);
        println!("{says}");
        for it in ["Shop", "Offer 5", "6 emails", "ada@example.com"] {
            assert!(says.contains(it), "{it}: {says}");
        }
    }
}
