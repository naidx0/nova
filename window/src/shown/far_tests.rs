//! The pictures of an answer that was written on another computer of the person. Nobody stands at the end of that road but
//! the test.

use std::collections::HashSet;

use base64::prelude::{BASE64_STANDARD, Engine};
use nova_model::{Body, Down, Ended, FilePiece, Get, Got, HostId, Item, ItemId, No, NoCode, RunId, ThingId, Up, Why};
use stencil_ui::{NodeId, PointerButton};

use crate::files::Stage;
use crate::files::beside_tests::{comes_back, goes_away};
use crate::files::far::tests::there;
use crate::tests::Screen;

const ROAD: &str = "other";
const AWAY: &str = "On Studio, which is offline";

fn png(wide: u32, high: u32) -> Vec<u8> {
    tinted(wide, high, [236, 190, 84, 255])
}

fn tinted(wide: u32, high: u32, ground: [u8; 4]) -> Vec<u8> {
    let tone = |at: u32| {
        let (x, y) = (at % wide, at / wide);
        let edge = x < 6 || y < 6 || x >= wide - 6 || y >= high - 6 || x / 40 == 3;
        stencil_ui::color::Rgba8(if edge { [40, 44, 58, 255] } else { ground })
    };
    let mut to = vec![];
    stencil_image::encode_png(wide, high, &(0..wide * high).map(tone).collect::<Vec<_>>(), &mut to).unwrap();
    to
}

struct Afar {
    s: Screen,
    talk: ThingId,
    host: HostId,
    over: HashSet<u64>,
    rows: Vec<Item>,
}

/// A talk on Studio with this as its answer.
fn afar(text: &str) -> Afar {
    of(text, ThingId::new())
}

fn of(text: &str, nova: ThingId) -> Afar {
    let (mut s, talk) = there(ThingId::new(), nova);
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    let host = s.window.nova.desk.host_on(ROAD).unwrap();
    let mut a = Afar { s, talk, host, over: HashSet::new(), rows: vec![] };
    a.says(text);
    a
}

impl Afar {
    fn says(&mut self, text: &str) {
        self.comes(text);
        self.s.run(400.0);
    }

    /// It is in the talk, and nobody has seen it yet.
    fn comes(&mut self, text: &str) {
        self.comes_with(text, vec![]);
    }

    /// With these files, of which the last words name one.
    fn comes_with(&mut self, text: &str, made: Vec<String>) {
        let run = RunId::new();
        let ended = Ended { why: Why::Done, took: 34_000, made, ..Ended::default() };
        for body in [Body::Words { text: text.into(), done: true }, Body::Ended(ended)] {
            let n = self.rows.len() as u64 + 1;
            let at = crate::nova::now() - 600_000 + n as i64 * 1_000;
            let (id, thing) = (ItemId::new(), self.talk);
            self.rows.push(Item { id, thing, n, rev: 5, at, run: Some(run), stands: None, body });
        }
        let (thing, items) = (self.talk, self.rows.clone());
        self.s.window.nova.act(|d| {
            d.hear(ROAD, Down::Items { thing, rev: 5, items, older: Some(false), anew: true });
            d.stand(thing, u64::MAX);
        });
    }

    /// What was asked for and has no answer yet.
    fn asks(&self) -> Vec<(u64, Get)> {
        let one = |up: &Up| match up {
            Up::Get { id, get: get @ (Get::Picture { .. } | Get::File { .. }) } if !self.over.contains(id) => {
                Some((*id, get.clone()))
            }
            _ => None,
        };
        self.s.window.nova.asked.iter().filter_map(one).collect()
    }

    fn names(&self) -> Vec<String> {
        self.asks()
            .into_iter()
            .map(|(_, get)| match get {
                Get::Picture { name, .. } | Get::File { name, .. } => name,
                _ => unreachable!(),
            })
            .collect()
    }

    /// The question that comes next.
    fn asked(&mut self) -> (u64, Get) {
        let over = self.over.clone();
        self.s.until("a question", |s| {
            s.window.nova.asked.iter().any(
                |up| matches!(up, Up::Get { id, get: Get::Picture { .. } | Get::File { .. } } if !over.contains(id)),
            )
        });
        self.asks().remove(0)
    }

    fn hears(&mut self, id: u64, got: Result<Got, No>) {
        self.over.insert(id);
        self.s.window.nova.hear(ROAD, vec![Down::Got { id, got }]);
        self.s.run(48.0);
    }

    fn no(&mut self, id: u64, code: NoCode) {
        self.hears(id, Err(No { code, words: "Something about it.".into() }));
    }

    fn gives(&mut self, id: u64, at: u64, size: u64, bytes: &[u8]) {
        let piece = BASE64_STANDARD.encode(bytes);
        self.hears(id, Ok(Got::File(FilePiece { path: "/shop/a.png".into(), written: 7, size, at, piece })));
    }

    fn gives_whole(&mut self, id: u64, bytes: &[u8]) {
        self.gives(id, 0, bytes.len() as u64, bytes);
    }

    /// Swipes the row to this end of it.
    fn swipes(&mut self, end: bool) {
        let row = self.s.one(".part-row");
        let to = if end { self.s.window.ui.max_scroll(row).x } else { 0.0 };
        self.s.window.ui.set_scroll(row, to, 0.0);
        self.s.run(100.0);
    }

    fn stand(&self) -> usize {
        stand(&self.s)
    }

    fn gone(&self) -> usize {
        self.s.all(".part-shot.is-gone").len()
    }

    fn says_why(&self) -> Vec<String> {
        self.s.each(".part-shot").into_iter().filter(|it| !it.is_empty()).collect()
    }
}

/// How many are drawn in their places.
fn stand(s: &Screen) -> usize {
    let whole = |it: &NodeId| s.window.ui.painted::<Stage>(*it).is_some();
    s.all(".part-shot").iter().filter(|it| whole(it)).count()
}

#[test]
fn the_pictures_of_an_answer_come_from_the_computer_of_its_agent_as_large_as_their_places() {
    let mut a = afar("```pictures\nshots/one.png | Night\n```\n\n```compare\n/shop/was.png\n/shop/is.png\n```\n");
    assert_eq!((a.s.all(".part-shot").len(), a.gone(), a.stand()), (3, 0, 0));
    let mut seen = vec![];
    while seen.len() < 3 {
        let (id, get) = a.asked();
        let Get::Picture { thing, name, dots } = get else { panic!("the whole file: {get:?}") };
        assert_eq!(thing, a.talk);
        seen.push((name, dots));
        a.gives_whole(id, &png(480, 300));
        let many = seen.len();
        a.s.until("it stands there", |s| stand(s) == many);
    }
    seen.sort();
    let (row, both) = ([720, 300], [1_600, 1_040]);
    let wants = [("/shop/is.png", both), ("/shop/was.png", both), ("shots/one.png", row)];
    assert_eq!(seen, wants.map(|(name, dots)| (name.to_owned(), dots)));
    a.s.run(300.0);
    assert_eq!((a.asks().len(), a.gone()), (0, 0), "each once");
    let place = a.s.rect(a.s.one(".part-open .part-shot"));
    assert_eq!(place[2..], [240.0, 150.0]);
    // Large it is a file like any other of that computer.
    a.s.press(".part-open");
    let (_, get) = a.asked();
    assert!(matches!(&get, Get::File { name, .. } if name == "shots/one.png"), "{get:?}");
}

/// The line between the two is pulled, so each opens large by its name under it.
#[test]
fn each_of_a_comparison_opens_large_by_its_name() {
    let mut a = afar("```compare\n/shop/was.png | Last week\n/shop/is.png\n```\n");
    let names = |a: &Afar| a.s.all(".part-ends button:not([disabled])");
    assert!(names(&a).is_empty(), "nothing is there yet");
    for many in 1..=2 {
        let (id, _) = a.asked();
        a.gives_whole(id, &png(480, 300));
        a.s.until("it stands there", |s| stand(s) == many);
    }
    a.s.run(100.0);
    assert_eq!(names(&a).len(), 2);
    let second = names(&a)[1];
    a.s.press_with(second, PointerButton::Primary);
    let (_, get) = a.asked();
    assert!(matches!(&get, Get::File { name, .. } if name == "/shop/is.png"), "{get:?}");
}

/// Two are on their way at once, and of forty in a row only those that somebody sees.
#[test]
fn of_forty_pictures_only_those_in_sight_come_two_at_a_time() {
    let names: Vec<_> = (0..40).map(|n| format!("/shop/{n}.png")).collect();
    let mut a = afar(&format!("```pictures\n{}\n```\n", names.join("\n")));
    let mut came = vec![];
    let mut all = |a: &mut Afar| {
        let mut quiet = 0;
        while quiet < 40 {
            let asked = a.asks();
            assert!(asked.len() <= 2, "{} at once", asked.len());
            quiet = if asked.is_empty() && stand(&a.s) == came.len() { quiet + 1 } else { 0 };
            for ((id, _), name) in asked.into_iter().zip(a.names()) {
                came.push(name);
                a.gives_whole(id, &png(480, 300));
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
            a.s.run(16.0);
        }
        came.clone()
    };
    let first = all(&mut a);
    assert!((2..8).contains(&first.len()) && first.contains(&names[0]), "{first:?}");
    a.swipes(true);
    let then = all(&mut a);
    assert!(then.len() < 16 && then.contains(&names[39]) && !then.contains(&names[20]), "{then:?}");
    a.swipes(false);
    let last = all(&mut a);
    assert_eq!((last.len(), last.iter().collect::<HashSet<_>>().len()), (then.len(), then.len()), "nothing twice");
}

/// More than are kept here, and none of them is there any more. Who swipes back is not a reason to ask on and on.
#[test]
fn forty_that_are_gone_are_not_asked_for_without_end() {
    let lines: String = (0..40).map(|n| format!("/shop/{n}.png\n")).collect();
    let mut a = afar(&format!("```pictures\n{lines}```\n"));
    let answers = |a: &mut Afar| {
        let mut many = 0;
        for _ in 0..30 {
            for (id, _) in a.asks() {
                a.no(id, NoCode::Missing);
                many += 1;
            }
            a.s.run(16.0);
        }
        many
    };
    let row = a.s.one(".part-row");
    let end = a.s.window.ui.max_scroll(row).x;
    let mut many = answers(&mut a);
    for n in 1..=20 {
        a.s.window.ui.set_scroll(row, end * n as f32 / 20.0, 0.0);
        a.s.run(100.0);
        many += answers(&mut a);
    }
    assert_eq!(many, 40, "each once");
    a.swipes(false);
    let again = answers(&mut a);
    assert!(again <= 8, "at most once for each in sight: {again}");
    assert_eq!(answers(&mut a), 0, "then nobody asks on");
}

/// Another computer answers on this road now, and will never say what was asked of the one before it.
#[test]
fn a_computer_that_took_the_place_of_another_keeps_no_picture_waiting() {
    let mut a = afar("```pictures\n/shop/one.png\n/shop/two.png\n```\n");
    a.asked();
    let old: Vec<_> = a.asks().into_iter().map(|it| it.0).collect();
    assert_eq!(old.len(), 2);
    a.over.extend(old);
    comes_back(&mut a.s, nova_model::HostId::new());
    a.s.run(100.0);
    comes_back(&mut a.s, a.host);
    let (id, _) = a.asked();
    a.gives_whole(id, &png(480, 300));
    a.s.until("it stands there", |s| stand(s) == 1);
}

#[test]
fn one_whose_computer_is_away_says_where_it_lies_and_comes_by_itself() {
    let mut a = afar("Good");
    a.comes("```pictures\n/shop/one.png | Night\n```\n");
    goes_away(&mut a.s);
    a.s.run(400.0);
    assert_eq!((a.says_why(), a.gone(), a.asks().len()), (vec![AWAY.to_owned()], 0, 0));
    a.s.shots("pictures-afar-away", &[(1440.0, 900.0), (480.0, 900.0)], 500.0);
    comes_back(&mut a.s, a.host);
    let (id, _) = a.asked();
    assert_eq!(a.says_why(), [""; 0], "it is on its way");
    a.gives_whole(id, &png(480, 300));
    a.s.until("it stands there", |s| stand(s) == 1);
    // It goes again. What somebody saw stays while the talk is open, also after a while in another tab.
    goes_away(&mut a.s);
    a.s.run(300.0);
    assert_eq!((a.stand(), a.says_why().len(), a.gone()), (1, 0, 0));
    a.s.press("#new-tab");
    a.s.run(400.0);
    a.s.jump(crate::lately::STAYS + 60.0);
    a.s.run(100.0);
    let talk = a.talk;
    a.s.window.nova.act(|d| d.go(nova_desk::View::Thing(talk)));
    a.s.run(400.0);
    assert_eq!((a.stand(), a.says_why().len(), a.gone()), (1, 0, 0));
    let shot = a.s.one(".part-shot");
    assert!(!a.s.window.ui.painted::<Stage>(shot).unwrap().is_tiny, "all of it");
}

/// No line to it comes about for a minute, and nobody knows why. It may be awake.
#[test]
fn one_whose_computer_only_does_not_answer_does_not_say_that_it_is_away() {
    let mut a = afar("Good");
    a.comes("```pictures\n/shop/one.png | Night\n```\n");
    a.s.window.nova.hear(ROAD, vec![Down::Bye { words: nova_model::COMING.into() }]);
    a.s.run(400.0);
    assert_eq!(a.says_why(), [""; 0], "a line is made, and nothing is known yet");
    let now = crate::nova::now();
    a.s.window.nova.act(|d| {
        d.time(now);
        (0..14).for_each(|n| d.time(now + n * 5_000));
    });
    a.s.run(400.0);
    assert_eq!(a.says_why(), ["On Studio, which isn't responding"]);
    comes_back(&mut a.s, a.host);
    let (id, _) = a.asked();
    a.gives_whole(id, &png(480, 300));
    a.s.until("it stands there", |s| stand(s) == 1);
}

/// The line broke while one was on its way. It is not asked for a second time beside the first.
#[test]
fn one_that_was_on_its_way_when_the_line_broke_still_comes() {
    let mut a = afar("```pictures\n/shop/one.png\n```\n");
    let (id, _) = a.asked();
    goes_away(&mut a.s);
    a.s.run(300.0);
    assert_eq!((a.says_why(), a.gone()), (vec![AWAY.to_owned()], 0));
    // The link asks again by itself, under the same number.
    comes_back(&mut a.s, a.host);
    a.s.run(300.0);
    assert_eq!((a.asks().len(), a.says_why().len()), (1, 0));
    a.gives_whole(id, &png(480, 300));
    a.s.until("it stands there", |s| stand(s) == 1);
}

#[test]
fn only_its_own_computer_says_that_one_is_gone() {
    let mut a = afar("```pictures\n/shop/one.png\n/shop/notes.png\n```\n");
    let (id, _) = a.asked();
    a.no(id, NoCode::Missing);
    assert_eq!((a.gone(), a.says_why().len()), (1, 0));
    let (id, _) = a.asked();
    a.no(id, NoCode::Failed);
    assert_eq!((a.gone(), a.says_why()), (1, vec!["Can't show this as an image".to_owned()]));
    a.s.run(300.0);
    assert!(a.asks().is_empty(), "nobody asks on");
}

/// Nova 0.0.11 there: the file comes as it is, in pieces, and is made small here.
#[test]
fn from_a_nova_before_this_question_the_whole_file_comes_and_is_made_small_here() {
    let mut a = afar("```pictures\n/shop/one.png\n/shop/two.png\n/shop/notes.png\n/shop/wall.png\n```\n");
    // All four are in sight from here.
    a.swipes(true);
    let whole = png(1_600, 1_000);
    let (one, two) = (a.asked(), a.asks()[1].clone());
    a.no(one.0, NoCode::Invalid);
    a.no(two.0, NoCode::Invalid);
    let mut left = 4;
    while left > 0 {
        assert!(a.asks().len() <= 2);
        let (id, get) = a.asked();
        let Get::File { name, at, .. } = get else { panic!("it is not asked this again: {get:?}") };
        match &*name {
            // Too large to come only for its place. A press still brings it.
            "/shop/wall.png" => a.gives(id, 0, 9 << 20, &whole[..1_000]),
            "/shop/notes.png" => a.gives(id, 0, 7 << 20, b"nobody else"),
            _ => {
                let end = whole.len().min(at as usize + whole.len() / 2 + 1);
                a.gives(id, at, whole.len() as u64, &whole[at as usize..end]);
                if end < whole.len() {
                    continue;
                }
            }
        }
        left -= 1;
    }
    a.s.until("two stand there", |s| stand(s) == 2);
    assert_eq!(super::pictures::copies(&a.s.window.nova), [[480, 300]; 2]);
    let why = ["Can't show this as an image", "Large file. Click to load"];
    assert_eq!((a.says_why(), a.gone()), (why.map(str::to_owned).to_vec(), 0));
    assert!(a.asks().is_empty());
    a.s.press_with(a.s.all(".part-open")[3], PointerButton::Primary);
    assert!(matches!(a.asked().1, Get::File { name, .. } if name == "/shop/wall.png"));
}

/// Its engine knows the question, and cannot make this one small.
#[test]
fn a_picture_that_is_not_made_small_there_comes_whole() {
    let mut a = afar("```pictures\n/shop/moves.gif\n```\n");
    let (id, _) = a.asked();
    let whole = png(900, 600);
    a.gives(id, 0, whole.len() as u64, b"");
    let (id, get) = a.asked();
    assert!(matches!(get, Get::File { at: 0, .. }), "{get:?}");
    a.gives_whole(id, &whole);
    a.s.until("it stands there", |s| stand(s) == 1);
}

/// Of a room that somebody shared, only its owner has the files.
#[test]
fn a_shared_room_is_never_asked_for_a_picture() {
    let mut a = of("```pictures\n/shop/one.png\n```\n", ThingId(Default::default()));
    a.s.run(500.0);
    assert_eq!((a.asks().len(), a.gone()), (0, 0));
    assert_eq!(a.says_why(), ["The owner needs to share it"]);
}

/// `NOVA_PICTURES=<folder>`: as one sees them at the other computer.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_pictures_from_afar() {
    let text = "The till is calmer now, and nothing else moved:\n\n```compare\ntitle The till\n/shop/was.png | Last week\n/shop/is.png | Now\n```\n\nAll of them:\n\n```pictures\n/shop/one.png | Night, 1200\n/shop/two.png | Black, 1200\n/shop/gone.png | An older one\n/shop/three.png | Narrow\n```\n";
    let mut a = afar(text);
    let mut left = 6;
    while left > 0 {
        let (id, get) = match a.asks().into_iter().next() {
            Some(it) => it,
            // Before this change nobody asks.
            None if left == 6 => break,
            None => {
                a.swipes(true);
                a.asked()
            }
        };
        let Get::Picture { name, dots, .. } = get else { panic!("{get:?}") };
        match name.trim_start_matches("/shop/") {
            "gone.png" => a.no(id, NoCode::Missing),
            "was.png" => a.gives_whole(id, &tinted(1_440, 900, [150, 160, 172, 255])),
            "three.png" => a.gives_whole(id, &png(200, 300)),
            _ => a.gives_whole(id, &png(dots[0].min(1_440), dots[1].min(900))),
        }
        left -= 1;
    }
    // They are read beside the window, and the large ones take a while.
    if left == 0 {
        a.s.until("all five stand there", |s| stand(s) == 5);
        a.swipes(true);
        a.s.run(600.0);
        a.s.shots("pictures-afar-swiped", &[(1440.0, 1000.0)], 500.0);
    }
    a.swipes(false);
    a.s.run(600.0);
    a.s.shots("pictures-afar", &[(1440.0, 1000.0), (480.0, 1000.0)], 500.0);
}

/// What a turn on another computer is about is the same card here, and its picture comes as those in an answer do.
#[test]
fn the_result_of_a_turn_on_another_computer_is_a_card_with_its_picture() {
    let mut a = of("I drew [the poster](/shop/poster.png).", ThingId::new());
    a.comes_with("It is [the poster](/shop/poster.png).", vec!["file:///shop/poster.png".into()]);
    let shows = |s: &Screen| s.all(".result .made-shows").len();
    let (id, get) = a.asked();
    let Get::Picture { thing, name, dots } = get else { panic!("the whole file: {get:?}") };
    assert_eq!((thing, name.as_str(), dots[0]), (a.talk, "/shop/poster.png", 1_360));
    let place = a.s.rect(a.s.one(".result"));
    assert_eq!((shows(&a.s), a.s.says(".result-open")), (0, "Open".into()), "its place is there before");
    a.gives_whole(id, &png(1_360, 2_000));
    a.s.until("it stands there", |s| shows(s) == 1);
    assert_eq!(a.s.rect(a.s.one(".result")), place, "nothing moved");
    assert_eq!((a.s.all(".result .made-fades").len(), a.asks().len()), (1, 0));
    a.s.shot("result-of-another-computer");
}

/// Where no picture comes, the card is the line alone, and it says nothing of why.
#[test]
fn a_result_that_cannot_be_seen_from_here_is_its_line() {
    let mut a = of("Here it is.", ThingId::new());
    a.comes_with("It is [the poster](/shop/poster.png).", vec!["file:///shop/poster.png".into()]);
    let (id, _) = a.asked();
    a.no(id, NoCode::Missing);
    a.s.until("the line alone", |s| s.all(".result .made-picture").is_empty());
    a.s.run(400.0);
    assert_eq!((a.s.rect(a.s.one(".result"))[3], a.asks().len()), (44.0, 0));
    // A page is made where it lies, and no picture of it goes over the road.
    a.comes_with("It is [the page](/shop/till.html).", vec!["file:///shop/till.html".into()]);
    a.s.run(600.0);
    assert!(a.s.all(".result").len() >= 2 && a.s.all(".result .made-picture").is_empty() && a.asks().is_empty());
}
