//! What a reader of numbers one can change tried, who did not build them (#743).

use super::*;

/// `text` stands there, `typed` goes into its first number, and that is sent. What stands in the fields before and behind it,
/// and what its agent reads.
fn sent(text: &str, typed: &str) -> (Vec<String>, String, Vec<String>) {
    let mut s = asked(text);
    let fields = |s: &Screen| -> Vec<String> {
        s.all("[role=slider]").into_iter().map(|it| s.window.ui.input_value(it).to_owned()).collect()
    };
    field(&mut s, 0);
    s.instead(typed);
    s.run(100.0);
    let before = fields(&s);
    s.press(SEND);
    s.run(200.0);
    if told(&s).len() == 1 {
        // The first press showed it, the second one sends it.
        s.press(SEND);
    }
    s.until("it was said", |s| told(s).len() == 2 && s.window.nova.desk.running().is_empty());
    s.run(600.0);
    (before, told(&s)[1].clone(), fields(&s))
}

/// A little more than one, of a number that can also be more than a thousand.
#[test]
fn a_number_with_three_digits_behind_its_point_is_no_thousand() {
    let (before, said, after) = sent("```numbers\nFlour, in kg | 0 to 5000 by 0.125, *2.5\n```\n", "1.125");
    println!("{before:?} {said:?} {after:?}");
    assert_eq!(said, "Flour, in kg | 1.125 | changed", "the field says {before:?}");
    assert_eq!(after, ["1.125"]);
}

#[test]
fn what_was_sent_is_there_afterwards_with_three_digits() {
    let (before, said, after) = sent("```numbers\nFlour, in kg | 0 to 5000 by 0.125, *2.5\n```\n", "1.25");
    println!("{before:?} {said:?} {after:?}");
    assert_eq!((said.as_str(), &after[..]), ("Flour, in kg | 1.250 | changed", &["1.250".to_owned()][..]));
}

/// A choice that cannot be drawn is words, and its braces are no numbers of this answer.
#[test]
fn what_was_sent_stays_beside_a_choice_that_is_words() {
    let text = "```numbers\nGuests | 10 to 60 by 2, *24\n```\n\n```choice\nThe barn | {Nights | 1 to 5, *2}\n | {Beds | 1 to 9, *3}\n```\n";
    let (before, said, after) = sent(text, "30");
    println!("{before:?} {said:?} {after:?}");
    assert_eq!((before[0].as_str(), after[0].as_str()), ("30", "30"), "{said}");
}

/// The wheel over a number that has the keyboard moves the talk, and Tab goes from one to the next and changes none.
#[test]
fn the_wheel_and_tab_change_no_number() {
    let mut s = asked(PARTY);
    field(&mut s, 0);
    let at = s.all(FIELD)[0];
    s.over(at);
    s.wheel(".talk-scroll", -120.0);
    s.over(at);
    s.wheel(".talk-scroll", 120.0);
    s.run(300.0);
    assert_eq!(stands(&s), BEGINS);
    s.key(Key::Tab, PLAIN);
    s.frame();
    assert_eq!(s.window.ui.focused(), Some(s.all(FIELD)[1]));
    s.instead("50");
    s.key(Key::Tab, PLAIN);
    s.frame();
    assert_eq!(s.window.ui.focused(), Some(s.one(".sum-chip input")));
    assert!(stands(&s).starts_with("24 50 /"), "{}", stands(&s));
    assert_eq!(told(&s).len(), 1);
}

/// Who writes in the box goes on there, also when numbers come above it.
#[test]
fn the_box_keeps_the_keyboard_when_numbers_come() {
    let mut s = answer("Good");
    let id = nova_model::ItemId::new();
    s.window.nova.focus_box();
    s.run(100.0);
    s.types("And the ");
    stand(&mut s, 60, &[(id, Body::Words { text: format!("{PARTY}\nThat is"), done: false })]);
    s.types("till");
    stand(&mut s, 61, &[(id, Body::Words { text: format!("{PARTY}{LINKED}"), done: true })]);
    s.types(" too");
    s.run(100.0);
    assert_eq!(s.window.nova.desk.paper(thing(&s)).text, "And the till too");
    assert_eq!(stands(&s), BEGINS);
}

/// Into the work with one press, then once more, and that one is taken back: what was sent first stands below it.
#[test]
fn the_second_one_is_taken_back_and_the_first_one_stays() {
    let mut s = Screen::with(|folder| std::fs::write(folder.join("cannot-steer"), "").unwrap());
    s.say(&format!("say {}\nhold", PARTY.replace('\n', "\\n")));
    s.until("it answers and works", |s| s.all("[role=slider]").len() == 3);
    s.run(300.0);
    for (n, to) in ["30", "40"].into_iter().enumerate() {
        field(&mut s, 0);
        s.instead(to);
        s.run(100.0);
        s.press(SEND);
        s.until("it waits", |s| s.all(".waits-line").len() == n + 1);
        s.run(400.0);
        assert!(stands(&s).starts_with(to), "{}", stands(&s));
    }
    let last = *s.all(".waits-line").last().unwrap();
    s.over(last);
    s.run(200.0);
    let away = *s.all(".waits-away").last().unwrap();
    s.press_with(away, PointerButton::Primary);
    s.until("one is left", |s| s.all(".waits-line").len() == 1);
    s.run(400.0);
    assert!(stands(&s).starts_with("40 45"), "what was taken back can be sent again: {}", stands(&s));
    s.press(BACK);
    s.run(100.0);
    assert_eq!(stands(&s), WITH_30, "and below it is what was sent first");
}

/// The hand still has the number when Ctrl and Enter send it: what stood there is what goes, and what the hand does after
/// that is a change that was not sent.
#[test]
fn what_is_sent_in_the_middle_of_a_pull_is_what_stood_there() {
    use stencil_ui::{InputEvent, Pointer};
    let mut s = asked(PARTY);
    let [x, y, w, h] = s.rect(s.one(".sum-chip"));
    let (x, y) = (x + w / 2.0, y + h / 2.0);
    let (pointer, button, mods) = (Pointer::default(), PointerButton::Primary, PLAIN);
    field(&mut s, 0);
    s.does(InputEvent::PointerMove { x, y, pointer, mods });
    s.does(InputEvent::PointerDown { x, y, button, clicks: 1, pointer, mods });
    s.does(InputEvent::PointerMove { x: x + 48.0, y, pointer, mods });
    s.frame();
    let shown = stands(&s);
    assert!(shown.starts_with("34 45 /"), "{shown}");
    let input = s.one(".sum-chip input");
    s.window.ui.focus(input);
    s.key(Key::Enter, Modifiers { primary: true, ..PLAIN });
    s.until("it was said", |s| told(s).len() == 2);
    assert!(told(&s)[1].contains("Guests | 34 | changed"), "{:?}", told(&s));
    s.does(InputEvent::PointerMove { x: x + 72.0, y, pointer, mods });
    s.does(InputEvent::PointerUp { x: x + 72.0, y, button, pointer, mods });
    s.until("it was heard", |s| s.window.nova.desk.running().is_empty());
    s.run(600.0);
    let changed = !stands(&s).starts_with("34 45 /");
    assert_eq!(s.all(SEND).len(), usize::from(changed), "{}", stands(&s));
}

/// The same person has the talk in two windows. What is half typed in one of them is not sent by the other.
#[test]
fn what_is_half_typed_in_one_window_is_not_sent_by_the_other() {
    let mut s = asked(PARTY);
    let talk = thing(&s);
    let mut b = s.beside();
    b.window.nova.act(|d| d.go(nova_desk::View::Thing(talk)));
    b.until("the answer", |s| s.all(".sum-foot").len() == 1);
    b.run(400.0);
    field(&mut s, 0);
    s.instead("3");
    s.run(100.0);
    field(&mut b, 1);
    b.instead("50");
    b.run(100.0);
    enters(&mut b);
    b.goes_out();
    s.until("the other one said it", |s| told(s).len() == 2 && s.window.nova.desk.running().is_empty());
    s.run(600.0);
    assert!(told(&s)[1].contains("Guests | 24 | as you guessed\nFood, a head | €50 | changed"), "{:?}", told(&s));
    assert_eq!(s.window.ui.input_value(s.all(FIELD)[0]), "3", "what I type stays");
    s.types("0");
    s.frame();
    assert!(stands(&s).starts_with("30 50 /"), "{}", stands(&s));
}
