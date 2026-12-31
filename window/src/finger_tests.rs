//! What shows only under a pointer, with a finger: that is over nothing before it presses.

use nova_desk::View;
use stencil_ui::{Key, Modifiers, NodeId, PointerButton};

use crate::tests::Screen;

const MADE: &str = "quiet tea.md # Tea in winter\\n\\nGreen sells best.\\n\nquiet prices.csv Tea,Price\\nGreen,4\nsay See [it](tea.md) and [the prices](prices.csv).";

fn rests(s: &mut Screen) {
    s.until("it rests", |s| !s.window.nova.desk.paper(s.window.nova.here().unwrap()).works);
    s.run(400.0);
}

/// With the mouse and with a finger, wide and in the smallest pane. `NOVA_PICTURES=<folder>`.
fn both(s: &mut Screen, name: &str) {
    for wide in [1200.0, 480.0] {
        s.window.ui.set_viewport(wide, 800.0, 2.0);
        s.over_nothing();
        s.run(900.0);
        s.shot(&format!("{name}-{wide}-mouse"));
        s.by_finger();
        s.run(400.0);
        s.shot(&format!("{name}-{wide}-finger"));
    }
    s.window.ui.set_viewport(1200.0, 800.0, 1.0);
    s.run(400.0);
}

fn ends(s: &mut Screen, all: &[NodeId]) -> Vec<[f32; 4]> {
    all.iter().map(|it| s.rect(*it)).collect()
}

/// A finger had no way to end a command: its cross came with the pointer.
#[test]
fn a_finger_ends_a_running_command() {
    let mut s = Screen::new();
    s.say("run npm test => 3 of 9\nhold\nsay I go on without it.");
    s.until("it runs", |s| s.says(".talk-now").contains("Running the tests"));
    s.run(300.0);
    let words = s.all(".talk-does .talk-says, .talk-now");
    let stood = ends(&mut s, &words);
    s.is_there_for_a_finger(".talk-does .line-stop");
    assert_eq!(ends(&mut s, &words), stood, "nothing moved for it");
    both(&mut s, "command");
    s.by_finger();
    let stop = s.one(".talk-does .line-stop");
    s.taps(stop, 60.0);
    s.until("it has ended", |s| s.all(".talk-does .line-stop").is_empty());
    s.until("the turn goes on", |s| s.says(".answer").contains("without it"));
}

/// Copy, at code and under each answer.
#[test]
fn a_finger_copies_code_and_an_answer() {
    let mut s = Screen::new();
    s.say("say Like this:\\n\\n```js\\npay(cart)\\n```\\n\\nThat is all.");
    rests(&mut s);
    s.say("say And on.");
    rests(&mut s);
    s.is_there_for_a_finger(".code-head");
    let told = s.all(".told")[0];
    assert!(s.can_be_pressed(told), "under the one before the last, too");
    s.taps(s.one(".code-head button"), 60.0);
    assert!(s.clipboard().is_some_and(|it| it.contains("pay(cart)")));
}

/// What all sessions made, in the Inbox and beside Nova's talk.
#[test]
fn a_finger_reaches_what_one_can_do_with_a_file_in_the_library() {
    let mut s = Screen::new();
    s.say(MADE);
    s.until("they are made", |s| s.says(".answer").contains("the prices"));
    rests(&mut s);
    let maker = s.window.nova.here().unwrap();
    s.window.nova.act(|d| d.go(View::Control));
    s.run(300.0);
    s.key(Key::Char('4'), Modifiers { alt: true, ..Modifiers::default() });
    s.until("both", |s| s.all(".library .piece").len() == 2);
    s.is_there_for_a_finger(".library .piece-acts > *");
    both(&mut s, "library");
    // The name of each is still to be read where there is least room.
    s.window.ui.set_viewport(480.0, 800.0, 1.0);
    s.by_finger();
    for (name, act) in s.all(".piece .entry-title").into_iter().zip(s.all(".piece .piece-acts")) {
        let ([x, _, w, _], [left, ..]) = (s.rect(name), s.rect(act));
        assert!(w > 60.0 && x + w <= left + 0.5, "{:?} before {left}", [x, w]);
    }
    let to = s.all(".piece-session")[0];
    s.taps(to, 60.0);
    s.until("its session", |s| s.window.nova.here() == Some(maker));
}

/// Who has a menu for the right button has it for a finger that is held, and nothing more is shown there.
#[test]
fn who_has_a_menu_has_it_for_a_finger_that_is_held() {
    let mut s = Screen::new();
    s.say(MADE);
    s.until("they are made", |s| s.says(".answer").contains("the prices"));
    rests(&mut s);
    s.key(Key::Char('t'), Modifiers { primary: true, ..Modifiers::default() });
    s.run(300.0);
    s.say("sleep 60000");
    s.until("it works", |s| s.all(".session").len() > 1);
    s.run(400.0);
    let holds = |s: &mut Screen, row: &str, says: &str| {
        s.by_finger();
        let all = s.all(row);
        let row = all.into_iter().find(|it| s.can_be_pressed(*it)).unwrap_or_else(|| panic!("no {row}"));
        s.taps(row, 900.0);
        s.run(200.0);
        assert!(s.says("[role=menu]").contains(says), "{:?}", s.says("[role=menu]"));
        s.key(Key::Escape, Modifiers::default());
        s.run(300.0);
    };
    holds(&mut s, ".session", "Rename");
    holds(&mut s, ".first-head", "New group");
    holds(&mut s, ".tab", "Close");
    let dots = s.all(".session .can");
    assert!(dots.iter().all(|it| !s.can_be_pressed(*it)), "it has a menu, so nothing more is shown");
    s.window.nova.act(|d| d.go(View::Control));
    s.until("what is at work", |s| !s.all(".row-of").is_empty());
    s.run(400.0);
    holds(&mut s, ".row-of", "Rename");
}
