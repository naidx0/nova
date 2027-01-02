//! The pictures that an agent reads: small under the line while it works and after, and large with a press.

use nova_model::{Body, Call, CallState, Down, Ended, Item, ItemId, RunId, Said, Sent, Tool, Who, Why};
use stencil_ui::{InputEvent, Key, Modifiers, Pointer, PointerButton};

use super::tests::thing;
use crate::tests::Screen;

pub const NONE: Modifiers = Modifiers { primary: false, secondary: false, shift: false, alt: false, alt_right: false };

/// A drawing of its own for each: a floor with rooms, on paper or on a dark ground.
fn draws(at: &std::path::Path, n: u32) {
    let (wide, high) = ([1_600, 900, 1_200][n as usize % 3], [1_000, 1_200, 800][n as usize % 3]);
    let (ground, ink) = if n % 4 == 3 { ([24, 26, 32], [150, 190, 250]) } else { ([250, 249, 246], [40, 44, 58]) };
    let tones = [[236, 120, 84], [84, 150, 236], [96, 190, 130], [226, 180, 70], [160, 120, 220]];
    let rooms: Vec<_> = (0..5 + n % 4)
        .map(|i| {
            let (x, y) = (wide / 12 + (i % 3) * wide / 4 + n * 7, high / 10 + (i / 3) * high / 4 + (i * n * 11) % 40);
            (x, y, wide / 5 + (i * 31 + n * 17) % 60, high / 6 + (i * 23) % 50, tones[(i + n) as usize % 5])
        })
        .collect();
    let dots: Vec<_> = (0..wide * high)
        .map(|at| {
            let (x, y) = (at % wide, at / wide);
            let room = rooms.iter().find(|r| (r.0..r.0 + r.2).contains(&x) && (r.1..r.1 + r.3).contains(&y));
            let [r, g, b] = room.map_or(ground, |r| {
                let edge = x < r.0 + 6 || y < r.1 + 6 || x >= r.0 + r.2 - 6 || y >= r.1 + r.3 - 6;
                if edge { ink } else { r.4 }
            });
            stencil_ui::color::Rgba8([r, g, b, 255])
        })
        .collect();
    std::fs::create_dir_all(at.parent().unwrap()).unwrap();
    stencil_image::write_png(at, wide, high, &dots).unwrap();
}

/// A talk whose engine says what is in it.
struct Told {
    all: Vec<Item>,
    run: RunId,
}

impl Told {
    fn new() -> Self {
        Self { all: vec![], run: RunId::new() }
    }

    fn put(&mut self, s: &Screen, id: ItemId, body: Body) {
        let n = self.all.len() as u64 + 1;
        let at = crate::nova::now() - 60_000 + n as i64 * 1_000;
        self.all.push(Item { id, thing: thing(s), n, rev: 50, at, run: Some(self.run), stands: None, body });
    }

    /// Read `name`. With a picture as the engine keeps it.
    fn read(&mut self, s: &Screen, name: &str) {
        let (id, n) = (ItemId::new(), self.all.len() as u32);
        let picture = nova_model::files::FileKind::of(name) == nova_model::files::FileKind::Picture;
        let kept = s.window.nova.data.join("seen").join(format!("{}.png", id.0));
        if picture {
            draws(&kept, n);
            std::fs::copy(&kept, s.folder().join(name)).unwrap();
        }
        let picture = picture.then(|| kept.to_string_lossy().into_owned());
        let target = s.folder().join(name).to_string_lossy().into_owned();
        self.put(
            s,
            id,
            Body::Call(Call { tool: Tool::Read, target, state: CallState::Done, picture, ..Call::default() }),
        );
    }

    fn says(&mut self, s: &Screen, text: &str) {
        self.put(s, ItemId::new(), Body::Words { text: text.into(), done: true });
    }

    fn hears(&self, s: &mut Screen) {
        let (thing, items) = (thing(s), self.all.clone());
        s.window
            .nova
            .act(|d| d.hear(nova_desk::HERE, Down::Items { thing, rev: 50, items, older: Some(false), anew: true }));
        s.run(400.0);
    }

    fn ends(&mut self, s: &mut Screen) {
        self.put(s, ItemId::new(), Body::Ended(Ended { why: Why::Done, took: 34_000, ..Ended::default() }));
        self.hears(s);
        let it = thing(s);
        s.window.nova.act(|d| d.stand(it, u64::MAX));
        s.run(400.0);
    }
}

pub fn drawn(s: &Screen, what: &str) -> usize {
    s.all(what).into_iter().filter(|it| super::sees::drawn(&s.window.ui, *it).is_some()).count()
}

/// The turn that is over, and in it the chapter that began with what it said.
pub fn opens_all(s: &mut Screen) {
    s.press(".took");
    s.run(400.0);
    if let [shut] = s.all(".told-chapter[aria-expanded=\"false\"]")[..] {
        s.press_with(shut, PointerButton::Primary);
        s.run(400.0);
    }
}

/// It works on a floor plan and has read three pictures so far.
fn works() -> (Screen, Told) {
    let mut s = Screen::new();
    s.say("hold");
    // With its row alone the talk is still on its way, and takes the place of what is told here.
    s.until("it works", |s| s.window.nova.desk.running().iter().any(|it| s.window.nova.desk.is_all_here(*it)));
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    let mut told = Told::new();
    // What the person said stays, and its engine may say it once more.
    let first = s.window.nova.desk.row_ids(thing(&s)).next().unwrap().0.item;
    let (text, sent) = ("hold".to_owned(), Sent::Taken);
    let said =
        Said { by: Who::Me, text, files: vec![], pick: None, sent, answers: vec![], left_out: false, chosen: vec![] };
    told.put(&s, first, Body::Said(said));
    told.says(&s, "I'll look at the drawings first.");
    for name in ["im_3.1_ground.png", "notes.md", "im_3.2_outline.png", "im_3.3_section.png"] {
        told.read(&s, name);
    }
    told.hears(&mut s);
    (s, told)
}

/// "What runs shows live under its line: a page or a picture a small picture" (LEAD, 30 December, #730). The last three
/// have their own under them, also once it speaks. Those before are in the line that counts, and a press shows each with its own (#755, 182).
#[test]
fn what_it_reads_has_its_line_and_its_small_picture() {
    let (mut s, mut told) = works();
    let last = |s: &Screen| s.each(".told-now:not(.bye) .told-what");
    let of = |all: &[&str]| all.iter().map(|it| format!("Read {it}.png")).collect::<Vec<_>>();
    s.until("the last of four", |s| last(s)[1..] == of(&["im_3.2_outline", "im_3.3_section"]));
    told.read(&s, "im_3.4_roof.png");
    told.hears(&mut s);
    s.run(600.0);
    assert_eq!(
        (last(&s), s.says(".told-quiet")),
        (of(&["im_3.2_outline", "im_3.3_section", "im_3.4_roof"]), "Read 2 files".into())
    );
    s.until("the small one", |s| drawn(s, ".row-live .read-tiny .seen-stage") == 3);
    let stood = s.rect(s.all(".told-now")[2]);
    told.says(&s, "All of them have the same outline.");
    told.hears(&mut s);
    s.run(600.0);
    assert_eq!((last(&s).len(), drawn(&s, ".row-live .read-tiny .seen-stage")), (3, 3));
    assert_eq!(s.rect(s.all(".told-now")[2])[0], stood[0]);
    s.press(".told-quiet");
    s.until("all of the small ones", |s| drawn(s, ".row-live .read-tiny .seen-stage") == 4);
}

#[test]
fn what_was_read_is_a_row_of_small_ones_and_a_press_goes_through_all_of_them() {
    let (mut s, mut told) = works();
    told.says(&s, "All three have the same outline.");
    told.ends(&mut s);
    opens_all(&mut s);
    s.until("three small ones", |s| drawn(s, ".row-quiet .read-tiny .seen-stage") == 3);
    assert_eq!(s.says(".told-quiet"), "Read 4 files");
    let names = |s: &Screen| {
        let title = |it| s.window.ui.attr(it, "title").and_then(|it| it.text()).map(|it| it.into_owned());
        s.all(".read-tiny").into_iter().filter_map(title).collect::<Vec<_>>()
    };
    assert_eq!(names(&s), ["im_3.1_ground.png", "im_3.2_outline.png", "im_3.3_section.png"]);

    // The page is in front once it is open.
    let talk = thing(&s);
    let second = s.all(".read-tiny")[1];
    s.press_with(second, PointerButton::Primary);
    let foot = |s: &Screen| s.says(".file-size");
    s.until("it is large", |s| foot(s).starts_with("2 of 3"));
    assert_eq!(s.says(".tool-name"), "im_3.2_outline.png", "by the name of its file");
    let head = s.one(".file-line b");
    assert_eq!(s.says(".file-line b"), "im_3.2_outline.png", "and no path of the copy");
    let whole = s.folder().join("im_3.2_outline.png").to_string_lossy().into_owned();
    assert_eq!(s.window.ui.attr(head, "title").and_then(|it| it.text()).as_deref(), Some(&*whole));
    assert_eq!(s.window.ui.focused(), Some(s.one(".file-stage")), "its keys are heard at once");
    let pages = |s: &Screen| s.window.nova.desk.tools_of(talk).len();
    s.key(Key::Right, NONE);
    s.until("the next one", |s| foot(s).starts_with("3 of 3") && s.says(".tool-name") == "im_3.3_section.png");
    s.key(Key::Right, NONE);
    s.run(100.0);
    assert!(foot(&s).starts_with("3 of 3"), "it is the last");
    s.press(".file-size .file-back");
    s.until("back", |s| foot(s).starts_with("2 of 3"));
    s.press("[aria-label=\"The next picture\"]");
    s.until("and on", |s| foot(s).starts_with("3 of 3"));
    s.run(50.0);
    s.key(Key::Left, NONE);
    s.until("the keys are still for the picture", |s| foot(s).starts_with("2 of 3"));
    let first = s.all(".read-tiny")[0];
    s.press_with(first, PointerButton::Primary);
    s.until("another small one", |s| foot(s).starts_with("1 of 3"));
    assert_eq!(pages(&s), 1, "in the page that is open");
    s.press("[aria-label=\"Copy the picture\"]");
    s.until("it is copied", |s| s.text().contains("Copied the picture"));
    s.run(50.0);
    s.key(Key::Escape, NONE);
    s.until("it is closed", |s| s.all(".file-picture").is_empty());

    s.press(".told-quiet");
    s.run(400.0);
    assert!(s.all(".row-quiet .read-tiny").is_empty(), "open its lines have them");
    assert_eq!(s.all(".row-live .read-tiny").len(), 3, "each its own");
    let line = s.all(".told-now .told-does")[2];
    s.press_with(line, PointerButton::Primary);
    s.until("a line leads there too", |s| foot(s).starts_with("2 of 3"));
    s.press(".file-line [aria-label=\"Open as a tab\"]");
    s.until("as a tab", |s| s.window.nova.desk.tab().is_some_and(|it| it.views().len() == 1));
}

#[test]
fn more_than_fit_are_a_number_and_what_is_gone_is_a_line() {
    let mut s = Screen::new();
    s.say("say Good");
    s.until("it rests", |s| s.window.nova.desk.running().is_empty() && s.says(".answer").contains("Good"));
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    let mut told = Told::new();
    (0..12).for_each(|n| told.read(&s, &format!("frame-{n:02}.png")));
    let Body::Call(gone) = &told.all[0].body else { unreachable!() };
    std::fs::remove_file(gone.picture.as_ref().unwrap()).unwrap();
    told.says(&s, "Done.");
    told.ends(&mut s);
    opens_all(&mut s);
    let seen = |s: &mut Screen, what: &str| {
        let all = s.all(what);
        all.into_iter().filter(|it| s.rect(*it)[2] > 0.0).count()
    };
    s.until("they are there", |s| !s.all(".read-tiny").is_empty());
    assert_eq!((seen(&mut s, ".read-tiny"), s.says(".if-wide-shots")), (8, "+3".into()));
    assert_eq!(s.says(".read-gone"), "1 picture is gone");
    s.press(".if-wide-shots");
    s.until("the first that did not fit", |s| s.says(".file-size").starts_with("10 of 12"));
    s.key(Key::Escape, NONE);
    s.window.ui.set_viewport(480.0, 800.0, 2.0);
    s.run(400.0);
    assert_eq!((seen(&mut s, ".read-tiny"), s.says(".if-few-shots")), (5, "+6".into()));
}

/// The last three stay in sight while the steps are put away, and one press goes on to those before them.
#[test]
fn the_last_three_stand_under_the_answer() {
    for many in [0, 1, 5, 100] {
        let mut s = Screen::new();
        s.say("say Good");
        s.until("it rests", |s| s.window.nova.desk.running().is_empty() && s.says(".answer").contains("Good"));
        s.window.ui.set_viewport(1440.0, 900.0, 2.0);
        let mut told = Told::new();
        told.read(&s, "notes.md");
        (0..many).for_each(|n| told.read(&s, &format!("frame-{n:03}.png")));
        // The last one is gone.
        if many == 5 {
            let Body::Call(gone) = &told.all.last().unwrap().body else { unreachable!() };
            std::fs::remove_file(gone.picture.as_ref().unwrap()).unwrap();
        }
        told.says(&s, "It is charged once now.");
        told.ends(&mut s);
        let there = if many == 5 { 4 } else { many as usize };
        s.until("they are drawn", |s| drawn(s, ".read-last .seen-stage") == there.min(3));
        s.run(100.0);
        assert_eq!(s.all(".read-last .read-tiny").len(), there.min(3), "{many}");
        for it in s.all(".read-last .read-tiny") {
            assert_eq!(s.rect(it)[3], 64.0);
        }
        let more = s.all(".read-last .read-more");
        assert_eq!(more.len(), usize::from(there > 3), "{many}");
        if there > 3 {
            assert_eq!(s.says(".read-last .read-more"), format!("{} more", there - 3));
            s.press(".read-last .read-more");
            let at = format!("{} of {}", there - 3, many);
            s.until("the one before them is large", |s| s.says(".file-size").starts_with(&at));
            s.key(Key::Right, NONE);
            let at = format!("{} of {}", there - 2, many);
            s.until("and on to the first of the three", |s| s.says(".file-size").starts_with(&at));
        }
    }
}

/// A picture that a tool of a server gave, and one of a page, are gone through with those that were read.
#[test]
fn a_picture_that_a_tool_gave_is_seen_like_one_that_was_read() {
    let (mut s, mut told) = works();
    let gives = |told: &mut Told, s: &Screen, tool: &str, n: u32| {
        let id = ItemId::new();
        let kept = s.window.nova.data.join("seen").join(format!("{}.png", id.0));
        draws(&kept, n);
        let (tool, picture) = (Tool::Other(tool.into()), Some(kept.to_string_lossy().into_owned()));
        told.put(s, id, Body::Call(Call { tool, state: CallState::Done, picture, ..Call::default() }));
    };
    gives(&mut told, &s, "cupshop draw", 7);
    gives(&mut told, &s, "Chrome", 8);
    told.says(&s, "Done.");
    told.ends(&mut s);
    opens_all(&mut s);
    // Each step has a line here, and the last ones lie under the box.
    s.wheel(".talk-scroll", 100_000.0);
    s.until("the small ones", |s| drawn(s, ".read-tiny .seen-stage") >= 2);
    s.run(600.0);
    // It stands under its step, and those that were read under the one line of all of them.
    let its = s.all(".row-live .read-tiny")[0];
    s.press_with(its, PointerButton::Primary);
    s.until("it is large", |s| s.says(".file-size").starts_with("4 of 5"));
    assert!(s.says(".file-line b").to_lowercase().contains("cupshop"), "{}", s.says(".file-line b"));
    s.key(Key::Right, NONE);
    s.until("the page", |s| s.says(".file-size").starts_with("5 of 5"));
    s.key(Key::Escape, NONE);
    s.until("back", |s| s.all(".file-picture").is_empty());
}

/// The file is another one by now, and what is seen is still what the agent saw.
#[test]
fn a_file_that_was_changed_since_shows_what_the_agent_saw() {
    let (mut s, mut told) = works();
    told.says(&s, "Done.");
    told.ends(&mut s);
    opens_all(&mut s);
    let file = s.folder().join("im_3.1_ground.png");
    let was = std::fs::read(&file).unwrap();
    draws(&file, 8);
    s.until("three small ones", |s| drawn(s, ".read-tiny .seen-stage") == 3);
    let (first, talk) = (s.all(".read-tiny")[0], thing(&s));
    s.press_with(first, PointerButton::Primary);
    s.until("it is large", |s| s.says(".file-size").starts_with("1 of 3"));
    let page = s.window.nova.desk.tools_of(talk)[0];
    let seen = crate::files::path(&s.window.nova, page).unwrap();
    assert!(std::fs::read(&seen).unwrap() == was && std::fs::read(&file).unwrap() != was, "{seen:?}");
}

/// A tall one stands whole on its ground, and the row stays even.
#[test]
fn a_small_one_shows_all_of_its_picture() {
    let (mut s, mut told) = works();
    told.says(&s, "Done.");
    told.ends(&mut s);
    opens_all(&mut s);
    s.until("three small ones", |s| drawn(s, ".read-tiny .seen-stage") == 3);
    s.run(400.0);
    let all = s.all(".read-tiny").into_iter().map(|it| s.rect(it)).collect::<Vec<_>>();
    assert!(all.iter().all(|it| it[2..] == [56.0, 40.0] && it[1] == all[0][1]), "{all:?}");
    // The second is 900 by 1200: 30 of 56 points wide, with its paper at the top and at the foot.
    let [x, y, ..] = all[1];
    let image = s.image();
    let one = |at: [f32; 2]| crate::tests::dots(&image, [at[0].round(), at[1].round(), 1.0, 1.0])[0].0;
    let (ground, paper) = (one([x + 5.0, y + 20.0]), [250, 249, 246, 255]);
    assert_eq!(one([x + 50.0, y + 20.0]), ground, "nothing at both sides");
    assert_ne!(ground, paper);
    assert_eq!([one([x + 28.0, y + 1.0]), one([x + 28.0, y + 38.0])], [paper; 2], "and all of it between them");
}

#[test]
fn a_small_one_is_pulled_into_the_box() {
    let (mut s, mut told) = works();
    told.says(&s, "Done.");
    told.hears(&mut s);
    s.until("the line that counts", |s| !s.all(".told-quiet").is_empty());
    s.press(".told-quiet");
    s.until("the small ones", |s| drawn(s, ".read-tiny .seen-stage") == 3);
    s.run(400.0);
    let middle = |[x, y, w, h]: [f32; 4]| (x + w / 2.0, y + h / 2.0);
    let shot = s.all(".read-tiny")[2];
    let from = middle(s.rect(shot));
    let to_box = |s: &mut Screen| {
        s.carries(from, (from.0 + 30.0, from.1));
        // What the system does with it on a computer.
        s.window.ui.drag_inside();
        let field = s.one(".box .field");
        let (x, y) = middle(s.rect(field));
        let (pointer, mods) = (Pointer::default(), NONE);
        for x in [x - 5.0, x] {
            s.does(InputEvent::PointerMove { x, y, pointer, mods });
            s.frame();
        }
        s.does(InputEvent::PointerUp { x, y, button: PointerButton::Primary, pointer, mods });
        s.run(100.0);
        s.window.nova.desk.paper(thing(s)).files.to_vec()
    };
    let file = s.folder().join("im_3.3_section.png");
    assert_eq!(to_box(&mut s), [file.to_string_lossy()], "the file itself");
    assert!(s.all(".file-picture").is_empty(), "and that was no press");
    // Another picture has this name by now, so the one that was read goes.
    draws(&file, 9);
    let all = to_box(&mut s);
    assert!(all.len() == 2 && all[1].contains("seen"), "{all:?}");
}

/// Only what stands there is read, and with no more dots than its place has.
#[test]
fn two_hundred_pictures_weigh_as_much_as_the_few_that_are_seen() {
    let mut s = Screen::new();
    s.say("say Good");
    s.until("it rests", |s| s.window.nova.desk.running().is_empty() && s.says(".answer").contains("Good"));
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    let one = s.window.nova.data.join("one.png");
    draws(&one, 1);
    let mut told = Told::new();
    for n in 0..200 {
        let id = ItemId::new();
        let kept = s.window.nova.data.join("seen").join(format!("{}.png", id.0));
        std::fs::create_dir_all(kept.parent().unwrap()).unwrap();
        std::fs::copy(&one, &kept).unwrap();
        let (target, picture) = (format!("frame-{n}.png"), Some(kept.to_string_lossy().into_owned()));
        let call = Call { tool: Tool::Read, target, state: CallState::Done, picture, ..Call::default() };
        told.put(&s, id, Body::Call(call));
    }
    told.says(&s, "Done.");
    told.put(&s, ItemId::new(), Body::Ended(Ended { why: Why::Done, took: 34_000, ..Ended::default() }));
    // It was over before anybody looked: else its newest one stood there large for a moment, and was read as well.
    let (it, items) = (thing(&s), told.all.clone());
    s.window.nova.act(|d| {
        d.hear(nova_desk::HERE, Down::Items { thing: it, rev: 50, items, older: Some(false), anew: true });
        d.stand(it, u64::MAX);
    });
    // Closed, the last three stand under the answer, and none of the others is read.
    s.until("the last three", |s| super::sees::copies(&s.window.nova).len() == 3);
    s.run(400.0);
    assert_eq!(super::sees::copies(&s.window.nova), [[204, 128]; 3]);
    opens_all(&mut s);
    s.until("the small ones", |s| drawn(s, ".read-tiny .seen-stage") == 8);
    let all = super::sees::copies(&s.window.nova);
    let bytes = all.iter().map(|it| it[0] * it[1] * 4).sum::<u32>();
    println!("200 pictures: {} are read, {bytes} bytes", all.len());
    assert!(all.len() == 3 + 8 && bytes <= (3 * 204 * 128 + 8 * 112 * 80) * 4, "{all:?}");
}

/// For who looks at them.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_what_an_agent_reads() {
    for frame in ["night", "ultra"] {
        let (mut s, mut told) = works();
        s.window.nova.act(|d| _ = d.set("frame", frame));
        let shoots = |s: &mut Screen, name: &str| {
            for (wide, high) in [(1440.0, 900.0), (860.0, 800.0), (480.0, 800.0)] {
                s.still_at(&format!("read-{frame}-{name}-{wide}"), wide, high);
            }
            s.window.ui.set_viewport(1440.0, 900.0, 2.0);
            s.run(300.0);
        };
        shoots(&mut s, "1-works");
        (4..11).for_each(|n| told.read(&s, &format!("im_3.{n}_room.png")));
        told.says(&s, "All of them have the same outline, so one drawing is enough for the wall.");
        told.ends(&mut s);
        s.until("the last three", |s| drawn(s, ".read-last .seen-stage") == 3);
        shoots(&mut s, "0-last");
        opens_all(&mut s);
        s.until("the small ones", |s| drawn(s, ".read-tiny .seen-stage") == 8);
        shoots(&mut s, "2-closed");
        s.press(".told-quiet");
        s.run(400.0);
        shoots(&mut s, "3-open");
        s.press(".told-quiet");
        s.run(400.0);
        let second = s.all(".read-tiny")[1];
        s.press_with(second, PointerButton::Primary);
        s.until("it is large", |s| s.says(".file-size").starts_with("2 of 10"));
        shoots(&mut s, "4-large");
    }
}

/// The next picture comes while it works, one is opened, and one goes on to the next, at 120 pictures a second.
#[test]
#[ignore = "pictures to look at"]
fn film_of_what_an_agent_reads() {
    let Some(folder) = std::env::var_os("NOVA_PICTURES").map(std::path::PathBuf::from) else { return };
    std::fs::create_dir_all(&folder).unwrap();
    let (mut s, mut told) = works();
    s.window.ui.set_viewport(1100.0, 700.0, 2.0);
    let policy = s.window.ui.frame_policy();
    s.window.ui.set_frame_policy(stencil_ui::anim::FramePolicy { interacting: true, ..policy });
    s.until("the newest one", |s| drawn(s, ".read-newest .seen-stage") == 1);
    s.run(600.0);
    s.over_nothing();
    let mut n = 0;
    let mut films = |s: &mut Screen| {
        for _ in 0..40 {
            s.pictures.invalidate();
            s.frame_at(s.now + 1000.0 / 120.0);
            s.picture(&folder.join(format!("{n:04}.png")));
            n += 1;
        }
    };
    films(&mut s);
    let it = thing(&s);
    for name in ["im_3.4_roof.png", "im_3.5_stairs.png"] {
        told.read(&s, name);
        let items = told.all.clone();
        s.window.nova.act(|d| {
            d.hear(nova_desk::HERE, Down::Items { thing: it, rev: 50, items, older: Some(false), anew: true })
        });
        films(&mut s);
    }
    let Body::Call(Call { picture: Some(last), .. }) = &told.all.last().unwrap().body else { unreachable!() };
    crate::files::looks_at(&mut s.window.nova, it, last);
    films(&mut s);
    let page = s.window.nova.desk.tools_of(it)[0];
    crate::files::steps(&mut s.window.nova, page, true);
    films(&mut s);
}
