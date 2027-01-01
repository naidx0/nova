//! Who splits the view is offered the open tabs.

use nova_desk::{Strip, View};
use nova_model::ThingId;
use stencil_ui::{Key, Modifiers};

use crate::nova::box_id;
use crate::tests::Screen;

const PLAIN: Modifiers = Modifiers { primary: false, secondary: false, alt: false, shift: false, alt_right: false };
const CTRL: Modifiers = Modifiers { primary: true, ..PLAIN };

/// So many sessions with a tab each. The last one is in front.
fn sessions(s: &mut Screen, names: &[&str]) -> Vec<ThingId> {
    let one = |name: &&str| {
        s.key(Key::Char('t'), CTRL);
        s.run(300.0);
        s.say(&format!("say {name}"));
        s.until("an answer", |s| s.says(".pane.on .answer").contains(name));
        let it = s.window.nova.here().unwrap();
        s.window.nova.act(|d| {
            d.keep_tab(View::Thing(it));
            d.rename(it, name);
        });
        // Who still works has a row under the box too, and a turn ends a moment after its answer: that waits for the disk.
        s.until("its name, and it rests", |s| {
            s.window.nova.desk.thing(it).is_some_and(|it| it.name == *name && !it.busy())
        });
        it
    };
    names.iter().map(one).collect()
}

fn splits(s: &mut Screen) {
    s.key(Key::Char('d'), CTRL);
    s.run(500.0);
}

fn in_panes(s: &Screen) -> Vec<View> {
    s.window.nova.desk.tab().unwrap().panes().iter().map(|it| it.view).collect()
}

fn has_keyboard(s: &Screen) -> String {
    let ui = &s.window.ui;
    ui.focused().and_then(|it| ui.attr(it, "id")).and_then(|it| it.text()).unwrap_or_default().into_owned()
}

#[test]
fn the_half_of_a_split_offers_the_open_tabs_and_one_press_puts_one_there() {
    let mut s = Screen::new();
    let all = sessions(&mut s, &["Labels", "Prices", "Receipt"]);
    splits(&mut s);
    assert_eq!(s.each(".pane.on .open-here .goes-first"), ["Prices", "Labels"], "the one used last is on top");
    // The box is under them, and has the keyboard.
    let new = s.window.nova.here().unwrap();
    assert_eq!(has_keyboard(&s), box_id(new));
    let (list, paper) = (s.one(".pane.on .open-here"), s.one(".pane.on .box"));
    let (list, paper) = (s.rect(list), s.rect(paper));
    assert!(list[1] + list[3] <= paper[1], "{list:?} {paper:?}");
    assert!(s.all(".pane.on .others .goes").is_empty(), "nothing stands there twice");
    let row = s.all(".pane.on .open-here .goes")[1];
    s.press_with(row, stencil_ui::PointerButton::Primary);
    s.run(500.0);
    assert_eq!(in_panes(&s), [View::Thing(all[2]), View::Thing(all[0])]);
    assert_eq!(s.window.nova.desk.tabs().len(), 2, "it is no tab of its own any more");
    assert_eq!(s.says(".pane.on .answer"), "Labels", "with its talk");
    assert_eq!(has_keyboard(&s), box_id(all[0]));
}

/// What is held for a new tab in this half: Control on a Mac, Alt elsewhere.
const SPLIT: Modifiers = Modifiers { secondary: cfg!(target_os = "macos"), alt: !cfg!(target_os = "macos"), ..PLAIN };

/// "Show it's like Control-T to open a new tab. It's in the split, Command-T to open a new tab in general."
#[test]
fn the_half_of_a_split_says_the_key_for_a_new_tab_there_and_the_plus_the_one_in_general() {
    let (here, general) = if cfg!(target_os = "macos") { ("Ctrl+T", "Cmd+T") } else { ("Alt+T", "Ctrl+T") };
    let title = |s: &Screen| {
        let it = s.window.ui.attr(s.one("#new-tab"), "title");
        it.and_then(|it| Some(it.text()?.into_owned())).unwrap_or_default()
    };
    for by_key in [false, true] {
        let mut s = Screen::new();
        let all = sessions(&mut s, &["Labels", "Prices", "Receipt"]);
        assert_eq!(title(&s), format!("New tab, {general}"));
        splits(&mut s);
        assert_eq!(s.says(".pane.on .open-here-new"), format!("New tab{here}"));
        let new = s.window.nova.here().unwrap();
        if by_key {
            s.key(Key::Char('t'), SPLIT);
        } else {
            s.press(".pane.on .open-here-new");
        }
        s.run(500.0);
        assert!(s.all(".open-here").is_empty(), "it is a whole new tab");
        assert_eq!((in_panes(&s), s.window.nova.desk.tabs().len()), (vec![View::Thing(all[2]), View::New(new)], 3));
        assert_eq!(has_keyboard(&s), box_id(new));
        assert!(s.all(".pane.on .kinds button").len() > 2, "it offers what every new tab does: {}", s.says(".pane.on"));
        s.shots(if by_key { "half-by-key" } else { "half-pressed" }, &[(1440.0, 900.0)], 400.0);
    }
}

/// In a half with a talk that is a tab of its own again, and the talk beside it stays where it is.
#[test]
fn in_a_half_with_a_session_the_key_opens_a_new_tab_there() {
    let mut s = Screen::new();
    let all = sessions(&mut s, &["Labels", "Receipt"]);
    splits(&mut s);
    s.press(".pane.on .open-here .goes");
    s.run(500.0);
    assert_eq!(in_panes(&s), [View::Thing(all[1]), View::Thing(all[0])]);
    s.key(Key::Char('t'), SPLIT);
    s.run(500.0);
    let new = s.window.nova.here().unwrap();
    assert_eq!(in_panes(&s), [View::Thing(all[1]), View::New(new)]);
    assert_eq!((s.window.nova.desk.tabs().len(), has_keyboard(&s)), (2, box_id(new)));
}

#[test]
fn what_one_types_in_the_half_finds_a_session_that_comes_there_and_the_box_stays() {
    let mut s = Screen::new();
    let all = sessions(&mut s, &["Labels", "Prices", "Receipt", "More labels"]);
    let tab = s.window.nova.desk.tabs().iter().find(|it| it.main == View::Thing(all[3])).unwrap().id;
    s.window.nova.act(|d| {
        d.close_tab(tab);
        d.go(View::Thing(all[2]));
    });
    s.run(300.0);
    splits(&mut s);
    let paper = s.one(".pane.on .box");
    let was = s.rect(paper);
    s.types("labels");
    s.run(400.0);
    let is = s.rect(paper);
    assert_eq!((is[0], is[1]), (was[0], was[1]));
    let first =
        s.each(".pane.on .ways .goes-first").into_iter().find(|it| it.contains("abels") && !it.starts_with("Search"));
    assert_eq!(first.as_deref(), Some("Labels"), "an open one before the others");
    let row = |s: &Screen| {
        let rows = s.all(".pane.on .ways .goes");
        rows.into_iter().find(|it| s.window.ui.text_content(*it).starts_with("Labels")).expect("it is found")
    };
    let row = row(&s);
    s.press_with(row, stencil_ui::PointerButton::Primary);
    s.run(500.0);
    assert_eq!(in_panes(&s), [View::Thing(all[2]), View::Thing(all[0])]);
}

/// One splits most often while an agent works, and what stands right beside is offered nowhere in the half.
#[test]
fn what_works_right_beside_is_not_listed_in_the_half_once_more() {
    let mut s = Screen::new();
    let all = sessions(&mut s, &["Labels", "Prices", "Receipt"]);
    let tab = s.window.nova.desk.tabs().iter().find(|it| it.main == View::Thing(all[0])).unwrap().id;
    s.window.nova.act(|d| d.close_tab(tab));
    s.run(300.0);
    s.say("hold\nsay It is counted");
    s.until("it works", |s| s.window.nova.desk.running().contains(&all[2]));
    splits(&mut s);
    assert_eq!(s.each(".pane.on .open-here .goes-first"), ["Prices"]);
    assert_eq!(s.each(".pane.on .others .goes-first"), ["Labels"]);
    // Also once the half is a new tab that offers none of the open ones: what works elsewhere is there then, and this is not.
    s.press(".pane.on .open-here-new");
    s.run(500.0);
    assert!(!s.each(".pane.on .others .goes-first").contains(&"Receipt".to_owned()), "{}", s.text());
    std::fs::write(s.folder().join("go"), "").unwrap();
}

#[test]
fn one_that_has_no_tab_stands_under_the_box_and_comes_into_the_half_too() {
    let mut s = Screen::new();
    let all = sessions(&mut s, &["Labels", "Prices", "Receipt"]);
    let tab = s.window.nova.desk.tabs().iter().find(|it| it.main == View::Thing(all[0])).unwrap().id;
    s.window.nova.act(|d| d.close_tab(tab));
    s.run(300.0);
    splits(&mut s);
    assert_eq!(s.each(".pane.on .open-here .goes-first"), ["Prices"]);
    assert_eq!(s.each(".pane.on .others .goes-first"), ["Labels"]);
    s.press(".pane.on .others .goes");
    s.run(500.0);
    assert_eq!(in_panes(&s), [View::Thing(all[2]), View::Thing(all[0])]);
}

#[test]
fn by_key_one_goes_up_to_the_tabs_and_back_into_the_box() {
    let mut s = Screen::new();
    let all = sessions(&mut s, &["Labels", "Prices", "Receipt"]);
    splits(&mut s);
    let new = s.window.nova.here().unwrap();
    let on = |s: &Screen| s.window.ui.focused().map(|it| s.window.ui.text_content(it)).unwrap_or_default();
    s.key(Key::Up, PLAIN);
    assert!(on(&s).starts_with("Labels"), "the nearest one: {}", on(&s));
    s.key(Key::Up, PLAIN);
    s.key(Key::Up, PLAIN);
    assert!(on(&s).starts_with("Prices"), "{}", on(&s));
    s.key(Key::Escape, PLAIN);
    assert_eq!(has_keyboard(&s), box_id(new));
    s.key(Key::Up, PLAIN);
    s.key(Key::Down, PLAIN);
    assert_eq!(has_keyboard(&s), box_id(new));
    s.key(Key::Up, PLAIN);
    s.key(Key::Enter, PLAIN);
    s.run(500.0);
    assert_eq!(in_panes(&s), [View::Thing(all[2]), View::Thing(all[0])]);
}

#[test]
fn of_many_tabs_six_stand_there_and_the_rest_one_press_away() {
    let mut s = Screen::new();
    sessions(&mut s, &["Receipt"]);
    let front = s.window.nova.here().unwrap();
    for n in 0..13 {
        let it = s.window.nova.act(|d| d.new_tab(Strip::Agent));
        s.window.nova.act(|d| d.typed(it, &format!("Later {n}")));
    }
    s.window.nova.act(|d| d.go(View::Thing(front)));
    s.run(200.0);
    splits(&mut s);
    assert_eq!(s.all(".pane.on .open-here .goes").len(), 6);
    assert_eq!(s.says(".pane.on .open-here .now-on-more"), "7 more");
    s.press(".pane.on .open-here .now-on-more");
    s.run(300.0);
    assert_eq!(s.all(".pane.on .open-here .goes").len(), 13);
    assert!(s.all(".pane.on .open-here .now-on-more").is_empty());
    let paper = s.one(".pane.on .box");
    let is = s.rect(paper);
    assert!(is[1] + is[3] < s.window.nova.wide.max(700.0), "the box is still in sight: {is:?}");
}

/// The open tabs grow upwards from the box, which is in the middle of its half as in the middle of a page (decided 116).
#[test]
fn the_box_is_in_the_middle_of_its_half() {
    let mut s = Screen::new();
    sessions(&mut s, &["Labels", "Prices", "Receipt"]);
    splits(&mut s);
    for (wide, high) in [(1440.0, 900.0), (1100.0, 800.0)] {
        s.window.ui.set_viewport(wide, high, 2.0);
        s.run(400.0);
        let (page, paper) = (s.one(".pane.on .fresh .dock"), s.one(".pane.on .fresh .box"));
        let (page, paper) = (s.rect(page), s.rect(paper));
        let off = paper[1] + paper[3] / 2.0 - page[1] - page[3] / 2.0;
        assert!(off.abs() < 1.0, "{off} beside the middle at {wide}: {paper:?} in {page:?}");
        s.shot(&format!("half-{wide}x{high}"));
    }
}

#[test]
fn a_new_tab_is_as_it_was() {
    let mut s = Screen::new();
    sessions(&mut s, &["Labels", "Receipt"]);
    s.key(Key::Char('t'), CTRL);
    s.run(300.0);
    assert!(s.all(".open-here").is_empty());
}

/// Who splits the view and wants nothing there after all is back with one key. No words are lost by it.
#[test]
fn escape_closes_the_empty_half_and_no_words() {
    let mut s = Screen::new();
    let all = sessions(&mut s, &["Labels", "Receipt"]);
    let new = |s: &mut Screen| {
        splits(s);
        s.window.nova.here().unwrap()
    };
    let half = new(&mut s);
    s.types("some");
    s.key(Key::Escape, PLAIN);
    s.run(500.0);
    assert_eq!(in_panes(&s), [View::Thing(all[1]), View::New(half)], "it has words");
    s.takes_all();
    s.backspace();
    s.run(100.0);
    // From a line over the box the first one goes back into the box.
    s.key(Key::Up, PLAIN);
    s.key(Key::Escape, PLAIN);
    s.run(500.0);
    assert_eq!((in_panes(&s).len(), has_keyboard(&s)), (2, box_id(half)));
    s.key(Key::Escape, PLAIN);
    s.run(500.0);
    assert_eq!(in_panes(&s), [View::Thing(all[1])]);
    assert_eq!(has_keyboard(&s), box_id(all[1]), "one goes on where one was");
    assert_eq!(s.window.nova.desk.tabs().len(), 2);
    // A new tab over the whole window stays.
    s.key(Key::Char('t'), CTRL);
    s.run(300.0);
    s.key(Key::Escape, PLAIN);
    s.run(500.0);
    assert_eq!(s.window.nova.desk.tabs().len(), 3);
}
