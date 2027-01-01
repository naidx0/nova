//! What a reader tried who did not build it (#747): does Escape stop something that the person did not mean?

use super::*;

const PLAIN: Modifiers = Modifiers { primary: false, secondary: false, alt: false, shift: false, alt_right: false };

fn helpers() -> Screen {
    let mut s = talk(&format!("{}run npm test\nwait", many(3).1));
    s.until("its switch", |s| !s.all(".crew-switch").is_empty());
    s.run(400.0);
    s
}

fn is_open(s: &Screen) -> bool {
    !s.all(".over-view.open .over-fold").is_empty()
}

fn asks_stop(s: &Screen) -> bool {
    s.window.nova.desk.asks_stop(thing(s))
}

fn works(s: &Screen) -> bool {
    let paper = s.window.nova.desk.paper(thing(s));
    paper.works && !paper.stopping
}

/// The pointer rests on who helps, and that opens them. Escape closes what one sees, like any other thing over the box.
#[test]
fn escape_closes_what_only_the_pointer_opened() {
    let mut s = helpers();
    s.over(s.one(".crew-switch"));
    s.run(1500.0);
    assert!(is_open(&s), "the pointer opened it");
    s.window.nova.focus_box();
    s.run(50.0);
    s.key(Key::Escape, PLAIN);
    s.run(400.0);
    assert!(!is_open(&s), "it is closed");
    assert!(!asks_stop(&s), "and nothing speaks of stopping yet: {}", s.says(".talk-now"));
}

/// Escape asked whether to stop. Then one opens who helps, closes that with Escape, and by habit presses once more.
#[test]
fn an_escape_from_before_does_not_count_for_what_was_opened_since() {
    let mut s = helpers();
    s.key(Key::Escape, PLAIN);
    s.run(100.0);
    assert!(asks_stop(&s));
    s.press(".crew-switch");
    s.over_nothing();
    s.until("it is open", is_open);
    s.key(Key::Escape, PLAIN);
    s.run(100.0);
    assert!(!is_open(&s) && works(&s));
    s.key(Key::Escape, PLAIN);
    s.run(100.0);
    assert!(works(&s), "this one was the second for the helpers and stopped the work");
}

/// Several things are open one behind the other: each Escape closes one, and only then it asks.
#[test]
fn each_escape_closes_one_thing() {
    for held in ["", "Half a sen"] {
        let mut s = helpers();
        s.window.nova.focus_box();
        s.run(50.0);
        s.types(held);
        s.press(".crew-switch");
        s.over_nothing();
        s.until("who helps", is_open);
        s.press(".model");
        s.run(400.0);
        assert!(!s.all(".sheet, .menu").is_empty(), "the models");
        s.key(Key::Escape, PLAIN);
        s.run(400.0);
        assert!(is_open(&s) && !asks_stop(&s), "the models went alone");
        s.window.nova.focus_box();
        s.run(50.0);
        s.key(Key::Escape, PLAIN);
        s.run(400.0);
        assert!(!is_open(&s) && !asks_stop(&s) && works(&s));
        assert_eq!(s.window.nova.desk.paper(thing(&s)).text, held);
        s.key(Key::Escape, PLAIN);
        s.run(100.0);
        assert!(asks_stop(&s) && works(&s));
    }
}

/// One keeps the key down: it closes one thing, and what the keyboard says again is for nobody.
#[test]
fn escape_that_is_held_down_stops_nothing() {
    let mut s = helpers();
    s.press(".crew-switch");
    s.over_nothing();
    s.until("it is open", is_open);
    for n in 0..12 {
        s.holds(Key::Escape, PLAIN, n > 0);
        s.run(100.0);
    }
    assert!(!is_open(&s) && !asks_stop(&s) && works(&s));
}

/// A message is on its way into the work and one waits for its end (117). Escape closes what is open, and both stay.
#[test]
fn escape_takes_no_message_back() {
    let mut s = helpers();
    s.say("Use the other till");
    s.window.nova.focus_box();
    s.run(50.0);
    s.types("And then the letter");
    s.key(Key::Enter, Modifiers { primary: true, ..PLAIN });
    s.run(1500.0);
    let stood = s.each(".waits-line");
    assert!(!stood.is_empty(), "{}", s.text());
    s.press(".crew-switch");
    s.over_nothing();
    s.until("it is open", is_open);
    s.key(Key::Escape, PLAIN);
    s.run(400.0);
    assert!(!is_open(&s) && !asks_stop(&s) && works(&s));
    assert_eq!(s.each(".waits-line").len(), stood.len());
}

/// While one writes in a message that waits, Escape is for that one.
#[test]
fn escape_in_a_message_that_waits_leaves_what_is_open_and_the_work() {
    let mut s = helpers();
    s.window.nova.focus_box();
    s.run(50.0);
    s.types("And then the letter");
    s.key(Key::Enter, Modifiers { primary: true, ..PLAIN });
    s.until("it waits", |s| !s.all(".waits-line").is_empty());
    s.run(400.0);
    s.press(".waits-says");
    s.until("one writes in it", |s| !s.all(".waits-edit").is_empty());
    s.run(200.0);
    s.key(Key::Escape, PLAIN);
    s.run(400.0);
    assert!(s.all(".waits-edit").is_empty() && !s.all(".waits-line").is_empty());
    assert!(!asks_stop(&s) && works(&s), "{}", s.says(".talk-now"));
}

/// After a stop the helpers go on. Who says something then has begun anew, and no press beside it ends those by mistake.
#[test]
fn stop_them_is_there_only_as_long_as_the_session_stands_still() {
    let mut s = talk(&format!("{}help h0 behind\nhelp h1 behind\nhold", many(2).1));
    s.until("both help", |s| s.window.nova.desk.helping(thing(s)).iter().filter(|it| it.took.is_none()).count() == 2);
    s.window.nova.focus_box();
    s.run(50.0);
    s.key(Key::Escape, PLAIN);
    s.key(Key::Escape, PLAIN);
    s.until("it is stopped", |s| s.says(".told-end").starts_with("Stopped"));
    s.run(400.0);
    assert_eq!(s.all(".stops-them").len(), 1);
    // Escape by habit, and Enter in the empty box: neither ends them.
    for key in [Key::Escape, Key::Escape, Key::Enter] {
        s.key(key, PLAIN);
        s.run(100.0);
    }
    let id = thing(&s);
    assert_eq!(s.window.nova.desk.waits_for_help(id).len(), 2);
    s.say("run npm test\nhold");
    s.until("it works again", works);
    s.run(400.0);
    assert!(s.all(".stops-them").is_empty(), "{}", s.says(".talk-now"));
}

/// A drawing is large over the window, and under it who helps is open: Escape puts the drawing back and nothing else.
#[test]
fn escape_puts_a_drawing_back_first() {
    let mut s = talk(&format!(
        "say So:\\n\\n```mermaid\\nflowchart TD\\n  A[Shop] --> B[Oven]\\n```\\n\\nThat is all.\n{}run npm test\nwait",
        many(3).1
    ));
    s.until("it is drawn", |s| {
        !s.all(".answer .mfig-body > svg").is_empty() && s.all(".draws").is_empty() && !s.all(".crew-switch").is_empty()
    });
    s.run(400.0);
    s.press(".crew-switch");
    s.over_nothing();
    s.until("it is open", is_open);
    s.press(".talk .mfig-body");
    s.until("it is large", |s| !s.all(".seen-large .mfig-body > svg").is_empty());
    s.run(300.0);
    s.key(Key::Escape, PLAIN);
    s.run(500.0);
    assert!(s.all(".seen-large").is_empty() && !asks_stop(&s) && works(&s));
    assert!(is_open(&s), "who helps stays");
}
