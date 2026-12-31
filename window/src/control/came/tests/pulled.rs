//! What is pulled that is no line of this computer: a card that came, and a letter of another computer. And the film of it.

use super::*;
use nova_model::brain::{Entry, GotBrain};
use nova_model::{Down, Got};
use std::path::PathBuf;
use stencil_ui::{InputEvent, NodeId, Pointer};

/// One session is in front, and another one asks something, which came as a card.
fn with_a_card() -> Screen {
    let mut s = Screen::with(boat);
    s.asks_first();
    s.press("#new-tab");
    s.say("hold\nask rm -r old");
    s.press("#new-tab");
    s.run(100.0);
    s.say("say The harbour is far");
    s.until("an answer", |s| s.says(".answer").contains("The harbour is far"));
    std::fs::write(s.folder().join("go"), "").unwrap();
    // That it asks comes before what it asks.
    s.until("its card", |s| s.all(".call:not(.bye)").len() == 1 && s.says(".call-about").contains("rm -r"));
    s.run(700.0);
    s
}

/// It stays as long as it is held, lies in the box as itself, and the agent that asked still waits.
#[test]
fn a_card_that_came_is_pulled_into_a_chat_and_nothing_is_answered_by_it() {
    let mut s = with_a_card();
    let needs = s.window.nova.desk.needs().len();
    let (card, paper) = (s.one(".call .call-open"), s.one(".pane.on .box"));
    let (from, to) = (middle(&mut s, card), middle(&mut s, paper));
    s.carries(from, to);
    assert!(s.says(".gives-to").starts_with("Give to "), "{}", s.says(".carries"));
    s.run(30_000.0);
    assert_eq!((s.all(".carried.gives").len(), s.all(".call:not(.bye)").len()), (1, 1), "it is still in the hand");
    lets_go(&mut s, to);
    s.until("the chip", |s| s.all(".chip-letter").len() == 1);
    assert!(s.says(".chip-letter").contains("rm -r"), "{}", s.says(".chip-letter"));
    assert_eq!(s.window.nova.desk.needs().len(), needs, "nothing is answered");
    assert!(!s.log().contains(nova_model::FROM_INBOX), "nothing went");
}

/// Also at the edges, where a letter opens beside the talk: there one could not read what happens.
#[test]
fn what_is_held_says_where_it_goes_at_the_edges_of_the_window_too() {
    for (wide, high) in [(1440.0, 900.0), (480.0, 640.0)] {
        let mut s = beside_a_session();
        let (row, line) = (row_of(&s, "The boat"), s.one(".session .what"));
        let (from, to) = (middle(&mut s, row), middle(&mut s, line));
        s.carries(from, to);
        s.run(900.0);
        s.window.ui.set_viewport(wide, high, 1.0);
        s.run(500.0);
        for to in [(wide - 20.0, high / 2.0), (wide - 4.0, high - 4.0), (wide / 2.0, high - 4.0)] {
            moves_to(&mut s, to);
            let plate = s.one(".carried.gives");
            let [x, y, w, h] = s.rect(plate);
            assert!(x >= 0.0 && x + w <= wide && y + h <= high, "{wide}, hand at {to:?}: {:?}", [x, y, w, h]);
        }
        moves_to(&mut s, (wide - 20.0, high / 2.0));
        assert_eq!(s.says(".gives-to"), "Open beside");
        // In the middle it lies where it always did.
        moves_to(&mut s, (wide / 3.0, high / 2.0));
        let plate = s.one(".carried.gives");
        let [x, y, ..] = s.rect(plate);
        assert_eq!([x.round(), y.round()], [(wide / 3.0 + 12.0).round(), (high / 2.0 + 8.0).round()]);
    }
}

/// It would lie under what is held, over the place where that goes.
#[test]
fn no_card_of_a_session_opens_while_something_is_held_over_it() {
    let mut s = beside_a_session();
    let (row, line) = (row_of(&s, "The boat"), s.one(".session .what"));
    let (from, to) = (middle(&mut s, row), middle(&mut s, line));
    s.carries(from, to);
    s.run(3_000.0);
    assert!(s.all("#about").is_empty(), "{}", s.says("#about"));
    lets_go(&mut s, to);
    // With an empty hand it comes as ever.
    s.over_nothing();
    s.run(300.0);
    let line = s.one(".session .what");
    s.over(line);
    s.run(1_500.0);
    assert_eq!(s.all("#about").len(), 1);
}

/// All that is in the hand is dimmer in the list, and none of it afterwards.
#[test]
fn all_that_were_chosen_are_dimmer_while_they_are_held() {
    let mut s = beside_a_session();
    for n in 0..2 {
        let tick = s.all(".mail-row:has(.mail-one) .mail-box")[n];
        s.press_with(tick, PointerButton::Primary);
    }
    let (row, line) = (s.all(".mail-taken .mail-one")[0], s.one(".session .what"));
    let (from, to) = (middle(&mut s, row), middle(&mut s, line));
    s.carries(from, to);
    assert_eq!(s.says(".carried.pile .fades:not(.gives-to)"), "2 letters");
    assert_eq!((s.all(".mail-one.lifted").len(), s.all(".mail-taken .lifted").len()), (2, 2));
    lets_go(&mut s, to);
    assert!(s.all(".lifted").is_empty());
}

/// On its way into the list the hand goes over the edge of the page, and half of that flashed. Whoever stays sees it.
#[test]
fn half_a_page_does_not_light_up_when_the_hand_only_passes_its_edge() {
    let mut s = beside_a_session();
    let row = row_of(&s, "The boat");
    let from = middle(&mut s, row);
    let page = s.one(".pane");
    let [x, y, w, h] = s.rect(page);
    let bright = |s: &mut Screen| {
        let image = s.image();
        let part = image.width as f32 / s.window.ui.viewport.w;
        let at = |it: f32| (it * part) as u32;
        image.pixels[(at(y + h - 60.0) * image.width + at(x + w * 0.3)) as usize].0[0]
    };
    let before = bright(&mut s);
    s.carries(from, (x + 40.0, from.1));
    assert_eq!((s.says(".gives-to"), bright(&mut s)), ("Open beside".into(), before), "it says so at once");
    s.run(500.0);
    assert!(bright(&mut s) > before + 8, "{before}, then {}", bright(&mut s));
}

/// A letter is written by a stranger, and its page elsewhere has the sign-ins of the person. To let it go opens it in Nova: in
/// the whole Inbox over the row of tabs, and at the side of a session over that side.
#[test]
fn a_letter_that_is_let_go_opens_in_nova_and_not_its_page_elsewhere() {
    let mut s = beside_a_session();
    let tabs = s.window.nova.desk.tabs().len();
    let row = row_of(&s, "The boat");
    let from = middle(&mut s, row);
    let line = s.one(".session .what");
    let on = middle(&mut s, line);
    let strip = s.one("#tabs");
    let [x, y, w, h] = s.rect(strip);
    let to = (x + w - 20.0, y + h / 2.0);
    s.carries(from, to);
    assert_eq!(s.says(".gives-to"), "Open in the Inbox");
    lets_go(&mut s, to);
    s.until("the letter", |s| {
        s.says(".centre.inbox").contains("Nine metres") || s.says(".centre.inbox").contains("whole week")
    });
    assert_eq!((page_in_front(&s), s.window.nova.desk.tabs().len()), (None, tabs), "no page and no new tab");
    // Held over the session that one opens, and at its right side the letter is read beside it.
    let row = row_of(&s, "The boat");
    let from = middle(&mut s, row);
    s.carries(from, on);
    s.run(900.0);
    let pane = s.one(".pane.on");
    let [x, y, w, h] = s.rect(pane);
    let to = (x + w * 0.95, y + h * 0.4);
    moves_to(&mut s, to);
    assert_eq!(s.says(".gives-to"), "Open beside");
    lets_go(&mut s, to);
    s.until("the letter at its side", |s| s.says(".inbox.aside").contains("whole week"));
    assert_eq!((page_in_front(&s), s.window.nova.desk.tabs().len()), (None, tabs));
    assert!(s.all(".chip-letter").is_empty(), "it is read, and nobody got it");
}

/// A session here, and the Inbox in front with a letter that only the other computer has.
fn with_a_far_letter() -> (Screen, Beside) {
    let mut s = Screen::with(|data| week(data, 6));
    s.say("say The harbour is far");
    s.until("an answer", |s| s.says(".answer").contains("The harbour is far"));
    opens(&mut s);
    s.until("the letters here", |s| !s.all(".mail-one").is_empty());
    let far = Beside::new(&mut s, "Studio", FAR);
    far.answers(&mut s);
    s.until("the letter from there", |s| s.says(".mail-lines").contains("Keys for the shed"));
    (s, far)
}

/// Into the session in the list, which is opened then.
fn pulls_it_in(s: &mut Screen) {
    let (row, line) = (row_of(s, "Keys for the shed"), s.one(".session .what"));
    let (from, to) = (middle(s, row), middle(s, line));
    s.pulls(from, to);
    s.press(".session .what");
    s.until("the chip", |s| s.all(".chip-letter").len() == 1);
}

/// Its words are asked for when it is let go, and the message waits for them.
#[test]
fn a_letter_of_another_computer_goes_along_as_soon_as_its_words_are_here() {
    let (mut s, _far) = with_a_far_letter();
    pulls_it_in(&mut s);
    assert!(!s.says(".pane.on .box").contains("away"), "{}", s.says(".pane.on .box"));
    both_looks(&mut s, "pull-far-there", &[(1440.0, 900.0), (480.0, 900.0)]);
    s.say("What does it want?");
    s.run(200.0);
    assert!(!s.log().contains(nova_model::FROM_INBOX), "not without its words");
    let text = "Bring the keys on Friday, before the rain.".into();
    let entries = vec![Entry { id: 1, who: "Iris Vale".into(), text, ..Entry::default() }];
    let got = Got::Inbox(GotBrain::Talk { id: 1, entries, facts: vec![] });
    s.window.nova.act(|d| (1..2_000).for_each(|id| d.hear("other", Down::Got { id, got: Ok(got.clone()) })));
    s.until("the agent has it", |s| s.log().contains(nova_model::FROM_INBOX));
    assert!(s.log().contains("before the rain") && s.all(".chip-letter").is_empty());
}

/// It says so at once, and the message stays in the box with it.
#[test]
fn a_letter_whose_computer_is_away_says_so_in_the_box_and_nothing_is_sent_without_it() {
    let (mut s, _far) = with_a_far_letter();
    Beside::goes(&mut s);
    pulls_it_in(&mut s);
    assert!(s.says(".pane.on .box").contains("Studio is away"), "{}", s.says(".pane.on .box"));
    both_looks(&mut s, "pull-far-away", &[(1440.0, 900.0), (480.0, 900.0)]);
    s.say("What does it want?");
    s.run(3_000.0);
    assert!(!s.log().contains("What does it want?"), "nothing goes without what stood in the box");
    let thing = s.window.nova.here().unwrap();
    let paper = s.window.nova.desk.paper(thing);
    assert_eq!((paper.files.len(), paper.text), (1, "What does it want?"));
    assert!(s.window.nova.note().is_some_and(|it| it.contains("Studio") && it.contains("away")));
}

/// 120 pictures a second, each with its case and the hand in it.
pub struct Film {
    folder: PathBuf,
    /// What stands before the number of each picture.
    name: String,
    size: (f32, f32),
    /// Of so many pictures one is kept.
    each: usize,
    n: usize,
    pub hand: (f32, f32),
    down: bool,
}

impl Film {
    /// Nothing when nobody asked for pictures.
    pub fn new(name: &str, size: (f32, f32), each: usize) -> Option<Self> {
        let folder = std::env::var_os("NOVA_PICTURES").map(PathBuf::from)?;
        std::fs::create_dir_all(&folder).unwrap();
        Some(Self { folder, name: name.into(), size, each, n: 0, hand: (0.0, 0.0), down: false })
    }

    pub fn begins(&mut self, s: &mut Screen, words: &str) {
        s.window.ui.set_viewport(self.size.0, self.size.1, 2.0);
        s.window.rate.screen = 120.0;
        s.run(900.0);
        let (label, body) = (s.window.ui.create(stencil_ui::Tag::Div), s.window.ui.body());
        s.window.ui.set_style(label, "position: fixed; z-index: 99; right: 16px; bottom: 12px; padding: 6px 12px; font: 600 15px sans-serif; color: #000; background: #ffd34d; border-radius: 8px");
        s.window.ui.append_text(label, words);
        s.window.ui.append(body, label);
        (self.hand, self.down) = ((self.size.0 / 2.0, self.size.1 - 60.0), false);
        self.runs(s, 12);
    }

    pub fn runs(&mut self, s: &mut Screen, many: usize) {
        for _ in 0..many {
            s.pictures.invalidate();
            s.moment();
            self.n += 1;
            if !self.n.is_multiple_of(self.each) {
                continue;
            }
            let mut image = s.image();
            let (x, y) = (self.hand.0 * 2.0, self.hand.1 * 2.0);
            for a in -22..=22_i32 {
                for b in -22..=22_i32 {
                    let far = ((a * a + b * b) as f32).sqrt();
                    let (px, py) = (x as i32 + a, y as i32 + b);
                    let inside = px >= 0 && py >= 0 && px < image.width as i32 && py < image.height as i32;
                    let light = if (16.0..20.0).contains(&far) || self.down && far < 9.0 { 255 } else { 0 };
                    if inside && (light > 0 || (20.0..22.0).contains(&far)) {
                        image.pixels[(py as u32 * image.width + px as u32) as usize].0 = [light, light, light, 255];
                    }
                }
            }
            let file = self.folder.join(format!("{}{:04}.png", self.name, self.n / self.each));
            stencil_image::write_png(&file, image.width, image.height, &image.pixels).unwrap();
        }
    }

    pub fn moves(&mut self, s: &mut Screen, to: (f32, f32), many: usize) {
        let was = self.hand;
        for step in 1..=many {
            let part = step as f32 / many as f32;
            let part = part * part * (3.0 - 2.0 * part);
            self.hand = (was.0 + (to.0 - was.0) * part, was.1 + (to.1 - was.1) * part);
            let ((x, y), pointer, mods) = (self.hand, Pointer::default(), Modifiers::default());
            s.does(InputEvent::PointerMove { x, y, pointer, mods });
            self.runs(s, 1);
        }
    }

    pub fn takes(&mut self, s: &mut Screen, node: NodeId) {
        let at = middle(s, node);
        self.moves(s, at, 24);
        let ((x, y), button, pointer, mods) = (at, PointerButton::Primary, Pointer::default(), Modifiers::default());
        s.does(InputEvent::PointerDown { x, y, button, clicks: 1, pointer, mods });
        self.down = true;
        self.runs(s, 8);
    }

    pub fn lets_go(&mut self, s: &mut Screen, many: usize) {
        let ((x, y), button, pointer, mods) =
            (self.hand, PointerButton::Primary, Pointer::default(), Modifiers::default());
        s.does(InputEvent::PointerUp { x, y, button, pointer, mods });
        self.down = false;
        self.runs(s, many);
    }
}

/// `NOVA_PICTURES=<folder>`: a letter into a chat, three into a session in the list, a card into a chat, a letter beside one,
/// and one that nobody takes.
#[test]
#[ignore = "pictures to look at"]
fn film_of_pulling() {
    let Some(mut film) = Film::new("film-", (1120.0, 700.0), 1) else { return };

    let mut s = beside_a_session();
    film.begins(&mut s, "1  A letter into a chat");
    let row = row_of(&s, "The boat");
    film.takes(&mut s, row);
    let line = s.one(".session .what");
    let to = middle(&mut s, line);
    film.moves(&mut s, to, 60);
    film.runs(&mut s, 100);
    let paper = s.one(".pane.on .box");
    let to = middle(&mut s, paper);
    film.moves(&mut s, to, 60);
    film.runs(&mut s, 20);
    film.lets_go(&mut s, 80);
    assert_eq!(s.all(".chip-letter").len(), 1);

    let mut s = beside_a_session();
    for n in 0..3 {
        let tick = s.all(".mail-row:has(.mail-one) .mail-box")[n];
        s.press_with(tick, PointerButton::Primary);
    }
    film.begins(&mut s, "2  Three letters into a session in the list");
    let row = row_of(&s, "The boat");
    film.takes(&mut s, row);
    let line = s.one(".session .what");
    let to = middle(&mut s, line);
    film.moves(&mut s, to, 60);
    film.runs(&mut s, 20);
    film.lets_go(&mut s, 60);
    s.press_with(line, PointerButton::Primary);
    film.runs(&mut s, 60);
    assert_eq!(s.all(".chip-letter").len(), 3);

    let mut s = with_a_card();
    film.begins(&mut s, "3  A card into a chat");
    let card = s.one(".call .call-open");
    film.takes(&mut s, card);
    let paper = s.one(".pane.on .box");
    let to = middle(&mut s, paper);
    film.moves(&mut s, to, 60);
    film.runs(&mut s, 20);
    film.lets_go(&mut s, 80);
    assert_eq!(s.all(".chip-letter").len(), 1);

    let mut s = beside_a_session();
    film.begins(&mut s, "4  A letter beside a chat");
    let row = row_of(&s, "The boat");
    film.takes(&mut s, row);
    let line = s.one(".session .what");
    let to = middle(&mut s, line);
    film.moves(&mut s, to, 60);
    film.runs(&mut s, 100);
    let pane = s.one(".pane.on");
    let [x, y, w, h] = s.rect(pane);
    film.moves(&mut s, (x + w - 40.0, y + h / 2.0), 70);
    film.runs(&mut s, 30);
    film.lets_go(&mut s, 90);
    assert_eq!(s.all(".pane").len(), 2);

    let mut s = beside_a_session();
    film.begins(&mut s, "5  Nobody takes it");
    let row = row_of(&s, "Search finds nothing");
    film.takes(&mut s, row);
    let (x, y) = film.hand;
    film.moves(&mut s, (x + 60.0, y + 300.0), 60);
    film.runs(&mut s, 20);
    film.lets_go(&mut s, 60);
    assert!(s.all(".carried").is_empty());
}

/// In the hand over each place that takes it, and what lies there then: `NOVA_PICTURES=<folder>`.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_pulling_over_each_place() {
    let sizes = [(1440.0, 900.0), (860.0, 900.0), (480.0, 900.0)];
    for (wide, high) in sizes {
        let mut s = beside_a_session();
        let (row, line) = (row_of(&s, "The boat"), s.one(".session .what"));
        let (from, to) = (middle(&mut s, row), middle(&mut s, line));
        s.carries(from, to);
        s.run(900.0);
        assert!(s.window.nova.desk.front() != View::Control, "it opened");
        s.window.ui.set_viewport(wide, high, 2.0);
        s.run(500.0);
        let places = [
            ("session", ".session .what"),
            ("project", ".group"),
            ("new", "#new-tab"),
            ("tabs", "#tabs"),
            ("nova", "#nova, #face"),
            ("box", ".pane.on .box"),
            ("beside", ".pane.on"),
        ];
        for (name, what) in places {
            let all = s.all(what);
            let Some([x, y, w, h]) = all.into_iter().map(|it| s.rect(it)).find(|it| it[2] > 0.0 && it[0] >= 0.0) else {
                println!("{name} is not there at {wide}");
                continue;
            };
            let to = match name {
                "beside" => (x + w - 30.0, y + h / 2.0),
                "tabs" => (x + w - 20.0, y + h / 2.0),
                "project" => (x + w / 2.0, y + 12.0),
                _ => (x + w / 2.0, y + h / 2.0),
            };
            moves_to(&mut s, to);
            for look in ["ultra", "night"] {
                s.window.nova.act(|d| _ = d.set("frame", look));
                s.run(300.0);
                println!("{name} at {wide}: {:?}", s.says(".gives-to"));
                s.shot(&format!("over-{name}-{look}-{wide}"));
            }
        }
    }
    let mut s = Screen::with(|data| week(data, 24));
    opens(&mut s);
    s.until("the list", |s| s.all(".mail-one").len() > 6);
    let one = (s.all(".mail-one")[0], s.one("#new-tab"));
    let (from, to) = (middle(&mut s, one.0), middle(&mut s, one.1));
    s.pulls(from, to);
    s.until("it", |s| s.all(".chip-letter").len() == 1);
    both_looks(&mut s, "box-one", &sizes);
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    opens(&mut s);
    for n in 0..5 {
        let tick = s.all(".mail-row:has(.mail-one) .mail-box")[n];
        s.press_with(tick, PointerButton::Primary);
    }
    let one = (s.all(".mail-one")[0], s.one("#new-tab"));
    let (from, to) = (middle(&mut s, one.0), middle(&mut s, one.1));
    s.pulls(from, to);
    s.until("all of them", |s| s.all(".chip-letter").len() == 5);
    both_looks(&mut s, "box-five", &sizes);
}
