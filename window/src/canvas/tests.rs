//! Drawings in the real window, on files in a folder of the test.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use nova_desk::{Command as Asks, View};
use nova_model::ThingId;
use stencil_canvas::doc::Doc;
use stencil_canvas::editor::Make;
use stencil_canvas::editor::{Command, Editor, Tool};
use stencil_canvas::export;
use stencil_canvas::geom::DRect;
use stencil_canvas::model::{Form, Id, Ids, Kind, Snapshot};
use stencil_canvas::view::CanvasView;
use stencil_math::DVec2;
use stencil_ui::{InputEvent, Key, Modifiers, PointerButton};

use super::by_name;
use super::frames::{self, Frame};
use crate::tests::Screen;

const NONE: Modifiers = Modifiers { shift: false, alt: false, primary: false, secondary: false, alt_right: false };
pub(super) const MAIN: Modifiers = Modifiers { primary: true, ..NONE };
/// What was taken back is done again: each system has its own key for that.
const AGAIN: (Key, Modifiers) = if cfg!(target_os = "macos") {
    (Key::Char('z'), Modifiers { shift: true, ..MAIN })
} else {
    (Key::Char('y'), MAIN)
};

/// A window with a project in a folder, and an empty drawing in front that was begun under the plus.
pub(super) fn begun() -> (Screen, PathBuf) {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    let work = s.folder().join("shop");
    std::fs::create_dir_all(&work).unwrap();
    let work = nova_model::files::real(work).unwrap();
    let (thing, folder) = (s.window.nova.here().unwrap(), work.to_string_lossy().into_owned());
    s.window.nova.act(|d| {
        let project = d.make_project(0, "Shop", Some(folder));
        d.choose_project(thing, project);
    });
    s.run(48.0);
    s.press("#new-tab");
    s.run(48.0);
    s.press("#new-canvas");
    ready(&mut s);
    (s, work)
}

pub(super) fn ready(s: &mut Screen) {
    s.until("a drawing", |s| !s.all(".canvas-bar").is_empty() && s.all(".canvas .cv").len() == 1);
    s.run(300.0);
}

pub(super) fn here(s: &Screen) -> ThingId {
    s.window.nova.desk.front().thing().expect("a drawing is in front")
}

pub(super) fn view(s: &Screen) -> CanvasView {
    by_name(&s.window.ui, here(s)).expect("it has its surface")
}

pub(super) fn view_of(s: &Screen, thing: ThingId) -> CanvasView {
    by_name(&s.window.ui, thing).expect("it has its surface")
}

pub(super) fn count(s: &Screen) -> usize {
    view(s).editor().doc().snapshot().shapes.len()
}

/// So far from its upper left corner.
pub(super) fn at(s: &mut Screen, x: f32, y: f32) -> (f32, f32) {
    let [left, top, ..] = s.rect(s.one(".canvas-place"));
    (left + x, top + y)
}

pub(super) fn draws(s: &mut Screen, name: &str, from: (f32, f32), to: (f32, f32)) {
    s.press(&format!(".canvas-bar [aria-label=\"{name}\"]"));
    let (from, to) = (at(s, from.0, from.1), at(s, to.0, to.1));
    s.pulls(from, to);
}

pub(super) fn lies(path: &Path) -> Option<Snapshot> {
    export::open(&std::fs::read(path).ok()?, &mut Ids::new(1)).ok()
}

pub(super) fn holds(s: &mut Screen, path: &Path, count: usize) {
    s.until("it lies there", |_| lies(path).is_some_and(|it| it.shapes.len() == count));
}

/// Nobody saves anything: it lies in the folder of the project with its first stroke, and is there in the next window.
#[test]
fn a_new_drawing_is_kept_with_its_first_stroke_and_comes_back() {
    let (mut s, work) = begun();
    let file = work.join("Drawing.canvas.stx");
    s.run(3_000.0);
    assert!(!file.exists(), "nothing was drawn yet");
    assert_eq!(s.says(".tab.on"), "Drawing");
    assert_eq!(s.says(".canvas-hint"), "Draw, or describe what to draw");
    draws(&mut s, "Rectangle", (300.0, 200.0), (500.0, 320.0));
    assert!(s.all(".canvas-hint").is_empty());
    assert_eq!(count(&s), 1);
    holds(&mut s, &file, 1);
    let left: Vec<_> = std::fs::read_dir(&work).unwrap().map(|it| it.unwrap().file_name()).collect();
    assert_eq!(left, ["Drawing.canvas.stx"], "nothing else is left beside it");

    // The window goes in the middle of the next one.
    draws(&mut s, "Rectangle", (600.0, 200.0), (700.0, 320.0));
    let mut s = s.again();
    ready(&mut s);
    s.until("both are there", |s| count(s) == 2);
    assert_eq!(lies(&file).unwrap().shapes.len(), 2);
}

/// Two of them are two files, also before anything is in the first.
#[test]
fn the_next_one_has_a_name_of_its_own() {
    let (mut s, work) = begun();
    s.press("#new-tab");
    s.run(48.0);
    s.key(Key::Char('k'), MAIN);
    s.types("new canvas");
    s.until("its line", |s| s.says(".hit.on").contains("New canvas"));
    s.key(Key::Enter, NONE);
    s.until("the second", |s| s.says(".tab.on") == "Drawing 2");
    ready(&mut s);
    draws(&mut s, "Rectangle", (300.0, 200.0), (500.0, 320.0));
    holds(&mut s, &work.join("Drawing 2.canvas.stx"), 1);
    assert!(!work.join("Drawing.canvas.stx").exists());
}

/// What one draws is one step back from what was, also after another tab was in front. An empty one leaves no file.
#[test]
fn it_keeps_its_steps_while_another_tab_is_in_front() {
    let (mut s, work) = begun();
    let file = work.join("Drawing.canvas.stx");
    draws(&mut s, "Rectangle", (300.0, 200.0), (500.0, 320.0));
    holds(&mut s, &file, 1);
    let (thing, camera) = (here(&s), view(&s).editor().camera());
    s.press("#new-tab");
    s.until("it is away", |s| s.all(".canvas").is_empty());
    s.window.nova.act(|d| d.go(View::Thing(thing)));
    ready(&mut s);
    assert_eq!((count(&s), view(&s).editor().camera()), (1, camera));
    s.key(Key::Char('z'), MAIN);
    assert_eq!(count(&s), 0);
    s.until("its file is gone", |_| !file.exists());
    s.key(AGAIN.0, AGAIN.1);
    holds(&mut s, &file, 1);
}

/// Somebody else writes the file while one draws in it: both are there, in the window and on the disk.
#[test]
fn what_somebody_else_wrote_comes_in_and_nothing_is_lost() {
    let (mut s, work) = begun();
    let file = work.join("Drawing.canvas.stx");
    draws(&mut s, "Rectangle", (300.0, 200.0), (500.0, 320.0));
    holds(&mut s, &file, 1);
    let mut theirs = lies(&file).unwrap();
    let mut one = theirs.shapes[0].clone();
    (one.id, one.x) = (Ids::new(77).mint(), one.x + 400.0);
    theirs.shapes.push(one);
    std::fs::write(&file, export::file(&Doc::new(theirs))).unwrap();
    draws(&mut s, "Rectangle", (300.0, 400.0), (500.0, 520.0));
    s.until("theirs is in ours", |s| count(s) == 3);
    holds(&mut s, &file, 3);
}

/// The same when its tab goes before the window has seen what they wrote.
#[test]
fn what_somebody_else_wrote_is_kept_with_ours_when_the_tab_goes() {
    let (mut s, work) = begun();
    let file = work.join("Drawing.canvas.stx");
    draws(&mut s, "Rectangle", (300.0, 200.0), (500.0, 320.0));
    holds(&mut s, &file, 1);
    draws(&mut s, "Rectangle", (300.0, 400.0), (500.0, 520.0));
    let mut theirs = lies(&file).unwrap();
    let mut one = theirs.shapes[0].clone();
    (one.id, one.x) = (Ids::new(77).mint(), one.x + 400.0);
    theirs.shapes.push(one);
    std::fs::write(&file, export::file(&Doc::new(theirs))).unwrap();
    s.key(Key::Char('w'), MAIN);
    holds(&mut s, &file, 3);
    let _window = s.again();
    assert_eq!(lies(&file).unwrap().shapes.len(), 3);
}

/// The kit has keys that are those of the window too. There the window wins, and what is left is for drawing.
#[test]
fn the_keys_of_the_window_stay_its_own_and_letters_choose_what_one_draws_with() {
    let (mut s, _) = begun();
    let tool = |s: &Screen| view(s).editor().tool();
    s.key(Key::Char('r'), NONE);
    assert_eq!(tool(&s), Tool::Geo(Form::Rect));
    s.key(Key::Char('v'), NONE);
    assert_eq!(tool(&s), Tool::Select);
    draws(&mut s, "Rectangle", (300.0, 200.0), (500.0, 320.0));

    let mut both = vec![];
    for (name, does, _) in nova_desk::KEYS.iter().filter(|it| it.1 != Asks::Escape) {
        let mut parts: Vec<_> = name.split('+').collect();
        let key = match parts.pop().unwrap() {
            "Tab" => Key::Tab,
            "Enter" => Key::Enter,
            "Left" => Key::Left,
            "Right" => Key::Right,
            "Up" => Key::Up,
            "Down" => Key::Down,
            one => Key::Char(one.to_lowercase().chars().next().unwrap()),
        };
        let mods = Modifiers {
            primary: parts.contains(&"Ctrl"),
            shift: parts.contains(&"Shift"),
            alt: parts.contains(&"Alt"),
            ..NONE
        };
        if Command::from_key(&key, mods).is_some() {
            both.push((key, mods, *does));
        }
    }
    assert!(both.iter().any(|it| it.2 == Asks::Split(nova_desk::Side::Right)), "{both:?}");
    let zoom = view(&s).editor().camera().zoom;
    for (key, mods, _) in both.iter().filter(|it| matches!(it.2, Asks::Size(_))) {
        s.key(*key, *mods);
        assert_eq!(view(&s).editor().camera().zoom, zoom, "{key:?}");
    }
    let panes = s.all(".pane").len();
    s.key(Key::Char('d'), MAIN);
    s.run(300.0);
    assert_eq!(s.all(".pane").len(), panes + 1, "it splits, and nothing is drawn twice");
    let first = by_name(&s.window.ui, drawing(&s)).unwrap();
    assert_eq!(first.editor().doc().snapshot().shapes.len(), 1);
}

fn drawing(s: &Screen) -> ThingId {
    s.window.nova.desk.things().find(|it| it.kind.file().is_some()).unwrap().id
}

/// What is copied there comes back as the same shape and not as words, and a letter in a box is no key.
#[test]
fn shapes_are_copied_as_shapes_and_words_are_written_into_them() {
    let (mut s, _) = begun();
    draws(&mut s, "Rectangle", (300.0, 200.0), (500.0, 320.0));
    s.key(Key::Char('c'), MAIN);
    let clip = view(&s).copy().expect("it is chosen");
    let copied = stencil_ui::ClipboardData {
        text: clip.text,
        custom: vec![(stencil_canvas::editor::CLIP_TYPE.into(), clip.data)],
        ..Default::default()
    };
    assert!(stencil_window::Doc::paste(&mut s.window, &copied));
    s.run(48.0);
    assert_eq!(count(&s), 2);
    s.key(Key::Enter, NONE);
    s.run(48.0);
    s.types("rvo");
    s.key(Key::Escape, NONE);
    s.run(48.0);
    let words = export::file(view(&s).editor().doc());
    assert!(String::from_utf8_lossy(&words).contains("rvo"), "{}", String::from_utf8_lossy(&words));
    assert_eq!(count(&s), 2);
}

/// Beside what is chosen stands how it looks. A colour with its ground and its words is one step, there and back.
#[test]
fn what_belongs_to_a_shape_stands_beside_it() {
    use super::colors::{Ground, of};
    use stencil_canvas::model::{Color, Kind, Shape, Swatch};
    let (mut s, _) = begun();
    let one = |s: &Screen| view(s).editor().doc().snapshot().shapes[0].clone();
    let words = |it: &Shape| if let Kind::Geo(it) = &it.kind { it.label.style.color } else { panic!("{it:?}") };
    assert!(s.all(".canvas-beside").is_empty());
    draws(&mut s, "Rectangle", (300.0, 300.0), (500.0, 420.0));
    // It waits until one rests, which 300 were too short for.
    s.run(600.0);
    let [x, y, w, h] = s.rect(s.one(".canvas-beside"));
    let (left, top) = at(&mut s, 300.0, 300.0);
    assert!((x + w / 2.0 - left - 100.0).abs() < 2.0 && y + h < top, "{:?}", (x, y, w, h, left, top));
    let blue = format!(".canvas-beside [aria-label=\"{}\"]", Swatch::BLUE.label());
    s.press(&blue);
    let plain = one(&s);
    s.press(".canvas-beside [aria-label=\"Light fill\"]");
    let thin = one(&s);
    assert_eq!(of(&thin.kind), Ground::Thin);
    assert_ne!(words(&thin), Color::Swatch(Swatch::BLUE), "nobody could read it");
    assert_eq!(s.all(&format!("{blue}.on")).len(), 1, "it is still blue");
    s.press(".canvas-beside [aria-label=\"Solid fill\"]");
    let solid = one(&s);
    assert_eq!(of(&solid.kind), Ground::Solid);
    assert_ne!(words(&solid), words(&thin), "dark on the bright one, light on the thin one");
    for was in [&thin, &plain] {
        s.key(Key::Char('z'), MAIN);
        s.run(48.0);
        assert_eq!(&one(&s), was);
    }
    s.key(AGAIN.0, AGAIN.1);
    s.run(48.0);
    assert_eq!(words(&one(&s)), words(&thin), "also when it is done again");
}

/// It lay over what one had just drawn above. While one draws or writes it is away, and then it takes the side with the least
/// under it, and keeps that.
#[test]
fn the_colours_wait_until_one_rests_and_lie_over_nothing() {
    let (mut s, _) = begun();
    let glass = |s: &mut Screen| s.all(".canvas-beside:not(.bye)").first().copied().map(|it| s.rect(it));
    // Three boxes under each other, with no room for it between them.
    let boxes = [(200.0, 280.0), (320.0, 400.0), (440.0, 520.0)];
    for (n, (top, foot)) in boxes.into_iter().enumerate() {
        draws(&mut s, "Rectangle", (300.0, top), (500.0, foot));
        s.run(48.0);
        assert!(glass(&mut s).is_none(), "one draws on");
        s.key(Key::Enter, NONE);
        s.types(&format!("Part {n}"));
        s.run(900.0);
        assert!(glass(&mut s).is_none(), "one writes");
        s.key(Key::Escape, NONE);
        s.run(48.0);
        assert!(glass(&mut s).is_none(), "not at once");
        s.run(900.0);
        let [_, y, _, h] = glass(&mut s).expect("one rests");
        let (up, down) = (at(&mut s, 300.0, top).1, at(&mut s, 300.0, foot).1);
        if n == 0 {
            assert!(y + h <= up, "above it is as good as anywhere: {y} {up}");
        } else {
            assert!(y >= down, "over it there is another one: {y} {down}");
        }
    }
    let middle = with_words(&s, "Part 1");
    view(&s).edit(&mut s.window.ui, |it, _| it.select(&[middle]));
    s.run(900.0);
    let right = at(&mut s, 500.0, 320.0).0;
    let is = glass(&mut s).expect("it is chosen");
    assert!(is[0] >= right, "beside it, where nothing is: {is:?} {right}");
    s.press(".canvas-beside [aria-label=\"Light fill\"]");
    s.run(300.0);
    assert_eq!(glass(&mut s), Some(is), "it does not go away under the hand");
    s.press(".canvas-bar [aria-label=\"Rectangle\"]");
    s.run(300.0);
    assert!(glass(&mut s).is_none(), "the next one may begin right there");
}

/// Smaller, what stood over it is nearer than the glass is high.
#[test]
fn the_colours_look_for_another_side_when_one_sees_it_smaller() {
    let (mut s, _) = begun();
    for (top, foot) in [(200.0, 280.0), (380.0, 460.0)] {
        draws(&mut s, "Rectangle", (300.0, top), (500.0, foot));
        s.run(900.0);
    }
    let ids: Vec<_> = view(&s).editor().doc().paint_order().to_vec();
    let edge = |s: &mut Screen, id: Id, foot: bool| {
        let it = view(s).editor().doc().bounds(id);
        seen(s, it.x, if foot { it.y + it.h } else { it.y }).1
    };
    let glass = |s: &mut Screen| s.rect(s.one(".canvas-beside:not(.bye)"));
    let [_, y, _, h] = glass(&mut s);
    assert!(y >= edge(&mut s, ids[0], true) && y + h <= edge(&mut s, ids[1], false), "between them there is room");
    // At once, as when a talk opens beside it. The glass is there all the time.
    view(&s).edit(&mut s.window.ui, |it, _| {
        let now = it.camera();
        it.set_camera(stencil_canvas::camera::Camera { zoom: now.zoom / 2.0, ..now });
    });
    s.run(300.0);
    let [_, y, ..] = glass(&mut s);
    assert!(y >= edge(&mut s, ids[1], true), "and now there is none: {y}");
}

/// What the small arrow in the bar opens.
fn takes_other(s: &mut Screen, says: &str) {
    opens_more(s);
    chooses(s, says);
}

/// It looks into the folders of the sets first.
fn opens_more(s: &mut Screen) {
    s.press(".canvas-more");
    s.until("what is under the small arrow", |s| !s.all(".pop:not(.closing) .mi").is_empty());
    s.run(100.0);
}

fn named(s: &Screen, what: &str) -> String {
    let name = s.window.ui.attr(s.one(what), "aria-label");
    name.and_then(|it| it.text()).map(|it| it.into_owned()).unwrap_or_default()
}

/// Six stand in the bar and the rest under the small arrow, each with its sign. What was used last of the rest stands beside
/// it, whether it was chosen there or with its key.
#[test]
fn the_rest_is_under_the_small_arrow_and_the_last_one_stands_beside_it() {
    let (mut s, _) = begun();
    let tool = |s: &Screen| view(s).editor().tool();
    let lit = |s: &Screen| {
        let all = s.all(".canvas-bar .on");
        assert_eq!(all.len(), 1, "one is in the hand");
        let name = s.window.ui.attr(all[0], "aria-label");
        name.and_then(|it| it.text()).map(|it| it.into_owned()).unwrap_or_default()
    };
    assert_eq!(named(&s, ".canvas-last"), "Note", "people plan with notes");
    s.press(".canvas-last");
    assert_eq!((tool(&s), lit(&s)), (Tool::Geo(Form::Note), "Note".into()));
    opens_more(&mut s);
    let signs = s.all(".pop:not(.closing) .mi [part=lead] svg").len();
    let sets = s.all(".pop:not(.closing) .mi .pop-shot").len();
    // And the folder of the sets.
    assert_eq!((s.all(".pop:not(.closing) .mi").len(), signs, sets), (9 + 4 + 1, 9 + 1, 4));
    for shot in s.all(".pop:not(.closing) .pop-shot") {
        let row = s.window.ui.closest(shot, ".mi").unwrap();
        let ([x, y, w, h], [_, top, _, high]) = (s.rect(shot), s.rect(row));
        let lead = s.window.ui.closest(shot, ".mi-lead").unwrap();
        let [left, _, wide, _] = s.rect(lead);
        assert!(y >= top && y + h <= top + high, "it stays in its row");
        assert!(x >= left - 0.5 && x + w <= left + wide + 0.5, "and leaves the name alone");
    }
    chooses(&mut s, "Diamond");
    assert_eq!((tool(&s), lit(&s)), (Tool::Geo(Form::Diamond), "Diamond".into()));
    s.press(".canvas-bar [aria-label=\"Rectangle\"]");
    s.press(".canvas-bar [aria-label=\"Rectangle\"]");
    assert!(s.all(".pop:not(.closing) .mi").is_empty(), "nothing is hidden under a second press");
    assert_eq!((lit(&s), named(&s, ".canvas-last")), ("Rectangle".into(), "Diamond".into()));
    s.press(".canvas-last");
    assert_eq!((tool(&s), lit(&s)), (Tool::Geo(Form::Diamond), "Diamond".into()));
    s.press(".canvas-bar [aria-label=\"Frame\"]");
    assert_eq!(lit(&s), "Frame");
    s.press(".canvas-bar [aria-label=\"Rectangle\"]");
    assert_eq!(lit(&s), "Rectangle", "for the kit both are one tool");
    s.key(Key::Char('o'), NONE);
    assert_eq!((lit(&s), named(&s, ".canvas-last")), ("Circle".into(), "Circle".into()));
    for pen in ['p', 'd'] {
        s.key(Key::Char('v'), NONE);
        s.key(Key::Char(pen), NONE);
        assert_eq!((tool(&s), lit(&s)), (Tool::Draw, "Pen".into()), "{pen}");
    }
    assert_eq!(named(&s, ".canvas-last"), "Circle");
}

/// The bar stays where it is and as wide as it is whatever was used last, and has room in a small window, also when
/// something is chosen.
#[test]
fn the_bar_fits_and_does_not_jump() {
    let (mut s, _) = begun();
    draws(&mut s, "Rectangle", (300.0, 200.0), (500.0, 320.0));
    let id = view(&s).editor().doc().snapshot().shapes[0].id;
    for wide in [480.0, 860.0, 1440.0] {
        s.window.ui.set_viewport(wide, 660.0, 1.0);
        s.run(700.0);
        for chosen in [&[id][..], &[]] {
            view(&s).run(&mut s.window.ui, Command::Tool(Tool::Select));
            view(&s).edit(&mut s.window.ui, |it, _| it.select(chosen));
            s.run(100.0);
            let [left, _, room, _] = s.rect(s.one(".canvas-place"));
            let [x, _, w, _] = s.rect(s.one(".canvas-bar"));
            assert!(x >= left + 8.0 && x + w <= left + room - 8.0, "{wide}: {:?}", (x, w, left, room));
            let ask = s.one(".canvas-ask");
            assert!(s.window.ui.text_content(ask).starts_with("Ask"), "{wide}");
            let all: Vec<_> = s.all(".canvas-bar > button").into_iter().map(|it| s.rect(it)).collect();
            assert_eq!(all.len(), 9);
            assert!(all.windows(2).all(|it| it[0][0] + it[0][2] <= it[1][0] + 0.5), "{wide}: {all:?}");
            assert!(all[8][0] + all[8][2] <= x + w, "{wide}: Ask is in it");
        }
        let lies = |s: &mut Screen| {
            let all = s.all(".canvas-bar, .canvas-bar > button");
            all.into_iter().map(|it| s.rect(it)).collect::<Vec<_>>()
        };
        let was = lies(&mut s);
        for name in ["Circle", "Diamond", "Triangle", "Database", "Note", "Line", "Marker", "Eraser"] {
            takes_other(&mut s, name);
            s.run(300.0);
            assert_eq!(named(&s, ".canvas-last"), name);
            assert_eq!(lies(&mut s), was, "{wide}: {name}");
        }
    }
}

/// A file that is no drawing says so and stays what it is.
#[test]
fn a_file_that_is_no_drawing_is_left_alone() {
    let (mut s, work) = begun();
    let file = work.join("Drawing.canvas.stx");
    std::fs::write(&file, "This is a letter.").unwrap();
    s.until("why not", |s| s.text().contains("Nova can't read this drawing"));
    s.run(1_000.0);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "This is a letter.");
}

/// No dot of the paper is cut off by an edge, and none stands in the words, at any size.
#[test]
fn the_paper_of_an_empty_one_lies_clear_of_its_edges_and_words() {
    let (mut s, _) = begun();
    for (wide, high) in [(1440.0, 900.0), (900.0, 660.0), (1331.0, 777.0), (1200.0, 808.0)] {
        s.window.ui.set_viewport(wide, high, 1.0);
        s.run(400.0);
        let [_, top, w, h] = s.rect(s.one(".canvas-place"));
        let camera = view(&s).editor().camera();
        let [_, y, _, high] = s.rect(s.one(".canvas-hint"));
        for (origin, size, words) in [(camera.origin.x, w, None), (camera.origin.y, h, Some((y - top, y - top + high)))]
        {
            let size = f64::from(size);
            let all: Vec<_> =
                (0..40).map(|n| (-origin).rem_euclid(64.0) + 64.0 * f64::from(n)).filter(|it| *it <= size).collect();
            assert!(all[0] >= 15.0 && size - all[all.len() - 1] >= 15.0, "{wide}: {all:?} in {size}");
            if let Some((from, to)) = words {
                let hit = all.iter().any(|it| *it > f64::from(from) && *it < f64::from(to));
                assert!(!hit, "{wide}: {all:?} in the words at {from} to {to}");
            }
        }
    }
}

/// An agent is asked beside the drawing: it gets the file, and what is chosen is named. Nothing is sent.
#[test]
fn an_agent_is_asked_beside_the_drawing_about_what_is_chosen() {
    let (mut s, work) = begun();
    let (thing, file) = (here(&s), work.join("Drawing.canvas.stx"));
    s.press(".canvas-asks");
    s.run(300.0);
    let to = super::asks::beside(&s.window.nova, thing).expect("its box is beside it");
    assert!(file.exists(), "an agent can be given it");
    assert_eq!(s.window.nova.desk.paper(to).files, [nova_model::files::written(&file.to_string_lossy())]);
    assert_eq!(s.says(".given .chip"), "Drawing");
    assert_eq!(s.all(".canvas .cv").len(), 1, "it is still in sight");

    draws(&mut s, "Rectangle", (200.0, 200.0), (400.0, 320.0));
    s.key(Key::Enter, NONE);
    s.run(48.0);
    s.types("Checkout");
    s.key(Key::Escape, NONE);
    s.run(48.0);
    let panes = s.all(".pane").len();
    assert_eq!(s.says(".canvas-ask"), "Ask about this");
    s.press(".canvas-ask");
    s.run(300.0);
    assert_eq!(view_of(&s, thing).editor().selection().len(), 1, "one still sees what it is about");
    let paper = s.window.nova.desk.paper(to);
    // What is chosen is no word of the person's any more. It stands beside the file and goes along.
    assert_eq!((paper.text, paper.files.len()), ("", 1));
    assert_eq!(s.all(".pane").len(), panes, "the same box");
    assert!(s.window.nova.desk.thing(to).is_none(), "nothing was sent");
    // Nobody named it, so it is called after what was written on it, wherever it is named.
    s.until("it has its name", |s| s.window.nova.desk.thing(thing).unwrap().name == "Checkout");
    s.until("also in the message", |s| s.says(".given .chip") == "Checkout");
    assert_eq!(along(&s).as_deref(), Some("This is about \"Checkout\" in the drawing \"Checkout\"."));
}

/// A plan of a shop as a person draws it.
fn shop(s: &mut Screen) {
    use super::colors::{Ground, edits};
    use stencil_canvas::editor::End::Shape;
    use stencil_canvas::editor::StyleEdit as To;
    use stencil_canvas::model::{Color, Swatch};
    let on = |it| edits(Color::Swatch(it), Ground::Thin);
    view(s).edit(&mut s.window.ui, |it, m| {
        let mut all = it.batch(m);
        let mut one = |form, x, y, w, words: &str, style: &[To]| all.add(geo(form, x, y, w, words), style).unwrap();
        let shop = one(Form::Rect, 0.0, 0.0, 180.0, "Shop window", &[]);
        let basket = one(Form::Rect, 290.0, 0.0, 180.0, "Basket", &[]);
        let checkout = one(Form::Rect, 580.0, 0.0, 180.0, "Checkout", &on(Swatch::BLUE));
        let paid = one(Form::Diamond, 580.0, 190.0, 180.0, "Paid?", &on(Swatch::YELLOW));
        let orders = one(Form::Cylinder, 290.0, 190.0, 180.0, "Orders", &[]);
        let stock = one(Form::Cylinder, 0.0, 190.0, 180.0, "Stock", &[]);
        let parcel = one(Form::Rect, 290.0, 380.0, 180.0, "Parcel", &on(Swatch::GREEN));
        one(Form::Note, 610.0, 370.0, 150.0, "Gift cards come in spring", &[]);
        for (from, to, label) in [
            (shop, basket, "adds"),
            (basket, checkout, ""),
            (checkout, paid, ""),
            (paid, orders, "yes"),
            (orders, stock, "takes"),
            (orders, parcel, ""),
        ] {
            all.add(Make::Arrow { from: Shape(from), to: Shape(to), label: label.into() }, &[]).unwrap();
        }
    });
    s.key(Key::Escape, NONE);
    s.run(200.0);
}

fn geo(form: Form, x: f64, y: f64, w: f64, words: &str) -> Make {
    let h = if form == Form::Note { w } else { 100.0 };
    Make::Geo { form, rect: DRect { x, y, w, h }, label: words.into() }
}

/// What the agent makes of it: two parts more, and their arrows.
fn more(s: &mut Screen, file: &Path) -> Vec<u8> {
    use stencil_canvas::editor::End::Shape;
    let was = lies(file).unwrap();
    let find = |words: &str| was.shapes.iter().find(|it| it.kind.text() == Some(words)).unwrap().id;
    let (orders, parcel) = (find("Stock"), find("Parcel"));
    let mut it = Editor::new(was, 5);
    view(s).edit(&mut s.window.ui, |_, m| {
        let mut all = it.batch(m);
        let supplier = all.add(geo(Form::Rect, 0.0, 380.0, 180.0, "Supplier"), &[]).unwrap();
        let review = all.add(geo(Form::Rect, 290.0, 560.0, 180.0, "Review"), &[]).unwrap();
        for (from, to) in [(supplier, orders), (parcel, review)] {
            all.add(Make::Arrow { from: Shape(from), to: Shape(to), label: String::new() }, &[]).unwrap();
        }
    });
    export::file(it.doc())
}

/// An agent at work beside it draws with its hand, one shape after the other, and all of it is kept from the first on.
#[test]
fn an_agent_draws_with_its_hand_and_nothing_of_it_waits_for_the_hand() {
    let (mut s, work) = begun();
    let file = work.join("Drawing.canvas.stx");
    shop(&mut s);
    holds(&mut s, &file, 14);
    // All of it in sight, as after opening it.
    s.key(Key::Char('1'), Modifiers { shift: true, ..NONE });
    s.run(800.0);
    for ground in ["night", "ultra"] {
        s.window.nova.act(|d| d.set("frame", ground));
        s.shots(&format!("canvas-shop-{ground}"), &[(1440.0, 900.0)], 400.0);
    }
    s.window.nova.act(|d| d.set("frame", "night"));
    let next = s.folder().join("next.stx");
    let made = more(&mut s, &file);
    std::fs::write(&next, made).unwrap();
    let words = "Add where the stock comes from, and what happens after the parcel.";
    let script = format!(
        "say I add the supplier and the review.\nedit Drawing.canvas.stx <= {}\nsleep 6000\nsay The supplier fills the stock, and a review is asked for once the parcel is there.",
        next.display()
    );
    let plays = serde_json::json!({ words: script });
    std::fs::write(s.folder().join("plays.json"), plays.to_string()).unwrap();
    s.press(".canvas-ask");
    s.run(400.0);
    s.shots("canvas-asked", &[(1440.0, 900.0), (900.0, 660.0)], 400.0);
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.run(300.0);
    s.types(words);
    s.key(Key::Enter, NONE);
    let thing = drawing(&s);
    let has = |s: &Screen| by_name(&s.window.ui, thing).unwrap().editor().doc().snapshot().shapes.len();
    s.until("its hand", |s| !s.all(".canvas-agent").is_empty());
    assert!((15..18).contains(&has(&s)), "{}", has(&s));
    assert_eq!(s.says(".canvas-agent"), "Nova");
    s.until("two of them", |s| has(s) >= 16);
    s.run(180.0);
    let ([left, top, w, h], [x, y, ..]) = (s.rect(s.one(".canvas-place")), s.rect(s.one(".canvas-agent")));
    assert!(x > left && y > top && x < left + w && y < top + h, "one sees its hand: {x} {y}");
    s.shot("canvas-agent-draws-1440");
    assert_eq!(lies(&file).unwrap().shapes.len(), 18);
    s.until("all of them", |s| has(s) == 18);
    s.until("its hand goes", |s| s.all(".canvas-agent").is_empty());
    s.until("it is done", |s| s.window.nova.desk.running().is_empty());
    s.run(600.0);
    assert_eq!(lies(&file).unwrap().shapes.len(), 18);
    s.shots("canvas-beside", &[(1440.0, 900.0), (900.0, 660.0)], 500.0);
}

/// What the agent does with a drawing in one call.
pub(super) fn steps(file: &str, steps: serde_json::Value) -> String {
    format!("tool run {}", serde_json::json!({"page": file, "program": steps.to_string()}))
}

/// The whole way: a real call of the tool, the engine, this window, and back. It is one step for the person, words on it can
/// be read, and a wrong step does nothing at all.
#[test]
fn an_agent_draws_with_its_tool_and_one_step_takes_all_of_it_back() {
    let (mut s, work) = begun();
    let file = work.join("Drawing.canvas.stx");
    draws(&mut s, "Rectangle", (200.0, 200.0), (380.0, 300.0));
    holds(&mut s, &file, 1);
    let thing = here(&s);
    let shapes = |s: &Screen| view_of(s, thing).editor().doc().snapshot().shapes;
    s.press(".canvas-ask");
    s.run(300.0);
    let all = serde_json::json!([
        {"add": "box", "id": "pay", "at": [400, 0], "words": "Payment", "color": "blue", "fill": "thin"},
        {"add": "database", "id": "orders", "at": [700, 0], "words": "Orders"},
        {"add": "arrow", "from": "pay", "to": "orders", "words": "paid"},
    ]);
    s.say(&steps("Drawing", all));
    s.until("they are there", |s| shapes(s).len() == 4);
    s.until("its hand", |s| !s.all(".canvas-agent").is_empty());
    s.until("it is done", |s| s.window.nova.desk.running().is_empty());
    let heard = s.says(".answer");
    assert!(heard.contains("arrow from") && heard.contains("filled blue") && heard.contains("Payment"), "{heard}");
    holds(&mut s, &file, 4);

    s.say(&steps("Drawing", serde_json::json!([{"add": "box", "at": [0, 900]}, {"remove": "none"}])));
    s.until("it hears why", |s| s.text().contains("Nothing was drawn. Step 2"));
    assert_eq!(shapes(&s).len(), 4);

    let (x, y) = at(&mut s, 30.0, 500.0);
    s.press_at(x, y, stencil_ui::PointerButton::Primary);
    s.key(Key::Char('z'), MAIN);
    assert_eq!(shapes(&s).len(), 1, "one step");
}

/// As if somebody drew beside you: what comes outside of what one sees is in sight at once, and as large as before when there
/// is room. Who just moved the view keeps it.
#[test]
fn the_view_goes_along_with_what_an_agent_draws_and_not_when_the_person_moved_it() {
    let (mut s, work) = begun();
    let file = work.join("Drawing.canvas.stx");
    draws(&mut s, "Rectangle", (200.0, 200.0), (380.0, 300.0));
    holds(&mut s, &file, 1);
    let thing = here(&s);
    s.press(".canvas-ask");
    s.run(3_100.0);
    let shows = |s: &mut Screen, at: DRect| {
        let [_, _, w, h] = s.rect(s.one(".canvas-place"));
        super::sees(&at, &view_of(s, thing).editor().camera(), stencil_math::DVec2::new(w.into(), h.into()))
    };
    let draw = |s: &mut Screen, x: i32, words: &str| {
        let had = view_of(s, thing).editor().doc().snapshot().shapes.len();
        s.say(&steps("Drawing.canvas.stx", serde_json::json!([{"add": "box", "at": [x, 100], "words": words}])));
        s.until("it is there", |s| view_of(s, thing).editor().doc().snapshot().shapes.len() > had);
        s.until("it is done", |s| s.window.nova.desk.running().is_empty());
        s.run(900.0);
    };
    let place = |x: f64| DRect { x, y: 100.0, w: 180.0, h: 100.0 };
    let zoom = view_of(&s, thing).editor().camera().zoom;
    assert!(!shows(&mut s, place(3_000.0)));
    draw(&mut s, 3_000, "Supplier");
    assert!(shows(&mut s, place(3_000.0)));
    assert_eq!(view_of(&s, thing).editor().camera().zoom, zoom);

    // They look somewhere else: it stays there, and goes along again when they have let it be.
    s.wheel(".canvas-place", 40.0);
    s.run(200.0);
    let theirs = view_of(&s, thing).editor().camera();
    let drew = |s: &mut Screen| {
        s.window.nova.see::<super::Visits>().0.borrow_mut().insert(thing, (vec![place(-3_000.0)], false));
        s.run(900.0);
    };
    drew(&mut s);
    assert_eq!(view_of(&s, thing).editor().camera(), theirs);
    s.run(super::THEIRS);
    drew(&mut s);
    assert!(shows(&mut s, place(-3_000.0)));
}

/// One line says how much came onto it and where, and a press on it shows just that. No number of lines, and
/// no ending of a file.
#[test]
fn the_talk_says_what_was_drawn_and_a_press_shows_it() {
    let (mut s, work) = begun();
    s.press("#new-tab");
    s.run(48.0);
    let all = serde_json::json!([
        {"add": "box", "id": "a", "at": [0, 0], "words": "Supplier"},
        {"add": "box", "id": "b", "at": [400, 0], "words": "Review"},
        {"add": "arrow", "from": "a", "to": "b"},
        {"add": "arrow", "from": "b", "to": "a"},
    ]);
    s.say(&steps("Launch.canvas.stx", all));
    holds(&mut s, &work.join("Launch.canvas.stx"), 4);
    // Its pane came before the first stroke. It begins to draw in the next pictures, and not when it looks at the file again.
    s.run(96.0);
    let its = |it: &&nova_model::Thing| it.kind.file().is_some_and(|it| it.ends_with("Launch.canvas.stx"));
    let drawing = s.window.nova.desk.things().find(its).expect("it is a thing").id;
    let there = |s: &Screen| view_of(s, drawing).editor().doc().snapshot().shapes.len();
    assert!(there(&s) > 0);
    s.until("it is done", |s| s.window.nova.desk.running().is_empty());
    s.shot("canvas-drawn-by-an-agent-1440");
    // Its surface is made anew when it gets another place.
    let lit = |s: &Screen| by_name(&s.window.ui, drawing).map_or(0, |it: CanvasView| it.editor().selection().len());
    assert_eq!(lit(&s), 0);
    // The step leads there. It stands above a long answer, and is put away behind how long that took while nobody sees it: so
    // one turns the wheel until either is in sight, and presses it.
    let mut said = String::new();
    for _ in 0..60 {
        if lit(&s) > 0 {
            break;
        }
        let talk = s.one(".talk-scroll");
        let [_, top, _, high] = s.rect(talk);
        let says = |it: &stencil_ui::NodeId| s.window.ui.text_content(*it).contains("4 shapes on Launch");
        let step = s.window.ui.query_all_in(talk, "button").unwrap().into_iter().filter(says).next_back();
        let line = step.or_else(|| s.all(".took:not(.open)").first().copied());
        let there = line.filter(|it| {
            let [_, y, _, h] = s.rect(*it);
            y >= top && y + h <= top + high
        });
        match there {
            Some(line) => {
                said = s.window.ui.text_content(line).to_string();
                s.press_with(line, stencil_ui::PointerButton::Primary);
                s.run(400.0);
            }
            None => s.wheel(".talk-scroll", -200.0),
        }
    }
    s.until("they are lit", |s| lit(s) == 4);
    // The step that was pressed: beside the drawing the talk is narrower, and its line can be out of sight (#730).
    assert!(said.contains("Draw 4 shapes on Launch"), "{said}");
    assert!(!said.contains(".stx") && !said.contains("\u{2212}"), "{said}");
}

/// Nobody has to name one. Its tab, its head and what says it in a talk have the same name, and its file stays.
#[test]
fn a_drawing_is_called_after_the_first_words_on_it() {
    let (mut s, work) = begun();
    let file = work.join("Drawing.canvas.stx");
    draws(&mut s, "Rectangle", (200.0, 200.0), (380.0, 300.0));
    holds(&mut s, &file, 1);
    assert_eq!(s.says(".tab.on"), "Drawing");
    let thing = here(&s);
    s.press(".canvas-ask");
    s.run(300.0);
    s.say(&steps("Drawing", serde_json::json!([{"add": "box", "at": [0, 400], "words": "How we ship"}])));
    s.until("it has its name", |s| s.window.nova.desk.thing(thing).unwrap().name == "How we ship");
    s.until("it is done", |s| s.window.nova.desk.running().is_empty());
    // Its head has its name, and after it where it lies.
    assert_eq!(s.says(".file-line b"), "How we ship");
    assert_eq!(s.says(".file-lies"), nova_desk::words::short_path(&work.to_string_lossy()));
    // The agent finds it by either name.
    s.say(&steps("How we ship", serde_json::json!([{"add": "box", "at": [400, 400], "words": "Test"}])));
    holds(&mut s, &file, 3);
    s.until("it is done", |s| s.window.nova.desk.running().is_empty());
    let there = std::fs::read_dir(&work).unwrap().count();
    assert_eq!((there, s.all(".canvas .cv").len()), (1, 1), "it is the same one");
    assert_eq!(s.window.nova.desk.thing(thing).unwrap().name, "How we ship");
}

/// Also on a new one that no pane has: it is made, and opened beside the talk.
#[test]
fn an_agent_makes_a_drawing_of_its_own_and_reads_it_without_a_window() {
    let (mut s, work) = begun();
    s.press("#new-tab");
    s.run(48.0);
    let note = steps("Launch.canvas.stx", serde_json::json!([{"add": "note", "at": [0, 0], "words": "On Monday"}]));
    let read = "tool read {\"what\": \"Launch.canvas.stx\"}";
    s.say(&format!("{read}\n{note}\n{read}"));
    let file = work.join("Launch.canvas.stx");
    holds(&mut s, &file, 1);
    s.until("it read it", |s| s.window.nova.desk.running().is_empty() && s.text().contains("note at 0,0"));
    s.until("one sees it", |s| s.all(".canvas .cv").len() == 1);
    assert!(s.text().contains("On Monday"), "{}", s.text());
}

/// What was in the middle stays there, and who had all of it in sight has that with less room too.
#[test]
fn a_drawing_stays_in_sight_when_its_room_changes() {
    let (mut s, _) = begun();
    shop(&mut s);
    s.key(Key::Char('1'), Modifiers { shift: true, ..NONE });
    s.run(800.0);
    let shown = |s: &mut Screen| {
        let [_, _, w, h] = s.rect(s.one(".canvas-place"));
        let it = view(s);
        let it = it.editor();
        let (size, camera) = (stencil_math::DVec2::new(w.into(), h.into()), it.camera());
        let middle = camera.origin + size / camera.zoom / 2.0;
        (super::sees(&it.doc().content().unwrap(), &camera, size), middle)
    };
    let (all, middle) = shown(&mut s);
    assert!(all);
    for (wide, high) in [(900.0, 660.0), (700.0, 900.0), (1440.0, 900.0)] {
        s.window.ui.set_viewport(wide, high, 1.0);
        s.run(400.0);
        let (all, now) = shown(&mut s);
        assert!(all && now.distance(middle) < 1.0, "{wide} by {high}: {now} and not {middle}");
    }
}

/// A box beside it leaves it less room, and what one had in sight as a whole one still has.
#[test]
fn all_of_it_is_still_in_sight_beside_a_talk() {
    let (mut s, _) = begun();
    shop(&mut s);
    s.key(Key::Char('1'), Modifiers { shift: true, ..NONE });
    s.run(800.0);
    let thing = here(&s);
    let shown = |s: &mut Screen| {
        let [_, _, w, h] = s.rect(s.one(".canvas-place"));
        let it = view_of(s, thing);
        let it = it.editor();
        let size = stencil_math::DVec2::new(w.into(), h.into());
        (super::sees(&it.doc().content().unwrap(), &it.camera(), size), w)
    };
    let (all, wide) = shown(&mut s);
    assert!(all);
    s.press(".canvas-ask");
    s.run(800.0);
    let (all, now) = shown(&mut s);
    assert!(now < wide - 100.0, "{now} of {wide}");
    assert!(all, "half of it is cut off");
}

/// While one draws the disk may take its time. Once it rests, or its window goes, a power cut takes nothing of it any more.
#[test]
fn what_was_drawn_is_on_the_disk_for_good_when_it_rests_and_when_it_closes() {
    use super::keeps::{Keeps, Way};
    let (mut s, work) = begun();
    let way = s.window.nova.see::<Way>().clone();
    draws(&mut s, "Rectangle", (300.0, 200.0), (500.0, 320.0));
    s.until("it rests", |_| way.fast() == (1, 0));
    let one = lies(&work.join("Drawing.canvas.stx")).unwrap();
    draws(&mut s, "Rectangle", (600.0, 200.0), (700.0, 320.0));
    let next = s.again();
    assert_eq!(way.fast(), (2, 0), "the window waited for it");

    let (way, file) = (Way::default(), work.join("Many.canvas.stx"));
    let keeps = Keeps::new(file.clone(), &way, next.window.nova.post(), vec![]);
    (0..20).for_each(|_| keeps.gives(one.clone()));
    drop(keeps);
    way.leave();
    assert_eq!(way.fast(), (1, 0), "not with each stroke");
    assert_eq!(lies(&file).unwrap().shapes, one.shapes);
}

/// The person drew, and a tenth of a second later nobody looks any more. Nothing is drawn from there on, so nothing would wait
/// for the stroke to rest either.
#[test]
fn a_stroke_is_on_the_disk_at_once_when_nobody_looks_any_more() {
    use super::keeps::Way;
    type Goes = (&'static str, fn(&mut Screen));
    let ways: [Goes; 4] = [
        ("covered", |s| s.window.rate.covered = Some(|_| true)),
        ("the keyboard is elsewhere", |s| stencil_window::Doc::window_focus(&mut s.window, false)),
        ("its tab goes", |s| s.key(Key::Char('w'), MAIN)),
        ("another tab", |s| s.press("#new-tab")),
    ];
    for (how, goes) in ways {
        let (mut s, work) = begun();
        let (way, file) = (s.window.nova.see::<Way>().clone(), work.join("Drawing.canvas.stx"));
        draws(&mut s, "Rectangle", (300.0, 200.0), (500.0, 320.0));
        assert!(!file.exists(), "{how}: it is written while one draws");
        goes(&mut s);
        // It looks four times a second whether it is covered. It would rest after this.
        s.run(270.0);
        let end = Instant::now() + Duration::from_secs(1);
        while way.fast() != (1, 0) {
            assert!(Instant::now() < end, "{how}: {:?}", way.fast());
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(lies(&file).unwrap().shapes.len(), 1, "{how}");
    }
}

/// The system gives no more pictures, and nobody has said that the window lost the keyboard.
#[test]
fn a_stroke_goes_to_the_disk_also_when_no_picture_comes_any_more() {
    let (mut s, work) = begun();
    let file = work.join("Drawing.canvas.stx");
    // Its engine says nothing more, so that only the drawing can wake it.
    let mut quiet = Instant::now();
    while quiet.elapsed() < Duration::from_millis(400) {
        if s.window.nova.listen() {
            quiet = Instant::now();
        }
        s.frame();
        std::thread::sleep(Duration::from_millis(5));
    }
    draws(&mut s, "Rectangle", (300.0, 200.0), (500.0, 320.0));
    assert!(!file.exists());
    s.window.ui.set_occluded(true);
    let end = Instant::now() + Duration::from_secs(5);
    while !s.window.nova.listen() {
        assert!(Instant::now() < end, "nothing wakes it");
        std::thread::sleep(Duration::from_millis(5));
    }
    stencil_window::Doc::refresh(&mut s.window);
    s.window.nova.see::<super::keeps::Way>().arrives();
    assert_eq!(lies(&file).unwrap().shapes.len(), 1);
}

/// A tenth of a second after the last stroke, and in the middle of a word.
#[test]
fn a_window_that_closes_takes_the_last_stroke_and_the_words_with_it() {
    let (mut s, work) = begun();
    let file = work.join("Drawing.canvas.stx");
    draws(&mut s, "Rectangle", (300.0, 200.0), (500.0, 320.0));
    holds(&mut s, &file, 1);
    draws(&mut s, "Rectangle", (600.0, 200.0), (700.0, 320.0));
    s.key(Key::Enter, NONE);
    s.types("Basket");
    let _next = s.again();
    let it = lies(&file).unwrap();
    assert_eq!(it.shapes.len(), 2);
    assert!(it.shapes.iter().any(|it| it.kind.text() == Some("Basket")), "{:?}", it.shapes);
}

/// Nobody has it open. The second call knows what the first one drew, however soon it comes.
#[test]
fn two_calls_right_after_each_other_draw_on_the_same_drawing() {
    let (mut s, work) = begun();
    let (thing, file) = (here(&s), work.join("Drawing.canvas.stx"));
    draws(&mut s, "Rectangle", (300.0, 200.0), (500.0, 320.0));
    holds(&mut s, &file, 1);
    s.key(Key::Char('w'), MAIN);
    s.until("no pane has it", |s| s.all(".canvas").is_empty());
    let calls = |step: serde_json::Value, s: &mut Screen| {
        let steps = [step.as_object().unwrap().clone()];
        let done = super::agent::draws(&mut s.window.ui, &s.window.nova, thing, &steps);
        done.unwrap_or_else(|why| panic!("{why}")).all.as_ref().clone()
    };
    let first = calls(serde_json::json!({"add": "box", "at": [0, 0], "words": "Basket"}), &mut s);
    let basket = first.shapes.iter().find(|it| it.kind.text() == Some("Basket")).unwrap().id.to_string();
    let both = calls(serde_json::json!({"change": basket, "words": "Order"}), &mut s);
    assert!(both.shapes.len() == 2 && both.shapes.iter().any(|it| it.kind.text() == Some("Order")));
    assert_eq!(lies(&file).unwrap().shapes.len(), 2);
}

/// One reads the part at the upper left first, whichever came last or lies behind all others.
#[test]
fn a_drawing_with_several_frames_is_called_after_the_first_one() {
    let (mut s, _) = begun();
    let thing = here(&s);
    let steps = [("Order", 0), ("Pay", 900), ("Bake", 1_800)].map(|(name, x)| {
        let it = serde_json::json!({"add": "frame", "at": [x, 0], "size": [800, 500], "words": name});
        it.as_object().unwrap().clone()
    });
    let done = super::agent::draws(&mut s.window.ui, &s.window.nova, thing, &steps);
    done.unwrap_or_else(|why| panic!("{why}"));
    s.until("it has a name", |s| s.window.nova.desk.thing(thing).unwrap().name != "Drawing");
    assert_eq!(s.window.nova.desk.thing(thing).unwrap().name, "Order");
}

/// Who draws wants to give it to somebody: it is found without a menu under the right button, and is as it looks here.
#[test]
fn a_drawing_goes_out_as_a_picture() {
    let (mut s, work) = begun();
    assert!(s.all(".canvas-sight").is_empty(), "nothing is there to show or to give");
    shop(&mut s);
    assert_eq!(s.each(".canvas-word").last().map(String::as_str), Some("Export"));
    // It is called after its first words, which the engine keeps a moment later.
    s.until("it has its name", |s| s.window.nova.desk.thing(here(s)).unwrap().name == "Shop window");
    let export = s.one("[id^=\"canvas-out-\"]");
    s.press_with(export, stencil_ui::PointerButton::Primary);
    s.run(100.0);
    s.choose("Save as SVG");
    s.run(100.0);
    let (dialog, then) = s.window.nova.take_saves().pop().expect("where to?");
    let name = s.window.nova.desk.thing(here(&s)).unwrap().name.clone();
    assert_eq!(dialog.name, Some(format!("{name}.svg")));
    let to = work.join("for a letter.svg");
    then(&mut s.window.nova, vec![to.clone()]);
    s.until("it says so", |s| s.window.nova.note().is_some_and(|it| it.contains("for a letter.svg")));
    let svg = std::fs::read_to_string(&to).unwrap();
    assert!(svg.contains("<svg") && svg.contains("Checkout"), "{}", &svg[..200.min(svg.len())]);
    // Only what is chosen, when something is.
    let basket =
        view(&s).editor().doc().snapshot().shapes.iter().find(|it| it.kind.text() == Some("Basket")).unwrap().id;
    view(&s).edit(&mut s.window.ui, |it, _| it.select(&[basket]));
    s.window.nova.take_asks();
    let [x, y, w, h] = s.rect(s.one(".canvas-place"));
    let at = view(&s).editor().camera().to_view(stencil_math::DVec2::new(320.0, 0.0));
    assert!(at.x > 0.0 && at.x < f64::from(w) && at.y < f64::from(h));
    s.press_at(x + at.x as f32, y + at.y as f32, stencil_ui::PointerButton::Secondary);
    s.run(100.0);
    s.choose("Copy as SVG");
    s.run(100.0);
    assert!(!s.window.nova.take_asks().is_empty(), "it is on the clipboard");
    assert_eq!(s.window.nova.note(), Some(super::out::COPIED));
    let svg = view(&s).svg(true, &mut s.window.ui.fonts).unwrap();
    assert!(svg.contains("Basket") && !svg.contains("Checkout"));
}

/// How large one sees it stands there, and leads to all of it and to exactly 100%.
#[test]
fn how_large_one_sees_it_is_in_sight_and_can_be_changed_there() {
    let (mut s, _) = begun();
    shop(&mut s);
    let now = |s: &Screen| view(s).editor().landing();
    let to = |s: &mut Screen, says: &str| {
        let zoom = s.one(".canvas-zoom");
        s.press_with(zoom, stencil_ui::PointerButton::Primary);
        s.run(100.0);
        // Its key stands behind it.
        let line =
            s.all(".pop:not(.closing) .mi").into_iter().find(|it| s.window.ui.text_content(*it).starts_with(says));
        s.press_with(line.unwrap_or_else(|| panic!("no {says}")), stencil_ui::PointerButton::Primary);
        s.run(800.0);
    };
    view(&s).edit(&mut s.window.ui, |it, _| {
        it.set_camera(stencil_canvas::camera::Camera { origin: stencil_math::DVec2::splat(4_000.0), zoom: 0.37 });
    });
    s.run(100.0);
    assert_eq!(s.says(".canvas-zoom"), "37%");
    to(&mut s, "100%");
    assert_eq!((now(&s).zoom, s.says(".canvas-zoom").as_str()), (1.0, "100%"));
    to(&mut s, "Fit to screen");
    let [_, _, w, h] = s.rect(s.one(".canvas-place"));
    let all = view(&s).editor().doc().content().unwrap();
    assert!(super::sees(&all, &now(&s), stencil_math::DVec2::new(w.into(), h.into())));
    // With little room it stands on top, clear of the bar.
    s.window.ui.set_viewport(700.0, 700.0, 1.0);
    s.run(400.0);
    let ([_, y, _, high], [_, bar, ..]) = (s.rect(s.one(".canvas-sight")), s.rect(s.one(".canvas-bar")));
    assert!(y + high <= bar || s.rect(s.one(".canvas-place"))[2] >= 660.0);
}

/// No menu of it promises a key that does something else in this window.
#[test]
fn a_menu_shows_no_key_that_the_window_has() {
    use super::out::is_of_the_window;
    use stencil_canvas::view::{MenuCommand, menu_items};
    let (mut s, _) = begun();
    draws(&mut s, "Rectangle", (300.0, 200.0), (500.0, 320.0));
    let all = menu_items(&view(&s).editor().menu());
    let double = all.iter().find(|it| it.command == Some(MenuCommand::Run(Command::Duplicate))).unwrap();
    assert!(is_of_the_window(double.keys.as_ref().unwrap()), "or this proves nothing: {double:?}");
    // The colours come when one rests.
    s.run(600.0);
    let more = s.one(".canvas-beside [aria-label=\"More\"]");
    s.press_with(more, stencil_ui::PointerButton::Primary);
    s.run(100.0);
    let says = s.each(".pop:not(.closing) .mi");
    let double = says.iter().find(|it| it.starts_with("Duplicate")).unwrap_or_else(|| panic!("{says:?}"));
    assert!(double.contains("drag"), "{double}");
    let line =
        s.all(".pop:not(.closing) .mi").into_iter().find(|it| s.window.ui.text_content(*it).starts_with("Duplicate"));
    s.press_with(line.unwrap(), stencil_ui::PointerButton::Primary);
    s.run(100.0);
    assert_eq!(count(&s), 2);
}

/// From a folder onto it: a picture lies where it was let go, and the window makes nothing else of the file.
#[test]
fn a_picture_that_is_let_go_over_it_lies_there() {
    use stencil_ui::{DragData, DragKinds, DragOps, DropOp, InputEvent};
    let (mut s, work) = begun();
    let (tabs, file) = (s.all(".tab").len(), work.join("logo.png"));
    let mut png = vec![];
    let pixels = vec![stencil_ui::color::Rgba8([200, 30, 30, 255]); 40 * 30];
    stencil_image::encode_png(40, 30, &pixels, &mut png).unwrap();
    std::fs::write(&file, png).unwrap();
    let ((x, y), allowed) = (at(&mut s, 400.0, 300.0), DragOps::COPY);
    s.does(InputEvent::DragEnter {
        x,
        y,
        kinds: DragKinds { files: 1, text: false, urls: false },
        allowed,
        mods: NONE,
    });
    s.does(InputEvent::DragOver { x, y, allowed, mods: NONE });
    s.run(32.0);
    s.does(InputEvent::Drop { x, y, data: DragData { files: vec![file], ..Default::default() }, op: DropOp::Copy });
    s.run(300.0);
    assert_eq!((count(&s), s.all(".tab").len()), (1, tabs));
    assert!(s.all(".window-takes").is_empty());
    holds(&mut s, &work.join("Drawing.canvas.stx"), 1);
}

/// The file is called as the person calls the drawing. What one draws goes there, and what was said about it still finds it.
#[test]
fn the_file_follows_the_name_that_the_person_gives() {
    let (mut s, work) = begun();
    let (old, new) = (work.join("Drawing.canvas.stx"), work.join("Now next.canvas.stx"));
    let thing = here(&s);
    draws(&mut s, "Rectangle", (200.0, 200.0), (380.0, 300.0));
    holds(&mut s, &old, 1);
    s.press(".canvas-ask");
    s.run(300.0);
    let to = super::asks::beside(&s.window.nova, thing).unwrap();
    // The last stroke is still on its way when it gets its name.
    draws(&mut s, "Rectangle", (200.0, 360.0), (380.0, 440.0));
    s.window.nova.act(|d| d.rename(thing, "Now / next"));
    holds(&mut s, &new, 2);
    s.until("the old one is gone", |_| !old.exists());
    assert_eq!(std::fs::read_dir(&work).unwrap().count(), 1);
    assert_eq!(
        s.window.nova.desk.paper(to).files,
        [nova_model::files::written(&old.to_string_lossy())],
        "or the rest proves nothing"
    );
    s.until("the message has the name", |s| s.says(".given .chip") == "Now / next");

    // With the box as it was, and by the name that the agent knows.
    s.press(".canvas-ask");
    s.run(300.0);
    s.say(&steps("Drawing.canvas.stx", serde_json::json!([{"add": "box", "at": [0, 600], "words": "Later"}])));
    holds(&mut s, &new, 3);
    s.until("it is done", |s| s.window.nova.desk.running().is_empty());
    assert!(!old.exists());
    // What was said of it before still leads there.
    let link = nova_model::files::file_url(&old.to_string_lossy());
    assert_eq!(crate::files::find(&s.window.nova, to, &link), Some(new.clone()));

    // Somebody has that name already: theirs stays, and ours too.
    std::fs::write(work.join("Taken.canvas.stx"), "theirs").unwrap();
    s.window.nova.act(|d| d.rename(thing, "Taken"));
    s.run(300.0);
    draws(&mut s, "Rectangle", (200.0, 460.0), (380.0, 520.0));
    holds(&mut s, &new, 4);
    assert_eq!(std::fs::read_to_string(work.join("Taken.canvas.stx")).unwrap(), "theirs");
}

/// Pictures of an empty one, in both grounds.
#[test]
fn how_an_empty_one_looks() {
    let (mut s, _) = begun();
    for (ground, name) in [("night", "night"), ("ultra", "ultra")] {
        s.window.nova.act(|d| d.set("frame", ground));
        s.shots(&format!("canvas-empty-{name}"), &[(1440.0, 900.0), (900.0, 660.0)], 400.0);
    }
}

/// Where this place of the paper is on the screen.
pub(super) fn seen(s: &mut Screen, x: f64, y: f64) -> (f32, f32) {
    let to = view(s).editor().camera().to_view(DVec2::new(x, y));
    at(s, to.x as f32, to.y as f32)
}

fn frame(s: &Screen) -> Frame {
    let all = frames::all(view(s).editor().doc());
    assert_eq!(all.len(), 1, "{all:?}");
    all[0]
}

fn with_words(s: &Screen, words: &str) -> Id {
    let all = view(s).editor().doc().snapshot().shapes;
    all.iter().find(|it| it.kind.text() == Some(words)).unwrap_or_else(|| panic!("no {words}")).id
}

fn lies_at(s: &Screen, id: Id) -> DVec2 {
    let is = view(s).editor().doc().bounds(id);
    DVec2::new(is.x, is.y)
}

/// The line of a menu that begins so. Its key stands behind it.
pub(super) fn chooses(s: &mut Screen, says: &str) {
    let all = s.all(".pop:not(.closing) .mi");
    let line = all.into_iter().find(|it| s.window.ui.text_content(*it).starts_with(says));
    s.press_with(line.unwrap_or_else(|| panic!("no {says}")), PointerButton::Primary);
    s.run(100.0);
}

/// A frame named Checkout with Pay on it, and Ship beside it. Everything is made as a person makes it.
fn framed(s: &mut Screen) {
    s.key(Key::Char('f'), NONE);
    let (from, to) = (at(s, 200.0, 150.0), at(s, 700.0, 500.0));
    s.pulls(from, to);
    let is = frame(s);
    assert_eq!(view(s).editor().tool(), Tool::Select);
    assert_eq!(frames::chosen(&view(s).editor()), Some(is));
    assert!((is.lies.w - 500.0).abs() < 1.0 && (is.lies.h - 350.0).abs() < 1.0, "{is:?}");
    twice(s, is.lies.x + 20.0, is.lies.y - 12.0);
    s.takes_all();
    s.types("Checkout");
    s.key(Key::Escape, NONE);
    s.run(100.0);
    assert_eq!(frames::called(view(s).editor().doc(), &frame(s)), "Checkout");
    for (words, from, to) in [("Pay", (300.0, 250.0), (400.0, 320.0)), ("Ship", (800.0, 200.0), (900.0, 300.0))] {
        draws(s, "Rectangle", from, to);
        s.key(Key::Enter, NONE);
        s.run(48.0);
        s.types(words);
        s.key(Key::Escape, NONE);
        s.run(48.0);
    }
    assert_eq!(count(s), 5, "a line, a name, both together, and two boxes");
}

fn twice(s: &mut Screen, x: f64, y: f64) {
    let (x, y) = seen(s, x, y);
    let (pointer, mods, button) = (Default::default(), NONE, PointerButton::Primary);
    s.does(InputEvent::PointerMove { x, y, pointer, mods });
    for clicks in 1..=2 {
        s.does(InputEvent::PointerDown { x, y, button, clicks, pointer, mods });
        s.frame();
        s.does(InputEvent::PointerUp { x, y, button, pointer, mods });
        s.run(48.0);
    }
}

/// It has a name, and what lies on it goes where it goes, by hand and by key, and with it when it is deleted. Each is one
/// step. What is beside it stays.
#[test]
fn a_frame_takes_along_what_lies_on_it() {
    let (mut s, _) = begun();
    framed(&mut s);
    let (pay, ship) = (with_words(&s, "Pay"), with_words(&s, "Ship"));
    let was = (frame(&s).lies, lies_at(&s, pay), lies_at(&s, ship));
    let moved = |s: &Screen| {
        let is = frame(s).lies;
        (DVec2::new(is.x - was.0.x, is.y - was.0.y), lies_at(s, pay) - was.1, lies_at(s, ship) - was.2)
    };
    let (from, to) = (seen(&mut s, was.0.x, was.0.y + 260.0), seen(&mut s, was.0.x + 57.0, was.0.y + 303.0));
    s.pulls(from, to);
    let (all, its, other) = moved(&s);
    assert!(all.length() > 40.0, "{all:?}");
    assert!((all - its).length() < 0.01, "{all:?} {its:?}");
    assert_eq!(other, DVec2::ZERO);
    assert_eq!(frames::chosen(&view(&s).editor()), Some(frame(&s)), "the hand has only the frame again");
    s.key(Key::Char('z'), MAIN);
    s.run(48.0);
    assert!(moved(&s).0.length() < 0.01 && moved(&s).1.length() < 0.01, "one step takes all of it back");

    view(&s).edit(&mut s.window.ui, |it, _| it.select(&[frames::all(it.doc())[0].id]));
    s.key(Key::Right, NONE);
    let (all, its, _) = moved(&s);
    assert!((all.x - 1.0).abs() < 0.01 && (all - its).length() < 0.01, "{all:?} {its:?}");

    // One made after it was in the hand is a shape of its own, also when it lies there.
    draws(&mut s, "Rectangle", (450.0, 250.0), (550.0, 320.0));
    let parts = view(&s).editor().doc().snapshot().shapes;
    assert_eq!((parts.len(), parts.iter().filter(|it| it.parent.is_some()).count()), (6, 2));
    s.key(Key::Char('z'), MAIN);
    view(&s).edit(&mut s.window.ui, |it, _| it.select(&[frames::all(it.doc())[0].id]));
    s.key(Key::Delete, NONE);
    s.run(48.0);
    assert_eq!(count(&s), 1, "only Ship is left");
    s.key(Key::Char('z'), MAIN);
    s.run(48.0);
    assert_eq!(count(&s), 5);
}

/// Whatever is done to its size, its name stands over its corner as large as before, and what lies on it keeps its size.
#[test]
fn a_frame_gets_larger_and_its_name_does_not() {
    let (mut s, _) = begun();
    framed(&mut s);
    let (is, pay) = (frame(&s), with_words(&s, "Pay"));
    let was = view(&s).editor().doc().bounds(pay);
    view(&s).edit(&mut s.window.ui, |it, _| it.select(&[is.id]));
    s.run(48.0);
    let (x, y) = (is.lies.x + is.lies.w, is.lies.y + is.lies.h);
    let (from, to) = (seen(&mut s, x, y), seen(&mut s, x + 60.0, y));
    s.pulls(from, to);
    s.run(100.0);
    let now = frame(&s);
    assert!(now.lies.w > is.lies.w + 40.0 && (now.lies.h - is.lies.h).abs() < 1.0, "only wider: {now:?}");
    let it = view(&s);
    let it = it.editor();
    assert_eq!(it.doc().bounds(pay), was);
    let name = it.doc().shape(now.name.unwrap()).unwrap();
    assert!(matches!(&name.kind, Kind::Text(it) if it.style.size == 18.0), "{name:?}");
    let at = it.doc().bounds(name.id);
    assert!((at.x - now.lies.x).abs() < 1.0 && at.y + at.h <= now.lies.y && at.y + at.h > now.lies.y - 12.0, "{at:?}");
}

/// By itself it is copied and saved with what lies on it, and under its own name.
#[test]
fn a_frame_goes_out_by_itself() {
    let (mut s, _) = begun();
    framed(&mut s);
    let is = frame(&s);
    let at_line = seen(&mut s, is.lies.x, is.lies.y + 200.0);
    s.press_at(at_line.0, at_line.1, PointerButton::Primary);
    let its = view(&s);
    let all = super::out::svg(&mut s.window.ui, &its).unwrap();
    assert!(all.contains("Pay") && !all.contains("Ship"), "{all}");
    s.press_at(at_line.0, at_line.1, PointerButton::Secondary);
    s.run(100.0);
    chooses(&mut s, "Save as SVG");
    let (dialog, _) = s.window.nova.take_saves().pop().expect("where to?");
    assert_eq!(dialog.name.as_deref(), Some("Checkout.svg"));
    s.press_at(at_line.0, at_line.1, PointerButton::Secondary);
    s.run(100.0);
    chooses(&mut s, "Duplicate");
    assert_eq!(count(&s), 9, "the frame has three parts, and Pay is a fourth");
    let pays = view(&s).editor().doc().snapshot().shapes;
    assert_eq!(pays.iter().filter(|it| it.kind.text() == Some("Pay")).count(), 2);
    assert_eq!(view(&s).editor().selection().len(), 1, "the new one is in the hand");
}

/// "Put it into Checkout": by its name, where there is room, and it gets larger when there is none.
#[test]
fn an_agent_draws_into_a_frame_by_its_name() {
    let (mut s, work) = begun();
    framed(&mut s);
    holds(&mut s, &work.join("Drawing.canvas.stx"), 5);
    let thing = here(&s);
    let had = frame(&s);
    s.press(".canvas-ask");
    s.run(300.0);
    let doc = |s: &Screen| Doc::new(view_of(s, thing).editor().doc().snapshot());
    let add = |words: &str| serde_json::json!({"add": "box", "in": "checkout", "words": words});
    s.say(&steps("Drawing", serde_json::json!([add("Card"), add("Bill"), add("Cash"), add("Done")])));
    s.until("they are there", |s| doc(s).snapshot().shapes.len() == 9);
    s.until("it is done", |s| s.window.nova.desk.running().is_empty());
    assert!(s.says(".answer").contains("on frame \"Checkout\""), "{}", s.says(".answer"));
    let all = doc(&s);
    let is = frames::all(&all)[0];
    let there = frames::on(&all, is.id);
    assert_eq!(there.len(), 5, "with Pay, that was there");
    assert_eq!((is.lies.x, is.lies.y), (had.lies.x, had.lies.y));
    for (n, a) in there.iter().enumerate() {
        let a = all.bounds(*a);
        assert!(
            a.x > is.lies.x && a.x + a.w < is.lies.x + is.lies.w && a.y + a.h < is.lies.y + is.lies.h,
            "{a:?} {is:?}"
        );
        assert!(there[..n].iter().all(|b| super::bar::apart(&a, &all.bounds(*b))), "{a:?}");
    }
    // It goes with it, and a name that is there already is no second one.
    let pay = all.bounds(there[0]);
    s.say(&steps("Drawing", serde_json::json!([{"change": "Checkout", "at": [2000, 0]}])));
    s.until("it moved", |s| (frames::all(&doc(s))[0].lies.x - 2000.0).abs() < 0.01);
    let now = doc(&s).bounds(there[0]);
    assert!((now.x - pay.x - 2000.0 + is.lies.x).abs() < 0.01, "{now:?}");
    s.until("it is done", |s| s.window.nova.desk.running().is_empty());
    s.say(&steps("Drawing", serde_json::json!([{"add": "frame", "at": [0, 0], "words": "Checkout"}])));
    s.until("it hears why", |s| s.text().contains("There is a frame"));
    let (x, y) = at(&mut s, 30.0, 500.0);
    s.press_at(x, y, PointerButton::Primary);
    s.key(Key::Char('z'), MAIN);
    s.key(Key::Char('z'), MAIN);
    s.run(48.0);
    assert_eq!(doc(&s).snapshot().shapes.len(), 5, "two answers, two steps");
}

/// Undo and redo are in sight, with their keys, and off when there is nothing to do.
#[test]
fn a_step_is_taken_back_with_a_press() {
    let (mut s, _) = begun();
    assert!(s.all(".canvas-steps").is_empty(), "nothing was done yet");
    draws(&mut s, "Rectangle", (300.0, 200.0), (500.0, 320.0));
    let can = |s: &Screen| {
        (
            s.all(".canvas-steps [aria-label=\"Undo\"]:not([disabled])").len(),
            s.all(".canvas-steps [aria-label=\"Redo\"]:not([disabled])").len(),
        )
    };
    assert_eq!(can(&s), (1, 0));
    let title = s.window.ui.attr(s.one(".canvas-steps [aria-label=\"Undo\"]"), "title");
    let title = title.and_then(|it| it.text()).map(|it| it.into_owned()).unwrap_or_default();
    assert!(title.len() > "Undo ".len(), "{title:?}");
    s.press(".canvas-steps [aria-label=\"Undo\"]");
    assert_eq!((count(&s), can(&s)), (0, (0, 1)));
    s.press(".canvas-steps [aria-label=\"Redo\"]");
    assert_eq!((count(&s), can(&s)), (1, (1, 0)));
    // Nothing covers another at any width.
    view(&s).edit(&mut s.window.ui, |it, _| {
        it.set_camera(stencil_canvas::camera::Camera { origin: DVec2::splat(4_000.0), zoom: 1.0 });
    });
    for wide in [1440.0, 860.0, 760.0, 700.0] {
        s.window.ui.set_viewport(wide, 660.0, 1.0);
        s.run(400.0);
        let all: Vec<_> = [".canvas-steps", ".canvas-sight", ".canvas-bar", ".canvas-back"]
            .into_iter()
            .flat_map(|it| s.all(it))
            .collect();
        assert!(all.len() >= 3);
        let all: Vec<_> = all.into_iter().map(|it| s.rect(it)).collect();
        for (n, [x, y, w, h]) in all.iter().enumerate() {
            let clear = |[a, b, c, d]: &[f32; 4]| x + w <= *a || a + c <= *x || y + h <= *b || b + d <= *y;
            assert!(all[..n].iter().all(clear), "{wide}: {all:?}");
        }
    }
}

/// What the list says is what the keys do, and none of them belongs to the window.
#[test]
fn every_key_of_the_drawing_is_in_one_list() {
    for (name, keys, does) in super::list::ALL.iter().flat_map(|it| it.1) {
        let window = nova_desk::KEYS.iter().any(|it| it.0.eq_ignore_ascii_case(keys));
        assert!(!window, "{name}: {keys}");
        let Some(does) = does else { continue };
        let mut parts: Vec<_> = keys.split('+').collect();
        let key = Key::Char(parts.pop().unwrap().to_lowercase().chars().next().unwrap());
        let has = |it| parts.contains(&it);
        let mods = Modifiers { shift: has("Shift"), alt: has("Alt"), primary: has("Ctrl"), ..NONE };
        assert_eq!(Command::from_key(&key, mods), Some(*does), "{name}: {keys}");
    }
    let (mut s, _) = begun();
    let ask = |s: &mut Screen| s.key(Key::Char('?'), Modifiers { shift: true, ..NONE });
    ask(&mut s);
    assert!(s.says(".canvas-keys").contains("Eraser"));
    // Each row is as wide as the sheet. They had the look of the sample of a line: 14 px, and filled.
    let (sheet, row) = (s.one(".canvas-list"), s.all(".canvas-list .settings-line")[0]);
    let (sheet, row) = (s.rect(sheet), s.rect(row));
    assert!(row[2] > sheet[2] - 40.0, "{row:?} in {sheet:?}");
    s.key(Key::Escape, NONE);
    assert!(s.all(".canvas-keys").is_empty());
    draws(&mut s, "Rectangle", (300.0, 200.0), (500.0, 320.0));
    s.press(".canvas-zoom");
    s.run(100.0);
    chooses(&mut s, "Keyboard shortcuts");
    assert_eq!(s.all(".canvas-keys").len(), 1);
    let line = s.all(".canvas-keys .settings-line")[1];
    s.press_with(line, PointerButton::Primary);
    s.wheel(".canvas-keys", -200.0);
    assert_eq!(s.all(".canvas-keys").len(), 1, "one reads and scrolls in it");
    s.key(Key::Escape, NONE);
    assert!(s.all(".canvas-keys").is_empty(), "the keyboard is still that of the drawing");
    ask(&mut s);
    // A press beside it shuts it and draws nothing.
    draws(&mut s, "Rectangle", (300.0, 400.0), (500.0, 500.0));
    assert_eq!((s.all(".canvas-keys").len(), count(&s)), (0, 1));
    s.key(Key::Char('v'), NONE);
    ask(&mut s);
    ask(&mut s);
    assert!(s.all(".canvas-keys").is_empty(), "the same key shuts it");
}

/// Three frames, made in another order than one reads them.
fn three(s: &mut Screen) {
    view(s).edit(&mut s.window.ui, |it, m| {
        let mut all = it.batch(m);
        for (x, y, name) in [(0.0, 900.0, "Delivery"), (1000.0, 40.0, "Checkout"), (0.0, 0.0, "Basket")] {
            frames::adds(&mut all, DRect { x, y, w: 800.0, h: 500.0 }, name).unwrap();
        }
    });
    s.run(100.0);
}

/// All of one is in sight between what stands around the drawing, and it is chosen. In a drawing without one nothing is
/// different.
#[test]
fn one_goes_to_a_frame_by_its_name_and_from_one_to_the_next() {
    let (mut s, _) = begun();
    draws(&mut s, "Rectangle", (300.0, 200.0), (500.0, 320.0));
    let had = view(&s).editor().landing();
    s.key(Key::PageDown, NONE);
    assert!(s.all("[id^=\"canvas-frames-\"]").is_empty());
    assert_eq!(view(&s).editor().landing(), had, "there is none");
    s.key(Key::Char('z'), MAIN);
    three(&mut s);

    let is = |s: &Screen| {
        let it = view(s);
        let it = it.editor();
        frames::chosen(&it).map(|frame| frames::called(it.doc(), &frame))
    };
    for (wide, high) in [(1440.0, 900.0), (860.0, 660.0)] {
        s.window.ui.set_viewport(wide, high, 1.0);
        s.run(400.0);
        for name in ["Basket", "Checkout", "Delivery"] {
            s.press("[id^=\"canvas-frames-\"]");
            s.run(100.0);
            let menu: Vec<_> = s.all(".pop:not(.closing) .mi").iter().map(|it| s.window.ui.text_content(*it)).collect();
            assert_eq!(menu, ["Basket", "Checkout", "Delivery"], "as one reads them");
            chooses(&mut s, name);
            s.run(900.0);
            assert_eq!(is(&s).as_deref(), Some(name));
            let lies = {
                let it = view(&s);
                let it = it.editor();
                frames::chosen(&it).unwrap().lies
            };
            let ((x, y), (right, foot)) =
                (seen(&mut s, lies.x, lies.y), seen(&mut s, lies.x + lies.w, lies.y + lies.h));
            let [left, top, w, _] = s.rect(s.one(".canvas-place"));
            assert!(x >= left && y >= top && right <= left + w, "{name} at {wide}");
            assert!(foot <= s.rect(s.one(".canvas-bar"))[1], "{name} at {wide}: the bar covers it");
            let glass = s.rect(s.one(".canvas-beside"));
            assert!(glass[1] + glass[3] <= y, "{name} at {wide}: {glass:?} covers it at {y}");
        }
    }
    for (key, name) in
        [(Key::PageDown, "Basket"), (Key::PageDown, "Checkout"), (Key::PageUp, "Basket"), (Key::PageUp, "Delivery")]
    {
        s.key(key, NONE);
        s.run(50.0);
        assert_eq!(is(&s).as_deref(), Some(name), "{key:?}");
    }
}

/// With frames there is one word more beside the bar, and still nothing covers another.
#[test]
fn nothing_covers_another_with_frames_on_it() {
    let (mut s, _) = begun();
    three(&mut s);
    s.key(Key::PageDown, NONE);
    for wide in [1440.0, 1280.0, 1200.0, 1100.0, 960.0, 860.0, 700.0, 560.0] {
        s.window.ui.set_viewport(wide, 760.0, 1.0);
        s.run(600.0);
        let parts = [".canvas-steps", ".canvas-sight", ".canvas-bar", ".canvas-beside"];
        let all: Vec<_> = parts.into_iter().flat_map(|it| s.all(it)).collect();
        assert_eq!(all.len(), 4);
        let all: Vec<_> = all.into_iter().map(|it| s.rect(it)).collect();
        let [left, _, room, _] = s.rect(s.one(".canvas-place"));
        for (n, [x, y, w, h]) in all.iter().enumerate() {
            let clear = |[a, b, c, d]: &[f32; 4]| x + w <= *a || a + c <= *x || y + h <= *b || b + d <= *y;
            assert!(all[..n].iter().all(clear), "{wide}: {all:?}");
            assert!(*x >= left && x + w <= left + room, "{wide}: {} is cut off: {all:?}", parts[n]);
        }
    }
}

/// One page with the frame alone, as large as the paper has room, and dark on white. The browser has the printers.
#[test]
fn a_frame_is_printed_by_itself() {
    let (mut s, _) = begun();
    framed(&mut s);
    s.key(Key::PageDown, NONE);
    s.run(600.0);
    s.press("[id^=\"canvas-out-\"]");
    s.run(100.0);
    chooses(&mut s, "Print");
    s.until("it goes to the browser", |s| s.window.nova.went.iter().any(|it| it.ends_with("Checkout.html")));
    let went = s.window.nova.went.last().unwrap().clone();
    let page = std::fs::read_to_string(went.strip_prefix("open ").expect("opened, and not shown")).unwrap();
    assert!(page.contains("<title>Checkout</title>") && page.contains("size: landscape") && page.contains("print()"));
    assert!(page.matches("Checkout").count() > 1, "its name is on it");
    assert!(page.contains("Pay") && !page.contains("Ship"), "what lies beside it is not on it");
}

/// "Point their agents and their agents control": what one points at is where it works, whatever it was told besides, until
/// the person points at something else.
#[test]
fn an_agent_works_only_on_the_frame_that_the_person_points_at() {
    let (mut s, work) = begun();
    framed(&mut s);
    holds(&mut s, &work.join("Drawing.canvas.stx"), 5);
    let (thing, ship) = (here(&s), with_words(&s, "Ship"));
    let ship = ship.to_string();
    let shapes = |s: &Screen| view_of(s, thing).editor().doc().snapshot().shapes;
    let has = |s: &Screen, words: &str| shapes(s).iter().any(|it| it.kind.text() == Some(words));
    s.key(Key::PageDown, NONE);
    s.run(100.0);
    s.press(".canvas-ask");
    s.run(300.0);
    // The sentence has the name of the drawing, which comes a moment later.
    s.until("it has its name", |s| s.window.nova.desk.thing(thing).unwrap().name == "Checkout");
    assert_eq!(s.each(".taken [id^=\"along-\"]"), ["Frame Checkout"]);
    assert!(along(&s).unwrap().ends_with("Change nothing outside of it."), "{:?}", along(&s));

    let was = shapes(&s);
    let outside = [
        serde_json::json!([{"add": "box", "words": "Card"}, {"change": ship, "words": "Send"}]),
        serde_json::json!([{"remove": ship}]),
        serde_json::json!([{"add": "box", "at": [5000, 0], "words": "Far"}]),
        serde_json::json!([{"add": "arrow", "from": "Checkout", "to": ship}]),
        serde_json::json!([{"change": "Checkout", "size": [3000, 2000]}]),
    ];
    // The first goes with what one points at, and the others are said while it is still chosen.
    let talk = super::asks::beside(&s.window.nova, thing).unwrap();
    let heard = |s: &Screen| {
        let says = ["The person points at the frame", "would then cover"];
        let all = s.window.nova.desk.talk(talk).filter_map(|it| match it.is {
            nova_desk::Is::Words { text, .. } => Some(says.iter().any(|it| text.contains(it))),
            _ => None,
        });
        all.filter(|it| *it).count()
    };
    for (n, all) in outside.into_iter().enumerate() {
        if n == 0 {
            // The agent hears the sentence behind these words.
            let said = format!("Clear it up\n\n{}", along(&s).unwrap());
            let plays = serde_json::json!({ said: steps("Drawing", all.clone()) });
            std::fs::write(s.folder().join("plays.json"), plays.to_string()).unwrap();
            s.say("Clear it up");
        } else {
            s.say(&steps("Drawing", all.clone()));
        }
        s.until("it hears why", |s| heard(s) > n && s.window.nova.desk.running().is_empty());
        assert_eq!(shapes(&s), was, "{all}");
    }
    let other = work.join("Other.canvas.stx");
    std::fs::write(&other, export::file(&Doc::new(Snapshot::default()))).unwrap();
    s.say(&steps("Other.canvas.stx", serde_json::json!([{"add": "box", "at": [0, 0], "words": "Card"}])));
    s.until("nor another drawing", |s| s.text().contains("a frame of another drawing"));
    s.until("it is done", |s| s.window.nova.desk.running().is_empty());
    assert!(lies(&other).unwrap().shapes.is_empty());

    // What it adds without a place goes there.
    s.say(&steps("Drawing", serde_json::json!([{"add": "box", "words": "Card"}])));
    s.until("it is there", |s| has(s, "Card"));
    s.until("it is done", |s| s.window.nova.desk.running().is_empty());
    let all = Doc::new(view_of(&s, thing).editor().doc().snapshot());
    let is = frames::all(&all)[0];
    let card = shapes(&s).iter().find(|it| it.kind.text() == Some("Card")).unwrap().id;
    assert!(frames::on(&all, is.id).contains(&card));

    // To choose nothing is no word to the agent, so the limit stands where one sees it. It is lifted there, and the agent
    // hears that. Before, it went by itself with the choice, and nobody could see whether it still held.
    let sends = serde_json::json!([{"change": ship, "words": "Send"}]);
    view_of(&s, thing).edit(&mut s.window.ui, |it, _| it.select(&[]));
    s.run(100.0);
    let kept = |s: &Screen| s.each(".taken [id^=\"kept-\"]");
    assert_eq!(kept(&s), ["Frame Checkout"]);
    s.say(&steps("Drawing", sends.clone()));
    s.until("it hears why", |s| heard(s) > 5 && s.window.nova.desk.running().is_empty());
    assert!(!has(&s, "Send"));

    // Also in the next window, and in one that has no such drawing open.
    let mut s = s.again();
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.until("the limit is still there", |s| kept(s) == ["Frame Checkout"]);
    s.window.nova.act_then_type(|d| d.go(View::Thing(talk)));
    s.run(100.0);
    // Counted in what its program heard: the talk may still be loading what was said before.
    let refused = |s: &Screen| s.log().matches("Step 1: The person points at the frame").count();
    let before = refused(&s);
    assert!(before > 0, "or the rest proves nothing: {}", s.log());
    s.say(&steps("Drawing", sends.clone()));
    s.until("it hears why", |s| refused(s) > before && s.window.nova.desk.running().is_empty());
    assert!(!lies(&work.join("Drawing.canvas.stx")).unwrap().shapes.iter().any(|it| it.kind.text() == Some("Send")));

    s.press(&format!("#kept-{talk}"));
    s.run(100.0);
    assert!(kept(&s).is_empty());
    assert_eq!(s.each(".taken .chip").last().map(String::as_str), Some("All of the drawing"));
    let said = format!(
        "Send it\n\nThe limit to Frame Checkout is gone: you may work on all of the drawing \"Checkout\" again."
    );
    let plays = serde_json::json!({ said: steps("Drawing", sends) });
    std::fs::write(s.folder().join("plays.json"), plays.to_string()).unwrap();
    s.say("Send it");
    s.until("it may", |_| {
        let all = lies(&work.join("Drawing.canvas.stx")).unwrap();
        all.shapes.iter().any(|it| it.kind.text() == Some("Send"))
    });
    assert!(s.window.nova.desk.thing(talk).unwrap().only.is_none());
}

/// An agent can write the file by itself, past the tool that keeps it to the frame. Nobody stops that, but its talk says it,
/// and what lay outside comes back with one press. What it did on the frame stays.
#[test]
fn what_an_agent_writes_outside_of_the_frame_is_said_and_comes_back() {
    let (mut s, work) = begun();
    framed(&mut s);
    let file = work.join("Drawing.canvas.stx");
    holds(&mut s, &file, 5);
    let (thing, pay, ship) = (here(&s), with_words(&s, "Pay"), with_words(&s, "Ship"));
    let id = frame(&s).id;
    view(&s).edit(&mut s.window.ui, |it, _| it.select(&[id]));
    s.run(100.0);
    s.press(".canvas-ask");
    s.run(300.0);
    let talk = super::asks::beside(&s.window.nova, thing).unwrap();
    s.say("say There.\nhold");
    s.until("it works", |s| s.says(".answer").contains("There."));
    assert!(s.window.nova.desk.thing(talk).unwrap().only.is_some(), "or the rest proves nothing");
    // As another program writes it.
    let writes = |all: &[Id]| {
        let mut it = lies(&file).unwrap();
        it.shapes.iter_mut().filter(|it| all.contains(&it.id)).for_each(|it| it.opacity = 0.5);
        std::fs::write(&file, export::file(&Doc::new(it))).unwrap();
    };
    let how = |id: Id| lies(&file).unwrap().shapes.iter().find(|it| it.id == id).unwrap().opacity;
    let quiet = |s: &Screen| s.all(&format!("#stray-undo-{talk}")).is_empty();
    let has = |s: &Screen, id: Id| view_of(s, thing).editor().doc().shape(id).unwrap().opacity;
    writes(&[pay]);
    s.until("it came", |s| has(s, pay) == 0.5);
    s.run(200.0);
    assert!(quiet(&s), "on the frame it may");
    writes(&[ship]);
    s.until("it is said", |s| !quiet(s));
    assert!(s.text().contains("Changed outside the frame"));
    s.press(&format!("#stray-undo-{talk}"));
    s.until("it is as before", |_| how(ship) == 1.0);
    assert_eq!((how(pay), quiet(&s)), (0.5, true), "and what it did on the frame stays");
    std::fs::write(s.folder().join("go"), "").unwrap();
    s.until("it is done", |s| s.window.nova.desk.running().is_empty());
}

/// The bubble is what the person wrote. What Nova puts along stands under it as a chip that leads to the frame.
#[test]
fn the_bubble_has_only_the_words_of_the_person() {
    let (mut s, work) = begun();
    framed(&mut s);
    holds(&mut s, &work.join("Drawing.canvas.stx"), 5);
    let thing = here(&s);
    let id = frame(&s).id;
    // The sentence has the name of the drawing, which comes a moment later.
    s.until("it has its name", |s| s.window.nova.desk.thing(thing).unwrap().name == "Checkout");
    view(&s).edit(&mut s.window.ui, |it, _| it.select(&[id]));
    s.run(100.0);
    s.press(".canvas-ask");
    s.run(300.0);
    let talk = super::asks::beside(&s.window.nova, thing).unwrap();
    s.say("say Good.");
    s.until("it said so", |s| s.says(".answer").contains("Good.") && s.window.nova.desk.running().is_empty());
    let about = "This is about the frame \"Checkout\" in the drawing \"Checkout\". Change nothing outside of it.";
    assert!(s.log().contains(about), "the agent has it: {}", s.log());
    let bubble = |s: &Screen| (s.says(".row-mine .bubble p"), s.each(".row-mine .bubble .file"));
    let is = ("say Good.".to_owned(), vec!["Checkout".to_owned(), "Frame Checkout".to_owned()]);
    assert_eq!(bubble(&s), is);

    let mut s = s.again();
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.window.nova.act_then_type(|d| d.go(View::Thing(talk)));
    s.until("the same in the next window", |s| bubble(s) == is);
    let picked = |s: &Screen| {
        let open = !s.all(".canvas .cv").is_empty();
        if open { frames::picked(&view_of(s, thing).editor()) } else { vec![] }
    };
    assert!(picked(&s).is_empty(), "or the press proves nothing");
    s.press(".row-mine .bubble .file.along");
    s.until("the frame is chosen there", |s| picked(s) == [id]);
}

/// Pictures of a frame in the hand, of what is under the small arrow, and of the list, in both grounds.
#[test]
fn how_a_frame_and_the_keys_look() {
    const SIZES: [(f32, f32); 2] = [(1440.0, 900.0), (860.0, 660.0)];
    for (ground, name) in [("night", "night"), ("ultra", "ultra")] {
        let (mut s, _) = begun();
        s.window.nova.act(|d| d.set("frame", ground));
        framed(&mut s);
        let id = frame(&s).id;
        view(&s).edit(&mut s.window.ui, |it, _| it.select(&[id]));
        view(&s).run(&mut s.window.ui, Command::ZoomToFit);
        s.run(600.0);
        s.shots(&format!("canvas-frame-{name}"), &SIZES, 600.0);
        s.key(Key::Char('?'), Modifiers { shift: true, ..NONE });
        s.shots(&format!("canvas-keys-{name}"), &SIZES, 600.0);
        s.key(Key::Escape, NONE);
        s.window.ui.set_viewport(1440.0, 900.0, 1.0);
        s.run(300.0);
        for (wide, high) in SIZES.into_iter().chain([(480.0, 700.0)]) {
            s.window.ui.set_viewport(wide, high, 1.0);
            s.run(400.0);
            opens_more(&mut s);
            s.shots(&format!("canvas-more-{name}"), &[(wide, high)], 400.0);
            s.key(Key::Escape, NONE);
            s.run(300.0);
        }
    }
}

/// This drawing with a frame Checkout and two boxes on it, as another window writes it.
fn with_checkout(s: &mut Screen, file: &Path, more: Option<&str>) -> Snapshot {
    let was = lies(file).unwrap();
    // A drawing comes in the order of its ids: the line has to be there before the name, or this proves nothing.
    (1..)
        .find_map(|seed| {
            let mut it = Editor::new(was.clone(), seed);
            view(s).edit(&mut s.window.ui, |_, m| {
                let mut all = it.batch(m);
                let lies = DRect { x: 400.0, y: 600.0, w: 600.0, h: 300.0 };
                frames::adds(&mut all, lies, "Checkout").unwrap();
                for (x, words) in [(440.0, "Pay"), (700.0, "Ship")] {
                    all.add(geo(Form::Rect, x, 640.0, 180.0, words), &[]).unwrap();
                }
            });
            let mut all = it.doc().snapshot();
            let frame = frames::all(it.doc())[0];
            if let Some(more) = more {
                let mut other = it.doc().shape(frame.name?)?.clone();
                other.id = Ids::new(seed + 1_000).mint();
                let Kind::Text(text) = &mut other.kind else { return None };
                text.text = more.into();
                all.shapes.push(other);
            }
            (frame.edge < frame.name?).then_some(all)
        })
        .unwrap()
}

/// Shape by shape, with pictures in between: half a frame gets no name from this window, and it is one at the end.
#[test]
fn a_frame_that_comes_piece_by_piece_is_still_one() {
    let (mut s, work) = begun();
    let (thing, file) = (here(&s), work.join("Drawing.canvas.stx"));
    draws(&mut s, "Rectangle", (300.0, 200.0), (500.0, 320.0));
    holds(&mut s, &file, 1);
    s.run(1_000.0);
    let theirs = with_checkout(&mut s, &file, None);
    // Only what an agent at work beside it draws comes by hand. Anything else is there at once.
    s.press(".canvas-ask");
    s.run(300.0);
    s.say("hold");
    s.until("it works", |s| !s.window.nova.desk.running().is_empty());
    s.window.nova.act_then_type(|d| d.go(View::Thing(thing)));
    std::fs::write(&file, export::file(&Doc::new(theirs.clone()))).unwrap();
    s.until("it begins to come", |s| count(s) > 1);
    assert!(count(&s) < theirs.shapes.len(), "or nothing came piece by piece");
    s.until("all of it", |s| with_all(s, &["Checkout", "Pay", "Ship"]));
    s.run(3_000.0);
    assert_eq!(frames::called(view(&s).editor().doc(), &frame(&s)), "Checkout");
    assert_eq!(count(&s), theirs.shapes.len());
    assert_eq!(lies(&file).unwrap().shapes.len(), theirs.shapes.len());
}

fn with_all(s: &Screen, words: &[&str]) -> bool {
    let all = view(s).editor().doc().snapshot().shapes;
    words.iter().all(|one| all.iter().any(|it| it.kind.text() == Some(one)))
}

/// A frame with a name too many is mended, there and in its file, and the one that a person wrote stays. Two that persons wrote
/// are a group of theirs, from which nothing is taken.
#[test]
fn a_frame_with_two_names_keeps_the_one_that_somebody_wrote() {
    for (other, stays) in [("Frame", false), ("Later", true)] {
        let (mut s, work) = begun();
        let file = work.join("Drawing.canvas.stx");
        draws(&mut s, "Rectangle", (300.0, 200.0), (500.0, 320.0));
        holds(&mut s, &file, 1);
        s.run(1_000.0);
        let theirs = with_checkout(&mut s, &file, Some(other));
        std::fs::write(&file, export::file(&Doc::new(theirs.clone()))).unwrap();
        s.until("all of it", |s| with_all(s, &["Checkout", "Pay", "Ship"]));
        s.run(3_000.0);
        assert_eq!(with_all(&s, &[other]), stays);
        assert_eq!(frames::all(view(&s).editor().doc()).len(), usize::from(!stays));
        holds(&mut s, &file, theirs.shapes.len() - usize::from(!stays));
        assert!(with_all(&s, &["Checkout"]));
    }
}

fn lets_go(s: &mut Screen, files: Vec<PathBuf>) {
    use stencil_ui::{DragData, DragKinds, DragOps, DropOp};
    let ((x, y), allowed) = (at(s, 400.0, 300.0), DragOps::COPY);
    let kinds = DragKinds { files: files.len(), text: false, urls: false };
    s.does(InputEvent::DragEnter { x, y, kinds, allowed, mods: NONE });
    s.does(InputEvent::DragOver { x, y, allowed, mods: NONE });
    s.run(32.0);
    s.does(InputEvent::Drop { x, y, data: DragData { files, ..Default::default() }, op: DropOp::Copy });
    s.run(300.0);
}

/// What cannot lie on it says so in one line. A picture beside it lands all the same.
#[test]
fn a_file_that_is_no_picture_says_what_can_be_put_there() {
    let (mut s, work) = begun();
    let tabs = s.all(".tab").len();
    let (letter, wrong, logo) = (work.join("letter.txt"), work.join("wrong.png"), work.join("logo.png"));
    std::fs::write(&letter, "Dear all").unwrap();
    std::fs::write(&wrong, "This is no picture").unwrap();
    let (mut png, pixels) = (vec![], vec![stencil_ui::color::Rgba8([200, 30, 30, 255]); 40 * 30]);
    stencil_image::encode_png(40, 30, &pixels, &mut png).unwrap();
    std::fs::write(&logo, png).unwrap();
    lets_go(&mut s, vec![letter.clone()]);
    let said = s.window.nova.note().unwrap_or_default().to_owned();
    assert!(said.contains("letter.txt") && said.contains("images"), "{said}");
    assert_eq!((count(&s), s.all(".tab").len(), s.all(".cv.drop").len()), (0, tabs, 0));
    lets_go(&mut s, vec![wrong]);
    let said = s.window.nova.note().unwrap_or_default().to_owned();
    assert!(said.contains("wrong.png"), "{said}");
    assert_eq!(count(&s), 0);
    lets_go(&mut s, vec![letter, logo]);
    let said = s.window.nova.note().unwrap_or_default().to_owned();
    assert!(said.contains("letter.txt") && !said.contains("more"), "{said}");
    assert_eq!(count(&s), 1);
}

/// The file fell on the drawing, and the line that refuses it stood over the talk beside it, which had the keyboard.
#[test]
fn what_is_said_of_a_drop_stands_over_the_drawing() {
    let (mut s, work) = begun();
    draws(&mut s, "Rectangle", (200.0, 200.0), (380.0, 300.0));
    holds(&mut s, &work.join("Drawing.canvas.stx"), 1);
    s.press(".canvas-ask");
    s.run(300.0);
    std::fs::write(work.join("letter.txt"), "Dear all").unwrap();
    let over = |s: &mut Screen, what: &str| {
        let ([x, _, w, _], [left, _, wide, _]) = (s.rect(s.one(".note")), s.rect(s.one(what)));
        (left..left + wide).contains(&(x + w / 2.0))
    };
    assert!(s.all(".pane.on .canvas-place").is_empty(), "the talk has the keyboard");
    lets_go(&mut s, vec![work.join("letter.txt")]);
    assert!(s.says(".note").contains("letter.txt") && over(&mut s, ".canvas-place"));
    // What is about no pane stands over the one in front, as ever.
    s.window.nova.tell("Something else.");
    s.until("the next one", |s| s.says(".note").contains("Something else."));
    s.run(300.0);
    assert!(!over(&mut s, ".canvas-place"));
}

/// Its handles were as dark as the ground and looked like gaps in its line.
#[test]
fn the_handles_of_what_is_chosen_are_seen_on_the_ground_and_on_a_line() {
    for ground in ["night", "ultra"] {
        let (mut s, _) = begun();
        s.window.nova.act(|d| d.set("frame", ground));
        draws(&mut s, "Rectangle", (300.0, 250.0), (500.0, 400.0));
        s.run(300.0);
        let corners = {
            let view = view(&s);
            let it = view.editor();
            let all = it.overlay().selection.as_ref().expect("it is chosen").corners;
            all.map(|corner| it.camera().to_view(corner))
        };
        let [left, top, ..] = s.rect(s.one(".canvas-place"));
        let image = s.image();
        let dot = |x: f64, y: f64| {
            let (x, y) = ((left + x as f32) as usize, (top + y as f32) as usize);
            image.pixels[y * image.width as usize + x].rgb()
        };
        let paper = dot(corners[0].x - 40.0, corners[0].y - 40.0);
        let middle = (corners[0] + corners[1]) / 2.0;
        for at in corners.into_iter().chain([middle]) {
            assert!(dot(at.x, at.y).contrast(paper) >= 3.0, "{ground}: {:?} on {paper:?}", dot(at.x, at.y));
        }
    }
}

/// A name that is longer than its chip ran under the sign that takes it away.
#[test]
fn the_words_of_a_chip_end_before_its_cross() {
    let (mut s, _) = begun();
    let thing = here(&s);
    draws(&mut s, "Rectangle", (200.0, 200.0), (380.0, 300.0));
    s.window.nova.act(|d| d.rename(thing, "The way of an order from the shop window to the parcel"));
    s.press(".canvas-ask");
    s.run(300.0);
    let chips = s.all(".taken .chip");
    assert_eq!(chips.len(), 2);
    for chip in chips {
        let ([x, _, w, _], [cross, ..]) = (s.rect(s.part(chip, ".fades")), s.rect(s.part(chip, ".ico.small")));
        assert!(x + w <= cross + 0.5, "{} at {}, its cross at {cross}", s.window.ui.text_content(chip), x + w);
    }
}

/// "Make this clearer": the message says what is meant, also of what has no words, and on which frame. The agent sees just that
/// large, and one step takes back all that it made of it.
#[test]
fn an_agent_knows_what_the_person_means() {
    let (mut s, work) = begun();
    framed(&mut s);
    draws(&mut s, "Rectangle", (500.0, 250.0), (600.0, 320.0));
    s.run(100.0);
    let thing = here(&s);
    let doc = |s: &Screen| Doc::new(view_of(s, thing).editor().doc().snapshot());
    let bare = view(&s).editor().selection()[0];
    let pay = with_words(&s, "Pay");
    view(&s).edit(&mut s.window.ui, |it, _| it.select(&[pay, bare]));
    s.run(100.0);
    holds(&mut s, &work.join("Drawing.canvas.stx"), 6);
    s.press(".canvas-ask");
    s.run(300.0);
    let to = super::asks::beside(&s.window.nova, thing).unwrap();
    assert_eq!(s.window.nova.desk.paper(to).text, "", "the words are the person's");
    let text = along(&s).unwrap();
    let begins = "This is about \"Pay\" and a box (";
    assert!(text.starts_with(begins) && text.contains(") on the frame \"Checkout\" in the drawing"), "{text}");
    let sign: String = text[begins.len()..].chars().take_while(|it| *it != ')').collect();
    assert!(sign.len() >= 4 && bare.to_string().starts_with(&sign), "{text}");

    let was = doc(&s).snapshot();
    let all = serde_json::json!({"do": [
        {"change": sign, "words": "Card", "color": "blue"},
        {"add": "arrow", "from": "Checkout", "to": sign},
        {"add": "box", "in": "Checkout", "words": "Done"},
    ], "look": [sign]});
    s.say(&format!("tool run {}", serde_json::json!({"page": "Drawing", "program": all.to_string()})));
    s.until("it is there", |s| doc(s).snapshot().shapes.len() == 8);
    painted(&mut s, "it has its picture", |s| s.window.nova.desk.running().is_empty());
    let (x, y) = at(&mut s, 30.0, 560.0);
    s.press_at(x, y, PointerButton::Primary);
    s.key(Key::Char('z'), MAIN);
    s.run(48.0);
    assert_eq!(doc(&s).snapshot().shapes, was.shapes, "one step");
}

/// It points at something and changes nothing: its hand goes there, the talk says so, and there is no step to take back.
#[test]
fn an_agent_points_at_what_it_talks_about() {
    let (mut s, work) = begun();
    framed(&mut s);
    holds(&mut s, &work.join("Drawing.canvas.stx"), 5);
    let thing = here(&s);
    let was = view(&s).editor().doc().snapshot();
    s.press(".canvas-ask");
    s.run(300.0);
    s.say(&steps("Drawing", serde_json::json!([{"show": "Checkout"}])));
    s.until("its hand", |s| !s.all(".canvas-agent").is_empty());
    s.until("it is done", |s| s.window.nova.desk.running().is_empty());
    crate::talk::tests::later(&mut s);
    crate::talk::tests::opens_work(&mut s);
    s.until("it says so", |s| s.text().contains("Show Checkout on Checkout"));
    assert_eq!(view_of(&s, thing).editor().doc().snapshot(), was);
    s.say(&steps("Drawing", serde_json::json!([{"show": "Nowhere"}])));
    s.until("it hears why", |s| s.text().contains("There is no shape Nowhere"));
}

/// Pictures of a file that is refused, and of an agent that points at a frame beside its talk, in both grounds.
#[test]
fn how_pointing_and_a_refused_file_look() {
    const SIZES: [(f32, f32); 2] = [(1440.0, 900.0), (860.0, 660.0)];
    for (ground, name) in [("night", "night"), ("ultra", "ultra")] {
        let (mut s, work) = begun();
        s.window.nova.act(|d| d.set("frame", ground));
        framed(&mut s);
        holds(&mut s, &work.join("Drawing.canvas.stx"), 5);
        std::fs::write(work.join("letter.txt"), "Dear all").unwrap();
        lets_go(&mut s, vec![work.join("letter.txt")]);
        s.shots(&format!("canvas-refused-{name}"), &SIZES, 300.0);
        s.window.ui.set_viewport(1440.0, 900.0, 1.0);
        s.run(300.0);
        let pay = with_words(&s, "Pay");
        view(&s).edit(&mut s.window.ui, |it, _| it.select(&[pay]));
        s.run(100.0);
        s.press(".canvas-ask");
        s.run(400.0);
        s.shots(&format!("canvas-about-{name}"), &SIZES, 400.0);
        s.window.ui.set_viewport(1440.0, 900.0, 1.0);
        s.say(&steps("Drawing", serde_json::json!([{"show": "Checkout"}])));
        s.until("its hand", |s| !s.all(".canvas-agent").is_empty());
        s.shots(&format!("canvas-points-{name}"), &SIZES, 400.0);
    }
}

/// What stands at the box in front of what is sent, for the agent.
fn along(s: &Screen) -> Option<String> {
    let thing = s.window.nova.desk.things().find(|it| it.kind.file().is_some())?.id;
    let to = super::asks::beside(&s.window.nova, thing)?;
    crate::plugs::along(&s.window.nova, to).into_iter().find(|it| it.points).map(|it| it.tells)
}

/// Whoever chooses something and says "this" means that, also while the agent works. It is seen before, one press takes it
/// away, and what was sent is not sent again.
#[test]
fn what_the_person_points_at_goes_with_the_next_words() {
    let (mut s, work) = begun();
    framed(&mut s);
    holds(&mut s, &work.join("Drawing.canvas.stx"), 5);
    let thing = here(&s);
    let (pay, ship) = (with_words(&s, "Pay"), with_words(&s, "Ship"));
    s.press(".canvas-ask");
    s.run(300.0);
    let chips = |s: &Screen| s.each(".taken [id^=\"along-\"]");
    let choose = |s: &mut Screen, ids: &[Id]| {
        view_of(s, thing).edit(&mut s.window.ui, |it, _| it.select(ids));
        s.run(100.0);
    };
    choose(&mut s, &[pay]);
    assert_eq!(chips(&s), ["1 shape"]);
    s.press(".taken [id^=\"along-\"]");
    assert!(chips(&s).is_empty());
    // It was taken away, so nobody hears of it.
    s.say("say There.\nhold");
    s.until("it works", |s| s.says(".answer").contains("There."));
    assert!(!s.log().contains("This is about"), "{}", s.log());

    choose(&mut s, &[pay, ship]);
    assert_eq!(chips(&s), ["2 shapes"]);
    choose(&mut s, &[pay]);
    s.types("Make this blue");
    s.key(Key::Enter, NONE);
    let about = "This is about \"Pay\" on the frame \"Checkout\" in the drawing \"Checkout\".";
    s.until("it hears that while it works", |s| s.log().contains("steer Make this blue") && s.log().contains(about));
    s.run(100.0);
    assert!(chips(&s).is_empty(), "it has been told");
    std::fs::write(s.folder().join("go"), "").unwrap();
    s.until("it is done", |s| s.window.nova.desk.running().is_empty());
    s.say("say Good.");
    s.until("it said so", |s| s.says(".answer").contains("Good."));
    assert_eq!(s.log().matches("This is about").count(), 1, "{}", s.log());
    // Without the drawing beside it nothing goes along.
    choose(&mut s, &[ship]);
    assert_eq!(chips(&s).len(), 1);
    s.window.nova.act(|d| d.go(View::Thing(thing)));
    s.key(Key::Char('w'), MAIN);
    s.until("only the talk is there", |s| s.all(".canvas-place").is_empty());
    assert!(chips(&s).is_empty() && along(&s).is_none());
}

fn sketched(s: &Screen) -> Vec<String> {
    let Some(at) = s.all(".canvas-sketch .cv").first().copied() else { return vec![] };
    let all = CanvasView::from_node(&s.window.ui, at).unwrap().editor().doc().snapshot().shapes;
    let whole = all.iter().filter(|it| it.opacity == 1.0);
    whole.filter_map(|it| it.kind.text().filter(|it| !it.is_empty()).map(str::to_owned)).collect()
}

/// It makes Card of Pay, takes Ship away and puts Done on the frame, and asks before.
fn proposes(s: &mut Screen, (pay, ship): (Id, Id)) {
    let all = serde_json::json!({"propose": true, "do": [
        {"change": pay.to_string(), "words": "Card"},
        {"remove": ship.to_string()},
        {"add": "box", "in": "Checkout", "words": "Done"},
    ]});
    s.say(&format!("tool run {}", serde_json::json!({"page": "Drawing", "program": all.to_string()})));
    s.until("a sketch", |s| s.all(".canvas-decides").len() == 1);
    s.until("it is done", |s| s.window.nova.desk.running().is_empty());
}

/// A sketch over the drawing, which stays what it is, also in its file, until the person takes it. Then it is one step. Who
/// leaves it has lost nothing, and gets it back with Undo.
#[test]
fn a_change_that_is_proposed_is_taken_or_left() {
    let (mut s, work) = begun();
    framed(&mut s);
    let file = work.join("Drawing.canvas.stx");
    holds(&mut s, &file, 5);
    let (thing, both) = (here(&s), (with_words(&s, "Pay"), with_words(&s, "Ship")));
    let shapes = |s: &Screen| view_of(s, thing).editor().doc().snapshot().shapes;
    let has = |s: &Screen, words: &str| shapes(s).iter().any(|it| it.kind.text() == Some(words));
    s.press(".canvas-ask");
    s.run(300.0);
    let was = shapes(&s);
    proposes(&mut s, both);
    let new = sketched(&s);
    assert!(new.contains(&"Card".into()) && new.contains(&"Done".into()), "{new:?}");
    assert!(!new.contains(&"Pay".into()) && !new.contains(&"Ship".into()), "{new:?}");
    s.run(1_000.0);
    assert_eq!(shapes(&s), was);
    assert_eq!(lies(&file).unwrap().shapes, was);

    // This agent repeats all that it was told, so what it did stands far above that.
    s.wheel(".talk-scroll", -90_000.0);
    s.until("the talk says it", |s| s.text().contains("Proposed"));

    // One only looks while it stands there.
    let (x, y) = at(&mut s, 30.0, 560.0);
    s.press_at(x, y, PointerButton::Primary);
    s.key(Key::Char('a'), MAIN);
    s.key(Key::Delete, NONE);
    s.key(Key::Char('z'), MAIN);
    assert_eq!(shapes(&s), was);
    assert!(s.all(".canvas-bar").is_empty());

    s.press(&format!("#leave-{thing}"));
    s.run(100.0);
    assert!(s.all(".canvas-decides").is_empty() && sketched(&s).is_empty() && s.all(".canvas-bar").len() == 1);
    assert_eq!(shapes(&s), was);
    let (says, undoes) = s.window.nova.way().expect("it can be had again");
    assert_eq!(says, nova_desk::words::UNDO);
    undoes(&mut s.window.nova);
    s.until("it is there again", |s| s.all(".canvas-decides").len() == 1);

    let take = s.all(".canvas-decides .act").into_iter().find(|it| s.window.ui.text_content(*it) == "Apply").unwrap();
    s.press_with(take, PointerButton::Primary);
    s.until("it is drawn", |s| has(s, "Card") && has(s, "Done") && !has(s, "Ship") && !has(s, "Pay"));
    assert!(s.all(".canvas-decides").is_empty() && s.all(".canvas-sketch .cv").is_empty());
    s.press_at(x, y, PointerButton::Primary);
    s.key(Key::Char('z'), MAIN);
    s.run(100.0);
    assert_eq!(shapes(&s), was, "one step");
}

/// What somebody draws meanwhile stays, and the sketch is that of the drawing as it is now. It can be taken from the talk alone.
#[test]
fn a_change_is_taken_onto_the_drawing_as_it_is_by_then() {
    let (mut s, work) = begun();
    framed(&mut s);
    let file = work.join("Drawing.canvas.stx");
    holds(&mut s, &file, 5);
    let (thing, both) = (here(&s), (with_words(&s, "Pay"), with_words(&s, "Ship")));
    s.press(".canvas-ask");
    s.run(300.0);
    proposes(&mut s, both);
    s.say(&steps("Drawing", serde_json::json!([{"add": "box", "at": [100, 900], "words": "Later"}])));
    s.until("both are there", |s| {
        view_of(s, thing).editor().doc().snapshot().shapes.iter().any(|it| it.kind.text() == Some("Later"))
    });
    s.until("it is done", |s| s.window.nova.desk.running().is_empty());
    s.window.nova.act(|d| d.go(View::Thing(thing)));
    s.key(Key::Char('w'), MAIN);
    s.until("only the talk is there", |s| s.all(".canvas-place").is_empty());
    s.press(&format!("#take-{thing}"));
    let said = |it: &Snapshot, words: &str| it.shapes.iter().any(|it| it.kind.text() == Some(words));
    s.until("all of it is in the file", |_| {
        lies(&file).is_some_and(|it| said(&it, "Later") && said(&it, "Card") && said(&it, "Done") && !said(&it, "Ship"))
    });
}

/// It does not have to guess, and does not propose the same again: with the next words it hears whether its change was taken
/// or left, once, and the person sees that before.
#[test]
fn an_agent_hears_what_became_of_its_change() {
    let (mut s, work) = begun();
    framed(&mut s);
    holds(&mut s, &work.join("Drawing.canvas.stx"), 5);
    let (thing, both) = (here(&s), (with_words(&s, "Pay"), with_words(&s, "Ship")));
    s.press(".canvas-ask");
    s.run(300.0);
    let chips = |s: &Screen| s.each(".taken [id^=\"became-\"]");
    let ends = |s: &mut Screen| s.until("it is done", |s| s.window.nova.desk.running().is_empty());
    proposes(&mut s, both);
    assert!(chips(&s).is_empty(), "nothing became of it yet");
    s.press(&format!("#leave-{thing}"));
    s.run(100.0);
    assert_eq!(chips(&s), ["Change discarded"]);
    let (says, undoes) = s.window.nova.way().expect("it can be had again");
    assert_eq!(says, nova_desk::words::UNDO);
    undoes(&mut s.window.nova);
    s.until("it is there again", |s| s.all(".canvas-decides").len() == 1);
    assert!(chips(&s).is_empty(), "it was not left after all");
    s.press(&format!("#leave-{thing}"));
    s.run(100.0);
    s.say("say Good.");
    let left = "Your change for the drawing \"Checkout\" was left";
    s.until("it hears that", |s| s.log().contains(left));
    ends(&mut s);
    assert!(chips(&s).is_empty(), "it has been told");
    s.say("say Fine.");
    s.until("it said so", |s| s.says(".answer").contains("Fine."));
    ends(&mut s);
    assert_eq!(s.log().matches(left).count(), 1, "{}", s.log());

    proposes(&mut s, both);
    s.press(&format!("#take-{thing}"));
    s.until("it was taken", |s| chips(s) == ["Change applied"]);
    s.press(".taken [id^=\"became-\"]");
    assert!(chips(&s).is_empty());
    s.say("say Well.");
    s.until("it said so", |s| s.says(".answer").contains("Well."));
    assert!(!s.log().contains("was taken"), "what the person takes away is not sent: {}", s.log());
}

/// Pictures of a change that is proposed, in both grounds.
#[test]
fn how_a_proposed_change_looks() {
    for (ground, name) in [("night", "night"), ("ultra", "ultra")] {
        let (mut s, work) = begun();
        s.window.nova.act(|d| d.set("frame", ground));
        framed(&mut s);
        holds(&mut s, &work.join("Drawing.canvas.stx"), 5);
        let both = (with_words(&s, "Pay"), with_words(&s, "Ship"));
        s.press(".canvas-ask");
        s.run(300.0);
        proposes(&mut s, both);
        s.shots(&format!("canvas-proposed-{name}"), &[(1440.0, 900.0), (860.0, 660.0)], 900.0);
    }
}

/// The graphics card makes a picture for a file or an agent, together with the next one of the window.
fn painted(s: &mut Screen, what: &str, is: impl Fn(&Screen) -> bool) {
    let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while !is(s) {
        assert!(std::time::Instant::now() < end, "not in time: {what}");
        s.image();
        s.run(50.0);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

/// Everything of it but the system's own window: which name and kind that is asked for, that what is chosen there is a real
/// picture of the right size with something on it, and that a person hears when it is not kept.
#[test]
fn a_drawing_is_saved_as_a_png() {
    let (mut s, work) = begun();
    framed(&mut s);
    let ask = |s: &mut Screen| {
        let export = s.one("[id^=\"canvas-out-\"]");
        s.press_with(export, PointerButton::Primary);
        s.run(100.0);
        s.choose("Save as PNG");
        // Only the kit knows when it has drawn it, so the window of the system comes after that.
        let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
        loop {
            if let Some(it) = s.window.nova.take_saves().pop() {
                return it;
            }
            assert!(std::time::Instant::now() < end, "nobody asks where to");
            s.image();
            s.run(50.0);
        }
    };
    let png = |to: &Path| {
        let bytes = std::fs::read(to).unwrap();
        let it = stencil_image::decode(stencil_image::Format::Png, &bytes, stencil_image::Limits::EMBEDDED).unwrap();
        assert!(it.pixels.iter().filter(|dot| **dot != it.pixels[0]).count() > 500, "something is on it");
        [it.width, it.height].map(f64::from)
    };
    let near = |is: [f64; 2], to: [f64; 2]| is.iter().zip(to).all(|(is, to)| (is - to).abs() <= 4.0);
    let twice = f64::from(export::SCALE);

    // A frame goes out as large as it is and under its name.
    let is = frame(&s);
    view(&s).edit(&mut s.window.ui, |it, _| it.select(&[is.id]));
    s.run(100.0);
    let (dialog, then) = ask(&mut s);
    assert_eq!(dialog.name.as_deref(), Some("Checkout.png"));
    assert_eq!(dialog.filters.first().map(|it| it.extensions.clone()), Some(vec!["png".to_owned()]));
    let one = work.join("one.png");
    then(&mut s.window.nova, vec![one.clone()]);
    s.until("it says so", |s| s.window.nova.note().is_some_and(|it| it.contains("one.png")));
    let size = png(&one);
    assert!(near(size, [is.lies.w * twice, is.lies.h * twice]), "{size:?} of {:?}", is.lies);

    view(&s).edit(&mut s.window.ui, |it, _| it.select(&[]));
    s.run(100.0);
    let whole = view(&s).editor().doc().content().unwrap();
    let (_, then) = ask(&mut s);
    let all = work.join("all.png");
    then(&mut s.window.nova, vec![all.clone()]);
    s.until("it says so", |s| s.window.nova.note().is_some_and(|it| it.contains("all.png")));
    let size = png(&all);
    assert!(
        size[0] >= whole.w * twice && size[1] >= whole.h * twice && size[0] > png(&one)[0],
        "{size:?} of {whole:?}"
    );

    // Closed without a choice nothing happens, and what the disk does not take is said.
    let before = std::fs::read_dir(&work).unwrap().count();
    let (_, then) = ask(&mut s);
    then(&mut s.window.nova, vec![]);
    s.run(300.0);
    assert_eq!(std::fs::read_dir(&work).unwrap().count(), before);
    let (_, then) = ask(&mut s);
    then(&mut s.window.nova, vec![work.join("nowhere").join("it.png")]);
    s.until("it says why", |s| s.window.nova.note().is_some_and(|it| it.contains("Couldn't save there:")));
}

/// Whoever comes from Windows presses Ctrl+Y and whoever comes from a Mac or from Figma Ctrl+Shift+Z. On a Mac there is only
/// the second.
#[test]
fn a_step_is_done_again_with_each_of_its_keys() {
    let (mut s, _) = begun();
    draws(&mut s, "Rectangle", (300.0, 200.0), (500.0, 320.0));
    let shift = Modifiers { shift: true, ..MAIN };
    // With Shift some systems say the large letter.
    let both = [(Key::Char('z'), shift), (Key::Char('Z'), shift), (Key::Char('y'), MAIN)];
    for (key, mods) in both.into_iter().take(if cfg!(target_os = "macos") { 2 } else { 3 }) {
        s.key(Key::Char('z'), MAIN);
        s.run(48.0);
        assert_eq!(count(&s), 0);
        s.key(key, mods);
        s.run(48.0);
        assert_eq!(count(&s), 1, "{key:?}");
    }
}

/// Whoever has no agent yet sees what a drawing could do with one, and both ways lead to getting it, with the drawing still
/// in sight and at hand for the first message.
#[test]
fn without_an_agent_a_drawing_leads_to_the_sign_in() {
    let codex =
        r#"[{"name": "codex", "label": "Codex", "version": "0.179.0", "signed_in": false, "tried": "0.179.0"}]"#;
    for way in [".canvas-asks", ".canvas-ask"] {
        let mut s = Screen::with(|data| {
            std::fs::write(data.join("absent"), "").unwrap();
            std::fs::write(data.join("agents.json"), codex).unwrap();
        });
        s.window.ui.set_viewport(1440.0, 900.0, 1.0);
        s.until("nobody can answer", |s| !s.all(".minute").is_empty());
        s.press("#new-canvas");
        ready(&mut s);
        let thing = here(&s);
        assert!(s.window.nova.desk.nobody(thing), "or the rest proves nothing");
        assert_eq!(s.says(".canvas-hint"), "Draw, or describe what to draw");
        assert_eq!(s.says(".canvas-ask"), "Ask");
        s.press(way);
        s.until("the sign-in beside it", |s| s.says(".minute").contains("Sign in to Codex"));
        assert_eq!(s.all(".canvas .cv").len(), 1, "{way}: the drawing is still in sight");
        let to = super::asks::beside(&s.window.nova, thing).expect("its box is beside it");
        assert_eq!(s.window.nova.desk.paper(to).files.len(), 1, "{way}: it goes with the first message");
    }
}

/// What an agent proposed waits for the person, also when the window goes in between, and so does what became of it.
#[test]
fn a_proposed_change_is_still_there_in_the_next_window() {
    let (mut s, work) = begun();
    framed(&mut s);
    let file = work.join("Drawing.canvas.stx");
    holds(&mut s, &file, 5);
    let (thing, both) = (here(&s), (with_words(&s, "Pay"), with_words(&s, "Ship")));
    s.press(".canvas-ask");
    s.run(300.0);
    proposes(&mut s, both);
    let mut s = s.again();
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.until("the sketch is there again", |s| s.all(".canvas-decides").len() == 1);
    assert!(sketched(&s).contains(&"Card".into()), "{:?}", sketched(&s));
    s.press(&format!("#take-{thing}"));
    let said = |it: &Snapshot, words: &str| it.shapes.iter().any(|it| it.kind.text() == Some(words));
    s.until("it is drawn", |_| lies(&file).is_some_and(|it| said(&it, "Card") && !said(&it, "Ship")));
    let chips = |s: &Screen| s.each(".taken [id^=\"became-\"]");
    s.until("it was taken", |s| chips(s).len() == 1);
    let mut s = s.again();
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.until("the agent still has to hear it", |s| chips(s) == ["Change applied"]);
    assert!(s.all(".canvas-decides").is_empty(), "and nothing is asked twice");
}

/// Who takes a change and then takes the step back did not take it. Done again, it is taken.
#[test]
fn a_change_that_is_taken_back_does_not_count_as_taken() {
    let (mut s, work) = begun();
    framed(&mut s);
    holds(&mut s, &work.join("Drawing.canvas.stx"), 5);
    let (thing, both) = (here(&s), (with_words(&s, "Pay"), with_words(&s, "Ship")));
    s.press(".canvas-ask");
    s.run(300.0);
    let was = view_of(&s, thing).editor().doc().snapshot().shapes;
    proposes(&mut s, both);
    s.press(&format!("#take-{thing}"));
    let chip = |s: &Screen| s.each(".taken [id^=\"became-\"]").join(", ");
    s.until("it was taken", |s| chip(s) == "Change applied");
    s.run(200.0);
    let step = |s: &mut Screen, name: &str| s.press(&format!(".canvas-steps [aria-label=\"{name}\"]"));
    step(&mut s, "Undo");
    s.until("it is undone", |s| chip(s) == "Change undone");
    assert_eq!(view_of(&s, thing).editor().doc().snapshot().shapes, was);
    step(&mut s, "Redo");
    s.until("it is taken again", |s| chip(s) == "Change applied");
    // Something of their own on top, and only that taken back: the change still stands.
    let card = view_of(&s, thing).editor().doc().snapshot().shapes;
    let card = card.iter().find(|it| it.kind.text() == Some("Card")).unwrap().id;
    view_of(&s, thing).edit(&mut s.window.ui, |it, _| it.select(&[card]));
    view_of(&s, thing).focus(&mut s.window.ui);
    s.key(Key::Delete, NONE);
    s.run(100.0);
    assert_eq!(chip(&s), "Change applied");
    step(&mut s, "Undo");
    s.run(100.0);
    assert_eq!(chip(&s), "Change applied");
    step(&mut s, "Undo");
    s.until("it is undone", |s| chip(s) == "Change undone");
    let to = super::asks::beside(&s.window.nova, thing).unwrap();
    s.window.nova.act_then_type(|d| d.go(View::Thing(to)));
    s.run(100.0);
    s.say("say Good.");
    s.until("it hears that", |s| s.log().contains("was taken and then undone"));
    assert!(!s.log().contains("\"Checkout\" was taken."), "{}", s.log());
}

/// It had heard that its change was taken. The person undid it later, and it drew on as if all of that were there.
#[test]
fn an_agent_hears_once_that_a_change_it_knows_as_taken_was_undone() {
    let (mut s, work) = begun();
    framed(&mut s);
    holds(&mut s, &work.join("Drawing.canvas.stx"), 5);
    let (thing, both) = (here(&s), (with_words(&s, "Pay"), with_words(&s, "Ship")));
    s.press(".canvas-ask");
    s.run(300.0);
    let talk = super::asks::beside(&s.window.nova, thing).unwrap();
    proposes(&mut s, both);
    s.press(&format!("#take-{thing}"));
    let chip = |s: &Screen| s.each(".taken [id^=\"became-\"]").join(", ");
    s.until("it was taken", |s| chip(s) == "Change applied");
    let says = |s: &mut Screen, words: &str| {
        s.window.nova.act_then_type(|d| d.go(View::Thing(talk)));
        s.run(100.0);
        s.say(&format!("say {words}"));
        s.until("the answer", |s| s.says(".answer").contains(words) && s.window.nova.desk.running().is_empty());
    };
    says(&mut s, "One.");
    assert!(s.log().contains("\"Checkout\" was taken.") && chip(&s).is_empty(), "{}", s.log());
    let step = |s: &mut Screen, name: &str| s.press(&format!(".canvas-steps [aria-label=\"{name}\"]"));
    // Undone and done again before the next message: it knows that already.
    step(&mut s, "Undo");
    s.until("it is undone", |s| chip(s) == "Change undone");
    step(&mut s, "Redo");
    s.until("there is nothing new", |s| chip(s).is_empty());
    step(&mut s, "Undo");
    s.until("it is undone", |s| chip(s) == "Change undone");
    says(&mut s, "Two.");
    let told = |s: &Screen| s.log().matches("was taken and then undone").count();
    assert!(told(&s) == 1 && chip(&s).is_empty(), "{}", s.log());
    says(&mut s, "Three.");
    assert_eq!(told(&s), 1, "once");
}

/// It drew by itself, the person took that back, and it drew arrows to boxes that were gone.
#[test]
fn an_agent_hears_once_that_the_person_undid_what_it_drew_by_itself() {
    let (mut s, work) = begun();
    let file = work.join("Drawing.canvas.stx");
    framed(&mut s);
    holds(&mut s, &file, 5);
    let thing = here(&s);
    s.press(".canvas-ask");
    s.run(300.0);
    let talk = super::asks::beside(&s.window.nova, thing).unwrap();
    let says = |s: &mut Screen, words: &str| {
        s.window.nova.act_then_type(|d| d.go(View::Thing(talk)));
        s.run(100.0);
        s.say(&format!("say {words}"));
        s.until("the answer", |s| s.says(".answer").contains(words) && s.window.nova.desk.running().is_empty());
    };
    let adds = |s: &mut Screen, words: &str, count: usize| {
        let program = serde_json::json!({"do": [{"add": "box", "in": "Checkout", "words": words}]}).to_string();
        s.say(&format!("tool run {}", serde_json::json!({"page": "Drawing", "program": program})));
        s.until("it is drawn", |s| view_of(s, thing).editor().doc().snapshot().shapes.len() == count);
        s.until("it is done", |s| s.window.nova.desk.running().is_empty());
        s.run(100.0);
    };
    adds(&mut s, "Supplier", 6);
    adds(&mut s, "Review", 7);
    let chip = |s: &Screen| s.each(".taken [id^=\"became-\"]").join(", ");
    let step = |s: &mut Screen, name: &str| {
        s.press(&format!(".canvas-steps [aria-label=\"{name}\"]"));
        s.run(100.0);
    };
    let told = |s: &Screen, words: &str| s.log().matches(words).count();
    let called = |s: &Screen, words: &str| {
        let all = view_of(s, thing).editor().doc().snapshot().shapes;
        all.iter().find(|it| it.kind.text() == Some(words)).expect("it is there").id
    };
    assert!(chip(&s).is_empty(), "nothing was undone: {}", chip(&s));
    // Done again before the next message, it is as the agent knows it.
    step(&mut s, "Undo");
    s.until("it is undone", |s| chip(s) == "Steps undone");
    step(&mut s, "Redo");
    s.until("there is nothing new", |s| chip(s).is_empty());
    step(&mut s, "Undo");
    step(&mut s, "Undo");
    s.until("both are undone", |s| chip(s) == "Steps undone");
    says(&mut s, "One.");
    assert_eq!(told(&s, "you added Supplier; added Review."), 1, "{}", s.log());
    assert!(chip(&s).is_empty(), "{}", chip(&s));
    says(&mut s, "Two.");
    assert_eq!(told(&s, "The person undid"), 1, "once");
    // One of them comes back after that.
    step(&mut s, "Redo");
    s.until("it is back", |s| chip(s) == "Steps back");
    says(&mut s, "Three.");
    assert_eq!(told(&s, "The person brought back"), 1, "{}", s.log());

    // What its own next step removes, nobody undid.
    let own = called(&s, "Supplier").to_string();
    let program = serde_json::json!({"do": [{"remove": own}]}).to_string();
    s.say(&format!("tool run {}", serde_json::json!({"page": "Drawing", "program": program})));
    s.until("it is gone", |s| view_of(s, thing).editor().doc().snapshot().shapes.len() == 5);
    s.until("it is done", |s| s.window.nova.desk.running().is_empty());
    s.run(300.0);
    assert!(chip(&s).is_empty(), "{}", chip(&s));
    adds(&mut s, "Packer", 6);
    holds(&mut s, &file, 6);

    // After another start nobody knows who drew it, and nothing is said.
    let mut s = s.again();
    ready(&mut s);
    let gone = called(&s, "Packer");
    view_of(&s, thing).edit(&mut s.window.ui, |it, _| it.select(&[gone]));
    view_of(&s, thing).run(&mut s.window.ui, Command::Delete);
    s.run(300.0);
    assert!(chip(&s).is_empty(), "{}", chip(&s));
}

/// Sixty boxes with words, ten in a row.
fn board() -> serde_json::Value {
    (0..60)
        .map(
            |it| serde_json::json!({"add": "box", "at": [it % 10 * 300, it / 10 * 200], "words": format!("Part {it}")}),
        )
        .collect()
}

/// A board on a drawing that is not there yet, and a picture of it.
fn draws_board(s: &mut Screen, page: &str) {
    s.press("#new-tab");
    s.run(48.0);
    let program = serde_json::json!({"do": board(), "look": true}).to_string();
    s.say(&format!("tool run {}", serde_json::json!({"page": page, "program": program})));
}

/// A person gives it work and goes to another program. Its steps lay there until somebody looked, and the agent heard after a
/// minute that nobody had answered.
#[test]
fn an_agent_draws_a_whole_board_while_nobody_sees_the_window() {
    let (mut s, work) = begun();
    let file = work.join("Launch.canvas.stx");
    draws_board(&mut s, "Launch.canvas.stx");
    s.window.rate.covered = Some(|_| true);
    holds(&mut s, &file, 60);
    s.until("it hears of it", |s| s.window.nova.desk.running().is_empty());
    assert!(s.window.nova.undrawn, "somebody saw it");
    s.window.rate.covered = Some(|_| false);
    // Its steps stand in the message too, so they say nothing of the answer.
    s.until("its answer", |s| s.text().contains("nobody sees the window now"));
    assert!(!s.text().contains("in time"), "{}", s.text());
    // It is there once, also in the pane that comes now.
    s.run(1_000.0);
    let its = |it: &&nova_model::Thing| it.kind.file().is_some_and(|it| it.ends_with("Launch.canvas.stx"));
    let thing = s.window.nova.desk.things().find(its).unwrap().id;
    s.until("one sees it", |s| view_of(s, thing).editor().doc().snapshot().shapes.len() == 60);
    s.run(1_000.0);
    assert_eq!(lies(&file).unwrap().shapes.len(), 60);
}

/// The same on the drawing that was in front when the window was covered. What the agent reads then has its steps in it.
#[test]
fn what_an_agent_draws_in_a_covered_pane_is_in_its_file_at_once() {
    let (mut s, work) = begun();
    let (thing, file) = (here(&s), work.join("Drawing.canvas.stx"));
    draws(&mut s, "Rectangle", (200.0, 200.0), (380.0, 300.0));
    holds(&mut s, &file, 1);
    s.press(".canvas-ask");
    s.run(300.0);
    s.say(&steps("Drawing", serde_json::json!([{"add": "box", "at": [0, 600], "words": "Later"}])));
    s.window.rate.covered = Some(|_| true);
    holds(&mut s, &file, 2);
    s.until("it is done", |s| s.window.nova.desk.running().is_empty());
    s.window.rate.covered = Some(|_| false);
    s.run(1_000.0);
    let seen = view_of(&s, thing).editor().doc().snapshot().shapes.len();
    assert_eq!((seen, lies(&file).unwrap().shapes.len()), (2, 2));
}

/// The small window over other programs is a window of Nova too, and it is nearly always out of sight.
#[test]
fn the_window_that_shows_the_session_draws_and_not_the_small_one() {
    let (mut s, work) = begun();
    let mut small = s.small();
    small.until("Nova is there", |s| s.window.nova.desk.nova().is_some());
    let file = work.join("Launch.canvas.stx");
    s.press("#new-tab");
    s.run(48.0);
    s.say(&steps("Launch.canvas.stx", board()));
    // The small one gets no picture and is not even woken.
    holds(&mut s, &file, 60);
    s.until("it is done", |s| s.window.nova.desk.running().is_empty());
    assert!(!s.text().contains("in time"), "{}", s.text());
}

/// With another tab in front it is drawn all the same.
#[test]
fn an_agent_draws_on_one_behind_another_tab() {
    let (mut s, work) = begun();
    let file = work.join("Launch.canvas.stx");
    draws_board(&mut s, "Launch.canvas.stx");
    s.press("#new-tab");
    holds(&mut s, &file, 60);
    painted(&mut s, "it is done", |s| s.window.nova.desk.running().is_empty());
}

/// Its answer came too late, so the agent sends the same again: the window knows them.
#[test]
fn steps_that_come_again_are_not_drawn_twice() {
    use nova_model::{PageAsk, PageWant};
    let (mut s, _) = begun();
    let thing = here(&s);
    let ask = |s: &mut Screen, again: Option<uuid::Uuid>| {
        let id = uuid::Uuid::now_v7();
        let mut program = serde_json::json!({"do": [{"add": "box", "at": [0, 0], "words": "Pay"}]});
        if let Some(it) = again {
            program["again"] = it.to_string().into();
        }
        let want = PageWant::Run { program: program.to_string(), folder: String::new() };
        let it = PageAsk {
            id,
            page: thing,
            by: ThingId::new(),
            limit: 1_000,
            want,
            given: vec![],
            person: true,
            alone: None,
            signs_in: None,
        };
        super::agent::asked(&mut s.window.nova, it);
        id
    };
    let first = ask(&mut s, None);
    s.run(100.0);
    let second = ask(&mut s, Some(first));
    s.run(100.0);
    ask(&mut s, Some(second));
    s.run(100.0);
    assert_eq!(count(&s), 1);
    // One that was never begun is done now, and one that the agent gave up is not.
    ask(&mut s, Some(uuid::Uuid::now_v7()));
    let gone = ask(&mut s, None);
    super::agent::cut(&s.window.nova, gone);
    s.run(100.0);
    assert_eq!(count(&s), 2);
}

/// On a wide board the words are tiny when all of it is in sight. The agent sees them large in its picture, so it is told.
#[test]
fn an_agent_hears_that_its_words_are_too_small_to_read() {
    let (mut s, _) = begun();
    let thing = here(&s);
    let shapes = move |s: &Screen| view_of(s, thing).editor().doc().snapshot();
    s.press(".canvas-ask");
    s.run(300.0);
    let wide = |letters: u32| -> serde_json::Value {
        let one = |it: u32| serde_json::json!({"add": "box", "at": [it * 700, 0], "size": [600, 300], "words": "Pay", "letters": letters});
        (0..6).map(one).collect()
    };
    s.say(&steps("Drawing", serde_json::json!([{"add": "box", "at": [0, 0], "words": "Pay"}])));
    s.until("it is done", |s| s.window.nova.desk.running().is_empty() && shapes(s).shapes.len() == 1);
    assert!(!s.text().contains("Too small to read"), "{}", s.text());
    s.say(&steps("Drawing", wide(18)));
    s.until("it hears so", |s| s.text().contains("Too small to read"));
    s.until("it is done", |s| s.window.nova.desk.running().is_empty());
    let ids: Vec<_> = Doc::new(shapes(&s)).paint_order().iter().map(ToString::to_string).collect();
    let small = |s: &Screen| {
        let (all, room) = (Doc::new(shapes(s)), view_of(s, thing).editor().view());
        let own = all.paint_order().iter().copied().collect();
        super::reads::says(Some(room), &all, &super::reads::New::all(&own), &own).contains("Too small to read")
    };
    assert!(small(&s));
    s.say(&steps("Drawing", serde_json::json!([{"change": ids, "letters": 90}])));
    s.until("they can be read", |s| !small(s));
    s.until("it is done", |s| s.window.nova.desk.running().is_empty());
}

/// A film: 60 pictures a second, and where the pointer is in each, for no picture has one.
struct Film {
    folder: PathBuf,
    count: usize,
    at: (f32, f32),
    down: bool,
    said: String,
    /// To write a picture takes longer than to paint it.
    writes: Vec<std::thread::JoinHandle<()>>,
}

impl Film {
    fn runs(&mut self, s: &mut Screen, ms: f64) {
        let end = s.now + ms;
        while s.now < end {
            s.pictures.invalidate();
            s.frame_at(s.now + 1000.0 / 60.0);
            let (image, file) = (s.image(), self.folder.join(format!("{:05}.png", self.count)));
            if self.writes.len() == 6 {
                self.writes.remove(0).join().unwrap();
            }
            self.writes.push(std::thread::spawn(move || {
                stencil_image::write_png(&file, image.width, image.height, &image.pixels).unwrap();
            }));
            self.said += &format!("{} {} {}\n", self.at.0, self.at.1, u8::from(self.down));
            self.count += 1;
        }
        std::fs::write(self.folder.join("pointer.txt"), &self.said).unwrap();
    }

    /// As a hand goes: slow, fast and slow again.
    fn goes(&mut self, s: &mut Screen, to: (f32, f32), ms: f64) {
        let (from, start) = (self.at, s.now);
        while s.now < start + ms {
            let part = (((s.now - start) / ms) as f32 + 1.0 / 30.0).min(1.0);
            let part = part * part * (3.0 - 2.0 * part);
            self.at = (from.0 + (to.0 - from.0) * part, from.1 + (to.1 - from.1) * part);
            let (x, y) = self.at;
            s.does(InputEvent::PointerMove { x, y, pointer: Default::default(), mods: NONE });
            self.runs(s, 1.0);
        }
        self.at = to;
    }

    fn holds(&mut self, s: &mut Screen, down: bool) {
        let ((x, y), pointer, mods, button) = (self.at, Default::default(), NONE, PointerButton::Primary);
        self.down = down;
        s.does(if down {
            InputEvent::PointerDown { x, y, button, clicks: 1, pointer, mods }
        } else {
            InputEvent::PointerUp { x, y, button, pointer, mods }
        });
    }

    fn presses(&mut self, s: &mut Screen, to: (f32, f32)) {
        self.goes(s, to, 420.0);
        self.holds(s, true);
        self.runs(s, 70.0);
        self.holds(s, false);
        self.runs(s, 180.0);
    }

    fn press(&mut self, s: &mut Screen, what: &str) {
        let node = s.one(what);
        let to = s.middle(node);
        self.presses(s, to);
    }

    fn pulls(&mut self, s: &mut Screen, from: (f32, f32), to: (f32, f32)) {
        let (from, to) = (at(s, from.0, from.1), at(s, to.0, to.1));
        self.goes(s, from, 330.0);
        self.holds(s, true);
        self.goes(s, to, 480.0);
        self.holds(s, false);
        self.runs(s, 120.0);
    }

    fn types(&mut self, s: &mut Screen, words: &str) {
        for (n, letter) in words.chars().enumerate() {
            s.does(InputEvent::Text(letter.to_string()));
            self.runs(s, 45.0 + 25.0 * (n * 7 % 3) as f64);
        }
        self.runs(s, 200.0);
    }

    /// One box with words in it, by its key.
    fn box_of(&mut self, s: &mut Screen, words: &str, from: (f32, f32), to: (f32, f32)) {
        s.key(Key::Char('r'), NONE);
        self.pulls(s, from, to);
        s.key(Key::Enter, NONE);
        self.types(s, words);
        s.key(Key::Escape, NONE);
        self.runs(s, 100.0);
    }

    fn frame_of(&mut self, s: &mut Screen, name: &str, from: (f32, f32), to: (f32, f32)) {
        self.press(s, ".canvas-bar [aria-label=\"Frame\"]");
        self.pulls(s, from, to);
        s.key(Key::Enter, NONE);
        self.runs(s, 150.0);
        s.does(InputEvent::Command(stencil_ui::EditCommand::SelectAll));
        self.types(s, name);
        s.key(Key::Escape, NONE);
        self.runs(s, 150.0);
        s.key(Key::Escape, NONE);
        self.runs(s, 100.0);
    }
}

/// `NOVA_PICTURES=<folder>`: somebody draws the pages of a small shop for flowers, and an agent beside them works on the one
/// that they point at.
#[test]
#[ignore = "a film to look at"]
fn film_of_a_small_shop() {
    let Some(folder) = std::env::var_os("NOVA_PICTURES").map(PathBuf::from) else { return };
    std::fs::create_dir_all(&folder).unwrap();
    let (mut s, work) = begun();
    let words = "Show what delivery costs, and let people leave a note for the driver.";
    let about = "This is about the frame \"Basket\" in the drawing \"Front page\". Change nothing outside of it.";
    let steps = serde_json::json!({"do": [
        {"add": "box", "size": [270, 60], "words": "Delivery 4.50", "color": "blue", "fill": "thin"},
        {"add": "box", "size": [270, 60], "words": "Note for the driver"},
    ]});
    let program = serde_json::json!({"page": "Drawing.canvas.stx", "program": steps.to_string()});
    let script = format!(
        "say I put both on the basket, under the order.\nhold\ncall run {program}\nsay The basket now shows what delivery \
         costs, and people can leave a note for the driver."
    );
    let plays = serde_json::json!({ format!("{words}\n\n{about}"): script });
    std::fs::write(s.folder().join("plays.json"), plays.to_string()).unwrap();
    s.window.ui.set_viewport(1600.0, 1000.0, 1.25);
    // A folder and an agent that only a test has.
    s.window.ui.add_sheet("film", ".file-lies, .now-ready { visibility: hidden; }");
    s.run(600.0);
    let mut film = Film { folder, count: 0, at: (900.0, 620.0), down: false, said: String::new(), writes: vec![] };
    let it = &mut film;
    it.runs(&mut s, 600.0);

    it.frame_of(&mut s, "Front page", (60.0, 100.0), (500.0, 620.0));
    it.box_of(&mut s, "Flowers of the week", (90.0, 135.0), (470.0, 250.0));
    for (n, words) in ["Tulips", "Roses", "Peonies"].into_iter().enumerate() {
        let x = 90.0 + 135.0 * n as f32;
        it.box_of(&mut s, words, (x, 285.0), (x + 110.0, 420.0));
    }
    it.box_of(&mut s, "Workshops on Sundays", (90.0, 460.0), (470.0, 580.0));
    it.frame_of(&mut s, "Basket", (640.0, 100.0), (970.0, 620.0));
    it.box_of(&mut s, "12 peonies", (670.0, 135.0), (940.0, 215.0));
    it.box_of(&mut s, "Friday, 9 to 12", (670.0, 250.0), (940.0, 330.0));
    it.box_of(&mut s, "Order", (670.0, 365.0), (940.0, 430.0));
    // The colours come when one rests.
    it.runs(&mut s, 700.0);
    it.press(&mut s, ".canvas-beside [aria-label=\"Green\"]");
    it.press(&mut s, ".canvas-beside [aria-label=\"Solid fill\"]");
    it.press(&mut s, ".canvas-bar [aria-label=\"Arrow\"]");
    it.pulls(&mut s, (466.0, 350.0), (674.0, 175.0));
    s.key(Key::Char('n'), NONE);
    it.pulls(&mut s, (1040.0, 130.0), (1200.0, 290.0));
    s.key(Key::Enter, NONE);
    it.types(&mut s, "Gift cards come in spring");
    s.key(Key::Escape, NONE);
    it.runs(&mut s, 700.0);

    // They point at the basket, and the agent works on that alone.
    let line = at(&mut s, 640.0, 540.0);
    it.presses(&mut s, line);
    it.runs(&mut s, 500.0);
    it.press(&mut s, ".canvas-ask");
    it.runs(&mut s, 700.0);
    it.types(&mut s, words);
    it.runs(&mut s, 400.0);
    s.for_an_agent();
    s.key(Key::Enter, NONE);
    it.runs(&mut s, 1_800.0);
    std::fs::write(s.folder().join("go"), "").unwrap();
    let thing = s.window.nova.desk.things().find(|it| it.kind.file().is_some()).unwrap().id;
    let has = |s: &Screen, words: &str| {
        let all = view_of(s, thing).editor().doc().snapshot().shapes;
        all.iter().any(|it| it.kind.text() == Some(words))
    };
    let end = Instant::now() + Duration::from_secs(120);
    while !has(&s, "Note for the driver") || !s.window.nova.desk.running().is_empty() {
        assert!(Instant::now() < end, "never: {}", s.text());
        it.runs(&mut s, 50.0);
    }
    it.runs(&mut s, 3_500.0);

    // From one page to the other, and all of it at last.
    it.press(&mut s, "[id^=\"canvas-frames-\"]");
    it.runs(&mut s, 500.0);
    let line =
        s.all(".pop:not(.closing) .mi").into_iter().find(|it| s.window.ui.text_content(*it) == "Front page").unwrap();
    let to = s.middle(line);
    it.presses(&mut s, to);
    it.runs(&mut s, 1_800.0);
    s.key(Key::PageDown, NONE);
    it.runs(&mut s, 1_800.0);
    s.key(Key::Char('1'), Modifiers { shift: true, ..NONE });
    it.runs(&mut s, 2_000.0);
    film.writes.into_iter().for_each(|it| it.join().unwrap());
    assert!(work.join("Drawing.canvas.stx").exists());
}

/// The names under the small arrow, without the tools. It is shut again.
fn sets_there(s: &mut Screen) -> Vec<String> {
    opens_more(s);
    let all = s.all(".pop:not(.closing) .mi:has(.pop-shot)");
    let all = all.into_iter().map(|it| s.window.ui.text_content(it).trim().to_owned()).collect();
    s.key(Key::Escape, NONE);
    s.run(300.0);
    all
}

/// What one lays into the folder stands under the small arrow with a picture, and is gone when one takes it out. It goes in
/// as one step and lies beside what is there.
#[test]
fn a_set_of_shapes_is_a_file_and_one_step() {
    let (mut s, work) = begun();
    let own = nova_model::plugs::sets::own(&s.window.nova.data);
    assert_eq!(sets_there(&mut s), ["Board", "Page", "Phone", "Steps"]);
    let theirs = work.join(nova_model::plugs::sets::THEIRS);
    std::fs::create_dir_all(&theirs).unwrap();
    std::fs::copy(own.join("Page.canvas.stx"), theirs.join("Till @notes.canvas.stx")).unwrap();
    std::fs::write(theirs.join("Broken.canvas.stx"), "none").unwrap();
    std::fs::remove_file(own.join("Page.canvas.stx")).unwrap();
    let there = sets_there(&mut s);
    assert_eq!(there[..4], ["Board", "Phone", "Steps", "Broken"]);
    assert!(there.len() == 5 && there[4].starts_with("Till") && !there[4].contains('@'), "{there:?}");

    let names = |s: &Screen| {
        let it = view(s);
        let it = it.editor();
        frames::in_order(it.doc()).iter().map(|frame| frames::called(it.doc(), frame)).collect::<Vec<_>>()
    };
    takes_other(&mut s, "Phone");
    s.until("it is there", |s| count(s) > 5);
    s.run(600.0);
    let all = count(&s);
    assert_eq!(names(&s), ["Phone"]);
    let sees = |s: &Screen| {
        let it = view(s);
        let it = it.editor();
        super::sees(&it.doc().content().unwrap(), &it.camera(), it.view())
    };
    assert!(sees(&s), "all of it is in sight");
    s.key(Key::Char('z'), MAIN);
    s.run(100.0);
    assert_eq!(count(&s), 0, "one step");
    s.key(AGAIN.0, AGAIN.1);
    s.run(100.0);
    assert_eq!(count(&s), all);

    takes_other(&mut s, "Phone");
    s.until("the second one", |s| count(s) == 2 * all);
    s.run(600.0);
    assert_eq!(names(&s), ["Phone", "Phone 2"], "each can be named");
    let lie: Vec<_> = frames::all(view(&s).editor().doc()).iter().map(|it| it.lies).collect();
    assert!(super::bar::apart(&lie[0], &lie[1]), "nothing lies on what was there: {lie:?}");
    assert_eq!(view(&s).editor().selection().len(), 1, "the frame is chosen, as when one draws it");
}

/// Nobody needs to know the folder: what is chosen becomes a set under its own name, with all that lies on it.
#[test]
fn what_is_chosen_becomes_a_set() {
    let (mut s, _) = begun();
    framed(&mut s);
    let id = frame(&s).id;
    let name = frames::called(view(&s).editor().doc(), &frame(&s));
    let on = frames::on(view(&s).editor().doc(), id).len();
    for (n, file) in [name.clone(), format!("{name} 2")].into_iter().enumerate() {
        view(&s).edit(&mut s.window.ui, |it, _| it.select(&[id]));
        s.run(600.0);
        s.press(".canvas-beside [aria-label=\"More\"]");
        s.run(100.0);
        chooses(&mut s, "Save as shape set");
        let path = nova_model::plugs::sets::own(&s.window.nova.data).join(format!("{file}.canvas.stx"));
        s.until("its file", |_| lies(&path).is_some());
        let set = Doc::new(lies(&path).unwrap());
        let its = frames::all(&set);
        assert_eq!((its.len(), frames::on(&set, its[0].id).len()), (1, on), "{file}");
        assert_eq!(set.children(None).len(), 1 + on, "and nothing that lies beside it");
        s.until("it is said", |s| s.text().contains("Find it under More tools"));
        assert_eq!(sets_there(&mut s).len(), 5 + n);
    }
}

/// An agent uses one by its name, together with its other steps and in one step for the person. It makes one for the project.
#[test]
fn an_agent_uses_a_set_by_its_name_and_makes_one() {
    use serde_json::json;
    let (mut s, work) = begun();
    draws(&mut s, "Rectangle", (300.0, 200.0), (500.0, 320.0));
    let file = work.join("Drawing.canvas.stx");
    holds(&mut s, &file, 1);
    let thing = here(&s);
    let chosen = vec![view(&s).editor().doc().snapshot().shapes[0].id];
    view(&s).edit(&mut s.window.ui, |it, _| it.select(&chosen));
    s.press(".canvas-ask");
    s.run(300.0);
    let does = |s: &mut Screen, all: serde_json::Value| {
        s.say(&steps("Drawing.canvas.stx", all));
        s.until("its turn begins", |s| !s.window.nova.desk.running().is_empty());
        s.until("its turn is over", |s| s.window.nova.desk.running().is_empty());
        s.run(300.0);
    };
    let names = || {
        let all = lies(&file).map(Doc::new).unwrap();
        frames::in_order(&all).iter().map(|it| frames::called(&all, it)).collect::<Vec<_>>()
    };
    does(
        &mut s,
        json!([
            {"add": "set", "set": "phone", "words": "Sign in", "id": "in"},
            {"add": "box", "in": "in", "at": [40, 700], "size": [100, 60], "words": "Below"},
            {"save": "in", "words": "Login"},
        ]),
    );
    s.until("its frame", |_| names() == ["Sign in"]);
    let all = Doc::new(lies(&file).unwrap());
    let is = frames::all(&all)[0];
    let on = frames::on(&all, is.id).len();
    assert!(all.children(None).len() == on + 2 && is.lies.x > 500.0, "beside the box: {:?}", is.lies);
    assert_eq!(view_of(&s, thing).editor().selection(), chosen, "what the person chose stays chosen");
    let set = work.join(nova_model::plugs::sets::THEIRS).join("Login.canvas.stx");
    let set = Doc::new(lies(&set).expect("its set"));
    assert_eq!(frames::on(&set, frames::all(&set)[0].id).len(), on);

    // One of its steps is wrong: nothing of the set stays.
    let was = lies(&file).unwrap().shapes.len();
    does(&mut s, json!([{"add": "set", "set": "Login", "words": "Other"}, {"add": "fax", "at": [0, 0]}]));
    does(&mut s, json!([{"add": "box", "at": [0, 900]}, {"save": "Sign in", "words": "login"}]));
    assert_eq!(lies(&file).unwrap().shapes.len(), was);
    does(&mut s, json!([{"add": "set", "set": "Login", "words": "Other"}]));
    s.until("the one that it made", |_| names() == ["Sign in", "Other"]);

    view_of(&s, thing).run(&mut s.window.ui, Command::Undo);
    view_of(&s, thing).run(&mut s.window.ui, Command::Undo);
    assert_eq!(view_of(&s, thing).editor().doc().snapshot().shapes.len(), 1, "each call is one step");
}

/// A drawing on another computer, whose project lies there under the same path as one here.
pub(super) fn far_drawing(s: &mut Screen, work: &Path) -> ThingId {
    use nova_model::{Down, Host, HostId, Kind, PROTOCOL, Profile, Row, StartId, Thing, Workspace, WorkspaceId, files};
    let mut space = Workspace::new(WorkspaceId::new(), "Shop".into(), Some(work.to_string_lossy().into()), 0);
    let kind =
        Kind::Page { url: files::file_url(&work.join("Far.canvas.stx").to_string_lossy()), profile: Profile::Mine };
    let mut it = Thing::new(ThingId::new(), space.id, kind, "Far".into(), 0);
    (space.rev, it.rev) = (1, 1);
    let (id, rows) = (it.id, vec![Row::Workspace(space), Row::Thing(it)]);
    s.window.nova.act(|d| {
        d.link("other");
        let (name, system, version) = ("Studio".into(), "macos".into(), "1".into());
        let host = Host { id: HostId::new(), name, system, laptop: false, made: None, version };
        d.hear("other", Down::Welcome { protocol: PROTOCOL, host, start: StartId::new(), nova: ThingId::new() });
        d.hear("other", Down::Rows { rev: 1, rows, anew: true });
    });
    let desk = &s.window.nova.desk;
    assert!(
        !desk.is_here(id) && desk.project_at(id).is_some_and(|it| it.folder == work.to_str()),
        "or it proves nothing"
    );
    id
}

/// The path of a project of another computer can be one here too. What lies there belongs to the one here.
#[test]
fn a_drawing_of_another_computer_brings_no_sets_of_a_project_here() {
    let (mut s, work) = begun();
    let theirs = work.join(nova_model::plugs::sets::THEIRS);
    std::fs::create_dir_all(&theirs).unwrap();
    let own = nova_model::plugs::sets::own(&s.window.nova.data);
    assert_eq!(sets_there(&mut s).len(), 4);
    std::fs::copy(own.join("Page.canvas.stx"), theirs.join("Till.canvas.stx")).unwrap();
    let lines = |s: &mut Screen, thing: ThingId| {
        let (gives, gets) = std::sync::mpsc::channel();
        super::sets::looks(&mut s.window.nova, thing, move |_, all| {
            _ = gives.send(all.into_iter().map(|it| it.label).collect::<Vec<_>>());
        });
        let all = std::cell::RefCell::new(None);
        s.until("its sets", |_| {
            let mut all = all.borrow_mut();
            *all = all.take().or_else(|| gets.try_recv().ok());
            all.is_some()
        });
        all.into_inner().unwrap()
    };
    let (near, far) = (here(&s), far_drawing(&mut s, &work));
    let mine = lines(&mut s, near);
    assert!(mine.contains(&"Till".into()) && mine.contains(&"Phone".into()), "{mine:?}");
    let all = lines(&mut s, far);
    assert!(!all.contains(&"Till".into()) && all.contains(&"Phone".into()), "{all:?}");
}

#[test]
fn a_set_is_saved_only_from_a_drawing_on_this_computer() {
    let (mut s, work) = begun();
    let (near, far) = (here(&s), far_drawing(&mut s, &work));
    let nova = &s.window.nova;
    let to = work.join(nova_model::plugs::sets::THEIRS).join("Till.canvas.stx");
    assert_eq!(super::sets::place(nova, near, "Till"), Ok(to));
    let why = super::sets::place(nova, far, "Till").unwrap_err();
    assert_eq!(why, "Only from a drawing on this computer");
}

/// A set of a stranger with a long name, and one that was just put in beside something.
#[test]
fn how_the_sets_look() {
    for (wide, high) in [(1440.0, 900.0), (480.0, 700.0)] {
        let (mut s, work) = begun();
        s.window.ui.set_viewport(wide, high, 1.0);
        s.run(400.0);
        assert_eq!(sets_there(&mut s).len(), 4);
        let theirs = work.join(nova_model::plugs::sets::THEIRS);
        std::fs::create_dir_all(&theirs).unwrap();
        let own = nova_model::plugs::sets::own(&s.window.nova.data);
        let name = "Everything that the till of a small shop needs in spring.canvas.stx";
        std::fs::copy(own.join("Steps.canvas.stx"), theirs.join(name)).unwrap();
        draws(&mut s, "Rectangle", (100.0, 200.0), (260.0, 300.0));
        opens_more(&mut s);
        s.shots("canvas-sets", &[(wide, high)], 400.0);
        let menu = s.all(".pop:not(.closing)")[0];
        s.window.ui.scroll_to(menu, 0.0, 10_000.0, stencil_ui::ScrollBehavior::Auto);
        s.shots("canvas-sets-end", &[(wide, high)], 400.0);
        chooses(&mut s, "Phone");
        s.until("it is there", |s| count(s) > 5);
        s.shots("canvas-set-in", &[(wide, high)], 1_000.0);
    }
}

/// A drawing that the engine has only just made, with a file that has nothing on it, and one box for it from an agent.
pub(super) fn one_that_just_came(s: &Screen, work: &Path) -> (nova_model::Thing, nova_model::PageAsk, PathBuf) {
    use nova_model::{Kind as Page, PageAsk, PageWant, Profile};
    let file = work.join("Just.canvas.stx");
    std::fs::write(&file, export::file(&Doc::new(Snapshot::default()))).unwrap();
    let mut it = s.window.nova.desk.thing(here(s)).unwrap().clone();
    (it.id, it.name) = (ThingId::new(), "Just".into());
    it.kind = Page::Page { url: nova_model::files::file_url(&file.to_string_lossy()), profile: Profile::Mine };
    let program = serde_json::json!([{"add": "box", "at": [0, 0], "words": "Pay"}]);
    let want = PageWant::Run { program: serde_json::json!({"do": program}).to_string(), folder: String::new() };
    let id = uuid::Uuid::now_v7();
    let ask = PageAsk {
        id,
        page: it.id,
        by: ThingId::new(),
        limit: 1_000,
        want,
        given: vec![],
        person: true,
        alone: None,
        signs_in: None,
    };
    (it, ask, file)
}

/// Whether what was asked for was done, once it was answered.
fn answer(s: &Screen, id: uuid::Uuid) -> Option<(bool, String)> {
    s.window.nova.asked.iter().find_map(|it| match it {
        nova_model::Up::Paged { id: of, answer } if *of == id => Some((answer.ok, answer.text.clone())),
        _ => None,
    })
}

/// A computer with much to do hears both at once. The agent was told that this window does not have the page.
#[test]
fn an_agent_draws_on_one_that_comes_in_the_same_breath() {
    use nova_model::{Down, Row};
    let (mut s, work) = begun();
    let (it, ask, file) = one_that_just_came(&s, &work);
    let id = ask.id;
    let rows = Down::Rows { rev: 0, rows: vec![Row::Thing(it)], anew: false };
    s.window.nova.hear(crate::nova::HERE, vec![rows, Down::Page(ask)]);
    s.until("an answer", |s| answer(s, id).is_some());
    let (ok, text) = answer(&s, id).unwrap();
    assert!(ok, "{text}");
    holds(&mut s, &file, 1);
}

/// What is new in the list does not wait for the words of another session, and who asks for it gets it at once. Until 0.0.15
/// all of the list waited until those words had come to the eye.
#[test]
fn an_agent_draws_on_one_that_came_while_words_were_written() {
    use nova_model::{Down, ItemId, Row};
    let (mut s, work) = begun();
    let (it, ask, file) = one_that_just_came(&s, &work);
    let (id, new, near) = (ask.id, it.id, here(&s));
    let mut gone = ask.clone();
    gone.id = uuid::Uuid::now_v7();
    let not = gone.id;
    let rows = vec![Row::Thing(s.window.nova.desk.thing(near).unwrap().clone()), Row::Thing(it)];
    let text = "I draw it beside the other one. ".repeat(20);
    let all = vec![
        Down::Grow { thing: near, item: ItemId::new(), at: 0, text },
        Down::Rows { rev: 0, rows, anew: false },
        Down::Page(gone),
        Down::Page(ask),
    ];
    s.window.nova.hear(crate::nova::HERE, all);
    assert!(s.window.nova.desk.thing(new).is_some(), "it waits for words that are not about it");
    // The agent gave this one up before it was begun.
    s.window.nova.hear(crate::nova::HERE, vec![Down::PageCut { id: not }]);
    s.until("an answer", |s| answer(s, id).is_some());
    let (ok, text) = answer(&s, id).unwrap();
    assert!(ok, "{text}");
    holds(&mut s, &file, 1);
    assert_eq!(answer(&s, not), None);
}

/// Who hears that it is done can count on the file. It was said while the drawing was still on its way there.
#[test]
fn an_agent_hears_that_it_is_done_once_the_file_has_it() {
    let (mut s, work) = begun();
    let (_, mut ask, _) = one_that_just_came(&s, &work);
    ask.page = here(&s);
    let (id, hand) = (ask.id, super::hand_of(&s.window.ui, &view(&s)).unwrap());
    let its = hand.keeps.borrow().as_ref().unwrap().arrives();
    its.holds(true);
    super::agent::asked(&mut s.window.nova, ask);
    s.until("it is drawn", |s| count(s) == 1);
    for _ in 0..20 {
        s.frame();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(answer(&s, id), None, "it is not there yet");
    its.holds(false);
    s.until("an answer", |s| answer(s, id).is_some());
    assert_eq!(lies(&work.join("Drawing.canvas.stx")).unwrap().shapes.len(), 1);
}

/// It heard that all is done, and the file was never there.
#[test]
fn an_agent_hears_that_its_drawing_could_not_be_saved_and_why() {
    let (mut s, work) = begun();
    let (_, mut ask, _) = one_that_just_came(&s, &work);
    ask.page = here(&s);
    let (first, file) = (ask.id, work.join("Drawing.canvas.stx"));
    let thing = ask.page;
    let gone = Gone::folder(&mut s, thing, &work);
    let mut second = ask.clone();
    super::agent::asked(&mut s.window.nova, ask);
    s.until("an answer", |s| answer(s, first).is_some());
    let (ok, text) = answer(&s, first).unwrap();
    assert!(ok && text.contains("\"Pay\""), "it is on the canvas: {text}");
    let says = "It is on the canvas, but could not be saved to its file yet: ";
    let why = text.lines().last().unwrap().strip_prefix(says).unwrap_or_else(|| panic!("{text}"));
    assert!(why.len() > 5 && why.ends_with('.'), "{why}");
    assert_eq!(count(&s), 1);

    // The disk is well again: all of it gets there, and nobody hears of it any more.
    gone.back();
    holds(&mut s, &file, 1);
    second.id = uuid::Uuid::now_v7();
    let id = second.id;
    super::agent::asked(&mut s.window.nova, second);
    s.until("an answer", |s| answer(s, id).is_some());
    assert!(!answer(&s, id).unwrap().1.contains("could not be saved"));
    holds(&mut s, &file, 2);
}

/// Its folder or its file is gone until `back`: something else stands in its place.
struct Gone(PathBuf);

impl Gone {
    /// A file stands there, and nobody can write one in it. To read one there is refused too, but Windows says that there is
    /// none. Its engine takes no project whose folder it does not find, and then what is in it goes too. So it has it before.
    fn folder(s: &mut Screen, thing: ThingId, work: &Path) -> Self {
        s.until("its engine has the project", |s| s.window.nova.desk.thing(thing).is_some_and(|it| it.rev > 0));
        std::fs::rename(work, work.with_extension("away")).unwrap();
        std::fs::write(work, "").unwrap();
        Self(work.into())
    }

    /// A folder stands there. Every system refuses to read it and to write it.
    fn file(file: &Path) -> Self {
        std::fs::rename(file, file.with_extension("away")).unwrap();
        std::fs::create_dir(file).unwrap();
        Self(file.into())
    }

    fn back(self) {
        if self.0.is_dir() { std::fs::remove_dir(&self.0) } else { std::fs::remove_file(&self.0) }.unwrap();
        std::fs::rename(self.0.with_extension("away"), &self.0).unwrap();
    }
}

/// As much time passes in there as here.
fn lives(s: &mut Screen, ms: u64) {
    let since = Instant::now();
    while since.elapsed() < Duration::from_millis(ms) {
        s.frame();
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// The sheet went for a notice as soon as somebody looked at the file, and with it every stroke that was in no file.
#[test]
fn a_drawing_stays_when_its_file_cannot_be_read_any_more() {
    // For Windows a file is not there at all when its folder is a file, and one that is not there is nothing to be told.
    for folder in [false, true].into_iter().filter(|it| !it || cfg!(unix)) {
        let (mut s, work) = begun();
        let (thing, file) = (here(&s), work.join("Drawing.canvas.stx"));
        draws(&mut s, "Rectangle", (300.0, 200.0), (500.0, 320.0));
        holds(&mut s, &file, 1);
        // Nova looks at the file twice before it reads it, and only one that it has seen can be gone.
        lives(&mut s, 1_500);
        // Else the disk may refuse the last of it first, and that is said before this.
        let way = s.window.nova.see::<super::Way>().clone();
        s.until("it is there for good", |_| way.fast().1 == 0);
        let gone = if folder { Gone::folder(&mut s, thing, &work) } else { Gone::file(&file) };
        let stands = |s: &Screen| by_name(&s.window.ui, thing).is_some();
        // Nova tries at once to keep it, and why that fails can take the place of the first word before the next picture.
        let said = |s: &Screen, words: &str| s.window.nova.notes.iter().position(|it| it.ends_with(words));
        let stays = |s: &Screen| said(s, "The drawing stays here, and Nova keeps trying.");
        s.until("it was looked at", |s| !stands(s) || stays(s).is_some());
        assert!(stands(&s), "the sheet is gone: {}", s.text());
        let why = if folder { "a file has the same name as its folder" } else { "a folder has the same name" };
        let why = format!(": {why}. Nova keeps trying.");
        s.until("it is said why", |s| s.window.nova.note().is_some_and(|it| it.ends_with(&why)));
        assert!(stays(&s) < said(&s, &why), "{:?}", s.window.nova.notes);

        draws(&mut s, "Rectangle", (600.0, 200.0), (800.0, 320.0));
        // It is looked at again and again meanwhile.
        lives(&mut s, 1_500);
        assert!(stands(&s) && count(&s) == 2);
        gone.back();
        holds(&mut s, &file, 2);
        s.run(500.0);
        assert_eq!(count(&s), 2);
        // Every step back is still there too.
        s.key(Key::Char('z'), MAIN);
        holds(&mut s, &file, 1);
    }
}

/// An agent drew one box on the drawing in front, and heard that it is not in its file.
fn refused(s: &mut Screen, work: &Path, behind: bool) -> (ThingId, Gone) {
    let (_, mut ask, _) = one_that_just_came(s, work);
    let thing = here(s);
    ask.page = thing;
    let id = ask.id;
    if behind {
        s.press("#new-tab");
        s.run(100.0);
        assert!(s.window.nova.see::<super::Away>().0.borrow().contains_key(&thing), "or it proves nothing");
    }
    let gone = Gone::folder(s, thing, work);
    super::agent::asked(&mut s.window.nova, ask);
    s.until("an answer", |s| answer(s, id).is_some());
    assert!(answer(s, id).unwrap().1.contains("could not be saved"));
    (thing, gone)
}

/// "Nova goes on trying" was true only for a drawing that one sees.
#[test]
fn what_the_disk_refused_behind_a_tab_gets_there_by_itself() {
    let (mut s, work) = begun();
    let (_, gone) = refused(&mut s, &work, true);
    gone.back();
    holds(&mut s, &work.join("Drawing.canvas.stx"), 1);
    // It lies there a moment before that is counted.
    s.window.nova.see::<super::Way>().arrives();
    s.run(100.0);
    let tried = s.window.nova.see::<super::Way>().tried();
    std::thread::sleep(Duration::from_millis(1_500));
    s.run(100.0);
    assert_eq!(s.window.nova.see::<super::Way>().tried(), tried, "it is there, and nothing goes on");
}

/// Each time it waits twice as long. It tried more than twice a second, for hours.
#[test]
fn what_the_disk_refuses_is_tried_less_and_less() {
    for behind in [false, true] {
        let (mut s, work) = begun();
        let (_, gone) = refused(&mut s, &work, behind);
        let tried = |s: &Screen| s.window.nova.see::<super::Way>().tried();
        let was = tried(&s);
        lives(&mut s, 4_000);
        // After 0.4, 1.2 and 2.8 seconds, and then after 6.
        let more = tried(&s) - was;
        assert!((1..=3).contains(&more), "{more} times, behind {behind}");
        gone.back();
        holds(&mut s, &work.join("Drawing.canvas.stx"), 1);
    }
}

/// Whoever closes it before its next time comes has it all the same.
#[test]
fn what_the_disk_refused_is_tried_once_more_when_it_closes() {
    for behind in [false, true] {
        let (mut s, work) = begun();
        let (thing, gone) = refused(&mut s, &work, behind);
        let file = work.join("Drawing.canvas.stx");
        // The next time is far away by then.
        lives(&mut s, 3_200);
        gone.back();
        assert!(lies(&file).is_none(), "or it proves nothing");
        s.window.nova.act(|d| d.settle(thing, true));
        let end = Instant::now() + Duration::from_millis(1_000);
        while lies(&file).is_none() && Instant::now() < end {
            s.frame();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(lies(&file).map(|it| it.shapes.len()), Some(1), "behind {behind}");
    }
}

/// Nova's own folder takes no drawing either.
fn nothing_aside(s: &Screen) {
    let folder = s.folder().join("unsaved");
    if folder.exists() {
        std::fs::remove_dir_all(&folder).unwrap();
    }
    std::fs::write(&folder, "").unwrap();
}

/// It went with the window, and nobody was told. The person hears it before, and what they mend then is worth it.
#[test]
fn nova_does_not_close_over_a_drawing_that_the_disk_refuses_without_a_word() {
    for (behind, closed) in [(false, false), (true, false), (false, true)] {
        let (mut s, work) = begun();
        let (thing, gone) = refused(&mut s, &work, behind);
        if closed {
            s.window.nova.act(|d| d.settle(thing, true));
            lives(&mut s, 200);
        }
        nothing_aside(&s);
        let told = Rc::new(RefCell::new(vec![]));
        let (hears, mut gone) = (told.clone(), Some(gone));
        s.window.nova.told = Some(Box::new(move |words| {
            hears.borrow_mut().push(words.to_owned());
            gone.take().expect("it is asked once").back();
        }));
        // Its folder goes with it.
        let _next = s.again();
        let told = told.borrow();
        assert_eq!(told.len(), 1, "behind {behind}, closed {closed}");
        assert!(
            told[0].starts_with("Couldn't save the drawing “Drawing”: a file has the same name as its folder"),
            "{}",
            told[0]
        );
        assert!(!told[0].contains("what you typed"), "{}", told[0]);
        assert_eq!(lies(&work.join("Drawing.canvas.stx")).map(|it| it.shapes.len()), Some(1), "behind {behind}");
    }
}

#[cfg(unix)]
#[test]
fn words_and_a_drawing_that_the_disk_refuses_are_one_question() {
    use std::os::unix::fs::PermissionsExt;
    let (mut s, work) = begun();
    let folder = s.folder().join("window");
    let may = move |mode| std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(mode)).unwrap();
    let (_, gone) = refused(&mut s, &work, true);
    s.press(".field");
    may(0o500);
    s.types("half a sentence");
    nothing_aside(&s);
    let told = Rc::new(RefCell::new(vec![]));
    let (hears, mut gone) = (told.clone(), Some(gone));
    s.window.nova.told = Some(Box::new(move |words| {
        hears.borrow_mut().push(words.to_owned());
        may(0o700);
        gone.take().expect("it is asked once").back();
    }));
    let s = s.again();
    let told = told.borrow();
    assert_eq!(told.len(), 1);
    assert!(told[0].starts_with(nova_desk::words::DISK_LEAVES) && told[0].contains("“Drawing”"), "{}", told[0]);
    assert_eq!(lies(&work.join("Drawing.canvas.stx")).map(|it| it.shapes.len()), Some(1));
    let desk = &s.window.nova.desk;
    assert_eq!(desk.paper(desk.front().thing().unwrap()).text, "half a sentence");
}

/// Whoever closes a drawing does not give up what is on it.
#[test]
fn a_closed_drawing_that_the_disk_refused_gets_there_by_itself() {
    for behind in [false, true] {
        let (mut s, work) = begun();
        let (thing, gone) = refused(&mut s, &work, behind);
        s.window.nova.act(|d| d.settle(thing, true));
        lives(&mut s, 300);
        let kept = |s: &Screen| s.window.nova.see::<super::Away>().0.borrow().contains_key(&thing);
        assert!(lies(&work.join("Drawing.canvas.stx")).is_none() && kept(&s), "behind {behind}");
        gone.back();
        holds(&mut s, &work.join("Drawing.canvas.stx"), 1);
        s.until("nobody needs it any more", |s| !kept(s));
    }
}

/// One question less: it lies in Nova's own folder, and each start goes on from there. What others wrote meanwhile stays.
#[test]
fn what_the_disk_refused_is_there_at_the_next_start_and_goes_on() {
    let (mut s, work) = begun();
    let (thing, file) = (here(&s), work.join("Drawing.canvas.stx"));
    draws(&mut s, "Rectangle", (300.0, 200.0), (500.0, 320.0));
    holds(&mut s, &file, 1);
    lives(&mut s, 1_500);
    let gone = Gone::folder(&mut s, thing, &work);
    draws(&mut s, "Rectangle", (600.0, 200.0), (800.0, 320.0));
    let copy = super::aside::of(&s.window.nova, thing);
    s.until("a copy, also for a window that is killed", |_| copy.exists());

    let told = Rc::new(RefCell::new(vec![]));
    for start in 1..3 {
        let hears = told.clone();
        s.window.nova.told = Some(Box::new(move |words| hears.borrow_mut().push(words.to_owned())));
        s = s.again();
        assert_eq!(told.borrow().len(), start, "one question each time");
        assert!(copy.exists());
        s.until("it is shown", |s| by_name(&s.window.ui, thing).is_some());
        assert_eq!(count(&s), 2, "{}", s.text());
        s.until("it is said", |s| s.window.nova.note().is_some_and(|it| it.contains("Nova keeps trying")));
    }
    for says in &*told.borrow() {
        assert!(
            says.starts_with("Couldn't save the drawing “Drawing”: a file has the same name as its folder"),
            "{says}"
        );
        assert!(says.ends_with("It returns when Nova restarts."), "{says}");
    }
    // One of theirs is new meanwhile, and they moved the one that was there.
    let away = work.with_extension("away").join("Drawing.canvas.stx");
    let mut theirs = lies(&away).unwrap();
    let mut second = theirs.shapes[0].clone();
    (second.id, second.x) = (Ids::new(77).mint(), second.x + 400.0);
    theirs.shapes[0].x += 40.0;
    let first = theirs.shapes[0].clone();
    theirs.shapes.push(second.clone());
    std::fs::write(&away, export::file(&Doc::new(theirs))).unwrap();

    gone.back();
    holds(&mut s, &file, 3);
    let all = lies(&file).unwrap();
    assert!(all.shapes.iter().any(|it| it.id == second.id) && all.shapes.contains(&first));
    s.until("the pane has theirs too", |s| count(s) == 3);
    s.until("the copy goes when the file has it", |_| !copy.exists());
    s = s.again();
    s.until("nothing comes twice", |s| by_name(&s.window.ui, thing).is_some());
    assert_eq!((count(&s), lies(&file).unwrap().shapes.len()), (3, 3));
}

/// Nobody opens it at the next start, and it gets there all the same. A copy that nobody can read is somebody's work, and stays.
#[test]
fn a_closed_drawing_that_the_disk_refused_goes_on_at_the_next_start() {
    let (mut s, work) = begun();
    let (thing, gone) = refused(&mut s, &work, false);
    s.window.nova.act(|d| d.settle(thing, true));
    lives(&mut s, 300);
    let copy = super::aside::of(&s.window.nova, thing);
    let broken = copy.with_file_name(format!("{}.json", ThingId::new()));
    std::fs::write(&broken, "{").unwrap();
    s.window.nova.told = Some(Box::new(|_| ()));
    let mut s = s.again();
    s.until("it is said", |s| {
        let note = s.window.nova.note().unwrap_or_default();
        note.starts_with(
            "The drawing “Drawing” was restored but still can't be saved: a file has the same name as its folder",
        )
    });
    assert!(copy.exists());
    gone.back();
    holds(&mut s, &work.join("Drawing.canvas.stx"), 1);
    s.until("the copy goes", |_| !copy.exists());
    s.until("nobody needs it any more", |s| s.window.nova.see::<super::Away>().0.borrow().is_empty());
    assert!(broken.exists());
}

/// The window was killed, and its disk is well again.
#[test]
fn what_a_killed_window_could_not_save_is_in_its_file_at_the_next_start() {
    let (mut s, work) = begun();
    let (thing, file) = (here(&s), work.join("Drawing.canvas.stx"));
    draws(&mut s, "Rectangle", (300.0, 200.0), (500.0, 320.0));
    holds(&mut s, &file, 1);
    lives(&mut s, 300);
    let was = lies(&file).unwrap();
    let mut is = was.clone();
    let mut second = is.shapes[0].clone();
    (second.id, second.x) = (Ids::new(77).mint(), second.x + 400.0);
    is.shapes.push(second);
    let copy = super::aside::of(&s.window.nova, thing);
    assert!(!copy.exists(), "nothing was refused");
    super::aside::lays(&copy, &file, &was, &is).unwrap();
    let mut s = s.again();
    s.until("it is said", |s| {
        let note = s.window.nova.note();
        note == Some("The drawing “Drawing” wasn't saved last time. It's saved now.")
    });
    assert_eq!(lies(&file).unwrap().shapes.len(), 2);
    assert!(!copy.exists());
    s.until("the pane has it", |s| by_name(&s.window.ui, thing).is_some() && count(s) == 2);
}

/// A full disk: the file can be read, and it is older than what Nova has.
#[cfg(unix)]
#[test]
fn an_older_file_does_not_take_the_place_of_what_could_not_be_saved() {
    use std::os::unix::fs::PermissionsExt;
    let (mut s, work) = begun();
    let (thing, file) = (here(&s), work.join("Drawing.canvas.stx"));
    let may = |mode| std::fs::set_permissions(&work, std::fs::Permissions::from_mode(mode)).unwrap();
    draws(&mut s, "Rectangle", (300.0, 200.0), (500.0, 320.0));
    holds(&mut s, &file, 1);
    may(0o500);
    draws(&mut s, "Rectangle", (600.0, 200.0), (800.0, 320.0));
    let copy = super::aside::of(&s.window.nova, thing);
    s.until("a copy", |_| copy.exists());
    s.window.nova.told = Some(Box::new(|_| ()));
    let mut s = s.again();
    ready(&mut s);
    lives(&mut s, 500);
    assert_eq!((count(&s), lies(&file).unwrap().shapes.len()), (2, 1));
    let it = view(&s);
    let size = s.window.ui.box_size(it.surface());
    let is = it.editor().landing();
    let all = super::in_sight(&it.editor().doc().content().unwrap(), DVec2::new(size.w.into(), size.h.into()));
    assert_eq!((is.origin, is.zoom), (all.origin, all.zoom), "it lies as each that is opened");
    may(0o700);
    holds(&mut s, &file, 2);
    s.until("the copy goes", |_| !copy.exists());
    assert_eq!(count(&s), 2);
}

/// The window waits for each step. It copied all shapes four times, however little the step was.
#[test]
fn a_step_of_an_agent_copies_the_drawing_once_and_knows_what_it_wrote() {
    let (mut s, _work) = begun();
    let thing = here(&s);
    let all = super::measures::field(&mut s, 2_000);
    view(&s).reset(&mut s.window.ui, all);
    s.run(300.0);
    let calls = |s: &mut Screen, step: serde_json::Value| {
        let was = super::gone_through();
        let steps = [step.as_object().unwrap().clone()];
        let done = super::agent::draws(&mut s.window.ui, &s.window.nova, thing, &steps);
        (done.unwrap_or_else(|why| panic!("{why}")), super::gone_through() - was)
    };
    let (done, through) = calls(&mut s, serde_json::json!({"add": "box", "at": [0, -400], "words": "Basket"}));
    assert_eq!((through, done.all.shapes.len()), (2_001, 2_001), "one copy, for its file and for its words");
    let [(id, None, Some(is))] = &done.wrote[..] else { panic!("{:?}", done.wrote) };
    assert_eq!(is.kind.text(), Some("Basket"));

    let order = serde_json::json!({"change": id.to_string(), "words": "Order"});
    let (done, _) = calls(&mut s, order.clone());
    let [(same, Some(was), Some(is))] = &done.wrote[..] else { panic!("{:?}", done.wrote) };
    assert_eq!((same, was.kind.text(), is.kind.text()), (id, Some("Basket"), Some("Order")));
    // What came before it is not taken for its own.
    assert!(calls(&mut s, order).0.wrote.is_empty(), "nothing is different");
    let look = serde_json::json!({"show": id.to_string()});
    assert!(calls(&mut s, look).0.wrote.is_empty());
}

/// What is gone through for one picture is what changed and what is in sight, however large the drawing is. All of it is
/// copied for its file, once for each step of an agent and once when a hand rests.
#[test]
fn no_picture_goes_through_all_of_a_drawing_but_for_its_one_copy() {
    use stencil_canvas::camera::Camera;
    use stencil_ui::{Pointer, ScrollPhase};
    const MANY: usize = 2_000;
    /// More than is in sight, a few times over.
    const FEW: usize = 200;
    let (mut s, _work) = begun();
    let thing = here(&s);
    let all = super::measures::field(&mut s, MANY);
    view(&s).reset(&mut s.window.ui, all);
    s.run(100.0);
    let it = view(&s);
    let middle = it.editor().doc().content().unwrap().center();
    it.edit(&mut s.window.ui, |it, _| {
        let view = it.view();
        it.set_camera(Camera { origin: middle - view / 2.0, zoom: 1.0 });
    });
    // One frame is among them, and all of it was looked at once.
    it.edit(&mut s.window.ui, |it, m| {
        let mut step = it.batch(m);
        let lies = DRect { x: middle.x - 300.0, y: middle.y - 200.0, w: 600.0, h: 400.0 };
        frames::adds(&mut step, lies, "Checkout").unwrap();
    });
    s.run(4_000.0);
    let [x, y, w, h] = s.rect(s.one(".canvas-place"));
    let at = (x + w / 2.0, y + h / 2.0);
    let (pointer, mods, button) = (Pointer::default(), NONE, PointerButton::Primary);
    // How often all of it was copied. Nothing else may be more than a little.
    let copies = |all: &[usize], what: &str| {
        let little = |it: &usize| *it <= FEW || (MANY..=MANY + FEW).contains(it);
        assert!(all.iter().all(little), "{what}: {all:?}");
        all.iter().filter(|it| **it > FEW).count()
    };
    let picture = |s: &mut Screen, all: &mut Vec<usize>| {
        let was = super::gone_through();
        s.frame();
        all.push(super::gone_through() - was);
    };

    let (mut all, before) = (vec![], count(&s));
    for n in 0..60 {
        let phase = ScrollPhase::default();
        let (dx, dy) = (4.0, 3.0);
        s.does(InputEvent::Wheel { x: at.0, y: at.1, dx, dy, precise: true, phase, momentum: phase, mods });
        if n % 20 == 0 {
            let to = [middle.x + 3.0 * f64::from(n), middle.y];
            let program = serde_json::json!({"do": [{"add": "box", "at": to, "size": [30, 30]}]});
            let want = nova_model::PageWant::Run { program: program.to_string(), folder: String::new() };
            let (id, by) = (uuid::Uuid::now_v7(), ThingId::new());
            let ask = nova_model::PageAsk {
                id,
                page: thing,
                by,
                limit: 1_000,
                want,
                given: vec![],
                person: true,
                alone: None,
                signs_in: None,
            };
            super::agent::asked(&mut s.window.nova, ask);
        }
        picture(&mut s, &mut all);
    }
    (0..300).for_each(|_| picture(&mut s, &mut all));
    assert_eq!(count(&s), before + 3, "the agent drew");
    assert_eq!(copies(&all, "an agent draws"), 3);

    let pulled = {
        let (it, mut sees) = (it.editor(), vec![]);
        it.doc().query(it.camera().visible(it.view()), &mut sees);
        let is_box =
            |id: &Id| it.doc().shape(*id).is_some_and(|it| it.kind.text().is_some_and(|it| it.starts_with("Part")));
        let middle = it.camera().visible(it.view()).center();
        let far = |id: &Id| (it.doc().bounds(*id).center() - middle).length();
        sees.into_iter().filter(is_box).min_by(|a, b| far(a).total_cmp(&far(b))).unwrap()
    };
    it.edit(&mut s.window.ui, |it, _| it.select(&[pulled]));
    s.run(4_000.0);
    let was = lies_at(&s, pulled);
    let grip = it.editor().camera().to_view(it.editor().doc().bounds(pulled).center());
    let grip = (x + grip.x as f32, y + grip.y as f32);
    let mut all = vec![];
    s.does(InputEvent::PointerMove { x: grip.0, y: grip.1, pointer, mods });
    s.does(InputEvent::PointerDown { x: grip.0, y: grip.1, button, clicks: 1, pointer, mods });
    for n in 1..60u8 {
        s.does(InputEvent::PointerMove { x: grip.0 + 2.0 * f32::from(n), y: grip.1 + f32::from(n), pointer, mods });
        picture(&mut s, &mut all);
    }
    s.does(InputEvent::PointerUp { x: grip.0 + 118.0, y: grip.1 + 59.0, button, pointer, mods });
    (0..300).for_each(|_| picture(&mut s, &mut all));
    assert!((lies_at(&s, pulled).x - was.x).abs() > 50.0, "it was pulled");
    assert_eq!(copies(&all, "pulling one"), 1);

    it.edit(&mut s.window.ui, |it, _| it.select(&[]));
    it.run(&mut s.window.ui, Command::Tool(Tool::Draw));
    s.run(4_000.0);
    let before = count(&s);
    let free = {
        let it = it.editor();
        let mut spots =
            (0..400).map(|n| (at.0 - 300.0 + 30.0 * (n % 20) as f32, at.1 - 200.0 + 20.0 * (n / 20) as f32));
        spots
            .find(|(sx, sy)| {
                let is = it.camera().to_page(DVec2::new(f64::from(sx - x), f64::from(sy - y)));
                let mut there = vec![];
                it.doc().query(DRect { x: is.x - 12.0, y: is.y - 12.0, w: 24.0, h: 24.0 }, &mut there);
                there.is_empty()
            })
            .expect("a free place")
    };
    let mut all = vec![];
    s.does(InputEvent::PointerMove { x: free.0, y: free.1, pointer, mods });
    s.does(InputEvent::PointerDown { x: free.0, y: free.1, button, clicks: 1, pointer, mods });
    for n in 1..30u8 {
        s.does(InputEvent::PointerMove { x: free.0 + 2.0 * f32::from(n), y: free.1 + f32::from(n % 5), pointer, mods });
        picture(&mut s, &mut all);
    }
    s.does(InputEvent::PointerUp { x: free.0 + 58.0, y: free.1 + 4.0, button, pointer, mods });
    (0..300).for_each(|_| picture(&mut s, &mut all));
    assert_eq!(count(&s), before + 1, "it was drawn");
    assert_eq!(copies(&all, "one stroke"), 1);
}

/// It could never be saved again, and Nova asked about it at each closing. Whatever they wrote is theirs and stays.
#[test]
fn a_drawing_whose_file_became_something_else_goes_on_beside_it() {
    for (behind, draws_on) in [(false, true), (false, false), (true, true)] {
        let what = format!("behind {behind}, draws on {draws_on}");
        let (mut s, work) = begun();
        let (thing, file) = (here(&s), work.join("Drawing.canvas.stx"));
        draws(&mut s, "Rectangle", (300.0, 200.0), (500.0, 320.0));
        holds(&mut s, &file, 1);
        // Nobody else has this name, also when nothing is in its file.
        std::fs::write(work.join("Drawing 2.canvas.stx"), "").unwrap();
        lives(&mut s, 1_500);
        let (_, mut ask, _) = one_that_just_came(&s, &work);
        ask.page = thing;
        if behind {
            s.press("#new-tab");
            s.run(100.0);
        }
        let theirs = "Dear diary, this is no drawing.";
        std::fs::write(&file, theirs).unwrap();
        if draws_on {
            if behind {
                super::agent::asked(&mut s.window.nova, ask);
            } else {
                draws(&mut s, "Rectangle", (600.0, 200.0), (800.0, 320.0));
            }
        }
        let (to, many) = (work.join("Drawing 3.canvas.stx"), 1 + usize::from(draws_on));
        s.until("it is said", |s| {
            let says = "Drawing was changed by another app. Your version was saved as Drawing 3.";
            s.window.nova.note() == Some(says)
        });
        holds(&mut s, &to, many);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), theirs, "{what}");
        s.until("it is called so", |s| s.window.nova.desk.thing(thing).is_some_and(|it| it.name == "Drawing 3"));
        let copy = super::aside::of(&s.window.nova, thing);
        s.until("no copy waits", |_| !copy.exists());
        // It goes on there, and closing asks nothing: a question would end the test.
        if !behind {
            draws(&mut s, "Rectangle", (300.0, 400.0), (500.0, 520.0));
            holds(&mut s, &to, many + 1);
        }
        let mut s = s.again();
        s.until("the engine has it so too", |s| {
            let it = s.window.nova.desk.thing(thing);
            it.is_some_and(|it| it.rev > 0 && it.kind.file().is_some_and(|it| it.ends_with("Drawing 3.canvas.stx")))
        });
        assert_eq!(std::fs::read_to_string(&file).unwrap(), theirs, "{what}");
    }
}

/// A name that the person gave goes along with it, and their old file keeps its own.
#[test]
fn a_named_drawing_goes_on_under_the_next_name() {
    let (mut s, work) = begun();
    let thing = here(&s);
    draws(&mut s, "Rectangle", (300.0, 200.0), (500.0, 320.0));
    holds(&mut s, &work.join("Drawing.canvas.stx"), 1);
    s.window.nova.act(|d| d.rename(thing, "Plan"));
    let file = work.join("Plan.canvas.stx");
    holds(&mut s, &file, 1);
    lives(&mut s, 1_500);
    std::fs::write(&file, "no drawing").unwrap();
    holds(&mut s, &work.join("Plan 2.canvas.stx"), 1);
    s.until("it is called so", |s| s.window.nova.desk.thing(thing).is_some_and(|it| it.name == "Plan 2" && it.rev > 0));
    lives(&mut s, 500);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "no drawing");
    assert_eq!(lies(&work.join("Plan 2.canvas.stx")).map(|it| it.shapes.len()), Some(1));
}

/// Who writes it in two halves has not made something else of it.
#[test]
fn half_a_drawing_is_waited_for() {
    let (mut s, work) = begun();
    let file = work.join("Drawing.canvas.stx");
    draws(&mut s, "Rectangle", (300.0, 200.0), (500.0, 320.0));
    holds(&mut s, &file, 1);
    let (all, way) = (std::fs::read(&file).unwrap(), s.window.nova.see::<super::Way>().clone());
    let tried = way.tried();
    std::fs::write(&file, &all[..all.len() / 2]).unwrap();
    draws(&mut s, "Rectangle", (600.0, 200.0), (800.0, 320.0));
    s.until("it was tried", |_| way.tried() > tried);
    std::fs::write(&file, &all).unwrap();
    holds(&mut s, &file, 2);
    lives(&mut s, 1_000);
    assert!(!work.join("Drawing 2.canvas.stx").exists());
}

/// Two windows may have refused drawings at once. Only what a closed one left goes to the first.
#[test]
fn a_window_takes_only_its_own_copies_and_those_of_one_that_is_gone() {
    let (mut s, work) = begun();
    let file = work.join("Drawing.canvas.stx");
    draws(&mut s, "Rectangle", (300.0, 200.0), (500.0, 320.0));
    holds(&mut s, &file, 1);
    let is = lies(&file).unwrap();
    let data = s.folder().to_path_buf();
    let copy = |window: &str, name: &str| {
        let at = data.join("unsaved").join(window).join(format!("{}.json", ThingId::new()));
        super::aside::lays(&at, &work.join(name), &Snapshot::default(), &is).unwrap();
        at
    };
    let own = copy("window", "Own.canvas.stx");
    let gone = copy("window-2", "Gone.canvas.stx");
    let stays = [copy("window-3", "Stays.canvas.stx"), copy("over", "Small.canvas.stx")];
    std::fs::create_dir_all(data.join("window-3")).unwrap();
    std::fs::write(data.join("window-3/places"), "").unwrap();
    let mut s = s.again();
    holds(&mut s, &work.join("Own.canvas.stx"), 1);
    holds(&mut s, &work.join("Gone.canvas.stx"), 1);
    s.until("they go", |_| !own.exists() && !gone.exists());
    assert!(stays.iter().all(|it| it.exists()) && !data.join("unsaved/window-2").exists());
    assert!(!work.join("Stays.canvas.stx").exists() && !work.join("Small.canvas.stx").exists());
}

/// Both windows had the same drawing, and each something else on it. Whatever is moved is moved once.
#[test]
fn what_a_closed_window_could_not_save_is_put_together_with_ours() {
    for (refused, joined) in [(false, true), (true, true), (false, false)] {
        both_copies_get_there(refused, joined);
    }
}

/// `refused`: also at the next start, and only then the disk is well again. Not `joined`: the disk does not take the one that
/// both became. Had one of them stayed, it would come back over all that was done since.
fn both_copies_get_there(refused: bool, joined: bool) {
    let (mut s, work) = begun();
    let (thing, file) = (here(&s), work.join("Drawing.canvas.stx"));
    draws(&mut s, "Rectangle", (300.0, 200.0), (500.0, 320.0));
    holds(&mut s, &file, 1);
    let was = lies(&file).unwrap();
    let data = s.folder().to_path_buf();
    let copy = |window: &str, number: u64| {
        let mut is = was.clone();
        let mut one = is.shapes[0].clone();
        (one.id, one.x) = (Ids::new(number).mint(), one.x + 300.0 * number as f64);
        is.shapes.push(one);
        let at = data.join("unsaved").join(window).join(format!("{thing}.json"));
        super::aside::lays(&at, &file, &was, &is).unwrap();
    };
    copy(if joined { "window" } else { "window-3" }, 77);
    copy("window-2", 78);
    for from in ["window-2", "window-2", "window-3"] {
        super::aside::moves(&data, &data.join(from), &data.join("window"));
    }
    let kept = || std::fs::read_dir(data.join("unsaved/window")).into_iter().flatten().count();
    assert_eq!(kept(), 2, "one does not take the place of the other");
    if !joined {
        std::fs::create_dir(super::aside::of(&s.window.nova, thing)).unwrap();
    }
    let gone = refused.then(|| Gone::file(&file));
    let mut s = s.again();
    if let Some(gone) = gone {
        s.until("it is refused", |s| s.window.nova.note().is_some_and(|it| it.contains("Nova keeps trying")));
        lives(&mut s, 1_000);
        gone.back();
    }
    holds(&mut s, &file, 3);
    s.until("they go", |_| kept() == usize::from(!joined));
    s.until("the pane has both", |s| by_name(&s.window.ui, thing).is_some() && count(s) == 3);
}

/// "Ship" became "ship" before its first stroke was in a file. For this disk both are one, and what was just written went.
#[test]
fn a_drawing_whose_name_changes_only_in_large_and_small_letters_stays() {
    let (mut s, work) = begun();
    let thing = here(&s);
    draws(&mut s, "Rectangle", (300.0, 200.0), (500.0, 320.0));
    s.window.nova.act(|d| d.rename(thing, "drawing"));
    let new = work.join("drawing.canvas.stx");
    s.until("its file has the name", |s| {
        s.window
            .nova
            .desk
            .thing(thing)
            .is_some_and(|it| it.kind.file().is_some_and(|it| it.ends_with("drawing.canvas.stx")))
    });
    holds(&mut s, &new, 1);
    lives(&mut s, 3_000);
    assert_eq!(lies(&new).map(|it| it.shapes.len()), Some(1), "it was taken away");
    let names: Vec<_> = std::fs::read_dir(&work).unwrap().flatten().map(|it| it.file_name()).collect();
    assert_eq!(names.len(), 1, "{names:?}");
}

/// It is somebody's project: what a Nova that was killed left there does not stay for good.
#[test]
fn a_half_that_was_left_beside_a_drawing_goes_when_it_is_opened() {
    let (mut s, work) = begun();
    let file = work.join("Drawing.canvas.stx");
    draws(&mut s, "Rectangle", (300.0, 200.0), (500.0, 320.0));
    holds(&mut s, &file, 1);
    let left = work.join(".Drawing.canvas.stx.part");
    let half = std::fs::File::create_new(&left).unwrap();
    half.set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(25 * 60 * 60)).unwrap();
    let mut s = s.again();
    s.until("it goes", |_| !left.exists());
    assert!(file.exists());
}

/// Whoever made the project laid links where Nova writes beside a drawing and beside a set.
#[cfg(unix)]
#[test]
fn nothing_is_written_through_a_link_that_somebody_laid_beside_it() {
    use std::os::unix::fs::symlink;
    let (mut s, work) = begun();
    let theirs = s.folder().join("theirs");
    std::fs::write(&theirs, "theirs").unwrap();
    symlink(&theirs, work.join(".Drawing.canvas.stx.part")).unwrap();
    draws(&mut s, "Rectangle", (300.0, 200.0), (500.0, 320.0));
    holds(&mut s, &work.join("Drawing.canvas.stx"), 1);
    assert_eq!(std::fs::read_to_string(&theirs).unwrap(), "theirs", "a drawing");

    let sets = work.join(nova_model::plugs::sets::THEIRS);
    std::fs::create_dir_all(&sets).unwrap();
    for link in ["Card.canvas.part", ".Card.canvas.stx.part"] {
        symlink(&theirs, sets.join(link)).unwrap();
    }
    let to = super::sets::place(&s.window.nova, here(&s), "Card").unwrap();
    super::sets::keeps(&to, b"a set").unwrap();
    assert_eq!(std::fs::read(&to).unwrap(), b"a set");
    assert_eq!(std::fs::read_to_string(&theirs).unwrap(), "theirs", "a set");
}

/// The window that is closed for good was the only one that still tried, and the next one gets its number.
#[test]
fn what_a_second_window_could_not_save_goes_to_the_one_that_stays() {
    use crate::over::{self, larges};
    let (mut one, work) = begun();
    let (thing, file) = (here(&one), work.join("Drawing.canvas.stx"));
    larges::there_are(&[&one.window.nova]);
    draws(&mut one, "Rectangle", (300.0, 200.0), (500.0, 320.0));
    holds(&mut one, &file, 1);
    let parts = |one: &mut Screen| {
        let tab = one.window.nova.desk.tab().unwrap().id;
        one.press("#new-tab");
        let new = larges::parts(&mut one.window.nova, tab).unwrap().expect("a window of its own");
        let new = one.holding(new);
        one.run(64.0);
        new
    };
    let mut two = parts(&mut one);
    ready(&mut two);
    assert_eq!((two.window.nova.no, here(&two), count(&two)), (2, thing, 1));
    lives(&mut two, 1_500);
    let gone = Gone::folder(&mut two, thing, &work);
    draws(&mut two, "Rectangle", (600.0, 200.0), (800.0, 320.0));
    let copy = super::aside::of(&two.window.nova, thing);
    two.until("a copy", |_| copy.exists());
    let data = one.folder().to_path_buf();
    let of = |window: &str| std::fs::read_dir(data.join("unsaved").join(window)).into_iter().flatten().count();
    assert_eq!([of("window"), of("window-2")], [0, 1], "it is of the window that tries");

    // It is closed for good, and the other one stays.
    two.window.nova.told = Some(Box::new(|_| ()));
    over::stays(2);
    drop(two);
    one.run(64.0);
    assert_eq!([of("window"), of("window-2")], [1, 0]);
    // In a test nobody says that it is gone.
    larges::there_are(&[&one.window.nova]);
    // Only an empty tab is left there, and the only tab of a window goes nowhere: with words in it another one can stand
    // beside it.
    let left = here(&one);
    one.window.nova.act(|d| d.typed(left, "What the shop needs"));
    let next = parts(&mut one);
    assert_eq!(next.window.nova.no, 2);
    assert!(super::aside::all(&next.window.nova).is_empty(), "a new one under this number knows nothing of it");
    drop(next);
    assert_eq!([of("window"), of("window-2")], [1, 0]);

    gone.back();
    let mut one = one.again();
    holds(&mut one, &file, 2);
    one.until("the copy goes when the file has it", |_| of("window") == 0);
    let mut one = one.again();
    one.run(500.0);
    assert_eq!(lies(&file).unwrap().shapes.len(), 2, "it comes once");
}

/// The keys stood in the corner that is farthest from the button which opens them.
#[test]
fn the_list_of_keys_opens_above_the_bar_it_comes_from() {
    let (mut s, _) = begun();
    draws(&mut s, "Rectangle", (300.0, 200.0), (500.0, 320.0));
    s.press(".canvas-zoom");
    s.run(100.0);
    chooses(&mut s, "Keyboard shortcuts");
    s.run(300.0);
    let (keys, zoom) = (s.rect(s.one(".canvas-keys")), s.rect(s.one(".canvas-zoom")));
    let (ends, edge) = (keys[1] + keys[3], zoom[0] + zoom[2]);
    assert!(ends <= zoom[1] && zoom[1] - ends < 24.0, "{keys:?} above {zoom:?}");
    assert!(keys[0] < edge && edge <= keys[0] + keys[2] + 24.0, "{keys:?} over {zoom:?}");
    assert!(keys[0] >= 0.0 && keys[1] >= 0.0 && keys[0] + keys[2] <= 1440.0);
}
