//! One key through what waits for the person and back, and work that begins without leaving the new tab.

use nova_desk::View;
use stencil_ui::{Key, Modifiers};

use super::tests::thing;
use crate::tests::Screen;

const NONE: Modifiers = Modifiers { alt: false, alt_right: false, shift: false, primary: false, secondary: false };
const CTRL: Modifiers = Modifiers { primary: true, ..NONE };

fn next(s: &mut Screen) {
    s.key(Key::Char('a'), Modifiers { shift: true, ..CTRL });
    s.run(400.0);
}

/// Two that ask, and in front the one in which the person writes.
fn two_ask() -> Screen {
    let mut s = Screen::new();
    for (words, title) in [("choose The giver, Who returns it", "a question"), ("choose Red, Blue", "another one")] {
        s.say(words);
        s.until(title, |s| !s.all(".question").is_empty());
        s.press("#new-tab");
        s.run(300.0);
    }
    s.say("say It asks for each price on its own.");
    s.until("an answer", |s| s.says(".answer").contains("each price"));
    s.until("it is done", |s| s.window.nova.desk.button(thing(s)) != nova_desk::Round::Stop);
    s.types("and look at the pictu");
    s.until("both are known", |s| s.says(".key-leads").contains("2 waiting for you"));
    s.run(400.0);
    s
}

#[test]
fn one_key_goes_through_both_and_back_to_half_a_sentence() {
    let mut s = two_ask();
    let home = thing(&s);
    next(&mut s);
    assert!(s.says(".question").contains("Who returns it"), "the one that waited longest: {}", s.says(".question"));
    assert!(s.all(".key-leads").is_empty(), "a question says enough");
    s.types("1");
    s.key(Key::Enter, NONE);
    s.until("it is answered", |s| s.all(".question").is_empty() && s.says(".answered").ends_with("The giver"));
    s.until("one is left", |s| s.says(".key-leads").contains("1 waiting for you"));
    next(&mut s);
    assert!(s.says(".question").contains("Blue"), "{}", s.says(".question"));
    s.types("2");
    s.key(Key::Enter, NONE);
    s.until("the way back", |s| s.says(".key-leads").contains("Back to ") && s.says(".answered").ends_with("Blue"));
    next(&mut s);
    assert_eq!((thing(&s), &*s.typed(".pane.on .box .field")), (home, "and look at the pictu"));
    assert!(s.all(".key-leads").is_empty());
    s.types("res");
    assert_eq!(s.typed(".pane.on .box .field"), "and look at the pictures");
}

/// The line has the edges of the talk, which are those of the words in the box.
#[test]
fn the_line_begins_and_ends_where_the_talk_does() {
    let mut s = two_ask();
    for (wide, high) in [(1440.0, 900.0), (480.0, 800.0)] {
        s.window.ui.set_viewport(wide, high, 2.0);
        s.run(400.0);
        let [says, key, answer] = [".key-leads .fades", ".key-leads .tab-key", ".pane.on .answer"].map(|it| {
            let it = s.one(it);
            s.rect(it)
        });
        let ends = |it: [f32; 4]| it[0] + it[2];
        let off = [says[0] - answer[0], ends(key) - ends(answer)];
        assert!(off.iter().all(|it| it.abs() < 0.6), "{wide}: {off:?}, {says:?} {key:?} {answer:?}");
    }
}

/// How many wait is said whole, however narrow the talk is: its key goes first.
#[test]
fn how_many_wait_is_whole_in_the_narrowest_talk() {
    let mut s = two_ask();
    for wide in [480.0, 320.0, 280.0, 220.0] {
        s.window.ui.set_viewport(wide, 700.0, 2.0);
        s.run(400.0);
        let [says, key, dock] = [".key-leads .fades", ".key-leads .tab-key", ".pane.on .box"].map(|it| s.one(it));
        let hidden = s.window.ui.max_scroll(says).x;
        let [says, key, dock] = [says, key, dock].map(|it| s.rect(it));
        assert!(hidden < 1.0, "{wide}: {hidden} of it is hidden, {says:?} beside {key:?} in {dock:?}");
        let ends = if key[2] > 0.0 { key[0] + key[2] } else { says[0] + says[2] };
        assert!(ends <= dock[0] + dock[2] + 0.6, "{wide}: {says:?} {key:?} go out of {dock:?}");
        assert!(key[2] == 0.0 || says[0] + says[2] <= key[0] + 0.6, "{wide}: {says:?} lies under {key:?}");
    }
}

/// Beside what goes on it ends there too, also without its key where that has no room.
#[test]
fn beside_work_the_line_ends_where_the_talk_does() {
    let mut s = two_ask();
    s.press("#new-tab");
    s.run(300.0);
    s.say("hold");
    s.until("both stand there", |s| !s.all(".talk-does").is_empty() && !s.all(".key-leads").is_empty());
    for (wide, high, last) in [(1440.0, 900.0, ".key-leads .tab-key"), (480.0, 800.0, ".key-leads .fades")] {
        s.window.ui.set_viewport(wide, high, 2.0);
        s.run(400.0);
        let [last, dock] = [last, ".pane.on .box"].map(|it| {
            let it = s.one(it);
            s.rect(it)
        });
        // Words end before their fade, and the talk 12 within the box.
        let ends = last[0] + last[2] - if wide < 500.0 { 14.0 } else { 0.0 };
        assert!((ends - (dock[0] + dock[2] - 12.0)).abs() < 0.6, "{wide}: {last:?} in {dock:?}");
    }
}

/// The pointer does it as well.
#[test]
fn a_press_on_the_line_does_what_its_key_does() {
    let mut s = two_ask();
    s.press(".key-leads");
    s.run(400.0);
    assert!(s.says(".question").contains("Who returns it"));
}

/// Somebody asks while the person writes: a line says it, and what they read and write stays where it is.
#[test]
fn the_line_moves_nothing_when_it_comes() {
    let mut s = Screen::new();
    s.say("sleep 1500\nchoose Red, Blue");
    s.press("#new-tab");
    s.run(300.0);
    s.say("say It asks for each price on its own.");
    s.until("an answer", |s| s.says(".answer").contains("each price"));
    s.types("half a tho");
    let stands = |s: &mut Screen| {
        [".answer", ".pane.on .box"].map(|it| {
            let it = s.one(it);
            s.rect(it)[1]
        })
    };
    s.until("it is done", |s| s.window.nova.desk.button(thing(s)) != nova_desk::Round::Stop);
    s.run(600.0);
    let was = stands(&mut s);
    s.until("a line", |s| !s.all(".key-leads").is_empty());
    s.run(600.0);
    assert_eq!(stands(&mut s), was);
}

#[test]
fn with_ctrl_enter_work_begins_and_the_new_tab_stays() {
    let mut s = Screen::new();
    let tabs = |s: &Screen| s.window.nova.desk.tabs().len();
    let before = tabs(&s);
    s.types("say Fix the receipt");
    s.for_an_agent();
    assert!(s.says(".begins-behind").contains("starts it in the background"));
    for many in 1..=2 {
        s.key(Key::Enter, CTRL);
        s.run(300.0);
        assert!(matches!(s.window.nova.desk.front(), View::New(_)));
        assert_eq!((&*s.typed(".pane.on .box .field"), tabs(&s)), ("", before));
        s.until("it is in the list", |s| s.window.nova.desk.threads().len() == many);
        // At once the next one, without a press.
        s.types("say New photos for the site");
        s.for_an_agent();
    }
}

/// An address is a page, whatever is held.
#[test]
fn with_ctrl_enter_an_address_is_still_a_page() {
    let mut s = Screen::new();
    s.types("localhost:3000");
    assert!(s.all(".begins-behind").is_empty());
}

#[test]
#[ignore = "pictures to look at"]
fn pictures_of_the_key_that_goes_through_what_waits() {
    for look in ["gray", "black"] {
        let mut s = two_ask();
        s.window.nova.act(|d| _ = d.set("frame", look));
        for (wide, high) in [(1440.0, 900.0), (480.0, 800.0)] {
            s.still_at(&format!("turns-{look}-{wide}-1-waits"), wide, high);
        }
        s.window.ui.set_viewport(1440.0, 900.0, 2.0);
        for (at, answer, chosen) in [("2-first", "1", "The giver"), ("3-second", "2", "Blue")] {
            next(&mut s);
            s.still(&format!("turns-{look}-1440-{at}"));
            s.types(answer);
            s.key(Key::Enter, NONE);
            s.until("it is answered", |s| s.all(".question").is_empty() && s.says(".answered").ends_with(chosen));
        }
        s.until("the way back", |s| s.says(".key-leads").contains("Back to "));
        for (wide, high) in [(1440.0, 900.0), (480.0, 800.0)] {
            s.still_at(&format!("turns-{look}-{wide}-4-back"), wide, high);
        }
        s.press("#new-tab");
        s.types("Close the books of the year");
        s.for_an_agent();
        for (wide, high) in [(1440.0, 900.0), (480.0, 800.0)] {
            s.still_at(&format!("turns-{look}-{wide}-5-new"), wide, high);
        }
    }
}
