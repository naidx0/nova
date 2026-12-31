//! Files, taken to the list: from outside the window, and from an answer.

use std::path::PathBuf;

use nova_desk::View;
use nova_model::ThingId;
use stencil_ui::{DragData, DragKinds, DragOps, DropOp, InputEvent, Key, Modifiers, PointerButton};

use crate::control::came::tests::pulled::Film;
use crate::table::tests::{begins, row_of, sessions};
use crate::tests::Screen;

pub fn file(s: &Screen, name: &str) -> PathBuf {
    let path = s.folder().join(name);
    std::fs::write(&path, "Tea 2").unwrap();
    path
}

/// So many come over the window, and stand still there.
pub fn comes(s: &mut Screen, (x, y): (f32, f32), files: usize) {
    let (allowed, mods) = (DragOps::COPY, Modifiers::default());
    let kinds = DragKinds { files, text: false, urls: false };
    s.does(InputEvent::DragEnter { x, y, kinds, allowed, mods });
    s.does(InputEvent::DragOver { x, y, allowed, mods });
    s.run(48.0);
}

fn move_to(s: &mut Screen, (x, y): (f32, f32)) {
    s.does(InputEvent::PointerMove { x, y, pointer: Default::default(), mods: Modifiers::default() });
    s.run(48.0);
}

fn lets_go(s: &mut Screen, (x, y): (f32, f32)) {
    let (button, pointer, mods) = (PointerButton::Primary, Default::default(), Modifiers::default());
    s.does(InputEvent::PointerUp { x, y, button, pointer, mods });
    s.run(200.0);
}

pub fn drops(s: &mut Screen, (x, y): (f32, f32), files: &[&PathBuf]) {
    let data = DragData { files: files.iter().map(|it| (*it).clone()).collect(), ..Default::default() };
    s.does(InputEvent::Drop { x, y, data, op: DropOp::Copy });
    s.run(200.0);
}

fn files(s: &Screen, thing: ThingId) -> Vec<String> {
    s.window.nova.desk.paper(thing).files.to_vec()
}

fn over(s: &mut Screen, thing: ThingId) -> (f32, f32) {
    let row = row_of(s, thing);
    s.middle(row)
}

/// Under the last row, where nothing stands.
fn empty(s: &mut Screen) -> (f32, f32) {
    let list = s.one(".left .list");
    let [x, y, w, h] = s.rect(list);
    (x + w / 2.0, y + h + 80.0)
}

pub fn nothing_is_left(s: &Screen) {
    assert!(s.all(".carried").is_empty() && s.all(".lands").is_empty() && s.all(".window-takes").is_empty());
}

/// It is in the box of that session, and one stays where one is.
#[test]
fn a_file_from_outside_is_let_go_on_a_session_in_the_list() {
    let (mut s, all) = sessions(&["Till", "Receipt"]);
    let path = file(&s, "prices.txt");
    let at = over(&mut s, all[0]);
    comes(&mut s, at, 1);
    assert_eq!((s.says(".gives-to"), s.all(".window-takes").len()), ("Give to Till".into(), 0));
    drops(&mut s, at, &[&path]);
    assert_eq!(files(&s, all[0]), [path.display().to_string()]);
    assert_eq!((s.window.nova.desk.front(), s.window.nova.note()), (View::Thing(all[1]), Some("Given to Till")));
    assert_eq!(s.window.nova.desk.tabs().len(), 2, "and no new session has it too");
    nothing_is_left(&s);
    s.press("#note-undo");
    s.run(200.0);
    assert_eq!(files(&s, all[0]), [""; 0]);
}

#[test]
fn two_files_on_an_empty_place_begin_a_session_with_both() {
    let (mut s, all) = sessions(&["Till"]);
    let (one, other) = (file(&s, "prices.txt"), file(&s, "week.txt"));
    let at = empty(&mut s);
    comes(&mut s, at, 2);
    assert_eq!(s.says(".gives-to"), "New session with these 2");
    drops(&mut s, at, &[&one, &other]);
    let View::New(new) = s.window.nova.desk.front() else { panic!("a new session is in front") };
    assert_eq!(files(&s, new), [one, other].map(|it| it.display().to_string()));
    assert_eq!(files(&s, all[0]), [""; 0]);
    nothing_is_left(&s);
}

/// As over the rest of the window.
#[test]
fn a_folder_on_an_empty_place_begins_a_session_in_it() {
    let (mut s, _) = sessions(&["Till"]);
    let folder = s.folder().join("shop");
    std::fs::create_dir(&folder).unwrap();
    let at = empty(&mut s);
    comes(&mut s, at, 1);
    assert_eq!(s.says(".gives-to"), "New session with this");
    drops(&mut s, at, &[&folder]);
    let View::New(new) = s.window.nova.desk.front() else { panic!("a new session is in front") };
    assert_eq!(files(&s, new), [""; 0]);
    let project = s.window.nova.desk.project_of(new).and_then(|it| s.window.nova.desk.project(it));
    assert_eq!(project.map(|it| it.name), Some("shop"));
}

/// Quicker than a picture.
#[test]
fn a_file_that_is_let_go_at_once_lands_too() {
    let (mut s, all) = sessions(&["Till", "Receipt"]);
    let path = file(&s, "prices.txt");
    let (x, y) = over(&mut s, all[0]);
    let kinds = DragKinds { files: 1, text: false, urls: false };
    s.window.ui.handle_input(InputEvent::DragEnter { x, y, kinds, allowed: DragOps::COPY, mods: Modifiers::default() });
    drops(&mut s, (x, y), &[&path]);
    assert_eq!((files(&s, all[0]).len(), s.window.nova.desk.tabs().len()), (1, 2));
    nothing_is_left(&s);
}

/// They go out of the window again, and into a talk, and onto the page: the list keeps nothing of them.
#[test]
fn files_that_leave_the_list_leave_nothing_there() {
    let (mut s, all) = sessions(&["Till", "Receipt"]);
    let path = file(&s, "prices.txt");
    let at = over(&mut s, all[0]);
    comes(&mut s, at, 1);
    s.does(InputEvent::DragLeave);
    s.run(100.0);
    nothing_is_left(&s);
    comes(&mut s, at, 1);
    let talk = s.middle(s.one(".talk"));
    s.does(InputEvent::DragOver { x: talk.0, y: talk.1, allowed: DragOps::COPY, mods: Modifiers::default() });
    s.run(100.0);
    assert_eq!((s.all(".carried").len(), s.all(".talk-takes").len()), (0, 1));
    drops(&mut s, talk, &[&path]);
    assert_eq!((files(&s, all[0]).len(), files(&s, all[1]).len()), (0, 1));
    nothing_is_left(&s);
}

/// The session went for good while files were held over it: they go nowhere, and no other session gets them.
#[test]
fn files_over_a_session_that_goes_are_given_to_nobody() {
    let (mut s, all) = sessions(&["Till", "Receipt"]);
    let path = file(&s, "prices.txt");
    let at = over(&mut s, all[0]);
    comes(&mut s, at, 1);
    s.window.nova.act(|d| d.delete(all[0]));
    s.until("it is gone", |s| s.window.nova.desk.thing(all[0]).is_none());
    drops(&mut s, at, &[&path]);
    s.run(400.0);
    nothing_is_left(&s);
    assert_eq!((files(&s, all[1]).len(), s.window.nova.desk.tabs().len()), (0, 1));
}

/// Another session comes while one holds them. Nothing moves under the hand, and who was read there gets them.
#[test]
fn files_go_to_whom_one_read_when_the_list_changes_in_the_middle() {
    let (mut s, all) = sessions(&["Till", "Receipt"]);
    let path = file(&s, "prices.txt");
    let at = over(&mut s, all[0]);
    comes(&mut s, at, 1);
    let new = s.window.nova.act(|d| {
        d.new_tab(nova_desk::Strip::Agent);
        d.front().thing().unwrap()
    });
    s.run(600.0);
    assert_eq!(s.says(".gives-to"), "Give to Till");
    drops(&mut s, at, &[&path]);
    assert_eq!((files(&s, all[0]).len(), files(&s, all[1]).len(), files(&s, new).len()), (1, 0, 0));
    nothing_is_left(&s);
}

/// Somebody deleted it while it was in the hand.
#[test]
fn a_file_that_is_gone_when_it_is_let_go_lies_nowhere_and_that_is_said() {
    let mut s = Screen::new();
    let (other, _, folder) = made(&mut s);
    let card = s.one(".made-go");
    let (from, to) = (s.middle(card), over(&mut s, other));
    s.carries(from, to);
    std::fs::remove_file(folder.join("notes.md")).unwrap();
    lets_go(&mut s, to);
    s.run(400.0);
    assert_eq!((files(&s, other).len(), s.all(".carried").len()), (0, 0));
    assert_eq!(s.window.nova.note(), Some("notes.md is not there any more."));
}

/// A session in a folder of its own whose answer made a file, and one before it, "Till on one page".
pub fn made(s: &mut Screen) -> (ThingId, ThingId, PathBuf) {
    let other = begins(s, "Till on one page");
    s.press("#new-tab");
    let thing = s.window.nova.here().unwrap();
    let folder = s.folder().join("shop");
    std::fs::create_dir(&folder).unwrap();
    // A Mac has its temporary folder behind a link, and an agent says where a file really is.
    #[cfg(target_os = "macos")]
    let folder = nova_model::files::real(&folder).unwrap();
    s.window.nova.act(|d| {
        let project = d.make_project(0, "Shop", Some(folder.to_string_lossy().into_owned()));
        d.choose_project(thing, project);
    });
    s.run(48.0);
    s.say("edit notes.md # Mine\nsay The notes are in notes.md.");
    s.until("the card", |s| !s.all(".made-go").is_empty());
    s.run(400.0);
    (other, thing, folder)
}

/// What an agent made goes from its answer to another session, and Escape brings it back.
#[test]
fn a_file_goes_from_an_answer_to_another_session() {
    let mut s = Screen::new();
    let (other, thing, folder) = made(&mut s);
    let card = s.one(".made-go");
    let (from, to) = (s.middle(card), over(&mut s, other));
    s.carries(from, to);
    assert_eq!(s.says(".carried .fades:not(.gives-to)"), "notes.md");
    assert_eq!(s.says(".gives-to"), "Give to Till on one page");
    s.key(Key::Escape, Modifiers::default());
    s.run(400.0);
    assert_eq!((files(&s, other).len(), s.all(".carried").len()), (0, 0));
    s.carries(from, to);
    lets_go(&mut s, to);
    assert_eq!(files(&s, other), [folder.join("notes.md").display().to_string()]);
    // Beside its talk, and as a tab of its own.
    let [x, y, w, h] = s.rect(s.one(".pane.on"));
    s.carries(from, (x + w * 0.5, y + h * 0.5));
    assert_eq!(s.says(".gives-to"), "", "its own talk is all around it");
    let side = (x + w * 0.95, y + h * 0.5);
    move_to(&mut s, side);
    assert_eq!(s.says(".gives-to"), "Open beside");
    lets_go(&mut s, side);
    s.until("the file", |s| s.all(".pane").len() == 2);
    s.press(".pane.on .close, .pane.on [aria-label^=\"Close\"]");
    s.until("alone again", |s| s.all(".pane").len() == 1);
    s.run(400.0);
    let tabs = s.window.nova.desk.tabs().len();
    let (from, row) = (s.middle(s.one(".made-go")), s.one("#tabs"));
    let to = s.middle(row);
    s.carries(from, to);
    assert_eq!(s.says(".gives-to"), "Open as a tab");
    lets_go(&mut s, to);
    s.run(400.0);
    assert_eq!(s.window.nova.desk.tabs().len(), tabs + 1);
    s.window.nova.act(|d| d.go(View::Thing(thing)));
    s.run(400.0);
    // A press is still a press.
    let card = s.one(".made-go");
    s.press_with(card, PointerButton::Primary);
    s.until("the file", |s| s.all(".pane").len() == 2);
}

/// Without a hand too: the menu of its card has all who can have it.
#[test]
fn a_file_of_an_answer_is_given_by_its_menu() {
    let mut s = Screen::new();
    let (other, thing, folder) = made(&mut s);
    let card = s.one(".made-go");
    s.press_with(card, PointerButton::Secondary);
    s.run(300.0);
    s.choose("Give to\u{2026}");
    s.run(300.0);
    assert_eq!(s.each(".pop:not(.closing) .mi")[..2], ["New session", "Edit notes.md Mine"]);
    s.choose("Till on one page");
    s.run(300.0);
    assert_eq!(files(&s, other), [folder.join("notes.md").display().to_string()]);
    assert_eq!(s.window.nova.here(), Some(thing));
}

/// `NOVA_PICTURES=<folder>`: single pictures for a film.
#[test]
#[ignore = "pictures to look at"]
fn film_of_a_file_out_of_an_answer() {
    film((1440.0, 900.0));
}

#[test]
#[ignore = "pictures to look at"]
fn film_of_a_file_out_of_an_answer_at_480() {
    film((480.0, 900.0));
}

fn film(size: (f32, f32)) {
    let Some(mut film) = Film::new(&format!("27-drag-file-{}-", size.0), size, 2) else { return };
    let mut s = Screen::new();
    let (other, ..) = made(&mut s);
    s.window.nova.act(|d| _ = d.set("frame", "black"));
    film.begins(&mut s, "A file out of an answer");
    let card = s.one(".made-go");
    film.takes(&mut s, card);
    if size.0 < 640.0 {
        film.moves(&mut s, (5.0, 420.0), 80);
        film.runs(&mut s, 100);
    }
    let to = over(&mut s, other);
    film.moves(&mut s, to, 90);
    film.runs(&mut s, 44);
    film.lets_go(&mut s, 90);
    film.moves(&mut s, (size.0 * 0.6, size.1 * 0.7), 50);
    film.runs(&mut s, 50);
    assert_eq!(files(&s, other).len(), 1);
}

/// The system draws what is in the hand there, so only what the window does with it shows.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_files_from_outside() {
    let (mut s, all) = sessions(&["Receipt one cent off", "Berth in May"]);
    let folder = file(&s, "prices.txt");
    s.window.nova.act(|d| _ = d.set("frame", "black"));
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    s.run(600.0);
    let (row, place) = (over(&mut s, all[0]), empty(&mut s));
    for (name, at, many) in [("row", row, 1), ("empty", place, 3)] {
        comes(&mut s, at, many);
        s.run(400.0);
        s.shot(&format!("27-files-outside-{name}"));
        s.does(InputEvent::DragLeave);
        s.run(300.0);
    }
    comes(&mut s, row, 1);
    drops(&mut s, row, &[&folder]);
    s.shot("27-files-outside-given");
}
