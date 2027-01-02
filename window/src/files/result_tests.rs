//! The one result of a turn is a card that shows it, and all else stays small.

use stencil_image::PremulBitmap;
use stencil_ui::PointerButton;
use stencil_ui::color::{PremulRgba8, Rgba8};

use nova_model::tools::{Did, What};
use nova_model::{Body, Down, Ended, Item, ItemId, RunId, ThingId, Why};

use super::tests::{CHART, serves, talk, talk_in};
use crate::pages::small;
use crate::tests::Screen;

fn png(wide: u32, high: u32) -> Vec<u8> {
    let dots: Vec<_> = (0..wide * high).map(|n| Rgba8([(n / wide % 256) as u8, 120, 60, 255])).collect();
    let mut bytes = vec![];
    stencil_image::encode_png(wide, high, &dots, &mut bytes).unwrap();
    bytes
}

fn looks(s: &mut Screen) -> Vec<[f32; 4]> {
    s.all(".result .made-picture").into_iter().map(|it| s.rect(it)).collect()
}

/// "We said only the main output should get highlighted there."
#[test]
fn what_a_turn_was_for_is_one_card_that_shows_it_and_opens_with_any_press() {
    let (photo, notes) = (png(1_400, 1_800), b"# Notes".as_slice());
    let files = [("notes.md", notes), ("shop.png", &*photo), ("bell.wav", b"RIFF".as_slice())];
    let (mut s, _) = talk("It is [the shop](shop.png), see [notes](notes.md) and [the bell](bell.wav).", &files);
    s.until("the card", |s| !s.all(".result").is_empty());
    let (card, words) = (s.one(".result"), s.one(".row-answer .answer"));
    let (before, words) = (s.rect(card), s.rect(words));
    assert_eq!((before[0], before[2]), (words[0], words[2]), "as wide as the words");
    s.until("its picture", |s| !s.all(".result .made-shot").is_empty());
    s.run(300.0);
    assert_eq!(s.rect(card), before, "its place was there before the picture");
    let [[_, _, wide, high]] = looks(&mut s)[..] else { panic!("one picture") };
    assert_eq!(wide, words[2], "and so is its picture");
    assert!(high <= 320.5, "{high}");
    assert!((high - wide * 320.0 / 680.0).abs() < 1.0, "{wide} by {high}");
    assert_eq!((s.says(".result .made-name"), s.says(".result .made-kind")), ("shop.png".into(), "Image".into()));
    assert_eq!((s.each(".result .act"), s.all(".result .icon").len()), (vec!["Open".to_owned()], 0));
    // All else is behind one small word, and stands there as it always did.
    assert!(s.all(".made, .made-names").is_empty(), "{}", s.text());
    assert_eq!(s.says(".made-more"), "2 more");
    s.shot("result");
    s.press(".made-more");
    s.run(200.0);
    assert_eq!(
        (s.each(".made .made-name"), s.sees(".made-names .made-last")),
        (vec!["notes.md".into()], vec!["bell.wav".into()])
    );
    assert_eq!(s.all(".result").len(), 1);
    s.press(".made-less");
    s.run(200.0);
    // The picture is pressed, and not the word.
    let [x, y, ..] = looks(&mut s)[0];
    s.press_at(x + 30.0, y + 30.0, PointerButton::Primary);
    s.until("the file", |s| !s.all(".file-stage").is_empty());
    assert_eq!(s.all(".pane").len(), 2);
}

/// What one only reads is none, and a card is no wider than a narrow talk.
#[test]
fn where_nothing_is_to_be_looked_at_there_is_no_card() {
    let (mut s, _) = talk("See [notes](notes.md).", &[("notes.md", b"# Notes")]);
    s.until("the row", |s| !s.all(".made-one").is_empty());
    assert!(s.all(".result").is_empty());
    let mut s = Screen::new();
    s.window.ui.set_viewport(480.0, 900.0, 1.0);
    let (mut s, _) = talk_in(s, "See [it](chart.svg).", &[("chart.svg", CHART.as_bytes())]);
    s.until("the card", |s| !s.all(".result .made-shot").is_empty());
    let [[_, _, wide, high]] = looks(&mut s)[..] else { panic!("one picture") };
    assert!(wide > 300.0 && wide < 460.0 && (high - wide * 320.0 / 680.0).abs() < 1.0, "{wide} by {high}");
    assert!(s.all(".result-more").is_empty());
}

/// Without an engine for pages it is the line alone from the first picture of the window on. Where the engine tried in vain the
/// place goes, and nowhere stands an empty frame.
#[test]
fn a_page_without_a_picture_is_the_line_with_open() {
    let page = [("shop.html", b"<h1>Bread</h1>".as_slice())];
    let (mut s, _) = talk("It is [the shop](shop.html).", &page);
    s.until("the card", |s| !s.all(".result").is_empty());
    s.run(300.0);
    let card = s.one(".result");
    assert_eq!((looks(&mut s).len(), s.rect(card)[3], s.says(".result .made-kind")), (0, 44.0, "Page".into()));

    for works in [true, false] {
        let mut s = Screen::new();
        small::fills(&mut s.window.nova);
        let (mut s, _) = talk_in(s, "It is [the shop](shop.html).", &page);
        s.until("the card waits", |s| !s.all(".result .made-picture").is_empty() && small::waits(&s.window.nova) == 1);
        let card = s.one(".result");
        let before = s.rect(card);
        if works {
            let mut pixels = vec![PremulRgba8([250, 250, 250, 255]); 1_280 * 960];
            pixels[..90_000].fill(PremulRgba8([20, 20, 20, 255]));
            small::shows(&mut s.window.nova, PremulBitmap { width: 1_280, height: 960, pixels });
            s.until("its picture", |s| !s.all(".result .made-shot").is_empty());
            assert_eq!(s.rect(card), before);
        } else {
            small::fails(&mut s.window.nova);
            s.until("the line alone", |s| s.all(".result .made-picture").is_empty());
            let card = s.one(".result");
            assert_eq!(s.rect(card)[3], 44.0);
            s.run(300.0);
            assert_eq!(small::waits(&s.window.nova), 0, "and nobody tries once more");
        }
    }
}

/// It stands where the agent spoke of it as soon as it was shown, and at the end there is one and not two.
#[test]
fn what_is_shown_while_it_works_is_a_card_at_once_and_goes_to_the_end_with_its_picture() {
    let s = Screen::new();
    let shop = s.folder().join("shop.png");
    std::fs::write(&shop, png(1_400, 1_800)).unwrap();
    let url = nova_model::files::file_url(&shop.to_string_lossy());
    let mut t = Hears::new(s);
    t.hears(says("Here is the shop."));
    t.hears(showed("shop.png", &url));
    t.hears(says("Now I look at the prices."));
    let s = &mut t.0;
    s.until("its card with the picture", |s| s.all(".result .made-shot").len() == 1);
    let (card, last) = (s.one(".result"), *s.all(".row-answer").last().unwrap());
    assert!(s.rect(card)[1] + s.rect(card)[3] <= s.rect(last)[1], "where it spoke of it");
    s.run(300.0);
    s.shot("result-while-it-works");
    let ended = Ended { why: Why::Done, made: vec![url.clone()], shown: Some(url), ..Ended::default() };
    t.hears(Body::Ended(ended));
    let s = &mut t.0;
    for n in 0..30 {
        s.frame();
        assert!(s.all(".result").len() == 1 && s.all(".result .made-shot").len() == 1, "picture {n}");
    }
    let (card, last) = (s.one(".result"), *s.all(".row-answer").last().unwrap());
    assert!(s.rect(card)[1] >= s.rect(last)[1] + s.rect(last)[3], "under its last words");
    s.shot("result-at-the-end");
}

fn says(words: &str) -> Body {
    Body::Words { text: words.into(), done: true }
}

/// What the agent opened for the person with Nova's tool.
fn showed(name: &str, url: &str) -> Body {
    Body::Did(Did {
        what: What::Opened,
        thing: None,
        name: name.into(),
        no: None,
        picture: None,
        sign_in: None,
        set: None,
        drew: None,
        said: None,
        sorted: None,
        leads: None,
        shown: true,
        url: Some(url.into()),
    })
}

/// A talk that hears what its agent does, place after place.
struct Hears(Screen, ThingId, Option<RunId>, u64);

impl Hears {
    fn new(mut s: Screen) -> Self {
        s.say("say Good morning.");
        s.until("its answer", |s| !s.all(".told").is_empty() && s.window.nova.desk.running().is_empty());
        let thing = s.window.nova.here().unwrap();
        Self(s, thing, Some(RunId(ItemId::new().0)), 100)
    }

    fn hears(&mut self, body: Body) -> ItemId {
        let Self(s, thing, run, n) = self;
        *n += 1;
        let at = crate::nova::now();
        let item = Item { id: ItemId::new(), thing: *thing, n: *n, rev: 1_000 + *n, at, run: *run, stands: None, body };
        let id = item.id;
        let down = Down::Items { thing: *thing, rev: item.rev, items: vec![item], older: None, anew: false };
        s.window.nova.act(|d| d.hear(nova_desk::HERE, down));
        s.run(100.0);
        id
    }

    /// As in a new window: what it knew of pictures is gone, and only the disk has them.
    fn anew(&mut self) {
        super::card::forgets(&mut self.0.window.nova);
        self.0.run(600.0);
    }
}

fn a_page() -> PremulBitmap {
    let mut pixels = vec![PremulRgba8([250, 250, 250, 255]); 1_280 * 960];
    pixels[..90_000].fill(PremulRgba8([20, 20, 20, 255]));
    PremulBitmap { width: 1_280, height: 960, pixels }
}

/// While somebody looks at it the card that gets no picture is its line where it stood, and nothing that one reads moves. Its room goes
/// when nobody sees it, and then nothing moves either. One that nobody saw has no room to begin with.
#[test]
fn a_picture_that_fails_moves_nothing_that_one_reads() {
    let long = |n: u32| (0..n).map(|n| format!("Line {n} of what one reads.")).collect::<Vec<_>>().join("\n\n");
    for seen in [true, false] {
        let mut s = Screen::new();
        s.window.ui.set_viewport(1440.0, 900.0, 1.0);
        small::fills(&mut s.window.nova);
        let mut t = Hears::new(s);
        let shop = t.0.folder().join("shop.html");
        std::fs::write(&shop, b"<h1>Bread</h1>").unwrap();
        let url = nova_model::files::file_url(&shop.to_string_lossy());
        t.hears(says("It is shop.html."));
        t.hears(Body::Ended(Ended { why: Why::Done, made: vec![url], ..Ended::default() }));
        t.0.until("the card waits", |s| small::waits(&s.window.nova) == 1);
        t.2 = Some(RunId(ItemId::new().0));
        t.hears(says(if seen { "Now the prices." } else { &*Box::leak(long(60).into_boxed_str()) }));
        t.0.run(600.0);
        let under = |s: &mut Screen| {
            let at = *s.all(".row-answer").last().unwrap();
            s.rect(at)
        };
        let scroll = t.0.one(".talk-scroll");
        if !seen {
            let edge = t.0.rect(scroll);
            assert!(t.0.all(".result").iter().all(|it| t.0.rect(*it)[1] + t.0.rect(*it)[3] <= edge[1]), "out of sight");
        }
        let words = under(&mut t.0);
        let place = t.0.all(".result").first().map(|it| t.0.rect(*it));
        small::fails(&mut t.0.window.nova);
        for n in 0..40 {
            t.0.frame();
            assert!((under(&mut t.0)[1] - words[1]).abs() < 1.0, "{seen}: picture {n} moves what one reads");
        }
        assert!(t.0.all(".result .made-picture").is_empty(), "no empty frame");
        if seen {
            let (is, was) = (t.0.one(".result"), place.unwrap());
            let is = t.0.rect(is);
            assert_eq!((is[1], is[3]), (was[1], 44.0), "its line stands where the card began");
            t.0.shot("result-without-its-picture");
            t.hears(says(&long(60)));
            t.0.wheel(".talk-scroll", 100_000.0);
            t.0.run(900.0);
            let words = under(&mut t.0);
            t.0.run(300.0);
            assert!((under(&mut t.0)[1] - words[1]).abs() < 1.0, "its room goes, and nothing moves");
        }
        t.0.wheel(".talk-scroll", -100_000.0);
        t.0.run(900.0);
        let place = t.0.one(".result-place");
        assert!(t.0.rect(place)[3] < 50.0, "{seen}: and when one comes back it is a line like all others");
    }
}

/// A server ends with the work, and a file is taken away. The card shows what was there last, says so, and keeps its place.
#[test]
fn what_is_gone_keeps_its_picture_and_moves_nothing() {
    for site in [true, false] {
        let (mut s, server) = (Screen::new(), serves());
        small::fills(&mut s.window.nova);
        let mut t = Hears::new(s);
        let shop = t.0.folder().join("shop.png");
        std::fs::write(&shop, png(1_400, 1_800)).unwrap();
        let file = nova_model::files::file_url(&shop.to_string_lossy());
        let url = if site { format!("http://localhost:{}/", server.port) } else { file };
        t.hears(says("Here is the shop."));
        t.hears(showed("The shop", &url));
        if site {
            t.0.until("it is opened", |s| small::waits(&s.window.nova) == 1);
            small::shows(&mut t.0.window.nova, a_page());
        }
        t.0.until("its picture", |s| !s.all(".result .made-shot").is_empty());
        let card = t.0.one(".result");
        let was = t.0.rect(card);
        if site {
            server.end()
        } else {
            std::fs::remove_file(&shop).unwrap()
        }
        t.0.until("that it is gone", |s| ["Gone", "Stopped"].contains(&&*s.says(".result .made-kind")));
        t.0.run(600.0);
        let card = t.0.one(".result");
        assert_eq!((t.0.rect(card), t.0.all(".result .made-shot").len()), (was, 1), "{site}");
        assert!(t.0.all(".result-open").is_empty(), "nothing opens it");
    }
}

/// A server of this computer does something with each visit. So its page is opened unseen for the card only when the agent itself
/// opened it for the person, and once: not at the end of the turn again, not in the next window, and not after it gave no picture.
#[test]
fn a_page_of_a_server_here_is_opened_unseen_only_when_it_was_shown_and_once() {
    let server = serves();
    let url = &*format!("http://localhost:{}/", server.port);
    let site = || nova_model::Site { port: server.port, name: "Corner Bakery".into() };
    let ended = |shown: bool| {
        let shown = shown.then(|| url.to_owned());
        Body::Ended(Ended { why: Why::Done, made: vec![url.into()], sites: vec![site()], shown, ..Ended::default() })
    };
    let begins = || {
        let mut s = Screen::new();
        small::fills(&mut s.window.nova);
        Hears::new(s)
    };
    // It is only named: the line alone, also among what else came out.
    let mut t = begins();
    t.hears(says(&format!("It runs at {url}.")));
    t.hears(ended(false));
    t.0.until("its card", |s| !s.all(".result").is_empty());
    t.0.run(600.0);
    assert_eq!((looks(&mut t.0).len(), small::waits(&t.0.window.nova)), (0, 0), "nobody showed it");

    for works in [Some(true), Some(false), None] {
        let mut t = begins();
        t.hears(says("I start the shop."));
        t.hears(showed("Corner Bakery", url));
        t.0.until("it is opened", |s| small::waits(&s.window.nova) == 1);
        let blank = || PremulBitmap { width: 4, height: 4, pixels: vec![PremulRgba8([255; 4]); 16] };
        match works {
            Some(true) => small::shows(&mut t.0.window.nova, a_page()),
            // Nothing is on it yet: for a file one looks again, and here not.
            Some(false) => small::shows(&mut t.0.window.nova, blank()),
            None => small::fails(&mut t.0.window.nova),
        }
        let pictures = usize::from(works == Some(true));
        let stands = |t: &mut Hears, when: &str| {
            if pictures > 0 {
                t.0.until(when, |s| !s.all(".result .made-shot").is_empty());
            }
            t.0.run(2_500.0);
            assert_eq!(small::waits(&t.0.window.nova), 0, "{works:?}, {when}: once");
            assert_eq!(t.0.all(".result .made-shot").len(), pictures, "{works:?}, {when}");
        };
        stands(&mut t, "while it works");
        t.hears(says("The shop runs."));
        t.hears(ended(true));
        stands(&mut t, "at the end");
        t.anew();
        stands(&mut t, "in a new window");
        // What it shows the next time is another look.
        t.2 = Some(RunId(ItemId::new().0));
        t.hears(showed("Corner Bakery", url));
        t.0.until("it is opened again", |s| small::waits(&s.window.nova) == 1);
    }
}

/// In Nova's own talk each session that waits for a yes is the same line with what it asks. Three of them, and then how many more.
#[test]
fn what_waits_for_a_yes_stands_under_what_nova_says_and_a_press_goes_there() {
    use nova_model::{Kind, Mark, Row, Said, Sent, Thing, Who, tools};
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.say("say Good");
    s.until("Nova", |s| s.says(".answer").contains("Good") && s.window.nova.desk.nova().is_some());
    crate::reach::come(&mut s.window.nova);
    s.run(400.0);
    let nova = s.window.nova.desk.nova().unwrap();
    let space = s.window.nova.desk.things().find(|it| it.is_thread() && it.id != nova).unwrap().workspace;
    let asks = [
        ("Newsletter", "Send it to 1,204 people?"),
        ("Opening hours", "Put the new hours on the website?"),
        ("Prices", "Run ./publish.sh prices?"),
        ("Old photos", "Delete 48 photos?"),
    ];
    let all = asks.map(|(name, line)| Thing {
        mark: Mark::Asks,
        line: line.into(),
        rev: 5_000,
        ..Thing::new(ThingId::new(), space, Kind::Thread { pick: None }, name.into(), crate::nova::now())
    });
    let links: Vec<_> = all.iter().map(|it| format!("[{}](nova:{})", it.name, tools::short(it.id.0))).collect();
    let rows = all.iter().cloned().map(Row::Thing).collect();
    s.window.nova.act(|d| d.hear(nova_desk::HERE, Down::Rows { rev: 5_000, rows, anew: false }));
    let words = format!("Four things need your yes before they go on: {}.", links.join(", "));
    let run = Some(RunId(ItemId::new().0));
    let bodies = [
        Body::Said(Said {
            by: Who::Me,
            text: "What needs me?".into(),
            files: vec![],
            pick: None,
            sent: Sent::Taken,
            answers: vec![],
            left_out: false,
            chosen: vec![],
        }),
        Body::Words { text: words, done: true },
        Body::Ended(Ended::default()),
    ];
    let items = bodies.into_iter().zip(1_000..).map(|(body, n)| Item {
        id: ItemId::new(),
        thing: nova,
        n,
        rev: 5_000,
        at: crate::nova::now(),
        run,
        stands: None,
        body,
    });
    let down = Down::Items { thing: nova, rev: 5_000, items: items.collect(), older: Some(false), anew: true };
    s.window.nova.act(|d| d.hear(nova_desk::HERE, down));
    s.until("what waits", |s| s.all(".asking .result").len() == 3);
    s.run(600.0);
    let names = asks.map(|it| it.0.to_owned());
    assert_eq!(s.each(".asking .made-name"), names[..3]);
    assert_eq!(s.each(".asking .made-kind"), asks.map(|it| it.1.to_owned())[..3]);
    assert_eq!((s.each(".asking .act.main").len(), s.says(".asking .made-more")), (3, "1 more".into()));
    let first = s.one(".asking .result:first-child");
    assert_eq!(s.rect(first)[3], 44.0);
    let (scroll, opens) = (s.one(".messenger .talk-scroll"), s.all(".asking .act.main"));
    let edge = s.rect(scroll);
    for it in opens {
        let it = s.rect(it);
        assert!(it[0] + it[2] <= edge[0] + edge[2] - 8.0, "{it:?} is cut at {edge:?}");
    }
    s.shot("result-nova-asks");
    s.press(".asking .made-more");
    s.until("all of them", |s| s.each(".asking .made-name") == names);
    s.press(".asking .result:nth-child(2)");
    s.until("its talk", |s| s.window.nova.desk.front().thing() == Some(all[1].id));
}

/// A drawing is as large as its card lets it be, in a wide and in a narrow window, and nothing of it is cut. One that is nearly as
/// high as that begins at the top, and one that is much lower stands in the middle.
#[test]
fn a_drawing_fills_its_card_and_nothing_of_it_is_cut() {
    for (size, top) in [([68, 30], true), ([680, 300], true), ([300, 60], false), ([50, 50], false)] {
        for wide in [1440.0, 480.0] {
            let mut s = Screen::new();
            s.window.ui.set_viewport(wide, 900.0, 2.0);
            let [w, h] = size;
            let svg = format!(
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} {h}" width="{w}" height="{h}"><rect width="{w}" height="{h}" fill="#e02020"/></svg>"##
            );
            let (mut s, _) = talk_in(s, "See [it](route.svg).", &[("route.svg", svg.as_bytes())]);
            s.until("the card", |s| !s.all(".result .made-shot").is_empty());
            s.run(900.0);
            let [x, y, room_w, room_h] = looks(&mut s)[0];
            let by = (room_w / w as f32).min(room_h / h as f32);
            let (is, above) = ([w as f32 * by, h as f32 * by], if top { 0.0 } else { (room_h - h as f32 * by) / 2.0 });
            let image = s.image();
            let red = |x: f32, y: f32| {
                let it = crate::tests::dots(&image, [x, y, 1.0, 1.0])[0].0;
                it[0] > 200 && it[1] < 60
            };
            let (left, foot) = (x + (room_w - is[0]) / 2.0, y + above + is[1]);
            assert!(red(left + 16.0, y + above + 3.0) && red(left + is[0] - 16.0, foot - 3.0), "{size:?} {wide}: cut");
            if !top {
                assert!(
                    !red(x + room_w / 2.0, y + above - 4.0) && !red(x + room_w / 2.0, foot + 4.0),
                    "{size:?} {wide}"
                );
            }
        }
    }
}
