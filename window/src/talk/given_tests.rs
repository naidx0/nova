//! Pictures, files and words that are pasted or let go over a talk.

use std::path::PathBuf;

use stencil_ui::{ClipboardData, DragData, DragKinds, DragOps, DropOp, InputEvent, Key, Modifiers, PointerButton};
use stencil_window::Doc;

use super::tests::thing;
use crate::nova::box_id;
use crate::tests::Screen;

/// As a screen that was photographed: a head, and rows of text.
fn picture(width: u32, height: u32) -> stencil_window::Image {
    let dot = |i: u32| {
        let (x, y) = (i % width, i / width);
        let ink = y < height / 8 || y / 12 % 3 == 0 && x > width / 12 && x < width - width / (3 + y / 36 % 4);
        stencil_ui::color::Rgba8(if ink { [70, 110, 240, 255] } else { [246, 246, 246, 255] })
    };
    stencil_window::Image { width, height, scale: 1.0, pixels: (0..width * height).map(dot).collect(), template: false }
}

fn pastes(s: &mut Screen, what: ClipboardData) -> bool {
    let took = s.window.paste(&what);
    s.run(48.0);
    took
}

fn files(s: &Screen) -> Vec<String> {
    s.window.nova.desk.paper(thing(s)).files.to_vec()
}

fn value(s: &Screen) -> String {
    s.window.ui.input_value(s.one(&format!("#{}", box_id(thing(s))))).to_owned()
}

#[test]
fn a_pasted_picture_goes_with_the_message_and_stands_in_the_talk() {
    let mut s = Screen::new();
    s.types("What is wrong here?");
    assert!(pastes(&mut s, ClipboardData { image: Some(picture(3_000, 1_500)), ..Default::default() }));
    let [path] = files(&s).try_into().unwrap();
    assert!(PathBuf::from(&path).starts_with(s.folder().join("pasted")), "{path}");
    let bytes = std::fs::read(&path).unwrap();
    let side = |at: usize| u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap());
    assert_eq!((&bytes[1..4], side(16), side(20)), (&b"PNG"[..], 2_000, 1_000), "as large as every agent takes it");
    s.until("it is seen in the box", |s| s.all(".taken .given .made-shot").len() == 1);
    assert_eq!(value(&s), "What is wrong here?", "the words stay");
    s.key(Key::Enter, Modifiers::default());
    s.until("it is seen in the talk", |s| s.all(".said .given .made-shot").len() == 1);
    assert_eq!((files(&s).len(), s.all(".taken .given").len()), (0, 0), "and it is gone once");
    s.until("the agent has it", |s| s.log().contains(&format!("given {path}\n")));
}

/// One letter of the clipboard is no letter of theirs, though it looks as if it was typed.
#[test]
fn a_single_pasted_letter_did_not_come_by_hand() {
    for pasted in [false, true] {
        let mut s = Screen::new();
        s.types("show me the p");
        if pasted {
            pastes(&mut s, ClipboardData { text: Some("a".into()), ..Default::default() });
        } else {
            s.types("a");
        }
        s.types("ge");
        assert_eq!(value(&s), "show me the page");
        s.for_an_agent();
        s.key(Key::Enter, Modifiers::default());
        s.run(48.0);
        assert_eq!(value(&s), "", "it is sent");
        assert_eq!(s.window.nova.desk.has_habits(), !pasted, "only what is typed is learned");
    }
}

#[test]
fn a_picture_is_looked_at_and_taken_away_again() {
    let mut s = Screen::new();
    for _ in 0..2 {
        pastes(&mut s, ClipboardData { image: Some(picture(40, 30)), ..Default::default() });
        std::thread::sleep(std::time::Duration::from_millis(3));
    }
    let two = files(&s);
    assert_eq!(two.len(), 2, "each paste is one more");
    s.press_with(s.all(".given-away")[0], PointerButton::Primary);
    s.run(48.0);
    assert_eq!(files(&s), two[1..]);
}

#[test]
fn copied_files_go_with_it_and_words_stay_words() {
    let mut s = Screen::new();
    let prices = s.folder().join("prices.txt");
    std::fs::write(&prices, "Tea 2").unwrap();
    // A folder of files gives their names as words, too.
    assert!(pastes(
        &mut s,
        ClipboardData { files: vec![prices.clone()], text: Some("prices.txt".into()), ..Default::default() }
    ));
    pastes(&mut s, ClipboardData { files: vec![prices.clone()], ..Default::default() });
    assert_eq!((files(&s), value(&s)), (vec![prices.display().to_string()], String::new()));
    // A table gives its picture beside its words.
    s.types("A ");
    pastes(&mut s, ClipboardData { text: Some("Tea\t2".into()), image: Some(picture(9, 9)), ..Default::default() });
    assert_eq!((files(&s).len(), value(&s).as_str()), (1, "A Tea\t2"));
}

/// This talk is to be on another computer, and that one is away.
fn studio_is_away(s: &mut Screen) {
    use nova_model::{Down, Host, HostId, No, NoCode, PROTOCOL, Row, StartId, ThingId, Workspace, WorkspaceId};
    let it = thing(s);
    s.window.nova.act(|d| {
        let made = None;
        let (name, system, version) = ("Studio".into(), "macos".into(), "1".into());
        let host = Host { id: HostId::new(), name, system, laptop: false, made, version };
        d.link("other");
        d.hear("other", Down::Welcome { protocol: PROTOCOL, host, start: StartId::new(), nova: ThingId::new() });
        let shop = Workspace { rev: 1, ..Workspace::new(WorkspaceId::new(), "Shop".into(), None, 1) };
        d.hear("other", Down::Rows { rev: 1, rows: vec![Row::Workspace(shop)], anew: true });
        // Its list is whole once the question behind it has an answer.
        let no = || No { code: NoCode::Missing, words: String::new() };
        (1..99).for_each(|id| d.hear("other", Down::Got { id, got: Err(no()) }));
        let studio = d.own_computers().into_iter().find(|(_, it)| it.name == "Studio").unwrap().0;
        d.choose_computer(it, studio);
        d.hear("other", Down::Bye { words: String::new() });
    });
    s.run(48.0);
    assert!(s.window.nova.desk.is_far(it));
}

/// Enter took them out of the box without sending them, and a second Enter sent the words alone.
#[test]
fn files_for_a_computer_that_is_away_stay_at_the_box() {
    let mut s = Screen::new();
    let prices = s.folder().join("prices.txt");
    std::fs::write(&prices, "Tea 2").unwrap();
    pastes(&mut s, ClipboardData { files: vec![prices.clone()], ..Default::default() });
    s.types("Look at these");
    studio_is_away(&mut s);
    for _ in 0..2 {
        s.key(Key::Enter, Modifiers::default());
        s.run(48.0);
        assert!(s.window.nova.note().is_some_and(|it| it.contains("Studio is offline")));
        assert_eq!((files(&s), value(&s).as_str()), (vec![prices.display().to_string()], "Look at these"));
    }
}

/// It was not even at the box, and Enter sent the words alone.
#[test]
fn what_is_pasted_while_the_computer_is_away_stays_at_the_box_too() {
    let mut s = Screen::new();
    let prices = s.folder().join("prices.txt");
    std::fs::write(&prices, "Tea 2").unwrap();
    s.types("Look at these");
    studio_is_away(&mut s);
    pastes(&mut s, ClipboardData { files: vec![prices.clone()], ..Default::default() });
    s.key(Key::Enter, Modifiers::default());
    s.run(48.0);
    assert!(s.window.nova.note().is_some_and(|it| it.contains("Studio is offline")));
    assert_eq!((files(&s), value(&s).as_str()), (vec![prices.display().to_string()], "Look at these"));
}

#[test]
fn a_paste_finds_the_box_from_the_talk_and_leaves_other_fields_alone() {
    let mut s = Screen::new();
    s.window.ui.blur();
    pastes(&mut s, ClipboardData { text: Some("Tea".into()), ..Default::default() });
    assert_eq!(value(&s), "Tea");
    s.key(Key::Char('k'), Modifiers { primary: true, ..Modifiers::default() });
    s.run(300.0);
    assert!(
        !pastes(&mut s, ClipboardData { image: Some(picture(9, 9)), ..Default::default() }),
        "a search takes no picture"
    );
    assert_eq!(files(&s), [""; 0]);
}

#[test]
fn files_are_let_go_anywhere_over_the_talk() {
    let mut s = Screen::new();
    let prices = s.folder().join("prices.txt");
    std::fs::write(&prices, "Tea 2").unwrap();
    let (x, y) = s.middle(s.one(".talk"));
    let (allowed, mods) = (DragOps::COPY, Modifiers::default());
    let comes = |s: &mut Screen, files: usize| {
        let kinds = DragKinds { files, text: files == 0, urls: false };
        s.does(InputEvent::DragEnter { x, y, kinds, allowed, mods });
        s.does(InputEvent::DragOver { x, y, allowed, mods });
        s.run(32.0);
        s.all(".talk-takes").len()
    };
    assert_eq!(comes(&mut s, 0), 0, "words are not taken");
    s.does(InputEvent::DragLeave);
    assert_eq!(comes(&mut s, 1), 1);
    s.does(InputEvent::DragLeave);
    s.run(32.0);
    assert_eq!(s.all(".talk-takes").len(), 0);
    comes(&mut s, 1);
    s.does(InputEvent::Drop {
        x,
        y,
        data: DragData { files: vec![prices.clone()], ..Default::default() },
        op: DropOp::Copy,
    });
    s.run(48.0);
    assert_eq!((files(&s), s.all(".talk-takes").len()), (vec![prices.display().to_string()], 0));
}

/// Files that come before the box has its plus are for the window, and it is lit. When the talk takes them after all, that
/// light goes too: it stayed over everything until the next drag.
#[test]
fn nothing_stays_lit_when_the_box_was_ready_only_while_files_were_over_it() {
    let mut s = Screen::new();
    let folder = s.folder().join("shop");
    std::fs::create_dir(&folder).unwrap();
    let (plus, (x, y)) = (s.one(&format!("#plus-{}", thing(&s))), s.middle(s.one(".talk")));
    let id = format!("plus-{}", thing(&s));
    let (allowed, mods) = (DragOps::COPY, Modifiers::default());
    s.window.ui.remove_attr(plus, "id");
    s.does(InputEvent::DragEnter { x, y, kinds: DragKinds { files: 1, text: false, urls: false }, allowed, mods });
    s.does(InputEvent::DragOver { x, y, allowed, mods });
    assert_eq!((s.all(".window-takes").len(), s.all(".talk-takes").len()), (1, 0));
    s.window.ui.set_attr(plus, "id", id);
    s.does(InputEvent::DragOver { x, y, allowed, mods });
    assert_eq!((s.all(".window-takes").len(), s.all(".talk-takes").len()), (0, 1), "one light at a time");
    s.does(InputEvent::Drop { x, y, data: DragData { files: vec![folder], ..Default::default() }, op: DropOp::Copy });
    s.run(200.0);
    assert_eq!(s.all(".window-takes, .talk-takes"), []);
}

#[test]
#[ignore = "pictures to look at"]
fn pictures_of_what_is_given() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    let prices = s.folder().join("prices.txt");
    std::fs::write(&prices, "Tea 2").unwrap();
    s.types("The button lies over the text on a small screen, and in the second one it is gone. Can you look?");
    for (wide, high) in [(1_440, 900), (390, 844)] {
        pastes(&mut s, ClipboardData { image: Some(picture(wide, high)), ..Default::default() });
    }
    pastes(&mut s, ClipboardData { files: vec![prices], ..Default::default() });
    s.until("they are seen", |s| s.all(".taken .made-shot").len() == 2);
    s.still("given-new");
    let over = s.all(".given")[0];
    s.over(over);
    s.still("given-over");
    s.over_nothing();
    s.key(Key::Enter, Modifiers::default());
    s.until("they are sent", |s| s.all(".said .made-shot").len() == 2 && !s.window.nova.desk.paper(thing(s)).works);
    s.run(600.0);
    s.still("given-sent");
    let (x, y) = s.middle(s.one(".talk"));
    let (allowed, mods) = (DragOps::COPY, Modifiers::default());
    s.does(InputEvent::DragEnter { x, y, kinds: DragKinds { files: 1, text: false, urls: false }, allowed, mods });
    s.does(InputEvent::DragOver { x, y, allowed, mods });
    s.still("given-let-go");
}
