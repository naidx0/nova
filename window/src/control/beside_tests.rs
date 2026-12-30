//! The Inbox beside a session: over its box or at its side, and one Inbox in both places.

use nova_desk::{HERE, View};
use nova_model::{Decision, DecisionId, Down, Row, ThingId};
use stencil_ui::{Key, Modifiers, NodeId, PointerButton};

use super::came::tests::letters;
use crate::nova::box_id;
use crate::tests::Screen;

const FOUR: [(&str, &str, bool); 4] = [
    ("Ada", "Paper for the spring list", true),
    ("Bo", "Plums", true),
    ("Cleo", "The lease", true),
    ("Dan", "Paid twice", true),
];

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

/// Four letters, and a session that has answered.
fn session() -> (Screen, ThingId) {
    let mut s = Screen::with(|data| letters(data, &FOUR));
    sized(&mut s, 1440.0);
    let of = says(&mut s);
    (s, of)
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

/// The first press of the key: over the box, as high as what is in it, and neither the box nor the talk moves.
#[test]
fn the_key_opens_it_over_the_box_and_the_box_stays_where_it_is() {
    let (mut s, of) = session();
    let paper = s.one(&format!("[id=\"paper-{of}\"]"));
    let before = s.rect(paper);
    asks(&mut s);
    s.until("its lines", |s| s.all(".small .mail-one").len() == 4);
    s.run(400.0);
    assert_eq!(places(&s), (1, 0));
    assert_eq!(s.window.nova.desk.front(), View::Thing(of), "the session stays in front");
    assert_eq!(s.rect(paper), before);
    let it = s.rect(over(&s)[0]);
    assert!(it[1] + it[3] <= before[1] + 1.0 && it[0] > before[0], "it ends at the box: {it:?} over {before:?}");
    let last = s.rect(s.all(".small .mail-one")[3]);
    assert!(last[1] + last[3] <= it[1] + it[3] + 0.5, "all four are in sight: {last:?} in {it:?}");
    assert!(it[3] < 340.0, "and no more room than they need: {it:?}");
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
        s.types("one two three");
        let at = field(&s, of);
        s.window.ui.select_input_range(at, 7, 7);
        let caret = |s: &Screen| s.window.ui.node(field(s, of)).input().caret();
        assert_eq!(caret(&s), "one two".len());
        asks(&mut s);
        s.until("its lines", |s| s.all(".small .mail-one").len() == 4);
        if side {
            s.press("#inbox-place");
            s.run(500.0);
        }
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
        asks_for_an_answer(&mut s);
        asks(&mut s);
        if side {
            s.press("#inbox-place");
        }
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

/// With the keys in the box Escape closes it too, before it is for the agent.
#[test]
fn escape_in_the_box_closes_what_is_open_over_it() {
    let (mut s, of) = session();
    asks(&mut s);
    s.until("its lines", |s| s.all(".small .mail-one").len() == 4);
    s.press_with(field(&s, of), PointerButton::Primary);
    s.run(200.0);
    assert_eq!((s.window.ui.focused(), places(&s)), (Some(field(&s, of)), (1, 0)), "it stays while one writes");
    plain(&mut s, Key::Escape);
    s.run(400.0);
    assert_eq!(places(&s), (0, 0));
}

/// Beside the talk and back: the same letter, as far down in it, and the words of an answer with the caret in them.
#[test]
fn the_other_place_keeps_the_letter_how_far_one_was_and_the_words_begun() {
    let (mut s, _) = session();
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
    for place in [(0, 1), (1, 0), (0, 1)] {
        s.press("#inbox-place");
        s.run(600.0);
        assert_eq!(places(&s), place);
        assert_eq!(s.typed(".small #centre-words"), "Tuesday is good");
        let words = s.one(".small #centre-words");
        assert_eq!(s.window.ui.focused(), Some(words));
        assert_eq!(s.window.ui.node(words).input().caret(), caret);
        assert!(down(&s) > 0.0, "it does not begin at its top again: {}", down(&s));
    }
}

/// A letter that is only read stays as far down as it was, to the point.
#[test]
fn the_place_in_a_letter_that_one_reads_goes_along() {
    let (mut s, _) = session();
    let id = asks_for_an_answer(&mut s);
    asks(&mut s);
    s.until("its lines", |s| s.all(".small .mail-one").len() == 5);
    s.press_with(s.one(&format!("[id=\"mail-need-{id}\"]")), PointerButton::Primary);
    s.until("the letter", |s| s.says(".small .mail-open").contains("Monday or Tuesday"));
    s.run(300.0);
    let open = s.one(".small .mail-open");
    s.window.ui.set_scroll(open, 0.0, 120.0);
    s.run(100.0);
    s.press("#inbox-place");
    s.run(600.0);
    assert_eq!(places(&s), (0, 1));
    assert_eq!(s.window.ui.node(s.one(".small .mail-open")).scroll.y, 120.0);
    assert!(has_keys(&s, ".small"));
}

/// Its sign says what it does in each place, and who keeps it at the side finds it there the next time, also after a restart.
#[test]
fn the_choice_is_still_there_after_a_restart() {
    let (mut s, of) = session();
    asks(&mut s);
    let sign = |s: &Screen| {
        s.window.ui.attr(s.one("#inbox-place"), "aria-label").and_then(|it| it.text()).map(|it| it.into_owned())
    };
    assert_eq!(sign(&s).as_deref(), Some("Keep at the side"));
    s.press("#inbox-place");
    s.run(500.0);
    assert_eq!((places(&s), sign(&s).as_deref()), ((0, 1), Some("Back over the box")));
    // Its tab stands in the side like that of the changes, and has the keys.
    assert_eq!(s.all(".pane.on .inbox.small").len(), 1);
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
    s.press("#inbox-place");
    s.run(500.0);
    assert_eq!(places(&s), (1, 0));
}

/// Where the side does not fit it is over the box, and the choice waits for the room.
#[test]
fn with_too_little_room_it_is_over_the_box_and_at_the_side_again_with_more() {
    let (mut s, of) = session();
    asks(&mut s);
    s.press("#inbox-place");
    s.run(500.0);
    assert_eq!(places(&s), (0, 1));
    sized(&mut s, 900.0);
    assert_eq!(places(&s), (1, 0), "at 900");
    assert!(s.all("#inbox-place").is_empty(), "no sign that could do nothing");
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
    s.press("#inbox-place");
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
    asks(&mut s);
    assert_eq!((places(&s), heard(&s)), ((1, 0), 1));
    s.press("#inbox-place");
    s.run(500.0);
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
        asks(&mut s);
        if side {
            s.press("#inbox-place");
            s.run(400.0);
        }
        s.until("its lines", |s| s.all(".small .mail-one").len() == 4);
        let sessions = s.window.nova.desk.tabs().len();
        let about = s.says(".small .mail-row.here .mail-title");
        assert!(
            s.says(".small .mail-row.here").contains("Give to this session"),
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

/// While one writes no line comes in, and one word at the head says how many wait.
#[test]
fn while_one_writes_nothing_moves_and_its_head_says_what_is_new() {
    let (mut s, of) = session();
    asks(&mut s);
    s.until("its lines", |s| s.all(".small .mail-one").len() == 4);
    s.press_with(field(&s, of), PointerButton::Primary);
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

/// What waited while one wrote is there in the whole Inbox.
#[test]
fn the_whole_inbox_holds_nothing_back() {
    let (mut s, of) = session();
    asks(&mut s);
    s.until("its lines", |s| s.all(".small .mail-one").len() == 4);
    s.press_with(field(&s, of), PointerButton::Primary);
    s.run(100.0);
    asks_for_an_answer(&mut s);
    s.until("one is new", |s| s.each("#came-new") == ["1 new"]);
    s.press("#inbox-whole");
    s.until("all of them", |s| s.all(".mail-one").len() == 5);
}

/// What the agent asks stays where it is under it, and with the Inbox away one answers it as before.
#[test]
fn a_question_of_the_agent_stands_under_it_and_is_answered_after() {
    let (mut s, of) = session();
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

/// Both places in all four looks: `NOVA_PICTURES=<folder>`.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_the_inbox_beside_a_session() {
    let (mut s, of) = session();
    let id = asks_for_an_answer(&mut s);
    let looks = ["night", "dusk", "black", "ultra"];
    let sizes = [1440.0, 900.0];
    let mut each = |s: &mut Screen, name: &str, look: &str, wide: f32| {
        s.window.nova.act(|d| _ = d.set("frame", look));
        s.still_at(&format!("beside-{name}-{look}-{wide}"), wide, 900.0);
    };
    for side in [false, true] {
        let place = if side { "side" } else { "over" };
        sized(&mut s, 1440.0);
        asks(&mut s);
        if side {
            s.press("#inbox-place");
        }
        s.until("its lines", |s| s.all(".small .mail-one").len() == 5);
        for look in looks {
            for wide in sizes {
                each(&mut s, &format!("{place}-list"), look, wide);
            }
        }
        sized(&mut s, 1440.0);
        s.press_with(s.one(&format!("[id=\"mail-need-{id}\"]")), PointerButton::Primary);
        s.run(500.0);
        for look in looks {
            for wide in sizes {
                each(&mut s, &format!("{place}-letter"), look, wide);
            }
        }
        sized(&mut s, 1440.0);
        plain(&mut s, Key::Char('a'));
        s.run(300.0);
        if !side {
            s.types("Tuesday is good");
        }
        each(&mut s, &format!("{place}-answer"), "night", 1440.0);
        plain(&mut s, Key::Escape);
        plain(&mut s, Key::Escape);
        plain(&mut s, Key::Down);
        plain(&mut s, Key::Char('g'));
        each(&mut s, &format!("{place}-given"), "night", 1440.0);
        s.window.nova.act(|d| d.go(View::Thing(of)));
        s.run(100.0);
        asks(&mut s);
    }
}
