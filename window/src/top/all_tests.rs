//! The small arrow at the tabs, and the sweep beside it.

use nova_desk::{Strip, View};
use nova_model::{Kind, Profile, ThingId};
use stencil_ui::{Key, Modifiers, PointerButton};

use crate::nova::{WALL, now};
use crate::tests::Screen;

/// Pages in tabs of their own, and a new tab with words behind them, in front.
fn pages(s: &mut Screen, names: &[&str]) -> Vec<ThingId> {
    let all = names
        .iter()
        .map(|name| {
            s.window.nova.act(|d| {
                let new = d.new_tab(Strip::Browser);
                d.start(new, Kind::Page { url: format!("https://{name}.example"), profile: Profile::Mine }, name);
            });
            s.until("the page", |s| matches!(s.window.nova.desk.front(), View::Thing(_)));
            s.window.nova.desk.front().thing().unwrap()
        })
        .collect();
    s.window.nova.act(|d| {
        d.new_tab(Strip::Agent);
        let front = d.front().thing().unwrap();
        d.typed(front, "Not sent yet");
    });
    s.run(300.0);
    all
}

/// Nobody has the others in hand for a while.
fn rests(s: &mut Screen) {
    WALL.set(Some(now() + 11 * 60_000));
    s.window.nova.act(|d| d.hands_are_here());
    s.run(300.0);
}

fn close(s: &mut Screen, all: &[ThingId]) {
    for it in all {
        let tab = s.window.nova.desk.tabs().iter().find(|tab| tab.main == View::Thing(*it)).unwrap().id;
        s.window.nova.act(|d| d.close_tab(tab));
    }
    s.run(300.0);
}

fn open(s: &Screen, all: &[ThingId]) -> usize {
    all.iter().filter(|it| s.window.nova.desk.has_tab(View::Thing(**it))).count()
}

const NAMES: [&str; 9] = ["Bread", "Milk", "Jars", "Lids", "Signs", "Plums", "Pears", "Apples", "Honey"];

#[test]
fn the_arrow_has_what_is_open_and_five_that_were_closed_and_a_word_finds_an_older_one() {
    let mut s = Screen::new();
    let all = pages(&mut s, &NAMES);
    close(&mut s, &all[..7]);
    s.press("#closed-tabs");
    s.run(300.0);
    assert_eq!(s.each(".all-open .fades"), ["New tab", "Apples", "Honey"]);
    assert_eq!(s.each(".all-tabs > .all-go .fades"), ["Pears", "Plums", "Signs", "Lids", "Jars"]);
    // The keyboard is in the field, and Enter opens what was found.
    s.types("mil");
    s.run(100.0);
    assert_eq!(s.each(".all-go .fades"), ["Milk"]);
    s.key(Key::Enter, Modifiers::default());
    s.until("it is there", |s| s.window.nova.desk.front() == View::Thing(all[1]));
    s.run(300.0);
    assert!(s.all(".all-tabs").is_empty());
    // What nobody has says so.
    s.press("#closed-tabs");
    s.run(300.0);
    assert_eq!(s.all(".all-tabs > .all-go").len(), 5, "what one wrote last time is gone");
    s.types("nothing");
    s.run(100.0);
    assert!(s.all(".all-go").is_empty() && s.says(".all-tabs").contains("No tab here is called that"));
}

#[test]
fn by_key_one_goes_from_the_field_through_the_rows() {
    let mut s = Screen::new();
    let all = pages(&mut s, &NAMES[..3]);
    s.press("#closed-tabs");
    s.run(300.0);
    // The new tab stands first.
    for _ in 0..3 {
        s.key(Key::Down, Modifiers::default());
    }
    s.key(Key::Enter, Modifiers::default());
    s.until("it is there", |s| s.window.nova.desk.front() == View::Thing(all[1]));
}

#[test]
fn one_press_sweeps_the_tabs_that_nobody_needs_and_undo_has_them_back() {
    let mut s = Screen::new();
    let all = pages(&mut s, &NAMES[..4]);
    let front = s.window.nova.desk.front();
    assert!(s.all("#sweep").is_empty(), "they were in hand just now");
    rests(&mut s);
    let order: Vec<_> = s.window.nova.desk.tabs().iter().map(|it| it.id).collect();
    s.press("#sweep");
    s.run(400.0);
    assert_eq!((open(&s, &all), s.window.nova.desk.front()), (0, front));
    assert!(s.says(".note:not(.bye)").starts_with("4 tabs closed"), "{}", s.says(".note:not(.bye)"));
    assert!(s.all("#sweep").is_empty(), "nothing is left for it");
    s.press("#note-undo");
    s.run(400.0);
    assert_eq!(s.window.nova.desk.tabs().iter().map(|it| it.id).collect::<Vec<_>>(), order);
    assert_eq!(s.window.nova.desk.front(), front);
    // When the notice is gone it stands on top of what was closed.
    rests(&mut s);
    s.press("#sweep");
    s.run(20_000.0);
    assert!(s.all("#note-undo").is_empty());
    s.press("#closed-tabs");
    s.run(300.0);
    assert_eq!(s.says("#bring-back"), "Bring 4 back");
    s.press("#bring-back");
    s.run(400.0);
    assert_eq!(s.window.nova.desk.tabs().iter().map(|it| it.id).collect::<Vec<_>>(), order);
    s.press("#closed-tabs");
    s.run(300.0);
    assert!(s.all("#bring-back").is_empty());
    s.key(Key::Escape, Modifiers::default());
    s.run(300.0);
    rests(&mut s);
    // One alone has its cross.
    close(&mut s, &all[1..]);
    assert!(s.all("#sweep").is_empty());
    WALL.set(None);
}

/// It comes and goes without moving anything.
#[test]
fn where_the_sweep_stands_or_not_the_arrow_keeps_its_place() {
    let mut s = Screen::new();
    let all = pages(&mut s, &NAMES[..2]);
    rests(&mut s);
    let hold = |s: &mut Screen| (s.rect(s.one("#hold"))[0] - s.rect(s.one("#closed-tabs"))[0]).round();
    let before = hold(&mut s);
    assert_eq!(s.all("#sweep").len(), 1);
    close(&mut s, &all[..1]);
    s.run(400.0);
    assert_eq!((s.all("#sweep").len(), hold(&mut s)), (0, before));
    WALL.set(None);
}

#[test]
fn in_a_small_window_the_sweep_is_the_last_line_of_the_list() {
    let mut s = Screen::new();
    let all = pages(&mut s, &NAMES[..4]);
    rests(&mut s);
    s.window.ui.set_viewport(480.0, 800.0, 1.0);
    s.run(400.0);
    assert!(s.all("#sweep").is_empty());
    let at = if s.all("#more-tabs").is_empty() { "#closed-tabs" } else { "#more-tabs" };
    s.press(at);
    s.run(300.0);
    let line = s.one("#sweep-here");
    assert_eq!(s.says("#sweep-here"), "Close what nobody needs");
    s.press_with(line, PointerButton::Primary);
    s.run(400.0);
    assert_eq!((open(&s, &all), s.all(".all-tabs:not(.bye)").len()), (0, 0));
    WALL.set(None);
}

/// Whoever closed a terminal has nothing else that says that it runs on.
#[test]
fn a_terminal_that_runs_on_stands_first_and_beside_the_five() {
    let mut s = Screen::new();
    let shell = crate::terminal::tests::shell(&mut s);
    close(&mut s, &[shell]);
    let all = pages(&mut s, &NAMES[..6]);
    close(&mut s, &all);
    s.press("#closed-tabs");
    s.run(300.0);
    let lines = s.each(".all-tabs > .all-go");
    assert_eq!(lines.len(), 6, "{lines:?}");
    // It is called after its folder.
    assert_eq!(lines[0], "Shopruns");
    assert!(!lines[1..].iter().any(|it| it.contains("runs")), "{lines:?}");
    s.press_with(s.all(".all-tabs > .all-go")[0], PointerButton::Primary);
    s.until("it is there", |s| s.window.nova.desk.front() == View::Thing(shell));
}
