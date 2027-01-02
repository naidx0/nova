//! What an agent on another computer of the person saw. Nobody stands at the end of that road but the test.

use base64::prelude::{BASE64_STANDARD, Engine};
use nova_model::{
    Body, Call, CallState, Down, Ended, FilePiece, Got, Host, HostId, Item, ItemId, Kind, No, NoCode, PROTOCOL, Row,
    RunId, StartId, Thing, ThingId, Tool, Why, Workspace, WorkspaceId,
};
use stencil_ui::{Key, Modifiers, PointerButton};

use super::read_tests::{NONE, drawn, opens_all};
use super::sees;
use crate::files::far;
use crate::tests::Screen;

const ROAD: &str = "other";

/// As the engine there makes it: small, and with a room of its own.
fn png(wide: u32, high: u32) -> Vec<u8> {
    let tone = |at: u32| {
        let (x, y) = (at % wide, at / wide);
        let edge = x < 6 || y < 6 || x >= wide - 6 || y >= high - 6 || x / 40 == 3;
        stencil_ui::color::Rgba8(if edge { [40, 44, 58, 255] } else { [236, 190, 84, 255] })
    };
    let mut to = vec![];
    stencil_image::encode_png(wide, high, &(0..wide * high).map(tone).collect::<Vec<_>>(), &mut to).unwrap();
    to
}

/// Where the engine of a PC keeps the one of this step.
fn kept(id: ItemId) -> String {
    format!(r"C:\Users\ada\nova\seen\{}.png", id.0)
}

struct Afar {
    s: Screen,
    talk: ThingId,
    steps: Vec<ItemId>,
    run: RunId,
    all: Vec<Item>,
}

/// A talk on Studio whose agent read so many pictures, and is done.
fn read(many: usize) -> Afar {
    of(many, false, true)
}

fn of(many: usize, room: bool, over: bool) -> Afar {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    let (space, talk) = (WorkspaceId::new(), ThingId::new());
    let host = Host {
        id: HostId::new(),
        name: "Studio".into(),
        system: "windows".into(),
        laptop: false,
        made: None,
        version: "1".into(),
    };
    let nova = if room { ThingId(Default::default()) } else { ThingId::new() };
    let thread = Thing { rev: 1, ..Thing::new(talk, space, Kind::Thread { pick: None }, "Review".into(), 1) };
    let project = Workspace { rev: 1, ..Workspace::new(space, "Shop".into(), None, 1) };
    s.window.nova.act(|d| {
        d.link(ROAD);
        d.hear(ROAD, Down::Welcome { protocol: PROTOCOL, host, start: StartId::new(), nova });
        d.hear(ROAD, Down::Rows { rev: 1, rows: vec![Row::Workspace(project), Row::Thing(thread)], anew: true });
        let no = || No { code: NoCode::Missing, words: String::new() };
        (1..99).for_each(|id| d.hear(ROAD, Down::Got { id, got: Err(no()) }));
        d.go(nova_desk::View::Thing(talk));
    });
    s.run(48.0);
    let mut a = Afar { s, talk, steps: vec![], run: RunId::new(), all: vec![] };
    a.put(ItemId::new(), Body::Words { text: "I'll look at the drawings first.".into(), done: true });
    // Something else was read too, so that there is a line in any case.
    for name in ["notes.md", "prices.md"] {
        let call = Call { tool: Tool::Read, target: name.into(), state: CallState::Done, ..Call::default() };
        a.put(ItemId::new(), Body::Call(call));
    }
    if over {
        a.saw(many);
        a.ends();
    } else {
        let work = nova_model::Work::Read;
        let mark = nova_model::Mark::Working { work };
        let thread = Thing { rev: 2, mark, ..Thing::new(talk, space, Kind::Thread { pick: None }, "Review".into(), 1) };
        a.s.window.nova.act(|d| d.hear(ROAD, Down::Rows { rev: 2, rows: vec![Row::Thing(thread)], anew: false }));
        a.reads(many);
    }
    a
}

impl Afar {
    fn put(&mut self, id: ItemId, body: Body) {
        let n = self.all.len() as u64 + 1;
        let at = crate::nova::now() - 600_000 + n as i64 * 1_000;
        self.all.push(Item { id, thing: self.talk, n, rev: 50, at, run: Some(self.run), stands: None, body });
    }

    fn saw(&mut self, many: usize) {
        for _ in 0..many {
            let id = ItemId::new();
            let (target, picture) = (format!(r"C:\shop\im_{}.png", self.steps.len()), Some(kept(id)));
            let call = Call { tool: Tool::Read, target, state: CallState::Done, picture, ..Call::default() };
            self.put(id, Body::Call(call));
            self.steps.push(id);
        }
    }

    fn hears(&mut self, over: bool) {
        let (thing, items) = (self.talk, self.all.clone());
        self.s.window.nova.act(|d| {
            d.hear(ROAD, Down::Items { thing, rev: 50, items, older: Some(false), anew: true });
            if over {
                d.stand(thing, u64::MAX);
            }
        });
        self.s.run(400.0);
    }

    fn reads(&mut self, many: usize) {
        self.saw(many - self.steps.len());
        self.hears(false);
    }

    fn ends(&mut self) {
        self.put(ItemId::new(), Body::Words { text: "All of them have the same outline.".into(), done: true });
        self.put(ItemId::new(), Body::Ended(Ended { why: Why::Done, took: 34_000, ..Ended::default() }));
        self.hears(true);
        opens_all(&mut self.s);
    }

    fn answers(&mut self, id: u64, got: Result<Got, No>) {
        self.s.window.nova.hear(ROAD, vec![Down::Got { id, got }]);
    }

    fn no(&mut self, id: u64, code: NoCode) {
        self.answers(id, Err(No { code, words: "The picture no longer exists.".into() }));
    }

    fn gives(&mut self, id: u64, at: u64, size: u64, bytes: &[u8]) {
        let piece = BASE64_STANDARD.encode(bytes);
        self.answers(id, Ok(Got::File(FilePiece { path: String::new(), written: 7, size, at, piece })));
    }

    /// Gives all that is asked for, until nothing is. How many that were, and at most how many at once.
    fn gives_all(&mut self) -> (usize, usize) {
        let (mut many, mut most, mut quiet) = (0, 0, 0);
        let began = std::time::Instant::now();
        while quiet < 40 {
            assert!(began.elapsed().as_secs() < 60, "{many} were given, and it asks on");
            let asked = far::asked(&self.s.window.nova);
            (many, most) = (many + asked.len(), most.max(asked.len()));
            // What was given is made small beside the window, and on a full computer that takes longer than all these pictures.
            quiet = if asked.is_empty() && !sees::makes_small(&self.s.window.nova) { quiet + 1 } else { 0 };
            for (id, _) in asked {
                let it = png(480, 300);
                self.gives(id, 0, it.len() as u64, &it);
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
            self.s.run(16.0);
        }
        (many, most)
    }

    /// Presses on the small one at this place and gives it whole.
    fn opens(&mut self, at: usize, bytes: &[u8]) -> ThingId {
        let small = self.s.all(".read-tiny")[at];
        self.s.press_with(small, PointerButton::Primary);
        self.s.until("its place", |s| s.says(".file-size").contains("Loading"));
        let page = self.s.window.nova.desk.tools_of(self.talk)[0];
        self.s.until("a question", |s| far::waits(&s.window.nova, page).is_some());
        let id = far::waits(&self.s.window.nova, page).unwrap();
        self.gives(id, 0, bytes.len() as u64, bytes);
        self.s.until("all of it", |s| s.says(".file-size").contains("1600 by 1000"));
        page
    }

    /// In another tab, and back.
    fn away_for(&mut self, seconds: f64) {
        self.s.press("#new-tab");
        self.s.run(400.0);
        self.s.jump(seconds);
        self.s.run(100.0);
        let talk = self.talk;
        self.s.window.nova.act(|d| d.go(nova_desk::View::Thing(talk)));
    }

    fn tiny(&self) -> usize {
        drawn(&self.s, ".read-tiny .seen-stage")
    }

    fn stands(&mut self) -> Vec<[f32; 4]> {
        self.s.all(".read-shots, .answer").into_iter().map(|it| self.s.rect(it)).collect()
    }
}

#[test]
fn only_those_in_sight_are_asked_for_two_at_a_time_and_nothing_moves_when_they_come() {
    // The last ones stand under the answer before anybody opens its steps, so they are asked for first, and what came for
    // there is not asked for once more by the row. Of two hundred the row shows the first ones, so two more come.
    for (many, shown, under) in [(0, 0, 0), (1, 1, 0), (5, 5, 0), (200, 8, 2)] {
        let mut a = read(many);
        assert_eq!(a.s.all(".read-tiny").len(), shown, "{many}: their room is there at once");
        let (was, asked) = (a.stands(), far::asked(&a.s.window.nova));
        assert_eq!(asked.len(), shown.min(2), "{many}");
        if shown > 1 {
            let newest = [many - 1, many - 2].map(|n| kept(a.steps[n]));
            assert_eq!(asked.iter().map(|it| it.1.clone()).collect::<Vec<_>>(), newest, "from the end");
        }
        assert_eq!(a.gives_all(), (shown + under, shown.min(2)), "{many}: each once");
        assert_eq!((a.tiny(), a.stands()), (shown, was), "{many}");
        // Away and back: they are still here.
        let talk = a.talk;
        a.s.window.nova.act(|d| d.go(nova_desk::View::Control));
        a.s.run(300.0);
        a.s.window.nova.act(|d| d.go(nova_desk::View::Thing(talk)));
        a.s.run(300.0);
        assert_eq!((a.gives_all().0, a.tiny()), (0, shown), "{many}: nothing is asked for twice");
    }
}

/// One that is higher than wide fills its place under the answer with dots of its own.
#[test]
fn a_high_one_of_another_computer_is_sharp_under_the_answer() {
    let mut a = read(1);
    let (id, _) = far::asked(&a.s.window.nova)[0].clone();
    let it = png(300, 480);
    a.gives(id, 0, it.len() as u64, &it);
    a.s.until("the tiny one", |s| drawn(s, ".read-tiny .seen-stage") == 1);
    let all = sees::copies(&a.s.window.nova);
    assert!(all.len() == 2 && all.contains(&[204, 128]), "{all:?}");
}

#[test]
fn one_that_is_gone_is_said_and_one_that_cannot_be_small_is_a_line_that_opens_it() {
    let mut a = read(3);
    let mut left = vec![NoCode::Failed, NoCode::Missing];
    while !left.is_empty() {
        a.s.until("a question", |s| !far::asked(&s.window.nova).is_empty());
        let (id, _) = far::asked(&a.s.window.nova)[0].clone();
        a.no(id, left.remove(0));
        a.s.run(32.0);
    }
    a.gives_all();
    assert_eq!((a.s.all(".read-tiny").len(), a.tiny()), (1, 1));
    assert_eq!(a.s.says(".read-gone"), "1 picture is no longer available", "and the other one is not");
    a.s.press(".told-quiet");
    a.s.run(400.0);
    // Two that are no pictures were read before these.
    let line = a.s.all(".told-line")[4];
    a.s.press_with(line, PointerButton::Primary);
    a.s.until("the third one", |s| s.says(".file-size").starts_with("3 of 3"));
}

#[test]
fn a_nova_that_does_not_know_the_question_leaves_the_line_alone_until_it_is_a_newer_one() {
    let mut a = read(5);
    let (id, _) = far::asked(&a.s.window.nova)[0].clone();
    a.no(id, NoCode::Invalid);
    a.s.run(100.0);
    assert!(a.s.all(".read-tiny, .read-gone").is_empty());
    assert_eq!(a.s.says(".told-quiet"), "Read 7 files");
    let (id, _) = far::asked(&a.s.window.nova)[0].clone();
    a.no(id, NoCode::Invalid);
    a.s.run(100.0);
    assert!(far::asked(&a.s.window.nova).is_empty(), "nobody asks on");
    // It was updated, and comes back.
    let host = a.s.window.nova.desk.computer_at(ROAD).unwrap().name.to_owned();
    a.s.window.nova.act(|d| d.hear(ROAD, Down::Bye { words: String::new() }));
    a.s.run(100.0);
    assert!(a.s.all(".read-tiny").len() == 5 && far::asked(&a.s.window.nova).is_empty(), "{host} is offline");
}

/// Large it comes in pieces. An arrow goes on to the next one, and what still comes for the one before is not shown there.
#[test]
fn large_it_comes_with_a_press_and_who_goes_back_waits_for_nothing() {
    let mut a = read(3);
    a.gives_all();
    let first = a.s.all(".read-tiny")[0];
    a.s.press_with(first, PointerButton::Primary);
    let foot = |s: &Screen| s.says(".file-size");
    a.s.until("its place", |s| foot(s) == "1 of 3Loading");
    assert_eq!((a.s.says(".file-line b"), a.s.says(".tool-name")), ("im_0.png".into(), "im_0.png".into()));
    let page = a.s.window.nova.desk.tools_of(a.talk)[0];
    let waits = move |s: &Screen| far::waits(&s.window.nova, page);
    a.s.until("a question", |s| waits(s).is_some());
    let (one, two) = (png(1600, 1000), png(900, 1200));
    let id = waits(&a.s).unwrap();
    a.gives(id, 0, one.len() as u64, &one[..100]);
    // The line breaks here. What has come stays, and only the rest is asked for.
    let id = waits(&a.s).unwrap();
    a.gives(id, 100, one.len() as u64, &one[100..]);
    a.s.until("all of it", |s| foot(s) == "1 of 31600 by 1000");
    a.s.key(Key::Right, NONE);
    a.s.until("the next one is asked for", |s| foot(s) == "2 of 3Loading" && waits(s).is_some());
    let late = waits(&a.s).unwrap();
    a.s.key(Key::Right, NONE);
    a.s.until("the last one", |s| foot(s) == "3 of 3Loading" && waits(s).is_some_and(|it| it != late));
    a.gives(late, 0, two.len() as u64, &two);
    a.s.run(200.0);
    assert_eq!(foot(&a.s), "3 of 3Loading", "that is another one");
    let asked = waits(&a.s);
    a.s.key(Key::Left, NONE);
    a.s.until("back", |s| foot(s) == "2 of 3Loading" && waits(s).is_some_and(|it| Some(it) != asked));
    a.s.key(Key::Left, NONE);
    a.s.until("it is still here", |s| foot(s) == "1 of 31600 by 1000");
    a.s.run(2_500.0);
    assert_eq!(waits(&a.s), None, "and nobody asks whether it was written again");
    a.s.press("[aria-label=\"Copy picture\"]");
    a.s.until("it is copied", |s| s.text().contains("Picture copied"));
    a.s.key(Key::Escape, Modifiers::default());
    a.s.until("it is closed", |s| s.all(".file-picture").is_empty());
}

/// The keys stay with the picture whatever comes of it: past one that is gone, and back to one that is here.
#[test]
fn the_arrows_go_past_one_that_is_gone_and_back_from_one_that_is_away() {
    let mut a = read(4);
    a.gives_all();
    let (foot, one) = (|s: &Screen| s.says(".file-size"), png(1600, 1000));
    let page = a.opens(0, &one);
    let waits = move |s: &Screen| far::waits(&s.window.nova, page);
    a.s.key(Key::Right, NONE);
    a.s.until("the second is asked for", |s| foot(s).starts_with("2 of 4") && waits(s).is_some());
    let id = waits(&a.s).unwrap();
    a.no(id, NoCode::Missing);
    a.s.run(100.0);
    assert_eq!(foot(&a.s), "2 of 4This picture is no longer available");
    a.s.run(2_500.0);
    std::thread::sleep(std::time::Duration::from_millis(2_100));
    a.s.run(100.0);
    assert_eq!(waits(&a.s), None, "nobody asks for it again");
    a.s.key(Key::Right, NONE);
    a.s.until("the third", |s| foot(s) == "3 of 4Loading" && waits(s).is_some());
    a.s.key(Key::Left, NONE);
    a.s.until("the first, past the one that is gone", |s| foot(s) == "1 of 41600 by 1000");
    a.s.window.nova.act(|d| d.hear(ROAD, Down::Bye { words: String::new() }));
    a.s.run(100.0);
    a.s.key(Key::Right, NONE);
    a.s.until("the third is away", |s| foot(s) == "3 of 4Its computer is offline");
    a.s.key(Key::Left, NONE);
    a.s.until("the first is here", |s| foot(s) == "1 of 41600 by 1000");
}

#[test]
fn who_goes_quickly_to_and_fro_sees_each_as_it_is() {
    let mut a = read(2);
    a.gives_all();
    let foot = |s: &Screen| s.says(".file-size");
    let page = a.opens(0, &png(1600, 1000));
    a.s.key(Key::Right, NONE);
    a.s.until("the second is asked for", |s| {
        foot(s).starts_with("2 of 2") && far::waits(&s.window.nova, page).is_some()
    });
    let (id, two) = (far::waits(&a.s.window.nova, page).unwrap(), png(900, 1200));
    a.gives(id, 0, two.len() as u64, &two);
    a.s.until("both are here", |s| foot(s) == "2 of 2900 by 1200");
    // Both are read, and the page is at the first again when the second is done. That one was seen by nobody.
    for _ in 0..8 {
        let nova = &mut a.s.window.nova;
        for back in [true, false] {
            crate::files::steps(nova, page, back);
            far::looks(nova, page);
        }
        crate::files::steps(nova, page, true);
        std::thread::sleep(std::time::Duration::from_millis(250));
        a.s.frame();
        crate::files::steps(&mut a.s.window.nova, page, false);
        a.s.until("the second, not the first under its name", |s| foot(s) == "2 of 2900 by 1200");
        a.s.run(48.0);
        assert_eq!(foot(&a.s), "2 of 2900 by 1200");
    }
    for _ in 0..12 {
        // Not a picture passes between them, so both are read at once.
        crate::files::steps(&mut a.s.window.nova, page, true);
        a.s.frame();
        crate::files::steps(&mut a.s.window.nova, page, false);
        a.s.until("the second again", |s| foot(s) == "2 of 2900 by 1200");
    }
}

/// Nobody sees it for ten minutes, and it is let go. Whoever comes back sees it again.
#[test]
fn a_large_one_is_there_again_after_a_while_in_another_tab() {
    let mut a = read(2);
    a.gives_all();
    let one = png(1600, 1000);
    let page = a.opens(0, &one);
    a.away_for(601.0);
    a.s.until("it is there again", |s| s.says(".file-size") == "1 of 21600 by 1000");
    assert_eq!(far::waits(&a.s.window.nova, page), None);
}

/// The answer about the one before comes after the press and before the page asked for the next one.
#[test]
fn a_late_no_is_not_about_the_next_one() {
    let mut a = read(3);
    a.gives_all();
    let page = a.opens(0, &png(1600, 1000));
    a.s.key(Key::Right, NONE);
    a.s.until("the second is asked for", |s| far::waits(&s.window.nova, page).is_some());
    let id = far::waits(&a.s.window.nova, page).unwrap();
    crate::files::steps(&mut a.s.window.nova, page, false);
    a.no(id, NoCode::Missing);
    a.s.until("the third", |s| {
        s.says(".file-size") == "3 of 3Loading" && far::waits(&s.window.nova, page).is_some_and(|it| it != id)
    });
    assert!(a.s.all(".read-gone").is_empty());
}

/// What is said in the place of a picture is let go as a picture is, and said again.
#[test]
fn one_that_is_gone_says_so_again_after_a_while() {
    let mut a = read(3);
    a.gives_all();
    let page = a.opens(0, &png(1600, 1000));
    a.s.key(Key::Right, NONE);
    a.s.until("the second is asked for", |s| far::waits(&s.window.nova, page).is_some());
    let id = far::waits(&a.s.window.nova, page).unwrap();
    a.no(id, NoCode::Missing);
    let gone = |s: &Screen| s.says(".file-size") == "2 of 3This picture is no longer available";
    a.s.until("it is gone", gone);
    // The first time the words are its computer's, and from then on they are the same each time.
    for _ in 0..2 {
        a.away_for(601.0);
        a.s.until("it says so again", gone);
    }
    // The keys are in the box after another tab, as with every picture. The arrow beside it is not.
    a.s.press(".file-back");
    // This one was let go in that time too, so it comes once more.
    a.s.until("and the arrow goes on", |s| {
        s.says(".file-size") == "1 of 3Loading" && far::waits(&s.window.nova, page).is_some()
    });
    let (id, one) = (far::waits(&a.s.window.nova, page).unwrap(), png(1600, 1000));
    a.gives(id, 0, one.len() as u64, &one);
    a.s.until("it is there", |s| s.says(".file-size") == "1 of 31600 by 1000");
}

/// The computer was taken away while two were on their way, and is there again under the same name.
#[test]
fn a_road_that_was_taken_away_has_no_question_open() {
    let mut a = read(3);
    let asked = far::asked(&a.s.window.nova);
    assert_eq!(asked.len(), 2);
    far::ended(&mut a.s.window.nova, ROAD);
    a.s.run(100.0);
    let again = far::asked(&a.s.window.nova);
    assert!(again.len() == 2 && again.iter().all(|it| !asked.contains(it)), "{asked:?} {again:?}");
    a.gives_all();
    assert_eq!(a.tiny(), 3);
}

/// In a tab of its own the arrows go through the same turn, and Escape closes no tab.
#[test]
fn as_a_tab_it_goes_on_through_the_turn() {
    let mut a = read(3);
    a.gives_all();
    a.opens(0, &png(1600, 1000));
    a.s.press(".file-line [aria-label=\"Open as a tab\"]");
    a.s.until("as a tab", |s| s.window.nova.desk.tab().is_some_and(|it| it.views().len() == 1));
    a.s.until("one of its turn", |s| s.says(".file-size").starts_with("1 of 3"));
    a.s.press("[aria-label=\"Next picture\"]");
    a.s.until("the next one", |s| s.says(".file-size").starts_with("2 of 3"));
    let tabs = a.s.window.nova.desk.tabs().len();
    a.s.run(50.0);
    a.s.key(Key::Escape, NONE);
    a.s.run(100.0);
    assert_eq!(a.s.window.nova.desk.tabs().len(), tabs);
}

/// "What runs shows live under its line: a page or a picture a small picture" (LEAD, 30 December, #730). So each that it reads is
/// asked for while it works, once, and not again when the turn is over.
#[test]
fn each_picture_it_reads_is_asked_for_once_and_stands_under_its_step() {
    let mut a = of(1, false, false);
    a.reads(2);
    a.s.run(300.0);
    // One stands there and the others are in the line that counts, which opens into them (99, #743).
    assert_eq!(a.s.each(".told-now:not(.bye)").len(), 1, "{}", a.s.text());
    a.s.press(".told-quiet");
    a.s.run(300.0);
    assert_eq!(a.gives_all().0, 2);
    a.s.until("both are tiny", |s| drawn(s, ".read-tiny .seen-stage") == 2);
    a.ends();
    a.s.until("both are tiny", |s| drawn(s, ".read-tiny .seen-stage") == 2);
    assert_eq!(a.gives_all().0, 0, "they are here");
}

/// Its engine leaves the pictures out of what a guest gets. If one came all the same, nobody asks for it.
#[test]
fn a_guest_asks_for_none() {
    let mut a = of(3, true, true);
    a.s.run(300.0);
    assert!(a.s.window.nova.desk.computer_for(a.talk).unwrap().room);
    assert!(a.s.all(".read-tiny, .read-gone").is_empty());
    assert!(far::asked(&a.s.window.nova).is_empty() && sees::copies(&a.s.window.nova).is_empty());
}

/// On a slow line: the small ones come one after the other, a press opens one, and it comes whole.
#[test]
#[ignore = "pictures to look at"]
fn film_of_what_an_agent_saw_on_another_computer() {
    let Some(folder) = std::env::var_os("NOVA_PICTURES").map(std::path::PathBuf::from) else { return };
    std::fs::create_dir_all(&folder).unwrap();
    let mut a = read(5);
    a.s.window.ui.set_viewport(1100.0, 700.0, 2.0);
    let policy = a.s.window.ui.frame_policy();
    a.s.window.ui.set_frame_policy(stencil_ui::anim::FramePolicy { interacting: true, ..policy });
    a.s.over_nothing();
    let mut n = 0;
    let mut films = |s: &mut Screen, many: usize| {
        for _ in 0..many {
            s.pictures.invalidate();
            s.frame_at(s.now + 1000.0 / 120.0);
            s.picture(&folder.join(format!("{n:04}.png")));
            n += 1;
        }
    };
    films(&mut a.s, 30);
    while let Some((id, _)) = far::asked(&a.s.window.nova).first().cloned() {
        let it = png(480, 300);
        a.gives(id, 0, it.len() as u64, &it);
        films(&mut a.s, 24);
    }
    let first = a.s.all(".read-tiny")[0];
    a.s.press_with(first, PointerButton::Primary);
    films(&mut a.s, 60);
    let page = a.s.window.nova.desk.tools_of(a.talk)[0];
    a.s.until("a question", |s| far::waits(&s.window.nova, page).is_some());
    let (id, it) = (far::waits(&a.s.window.nova, page).unwrap(), png(1600, 1000));
    a.gives(id, 0, it.len() as u64, &it);
    films(&mut a.s, 60);
}

/// What its agent shows, as the engine there writes it.
fn shows(a: &mut Afar, urls: &[&str]) {
    a.put(ItemId::new(), Body::Words { text: String::new(), done: true });
    let mut it = serde_json::to_value(a.all.pop().unwrap()).unwrap();
    it["body"]["words"]["made"] = serde_json::json!({ "urls": urls });
    a.all.push(serde_json::from_value(it).unwrap());
    a.hears(false);
}

const SHOWN: &str = "file:///C:/shop/target/tea.png";

#[test]
fn what_an_agent_shows_on_another_computer_is_a_card_while_it_works() {
    let mut a = of(0, false, false);
    a.put(ItemId::new(), Body::Words { text: "The first one is there.".into(), done: true });
    shows(&mut a, &[SHOWN]);
    a.put(ItemId::new(), Body::Words { text: "I draw the next.".into(), done: true });
    a.hears(false);
    assert_eq!((a.s.each(".made-name"), a.s.all(".row-made").len()), (vec!["tea.png".to_owned()], 1));
    a.s.press(".made-go");
    // Its computer says first which file that is.
    let (id, it) = (far::tests::opening(&a.s), png(400, 300));
    let gives = |a: &mut Afar, id: u64, to: usize| {
        let (path, piece) = (r"C:\shop\target\tea.png".into(), BASE64_STANDARD.encode(&it[..to]));
        a.answers(id, Ok(Got::File(FilePiece { path, written: 7, size: it.len() as u64, at: 0, piece })));
    };
    gives(&mut a, id, 0);
    a.s.until("its place beside the talk", |s| !s.window.nova.desk.tools_of(a.talk).is_empty());
    let page = a.s.window.nova.desk.tools_of(a.talk)[0];
    a.s.until("a question", |s| far::waits(&s.window.nova, page).is_some());
    let id = far::waits(&a.s.window.nova, page).unwrap();
    gives(&mut a, id, it.len());
    a.s.until("all of it", |s| s.says(".file-size") == "400 by 300");
}

/// For who looks at them.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_what_an_agent_shows_on_another_computer() {
    let takes = |s: &mut Screen, name: &str| {
        for (look, wide, high) in
            [("black", 1440.0, 900.0), ("black", 480.0, 800.0), ("night", 1440.0, 900.0), ("night", 480.0, 800.0)]
        {
            s.window.nova.act(|d| _ = d.set("frame", look));
            s.still_at(&format!("afar-{name}-{look}-{wide}"), wide, high);
        }
    };
    let all = [SHOWN, "file:///C:/shop/target/proof/index.html"];
    let mut a = of(0, false, false);
    a.put(ItemId::new(), Body::Words { text: "The first ones are there.".into(), done: true });
    shows(&mut a, &all);
    a.put(ItemId::new(), Body::Words { text: "I draw the next.".into(), done: true });
    a.hears(false);
    takes(&mut a.s, "1-at-work");
    let at = a.all.len() - 2;
    a.all[at].body = Body::Words { text: String::new(), done: true };
    a.put(ItemId::new(), Body::Words { text: "All is done.".into(), done: true });
    let made = all.map(str::to_owned).to_vec();
    a.put(ItemId::new(), Body::Ended(Ended { why: Why::Done, took: 34_000, made, ..Ended::default() }));
    a.hears(true);
    takes(&mut a.s, "2-ended");
}

/// For who looks at them.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_what_an_agent_saw_on_another_computer() {
    for frame in ["night", "ultra"] {
        let mut a = read(5);
        a.s.window.nova.act(|d| _ = d.set("frame", frame));
        let shoots = |s: &mut Screen, name: &str| {
            for (wide, high) in [(1440.0, 900.0), (860.0, 800.0), (480.0, 800.0)] {
                s.still_at(&format!("afar-{frame}-{name}-{wide}"), wide, high);
            }
            s.window.ui.set_viewport(1440.0, 900.0, 2.0);
            s.run(300.0);
        };
        shoots(&mut a.s, "1-comes");
        a.gives_all();
        shoots(&mut a.s, "2-there");
        let first = a.s.all(".read-tiny")[0];
        a.s.press_with(first, PointerButton::Primary);
        a.s.until("its place", |s| s.says(".file-size").contains("Loading"));
        shoots(&mut a.s, "3-on-the-way");
        let page = a.s.window.nova.desk.tools_of(a.talk)[0];
        a.s.until("a question", |s| far::waits(&s.window.nova, page).is_some());
        let (id, it) = (far::waits(&a.s.window.nova, page).unwrap(), png(1600, 1000));
        a.gives(id, 0, it.len() as u64, &it);
        a.s.until("all of it", |s| s.says(".file-size").contains("1600 by 1000"));
        shoots(&mut a.s, "4-large");
    }
}

/// What lies there can be read there: Nova on this computer says so, and one on that computer takes it as it is.
#[test]
fn a_file_of_another_computer_goes_only_to_who_works_there() {
    use crate::gives::{Below, files::Files};
    use crate::table::Taken;
    let a = read(1);
    let link = r"C:\Users\ada\shop\week.txt";
    let nova = &a.s.window.nova;
    let it = Files::of(nova, a.talk, link).unwrap();
    assert_eq!(it.name(), "week.txt");
    let r = [0.0, 0.0, 200.0, 30.0];
    let says = |at: Below| it.over(nova, &at, None).map(|it| it.says);
    assert_eq!(says(Below::Nova(r)).as_deref(), Some("On another computer"));
    assert_eq!(says(Below::Line(a.talk, r)).as_deref(), Some("Send to Review"));
    assert_eq!(says(Below::Empty(r)), None, "a new session begins on this computer");
}
