//! A page of another computer and what lies beside it, without the engine that draws it: what is asked for over the line, and
//! what the page gets.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use base64::prelude::{BASE64_STANDARD, Engine};
use nova_model::{Down, FilePiece, Got as Answer, Host, HostId, Ms, No, NoCode, PROTOCOL, StartId, ThingId, far_page};
use nova_pages::{Lacks, News, Part, Wants};

use super::far::tests::{far, opening, there};
use super::{beside, far as afar, open, path};
use crate::pages::tests::hears;
use crate::pages::{self, did};
use crate::tests::Screen;

const HOME: &str = "/home/ada/shop";
const PIECE: usize = 128 << 10;

/// The other computer. It gives a file as the engine there does.
#[derive(Default)]
struct Studio {
    files: RefCell<HashMap<String, (Ms, Vec<u8>)>>,
    /// Where a link leads.
    leads: HashMap<&'static str, &'static str>,
    asked: RefCell<Vec<(String, u64)>>,
    no: Cell<u64>,
}

impl Studio {
    fn new(files: &[(&str, &[u8])]) -> Self {
        let it = Self::default();
        files.iter().for_each(|(name, bytes)| it.writes(name, 7, bytes));
        it
    }

    fn writes(&self, name: &str, written: Ms, bytes: &[u8]) {
        self.files.borrow_mut().insert(format!("{HOME}/{name}"), (written, bytes.to_vec()));
    }

    fn gives(&self, name: &str, at: u64) -> Result<Answer, No> {
        let path = self.leads.get(name).map_or(name, |it| it).to_owned();
        let files = self.files.borrow();
        let Some((written, all)) = files.get(name) else {
            return Err(No { code: NoCode::Missing, words: "The file is not there any more.".into() });
        };
        let piece = all.get(at.min(all.len() as u64) as usize..).unwrap_or_default();
        let piece = BASE64_STANDARD.encode(&piece[..piece.len().min(PIECE)]);
        Ok(Answer::File(FilePiece { path, written: *written, size: all.len() as u64, at, piece }))
    }

    /// Answers until nobody asks for more.
    fn serves(&self, s: &mut Screen) {
        while let Some((id, name, at)) = beside::asked(&s.window.nova).into_iter().next() {
            self.asked.borrow_mut().push((name.clone(), at));
            let got = self.gives(&name, at);
            s.window.nova.hear("other", vec![Down::Got { id, got }]);
        }
    }

    fn opens(&self, s: &mut Screen, talk: ThingId, name: &str) -> ThingId {
        let whole = format!("{HOME}/{name}");
        assert!(open(&mut s.window.nova, talk, name, false));
        let id = opening(s);
        let got = self.gives(&whole, u64::MAX);
        s.window.nova.hear("other", vec![Down::Got { id, got }]);
        let page = s.window.nova.here().unwrap();
        self.reads(s, page);
        s.run(48.0);
        page
    }

    /// The page itself is asked for, and comes.
    fn reads(&self, s: &mut Screen, page: ThingId) {
        s.until("the page is asked for", |s| afar::waits(&s.window.nova, page).is_some());
        while let Some(id) = afar::waits(&s.window.nova, page) {
            let name = path(&s.window.nova, page).unwrap().to_string_lossy().into_owned();
            // Only the first question of a look has an end here: the next look asks behind the last byte.
            let got = self.gives(&name, 0);
            s.window.nova.hear("other", vec![Down::Got { id, got }]);
        }
    }

    /// The engine wants this for the page.
    fn wants(&self, s: &mut Screen, page: ThingId, name: &str, part: Option<(u64, Option<u64>)>) -> u64 {
        let no = self.no.get() + 1;
        self.no.set(no);
        let on = s.window.nova.desk.host_on("other").unwrap();
        hears(s, page, News::Wants(Wants { no, place: far_page::place(on, HOME), name: name.into(), part }));
        no
    }

    fn takes(&self) -> Vec<(String, u64)> {
        let all = std::mem::take(&mut *self.asked.borrow_mut());
        all.into_iter().map(|(it, at)| (it.trim_start_matches(HOME).trim_start_matches('/').to_owned(), at)).collect()
    }
}

fn long(size: usize) -> Vec<u8> {
    (0..size).map(|n| (n % 251) as u8).collect()
}

fn all(size: usize) -> Result<Part, Lacks> {
    Ok(Part { size: size as u64, at: 0, bytes: long(size) })
}

fn line(s: &Screen) -> String {
    s.says(".file-line .file-kind")
}

#[test]
fn what_lies_beside_a_page_far_away_comes_when_the_page_wants_it_and_only_once() {
    let (mut s, talk) = far();
    let studio = Studio::new(&[
        ("index.html", b"<h1>Boats</h1>"),
        ("in/one.png", &long(300_000)),
        ("in/two.css", b"p {}"),
        ("empty.js", b""),
    ]);
    let page = studio.opens(&mut s, talk, "index.html");
    assert!(beside::asked(&s.window.nova).is_empty(), "nothing before somebody wants it");
    // The page itself is here already.
    let first = studio.wants(&mut s, page, "index.html", None);
    let got = beside::gave(&mut s.window.nova);
    assert_eq!(got, [(first, Ok(Part { size: 14, at: 0, bytes: b"<h1>Boats</h1>".to_vec() }))]);
    let one = studio.wants(&mut s, page, "in/one.png", None);
    let two = studio.wants(&mut s, page, "in/two.css", None);
    let again = studio.wants(&mut s, page, "in/one.png", None);
    let (gone, empty) = (studio.wants(&mut s, page, "gone.png", None), studio.wants(&mut s, page, "empty.js", None));
    assert_eq!(beside::asked(&s.window.nova).len(), 4, "all at once, and each once");
    studio.serves(&mut s);
    let mut got = beside::gave(&mut s.window.nova);
    got.sort_by_key(|it| it.0);
    let css = Ok(Part { size: 4, at: 0, bytes: b"p {}".to_vec() });
    let none = Ok(Part { size: 0, at: 0, bytes: vec![] });
    // One that is not there breaks nothing.
    let wanted = [(one, all(300_000)), (two, css), (again, all(300_000)), (gone, Err(Lacks::Gone)), (empty, none)];
    assert!(got == wanted, "{:?}", got.iter().map(|it| (it.0, it.1.as_ref().map(|it| it.size))).collect::<Vec<_>>());
    let mut asked = studio.takes();
    asked.sort();
    let whole = |at: usize| ("in/one.png".to_owned(), at as u64);
    let rest = [("empty.js".into(), 0), ("gone.png".into(), 0), whole(0), whole(PIECE), whole(2 * PIECE)];
    assert_eq!(asked, [&rest[..], &[("in/two.css".into(), 0)]].concat());
    // A moment later it is there without the line, and after a while its computer says that it is still the same.
    let no = studio.wants(&mut s, page, "in/one.png", None);
    assert!(beside::gave(&mut s.window.nova) == [(no, all(300_000))]);
    beside::grows_old(&mut s.window.nova);
    let no = studio.wants(&mut s, page, "in/one.png", None);
    studio.serves(&mut s);
    assert!(beside::gave(&mut s.window.nova) == [(no, all(300_000))]);
    assert_eq!(studio.takes(), [("in/one.png".to_owned(), u64::MAX)]);
}

#[test]
fn a_film_beside_a_page_far_away_comes_by_the_parts_that_are_played() {
    let (mut s, talk) = far();
    let size = 40 << 20;
    let studio = Studio::new(&[("index.html", b"<video>"), ("films/one.mp4", &long(size))]);
    let page = studio.opens(&mut s, talk, "index.html");
    let part =
        |from: usize, to: usize| Ok(Part { size: size as u64, at: from as u64, bytes: long(to)[from..].to_vec() });
    let mut film = |s: &mut Screen, from: usize, to: Option<usize>| {
        studio.wants(s, page, "films/one.mp4", Some((from as u64, to.map(|it| it as u64))));
        studio.serves(s);
        let got = beside::gave(&mut s.window.nova).pop().unwrap().1;
        (got, studio.takes().len())
    };
    // A Mac asks what it is by its first two bytes, and then for eight at a time: that costs no question each.
    assert!(film(&mut s, 0, Some(1)) == (part(0, 2), 1));
    assert!(film(&mut s, 8, Some(15)) == (part(8, 16), 0));
    // Windows wants all of it, and gets what it can begin with.
    assert!(film(&mut s, 0, None) == (part(0, PIECE), 0));
    // One jumps to the middle.
    let middle = 20 << 20;
    assert!(film(&mut s, middle + 5, None) == (part(middle + 5, middle + 5 + 4 * PIECE), 5));
    // No answer is larger than that, whatever is wanted, and none goes behind the end.
    let (got, _) = film(&mut s, 0, Some(size));
    assert!(got == part(0, 1 << 20));
    assert!(film(&mut s, size - 3, Some(size + 9)).0 == part(size - 3, size));
    assert!(film(&mut s, size + 9, None).0 == Ok(Part { size: size as u64, at: size as u64 + 9, bytes: vec![] }));
    // All of it at once is too much, and only the first piece came to find that out.
    let (got, asked) = film(&mut s, 0, Some(1));
    assert!(got.is_ok() && asked == 0);
    studio.wants(&mut s, page, "films/one.mp4", None);
    studio.serves(&mut s);
    assert_eq!(beside::gave(&mut s.window.nova).pop().unwrap().1, Err(Lacks::TooLarge));
}

#[test]
fn a_page_far_away_gets_nothing_from_above_its_folder_nothing_hidden_and_nothing_behind_a_link_that_leads_out() {
    let (mut s, talk) = far();
    let studio = Studio {
        leads: HashMap::from([
            ("/home/ada/shop/in/out.png", "/home/ada/private.png"),
            ("/home/ada/shop/in/hidden.png", "/home/ada/shop/.git/config"),
            ("/home/ada/shop/in/near.png", "/home/ada/shop/other/one.png"),
        ]),
        ..Studio::new(&[
            ("index.html", b"<img>"),
            ("in/out.png", b"secret"),
            ("in/hidden.png", b"secret"),
            ("in/near.png", b"one"),
        ])
    };
    let page = studio.opens(&mut s, talk, "index.html");
    for name in
        ["../private.png", "in/../../private.png", "/etc/hosts", ".env", "in/.git/config", r"..\a.png", "C:/a", ""]
    {
        let no = studio.wants(&mut s, page, name, None);
        assert_eq!(beside::gave(&mut s.window.nova), [(no, Err(Lacks::Shut))], "{name}");
    }
    assert!(beside::asked(&s.window.nova).is_empty(), "nobody was even asked");
    for (name, gets) in [
        ("in/out.png", Err(Lacks::Shut)),
        ("in/hidden.png", Err(Lacks::Shut)),
        ("in/near.png", Ok(Part { size: 3, at: 0, bytes: b"one".to_vec() })),
    ] {
        let no = studio.wants(&mut s, page, name, None);
        studio.serves(&mut s);
        assert_eq!(beside::gave(&mut s.window.nova), [(no, gets)], "{name}");
    }
    // Another folder there, one of another computer, and one that nobody has.
    let on = s.window.nova.desk.host_on("other").unwrap();
    for place in [
        far_page::place(on, "/home/bo"),
        far_page::place(on, "/home/ada/shop/in"),
        far_page::place(HostId::new(), HOME),
        nova_pages::Uuid::nil(),
    ] {
        hears(&mut s, page, News::Wants(Wants { no: 99, place, name: "one.png".into(), part: None }));
        assert_eq!(beside::gave(&mut s.window.nova), [(99, Err(Lacks::Shut))]);
        assert!(beside::asked(&s.window.nova).is_empty());
    }
}

/// A room is somebody else's computer, and a page there gets nothing of it.
#[test]
fn a_page_in_a_room_of_somebody_else_gets_no_file() {
    let (mut s, talk) = there(ThingId::new(), ThingId(Default::default()));
    assert!(s.window.nova.desk.computer_for(talk).unwrap().room);
    let on = s.window.nova.desk.host_on("other").unwrap();
    let it = Wants { no: 1, place: far_page::place(on, HOME), name: "index.html".into(), part: None };
    afar::wants(&mut s.window.nova, talk, nova_pages::PageId(3), it);
    assert_eq!(beside::gave(&mut s.window.nova), [(1, Err(Lacks::Shut))]);
    assert!(beside::asked(&s.window.nova).is_empty());
    assert!(beside::lies(&s.window.nova, talk, "/home/ada/shop/index.html").is_none(), "and it has no address");
}

#[test]
fn what_came_for_a_page_far_away_is_weighed_until_nobody_wanted_it_for_a_while() {
    let (mut s, talk) = far();
    let studio = Studio::new(&[("index.html", b"<h1>Boats</h1>"), ("one.png", &long(300_000))]);
    let page = studio.opens(&mut s, talk, "index.html");
    let weighs = |s: &Screen| super::weighs(&s.window.nova)[2];
    let before = weighs(&s).bytes;
    studio.wants(&mut s, page, "one.png", None);
    studio.serves(&mut s);
    assert_eq!(weighs(&s).bytes, before + 300_000);
    s.jump(crate::lately::STAYS + 60.0);
    s.jump(1.0);
    assert!(weighs(&s).bytes < 300_000, "{}", weighs(&s).bytes);
}

fn goes_away(s: &mut Screen) {
    s.window.nova.hear("other", vec![Down::Bye { words: "Asleep".into() }]);
    s.run(48.0);
}

fn comes_back(s: &mut Screen, id: HostId) {
    let host =
        Host { id, name: "Studio".into(), system: "macos".into(), laptop: false, made: None, version: "1".into() };
    let hello = Down::Welcome { protocol: PROTOCOL, host, start: StartId::new(), nova: ThingId::new() };
    s.window.nova.hear("other", vec![hello, Down::Rows { rev: 9, rows: vec![], anew: false }]);
    // Its list is whole once the question behind it has an answer, and until then nobody asks it for files.
    let no = || No { code: NoCode::Missing, words: String::new() };
    s.window.nova.act(|d| (1..999).for_each(|id| d.hear("other", Down::Got { id, got: Err(no()) })));
    s.run(48.0);
}

#[test]
fn a_page_whose_computer_goes_away_keeps_what_came_says_so_and_goes_on_when_it_is_back() {
    let (mut s, talk) = far();
    let studio = Studio::new(&[("index.html", b"<h1>Boats</h1>"), ("one.png", b"one"), ("two.png", b"two")]);
    let page = studio.opens(&mut s, talk, "index.html");
    let on = s.window.nova.desk.host_on("other").unwrap();
    assert_eq!(line(&s), "on Studio");
    goes_away(&mut s);
    let one = studio.wants(&mut s, page, "one.png", None);
    s.run(700.0);
    assert_eq!(line(&s), "Studio is away");
    assert!(s.all(".file-not").is_empty(), "what came stays: {}", s.text());
    assert!(beside::gave(&mut s.window.nova).is_empty() && beside::asked(&s.window.nova).is_empty());
    comes_back(&mut s, on);
    s.until("it is asked for", |s| !beside::asked(&s.window.nova).is_empty());
    s.run(700.0);
    assert_eq!(line(&s), "Coming from Studio");
    studio.serves(&mut s);
    s.run(48.0);
    assert_eq!(beside::gave(&mut s.window.nova), [(one, Ok(Part { size: 3, at: 0, bytes: b"one".to_vec() }))]);
    assert_eq!(line(&s), "on Studio");
    // It is none of the person's any more, and nobody waits for ever.
    let two = studio.wants(&mut s, page, "two.png", None);
    afar::ended(&mut s.window.nova, "other");
    assert_eq!(beside::gave(&mut s.window.nova), [(two, Err(Lacks::Away))]);
}

/// Nothing else happens in that moment, and the line still says it.
#[test]
fn the_line_over_a_page_says_at_once_that_its_computer_went_and_that_it_is_back() {
    let (mut s, talk) = far();
    let studio = Studio::new(&[("index.html", b"<h1>Boats</h1>"), ("one.png", b"one")]);
    let page = studio.opens(&mut s, talk, "index.html");
    let on = s.window.nova.desk.host_on("other").unwrap();
    goes_away(&mut s);
    assert_eq!(line(&s), "Studio is away", "nobody waits for anything");
    comes_back(&mut s, on);
    assert_eq!(line(&s), "on Studio");
    studio.wants(&mut s, page, "one.png", None);
    s.run(700.0);
    assert_eq!(line(&s), "Coming from Studio");
    goes_away(&mut s);
    assert_eq!(line(&s), "Studio is away", "and it waits for a picture");
    // Long after what lay beside it was forgotten here.
    comes_back(&mut s, on);
    studio.serves(&mut s);
    s.jump(crate::lately::STAYS + 60.0);
    goes_away(&mut s);
    assert_eq!(line(&s), "Studio is away");
}

#[test]
fn a_page_far_away_loads_again_when_it_or_what_lies_beside_it_was_written() {
    let (mut s, talk) = far();
    let studio = Studio::new(&[
        ("index.html", b"<h1>Boats</h1>"),
        ("look.css", b"p {}"),
        ("in/deep.css", b"p {}"),
        ("a.txt", b"a"),
    ]);
    let page = studio.opens(&mut s, talk, "index.html");
    for name in ["look.css", "in/deep.css", "a.txt"] {
        studio.wants(&mut s, page, name, None);
    }
    studio.serves(&mut s);
    beside::gave(&mut s.window.nova);
    studio.takes();
    let again = |s: &Screen| did(&s.window.nova).iter().filter(|it| it.0 == page && it.1 == "again").count();
    let looks = |s: &mut Screen| {
        beside::looks(&mut s.window.nova, page);
        studio.serves(s);
    };
    looks(&mut s);
    assert_eq!(studio.takes(), [("look.css".to_owned(), u64::MAX)], "what lies right beside it, as for a page here");
    assert_eq!(again(&s), 0);
    studio.writes("look.css", 8, b"p { color: red }");
    looks(&mut s);
    assert_eq!(again(&s), 0, "somebody may still be writing");
    looks(&mut s);
    assert_eq!(again(&s), 1);
    let no = studio.wants(&mut s, page, "look.css", None);
    studio.serves(&mut s);
    let new = Part { size: 16, at: 0, bytes: b"p { color: red }".to_vec() };
    assert_eq!(beside::gave(&mut s.window.nova), [(no, Ok(new))]);
    looks(&mut s);
    assert_eq!(again(&s), 1);
    // It stands there for longer than anything that came is kept.
    s.jump(crate::lately::STAYS + 60.0);
    s.jump(crate::lately::STAYS + 60.0);
    studio.takes();
    looks(&mut s);
    assert_eq!(studio.takes(), [("look.css".to_owned(), u64::MAX)], "its bytes went, and it is still looked at");
    studio.writes("look.css", 9, b"p { color: blue }");
    looks(&mut s);
    looks(&mut s);
    assert_eq!(again(&s), 2);
    // The page itself.
    studio.writes("index.html", 9, b"<h1>Ships</h1>");
    afar::looks(&mut s.window.nova, page);
    studio.reads(&mut s, page);
    assert_eq!(again(&s), 3);
    let no = studio.wants(&mut s, page, "index.html", None);
    let new = Part { size: 14, at: 0, bytes: b"<h1>Ships</h1>".to_vec() };
    assert_eq!(beside::gave(&mut s.window.nova), [(no, Ok(new))]);
}

/// Where the page went is its file there, and no address that only the engine knows.
#[test]
fn a_page_far_away_that_leads_to_the_next_one_is_that_file_from_then_on() {
    let (mut s, talk) = far();
    let studio = Studio::new(&[("index.html", b"<a href=sub/two.html>"), ("sub/two.html", b"<h1>Two</h1>")]);
    let page = studio.opens(&mut s, talk, "index.html");
    let on = s.window.nova.desk.host_on("other").unwrap();
    let at = |name: &str| far_page::address(far_page::place(on, HOME), name);
    for (name, title) in [("index.html", "Boats"), ("sub/two.html", "Two")] {
        hears(&mut s, page, News::Address(at(name) + "#top"));
        hears(&mut s, page, News::Title(title.into()));
        hears(&mut s, page, News::Loaded { ok: true });
        s.jump(30.0);
        assert_eq!(path(&s.window.nova, page).unwrap().to_string_lossy(), format!("{HOME}/{name}"));
    }
    // What lies beside the first one is still the page's to have, though its own file lies deeper now.
    let no = studio.wants(&mut s, page, "index.html", None);
    studio.serves(&mut s);
    assert!(matches!(&beside::gave(&mut s.window.nova)[..], [(it, Ok(_))] if *it == no));
    studio.reads(&mut s, page);
    let again = did(&s.window.nova).iter().any(|it| it.1 == "again");
    assert!(!again, "it stands there already, and nothing loads twice");
    s.press(".file-turns");
    s.until("the code of this one", |s| s.says(".file-room").contains("<h1>Two</h1>"));
}

/// What stands under the same name on this computer is another file, and never shown for it.
#[test]
fn a_page_far_away_is_never_looked_for_on_this_computer() {
    let (mut s, talk) = far();
    let here = s.folder().join("index.html");
    std::fs::write(&here, "<h1>Here</h1>").unwrap();
    let name = here.to_string_lossy().replace('\\', "/");
    open(&mut s.window.nova, talk, &name, false);
    let id = opening(&s);
    let piece = FilePiece { path: name, written: 7, size: 5, at: u64::MAX, piece: String::new() };
    s.window.nova.hear("other", vec![Down::Got { id, got: Ok(Answer::File(piece)) }]);
    let page = s.window.nova.here().unwrap();
    s.run(300.0);
    pages::anew(&mut s.window.nova, page);
    assert!(did(&s.window.nova).iter().all(|it| !it.1.contains("file:")), "{:?}", did(&s.window.nova));
    assert!(!pages::is_open(&s.window.nova, page), "the engine has none before its computer gave it");
}

#[test]
fn a_page_far_away_with_a_hidden_name_is_shown_as_its_words() {
    let (mut s, talk) = far();
    let studio = Studio::new(&[(".draft.html", b"<h1>Boats</h1>")]);
    studio.opens(&mut s, talk, ".draft.html");
    s.until("its words", |s| s.says(".file-room").contains("<h1>Boats</h1>"));
}

/// 25 pictures of 200 KB over a line on which an answer takes a while. Counted in answers one after the other, for a time
/// says something on the machine alone that measured it: with 20 ms for each the first one is there after 40 ms.
#[test]
fn many_pictures_come_a_few_at_once_and_the_first_one_soon() {
    let (mut s, talk) = far();
    let picture = long(200_000);
    let names: Vec<_> = (0..25).map(|n| format!("in/{n}.png")).collect();
    let mut files: Vec<(&str, &[u8])> = names.iter().map(|it| (it.as_str(), &picture[..])).collect();
    files.push(("index.html", b"<h1>Boats</h1>"));
    let studio = Studio::new(&files);
    let page = studio.opens(&mut s, talk, "index.html");
    names.iter().for_each(|it| _ = studio.wants(&mut s, page, it, None));
    let (mut first, mut rounds, mut there) = (0, 0, 0);
    while there < 25 {
        let asked = beside::asked(&s.window.nova);
        assert!((1..=8).contains(&asked.len()), "a talk goes on meanwhile: {}", asked.len());
        rounds += 1;
        for (id, name, at) in asked {
            let got = studio.gives(&name, at);
            s.window.nova.hear("other", vec![Down::Got { id, got }]);
        }
        there += beside::gave(&mut s.window.nova).iter().filter(|it| it.1.is_ok()).count();
        if there > 0 && first == 0 {
            first = rounds;
        }
    }
    println!("the first one after {first} answers, all of them after {rounds}");
    assert!(first == 2 && rounds <= 9, "{first} and {rounds}");
}

/// `NOVA_PICTURES=<folder>`, run with `--ignored`: the line over the page in each moment. The page itself is the engine's
/// to draw, and there is none here.
#[test]
#[ignore = "NOVA_PICTURES=<folder>"]
fn how_the_line_over_a_page_far_away_looks() {
    for (wide, high) in [(1440.0, 900.0), (480.0, 800.0)] {
        let (mut s, talk) = far();
        s.window.nova.act(|d| _ = d.set("frame", "night"));
        s.window.ui.set_viewport(wide, high, 2.0);
        let studio = Studio::new(&[("index.html", b"<h1>Boats</h1>\n<img src=one.png>\n"), ("one.png", b"one")]);
        let page = studio.opens(&mut s, talk, "index.html");
        s.still(&format!("far-1-stands-{wide}"));
        studio.wants(&mut s, page, "one.png", None);
        s.run(700.0);
        s.still(&format!("far-2-comes-{wide}"));
        goes_away(&mut s);
        s.run(700.0);
        s.still(&format!("far-3-away-{wide}"));
        s.press(".file-turns");
        s.run(700.0);
        s.still(&format!("far-4-code-{wide}"));
    }
}
