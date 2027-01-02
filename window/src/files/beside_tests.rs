//! A page of another computer and what lies beside it, without the engine that draws it: what is asked for over the line, and
//! what the page gets.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use base64::prelude::{BASE64_STANDARD, Engine};
use nova_model::files::file_url;
use nova_model::{
    Down, FilePiece, Got as Answer, Host, HostId, Kind, Ms, No, NoCode, PROTOCOL, Profile, Row, StartId, Thing,
    ThingId, Workspace, WorkspaceId, far_page,
};
use nova_pages::{Lacks, News, Part, Wants};

use super::far::tests::{far, links, opening, there};
use super::{beside, far as afar, open, path};
use crate::pages::tests::{has_arrived, hears};
use crate::pages::{self, did};
use crate::tests::Screen;

const HOME: &str = "/home/ada/shop";
const PIECE: usize = 128 << 10;

/// Another computer. It gives a file as the engine there does.
#[derive(Default)]
struct Studio {
    /// Which one, when it is not the first.
    road: Option<&'static str>,
    files: RefCell<HashMap<String, (Ms, Vec<u8>)>>,
    /// Where a link leads.
    leads: RefCell<HashMap<&'static str, &'static str>>,
    asked: RefCell<Vec<(String, u64)>>,
    no: Cell<u64>,
}

impl Studio {
    fn new(files: &[(&str, &[u8])]) -> Self {
        let it = Self::default();
        files.iter().for_each(|(name, bytes)| it.writes(name, 7, bytes));
        it
    }

    fn road(&self) -> &'static str {
        self.road.unwrap_or("other")
    }

    fn writes(&self, name: &str, written: Ms, bytes: &[u8]) {
        self.files.borrow_mut().insert(format!("{HOME}/{name}"), (written, bytes.to_vec()));
    }

    fn gives(&self, name: &str, at: u64) -> Result<Answer, No> {
        let path = self.leads.borrow().get(name).map_or(name, |it| it).to_owned();
        let files = self.files.borrow();
        let Some((written, all)) = files.get(name) else {
            return Err(No { code: NoCode::Missing, words: "The file no longer exists.".into() });
        };
        let piece = all.get(at.min(all.len() as u64) as usize..).unwrap_or_default();
        let piece = BASE64_STANDARD.encode(&piece[..piece.len().min(PIECE)]);
        Ok(Answer::File(FilePiece { path, written: *written, size: all.len() as u64, at, piece }))
    }

    /// Answers until nobody asks for more.
    fn serves(&self, s: &mut Screen) {
        while let Some((id, name, at)) = beside::asked(&s.window.nova, self.road()).into_iter().next() {
            self.asked.borrow_mut().push((name.clone(), at));
            let got = self.gives(&name, at);
            s.window.nova.hear(self.road(), vec![Down::Got { id, got }]);
        }
    }

    fn opens(&self, s: &mut Screen, talk: ThingId, name: &str) -> ThingId {
        let whole = format!("{HOME}/{name}");
        assert!(open(&mut s.window.nova, talk, name, false));
        let id = opening(s);
        let got = self.gives(&whole, u64::MAX);
        s.window.nova.hear(self.road(), vec![Down::Got { id, got }]);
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
            s.window.nova.hear(self.road(), vec![Down::Got { id, got }]);
        }
    }

    /// It is looked at whether somebody wrote the page or what lies beside it.
    fn looks(&self, s: &mut Screen, page: ThingId) {
        beside::looks(&mut s.window.nova, page);
        self.serves(s);
    }

    /// The engine wants this for the page.
    fn wants(&self, s: &mut Screen, page: ThingId, name: &str, part: Option<(u64, Option<u64>)>) -> u64 {
        let no = self.no.get() + 1;
        self.no.set(no);
        let on = s.window.nova.desk.host_on(self.road()).unwrap();
        hears(s, page, News::Wants(Wants { no, place: far_page::place(on, HOME), name: name.into(), part }));
        no
    }

    /// What the page has at once when it wants this.
    fn gets(&self, s: &mut Screen, page: ThingId, name: &str) -> Result<Part, Lacks> {
        let no = self.wants(s, page, name, None);
        self.serves(s);
        let mut all = beside::gave(&mut s.window.nova);
        assert_eq!(all.iter().map(|it| it.0).collect::<Vec<_>>(), [no]);
        all.remove(0).1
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

fn whole(bytes: &[u8]) -> Result<Part, Lacks> {
    Ok(Part { size: bytes.len() as u64, at: 0, bytes: bytes.to_vec() })
}

/// How often this page was loaded again.
fn again(s: &Screen, page: ThingId) -> usize {
    did(&s.window.nova).iter().filter(|it| it.0 == page && it.1 == "again").count()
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
    assert!(beside::asked(&s.window.nova, "other").is_empty(), "nothing before somebody wants it");
    // The page itself is here already.
    let first = studio.wants(&mut s, page, "index.html", None);
    let got = beside::gave(&mut s.window.nova);
    assert_eq!(got, [(first, Ok(Part { size: 14, at: 0, bytes: b"<h1>Boats</h1>".to_vec() }))]);
    let one = studio.wants(&mut s, page, "in/one.png", None);
    let two = studio.wants(&mut s, page, "in/two.css", None);
    let again = studio.wants(&mut s, page, "in/one.png", None);
    let (gone, empty) = (studio.wants(&mut s, page, "gone.png", None), studio.wants(&mut s, page, "empty.js", None));
    assert_eq!(beside::asked(&s.window.nova, "other").len(), 4, "all at once, and each once");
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
    let film = |s: &mut Screen, from: usize, to: Option<usize>| {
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
    // Nor behind the last number there is.
    let last = usize::MAX - 1;
    for to in [None, Some(last)] {
        assert!(film(&mut s, last, to) == (Ok(Part { size: size as u64, at: last as u64, bytes: vec![] }), 0));
    }
    studio.wants(&mut s, page, "films/one.mp4", None);
    studio.serves(&mut s);
    assert_eq!(beside::gave(&mut s.window.nova).pop().unwrap().1, Err(Lacks::TooLarge));
}

#[test]
fn a_page_far_away_gets_nothing_from_above_its_folder_nothing_hidden_and_nothing_behind_a_link_that_leads_out() {
    let (mut s, talk) = far();
    let studio = Studio {
        leads: RefCell::new(HashMap::from([
            ("/home/ada/shop/in/out.png", "/home/ada/private.png"),
            ("/home/ada/shop/in/hidden.png", "/home/ada/shop/.git/config"),
            ("/home/ada/shop/in/near.png", "/home/ada/shop/other/one.png"),
        ])),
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
    assert!(beside::asked(&s.window.nova, "other").is_empty(), "nobody was even asked");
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
        assert!(beside::asked(&s.window.nova, "other").is_empty());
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
    assert!(beside::asked(&s.window.nova, "other").is_empty());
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

pub fn goes_away(s: &mut Screen) {
    s.window.nova.hear("other", vec![Down::Bye { words: "Asleep".into() }]);
    s.run(48.0);
}

pub fn comes_back(s: &mut Screen, id: HostId) {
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
    assert_eq!(line(&s), "Studio is offline");
    assert!(s.all(".file-not").is_empty(), "what came stays: {}", s.text());
    assert!(beside::gave(&mut s.window.nova).is_empty() && beside::asked(&s.window.nova, "other").is_empty());
    comes_back(&mut s, on);
    s.until("it is asked for", |s| !beside::asked(&s.window.nova, "other").is_empty());
    s.run(700.0);
    assert_eq!(line(&s), "Loading from Studio");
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
    assert_eq!(line(&s), "Studio is offline", "nobody waits for anything");
    comes_back(&mut s, on);
    assert_eq!(line(&s), "on Studio");
    studio.wants(&mut s, page, "one.png", None);
    s.run(700.0);
    assert_eq!(line(&s), "Loading from Studio");
    goes_away(&mut s);
    assert_eq!(line(&s), "Studio is offline", "and it waits for a picture");
    // Long after what lay beside it was forgotten here.
    comes_back(&mut s, on);
    studio.serves(&mut s);
    s.jump(crate::lately::STAYS + 60.0);
    goes_away(&mut s);
    assert_eq!(line(&s), "Studio is offline");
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

#[test]
fn a_style_that_is_gone_or_leads_out_is_none_and_the_page_is_loaded_again_when_it_is_back() {
    const LOOK: &str = "/home/ada/shop/look.css";
    let (mut s, talk) = far();
    let studio = Studio::new(&[("index.html", b"<h1>Boats</h1>"), ("look.css", b"p {}")]);
    let page = studio.opens(&mut s, talk, "index.html");
    assert_eq!(studio.gets(&mut s, page, "look.css"), whole(b"p {}"));
    studio.files.borrow_mut().remove(LOOK);
    studio.looks(&mut s, page);
    assert_eq!(again(&s, page), 0, "who writes a file anew takes it away for a moment");
    studio.looks(&mut s, page);
    assert_eq!(again(&s, page), 1);
    assert_eq!(studio.gets(&mut s, page, "look.css"), Err(Lacks::Gone), "not one with nothing in it");
    (0..2).for_each(|_| studio.looks(&mut s, page));
    assert_eq!(again(&s, page), 1, "it is as gone as before");
    studio.writes("look.css", 7, b"p {}");
    (0..2).for_each(|_| studio.looks(&mut s, page));
    assert_eq!(again(&s, page), 2);
    assert_eq!(studio.gets(&mut s, page, "look.css"), whole(b"p {}"));
    // Its time and its size are the same, and it is another one.
    studio.leads.borrow_mut().insert(LOOK, "/home/ada/look.css");
    (0..2).for_each(|_| studio.looks(&mut s, page));
    assert_eq!(again(&s, page), 3);
    assert_eq!(studio.gets(&mut s, page, "look.css"), Err(Lacks::Shut));
}

/// Two of them stand side by side and are looked at in the same moment. Nobody sees the third one meanwhile.
#[test]
fn every_page_that_has_a_style_in_it_is_loaded_again_when_somebody_writes_that() {
    let (mut s, talk) = far();
    let names = ["index.html", "two.html", "three.html"];
    let studio = Studio::new(&[
        (names[0], b"<h1>Boats</h1>"),
        (names[1], b"<h1>Two</h1>"),
        (names[2], b"<h1>Three</h1>"),
        ("look.css", b"p {}"),
    ]);
    let all = names.map(|it| studio.opens(&mut s, talk, it));
    all.iter().for_each(|it| _ = studio.gets(&mut s, *it, "look.css"));
    studio.writes("look.css", 8, b"p { color: red }");
    let many = |s: &Screen| all.map(|it| again(s, it));
    for _ in 0..2 {
        all[..2].iter().for_each(|it| beside::looks(&mut s.window.nova, *it));
        studio.serves(&mut s);
    }
    assert_eq!(many(&s), [1, 1, 0]);
    all.iter().for_each(|it| _ = studio.gets(&mut s, *it, "look.css"));
    // It got the new one by itself in the meantime.
    for _ in 0..2 {
        all.iter().for_each(|it| studio.looks(&mut s, *it));
    }
    assert_eq!(many(&s), [1, 1, 0]);
    studio.writes("look.css", 9, b"p { color: blue }");
    (0..2).for_each(|_| studio.looks(&mut s, all[0]));
    assert_eq!(many(&s), [2, 1, 0]);
    // Somebody sees them again.
    (0..2).for_each(|_| all[1..].iter().for_each(|it| studio.looks(&mut s, *it)));
    assert_eq!(many(&s), [2, 2, 1]);
}

/// Not all of them can be looked at every two seconds. What somebody writes comes first.
#[test]
fn a_page_with_many_pictures_is_still_loaded_again_when_its_style_is_written() {
    let (mut s, talk) = far();
    let names: Vec<_> = (0..30).map(|n| format!("{n}.png")).collect();
    let mut files: Vec<(&str, &[u8])> = names.iter().map(|it| (it.as_str(), &b"one"[..])).collect();
    files.extend([("index.html", &b"<h1>Boats</h1>"[..]), ("look.css", b"p {}"), ("till.js", b"1")]);
    files.push(("two.html", b"<h1>Two</h1>"));
    let studio = Studio::new(&files);
    let page = studio.opens(&mut s, talk, "index.html");
    ["look.css", "till.js"].iter().for_each(|it| _ = studio.gets(&mut s, page, it).unwrap());
    names.iter().for_each(|it| _ = studio.gets(&mut s, page, it).unwrap());
    studio.takes();
    studio.looks(&mut s, page);
    let asked = studio.takes();
    assert_eq!(asked.len(), 10);
    assert!(["look.css", "till.js"].iter().all(|name| asked.iter().any(|it| it.0 == *name)), "{asked:?}");
    // Nor do they hold up another page that is looked at in the same moment.
    let two = studio.opens(&mut s, talk, "two.html");
    studio.gets(&mut s, two, "0.png").unwrap();
    studio.writes("0.png", 8, b"two");
    for _ in 0..2 {
        [page, two].iter().for_each(|it| beside::looks(&mut s.window.nova, *it));
        studio.serves(&mut s);
    }
    assert_eq!(again(&s, two), 1);
}

/// More than are looked at at once. Each has its turn, and no style waits long because of pictures.
#[test]
fn each_of_many_files_beside_a_page_is_looked_at_in_its_turn() {
    let (mut s, talk) = far();
    let named = |many: usize, end: &str| (0..many).map(|n| format!("{n}.{end}")).collect::<Vec<_>>();
    let (styles, pictures) = (named(11, "css"), named(30, "png"));
    let mut files: Vec<(&str, &[u8])> = styles.iter().chain(&pictures).map(|it| (it.as_str(), &b"one"[..])).collect();
    files.push(("index.html", b"<h1>Boats</h1>"));
    let studio = Studio::new(&files);
    let page = studio.opens(&mut s, talk, "index.html");
    styles.iter().chain(&pictures).for_each(|it| _ = studio.gets(&mut s, page, it).unwrap());
    studio.takes();
    let mut rounds = vec![];
    for _ in 0..15 {
        studio.looks(&mut s, page);
        rounds.push(studio.takes().into_iter().map(|it| it.0).collect::<Vec<_>>());
    }
    assert!(rounds.iter().all(|it| it.len() == 10), "{rounds:?}");
    for it in &styles {
        assert!(rounds.windows(2).all(|two| two.concat().contains(it)), "{it} waits: {rounds:?}");
    }
    for it in &pictures {
        assert!(rounds.concat().contains(it), "{it} is never looked at: {rounds:?}");
    }
    assert_eq!(again(&s, page), 0);
    // Whichever of them is written: it has to stand still for one more look, and that one comes at once.
    for (many, name) in ["0.css", "10.css", "29.png"].into_iter().enumerate() {
        studio.writes(name, 8, b"two");
        let mut looks = 0;
        while again(&s, page) == many {
            studio.looks(&mut s, page);
            looks += 1;
            assert!(looks <= if name.ends_with("css") { 3 } else { 16 }, "{name} was written, and nobody sees it");
        }
        assert_eq!(again(&s, page), many + 1);
        studio.gets(&mut s, page, name).unwrap();
    }
}

#[test]
fn a_script_with_the_other_ending_counts_as_one_too() {
    let (mut s, talk) = far();
    let studio = Studio::new(&[("index.html", b"<script type=module src=app.mjs>"), ("app.mjs", b"1")]);
    let page = studio.opens(&mut s, talk, "index.html");
    studio.gets(&mut s, page, "app.mjs").unwrap();
    studio.writes("app.mjs", 8, b"2");
    (0..2).for_each(|_| studio.looks(&mut s, page));
    assert_eq!(again(&s, page), 1);
}

/// It is looked at whether somebody wrote the page itself, and what came is there.
fn looks_at_it(s: &mut Screen, studio: &Studio, page: ThingId) {
    afar::looks(&mut s.window.nova, page);
    studio.reads(s, page);
    s.run(48.0);
}

/// The engine has the page from before for as long as one reads its code.
#[test]
fn a_page_far_away_that_was_written_while_one_read_its_code_is_the_new_one_when_one_turns_back() {
    let (mut s, talk) = far();
    let studio = Studio::new(&[("index.html", b"<h1>Boats</h1>")]);
    let page = studio.opens(&mut s, talk, "index.html");
    let code = |s: &mut Screen, says: &str| s.until("its code", |s| s.says(".file-room").contains(says));
    let is_page = |s: &mut Screen| s.until("the page", |s| !s.all(".file-room .web").is_empty());
    s.press(".file-turns");
    code(&mut s, "Boats");
    s.press(".file-turns");
    is_page(&mut s);
    assert_eq!(again(&s, page), 0, "nobody wrote it");
    s.press(".file-turns");
    code(&mut s, "Boats");
    studio.writes("index.html", 8, b"<h1>Ships</h1>");
    looks_at_it(&mut s, &studio, page);
    code(&mut s, "Ships");
    assert_eq!(again(&s, page), 0, "nobody sees it yet");
    s.press(".file-turns");
    is_page(&mut s);
    assert_eq!(again(&s, page), 1);
    assert_eq!(studio.gets(&mut s, page, "index.html"), whole(b"<h1>Ships</h1>"));
    looks_at_it(&mut s, &studio, page);
    assert_eq!(again(&s, page), 1, "it is that one now");
}

/// The page went there by itself: a link was pressed, or the arrow back.
fn goes_to(s: &mut Screen, page: ThingId, name: &str, after: &str) {
    let on = s.window.nova.desk.host_on("other").unwrap();
    let at = far_page::address(far_page::place(on, HOME), name) + after;
    hears(s, page, News::Address(at));
    hears(s, page, News::Title(name.into()));
    hears(s, page, News::Loaded { ok: true });
    s.jump(30.0);
    assert_eq!(path(&s.window.nova, page).unwrap().to_string_lossy(), format!("{HOME}/{name}"));
}

/// The engine may bring it back as it kept it, without asking for the file.
#[test]
fn a_page_far_away_that_was_written_while_one_was_on_the_next_one_is_loaded_again_when_one_goes_back() {
    let (mut s, talk) = far();
    let studio = Studio::new(&[("index.html", b"<a href=two.html>"), ("two.html", b"<h1>Two</h1>")]);
    let page = studio.opens(&mut s, talk, "index.html");
    goes_to(&mut s, page, "two.html", "");
    studio.reads(&mut s, page);
    goes_to(&mut s, page, "index.html", "");
    studio.reads(&mut s, page);
    assert_eq!(again(&s, page), 0, "nobody wrote any of them");
    goes_to(&mut s, page, "two.html", "");
    studio.reads(&mut s, page);
    studio.writes("index.html", 8, b"<h1>Ships</h1>");
    goes_to(&mut s, page, "index.html", "");
    studio.reads(&mut s, page);
    assert_eq!(again(&s, page), 1);
}

#[test]
fn a_page_far_away_comes_back_to_where_it_was_in_itself() {
    let (mut s, talk) = far();
    let studio = Studio::new(&[("index.html", b"<h1>Boats</h1>")]);
    let page = studio.opens(&mut s, talk, "index.html");
    let own = afar::lies(&s.window.nova, page).unwrap();
    for after in ["?tab=2", "#prices", "?tab=2#prices"] {
        goes_to(&mut s, page, "index.html", after);
        assert_eq!(afar::lies(&s.window.nova, page).unwrap(), format!("{own}{after}"));
        pages::anew(&mut s.window.nova, page);
        let went = did(&s.window.nova).iter().rev().find(|it| it.1.starts_with("anew")).unwrap().1.clone();
        assert_eq!(went, format!("anew {own}{after}"));
    }
    goes_to(&mut s, page, "index.html", "");
    assert_eq!(afar::lies(&s.window.nova, page), Some(own));
}

/// It was opened for what lies in its folder. Under a name that leads to another one now stands another page.
#[test]
fn a_page_whose_name_leads_out_of_its_folder_now_is_not_shown_until_it_is_there_again() {
    let (mut s, talk) = far();
    let studio = Studio::new(&[("index.html", b"<h1>Boats</h1>")]);
    let page = studio.opens(&mut s, talk, "index.html");
    let on = s.window.nova.desk.host_on("other").unwrap();
    studio.leads.borrow_mut().insert("/home/ada/shop/index.html", "/home/ada/private/index.html");
    studio.writes("index.html", 8, b"<h1>Secret</h1>");
    looks_at_it(&mut s, &studio, page);
    assert!(
        s.says(".file-not").contains("This file moved out of its folder. Open it at its new place"),
        "{}",
        s.text()
    );
    let it = Wants { no: 99, place: far_page::place(on, "/home/ada/private"), name: "index.html".into(), part: None };
    hears(&mut s, page, News::Wants(it));
    assert_eq!(beside::gave(&mut s.window.nova), [(99, Err(Lacks::Shut))]);
    assert_eq!(again(&s, page), 0);
    studio.leads.borrow_mut().clear();
    studio.writes("index.html", 9, b"<h1>Ships</h1>");
    looks_at_it(&mut s, &studio, page);
    assert!(s.all(".file-not").is_empty(), "{}", s.text());
    assert_eq!(studio.gets(&mut s, page, "index.html"), whole(b"<h1>Ships</h1>"));
    assert_eq!(again(&s, page), 1, "the engine still has the one from before");
}

/// Over a slow line the page of the first one waits for more pictures than are asked for at once, and then it goes to sleep.
#[test]
fn a_computer_that_is_away_holds_up_no_page_of_another_one() {
    let (mut s, talk) = far();
    let names: Vec<_> = (0..20).map(|n| format!("in/{n}.png")).collect();
    let mut files: Vec<(&str, &[u8])> = names.iter().map(|it| (it.as_str(), &b"one"[..])).collect();
    files.push(("index.html", b"<h1>Boats</h1>"));
    let studio = Studio::new(&files);
    let page = studio.opens(&mut s, talk, "index.html");
    names.iter().for_each(|it| _ = studio.wants(&mut s, page, it, None));
    let asked = beside::asked(&s.window.nova, "other");
    assert_eq!(asked.len(), 8);
    beside::takes_long(&mut s.window.nova);
    for (id, name, at) in &asked[..3] {
        s.window.nova.hear("other", vec![Down::Got { id: *id, got: studio.gives(name, *at) }]);
    }
    beside::gave(&mut s.window.nova);
    goes_away(&mut s);
    let space = WorkspaceId::new();
    let near = Thing { rev: 1, ..Thing::new(ThingId::new(), space, Kind::Thread { pick: None }, "Barn".into(), 1) };
    let project = Workspace { rev: 1, ..Workspace::new(space, "Barn".into(), None, 1) };
    let talk = near.id;
    let rows = vec![Row::Workspace(project), Row::Thing(near)];
    links(&mut s, ("third", "Barn", HostId::new()), ThingId::new(), rows);
    s.window.nova.act(|d| d.go(nova_desk::View::Thing(talk)));
    s.run(48.0);
    let barn = Studio {
        road: Some("third"),
        ..Studio::new(&[("index.html", b"<h1>Hay</h1>"), ("one.png", &long(1_300_000))])
    };
    let page = barn.opens(&mut s, talk, "index.html");
    assert_eq!(barn.gets(&mut s, page, "index.html"), whole(b"<h1>Hay</h1>"));
    barn.wants(&mut s, page, "one.png", None);
    // The first piece says how many there are.
    let (id, name, at) = beside::asked(&s.window.nova, "third").remove(0);
    s.window.nova.hear("third", vec![Down::Got { id, got: barn.gives(&name, at) }]);
    assert_eq!(beside::asked(&s.window.nova, "third").len(), 8, "its own line is quick");
    barn.serves(&mut s);
    assert!(beside::gave(&mut s.window.nova).pop().unwrap().1 == all(1_300_000));
}

/// A tab went over there with this page in it.
fn in_another_window(one: &mut Screen, page: ThingId, url: &str) -> Screen {
    let (mut two, space) = (Screen::new(), WorkspaceId::new());
    let kind = Kind::Page { url: url.into(), profile: Profile::Mine };
    let thing = Thing { rev: 1, ..Thing::new(page, space, kind, "Boats".into(), 1) };
    let project = Workspace { rev: 1, ..Workspace::new(space, "Shop".into(), None, 1) };
    let on = one.window.nova.desk.host_on("other").unwrap();
    links(&mut two, ("other", "Studio", on), ThingId::new(), vec![Row::Workspace(project), Row::Thing(thing)]);
    two.window.nova.act(|d| d.go(nova_desk::View::Thing(page)));
    pages::goes_along(&mut one.window.nova, &mut two.window.nova, &[page]);
    has_arrived(&mut two);
    two.run(48.0);
    two
}

#[test]
fn a_page_that_went_to_a_site_comes_back_to_its_file_in_another_window_too() {
    let (mut one, talk) = far();
    let studio = Studio::new(&[("index.html", b"<h1>Boats</h1>")]);
    let page = studio.opens(&mut one, talk, "index.html");
    hears(&mut one, page, News::Address("https://boats.example/".into()));
    let mut two = in_another_window(&mut one, page, "https://boats.example/");
    assert_eq!(studio.gets(&mut two, page, "index.html"), whole(b"<h1>Boats</h1>"));
}

#[test]
fn a_page_far_away_is_loaded_again_in_the_window_it_went_to() {
    let (mut one, talk) = far();
    let studio = Studio::new(&[("index.html", b"<h1>Boats</h1>"), ("look.css", b"p {}")]);
    let page = studio.opens(&mut one, talk, "index.html");
    studio.gets(&mut one, page, "look.css").unwrap();
    let mut two = in_another_window(&mut one, page, &file_url(&format!("{HOME}/index.html")));
    studio.writes("look.css", 8, b"p { color: red }");
    (0..2).for_each(|_| studio.looks(&mut two, page));
    assert_eq!(again(&two, page), 1);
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
        let asked = beside::asked(&s.window.nova, "other");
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

/// A gallery of sixty pictures, and a press on a link in it: the next page does not stand behind them, and they go with the page.
#[test]
fn the_next_page_far_away_waits_for_no_picture_of_the_one_before() {
    let (mut s, talk) = far();
    let names: Vec<_> = (0..60).map(|n| format!("in/{n}.png")).collect();
    let mut files: Vec<(&str, &[u8])> = names.iter().map(|it| (it.as_str(), &b"one"[..])).collect();
    files.extend([("index.html", &b"<h1>Boats</h1>"[..]), ("next.html", b"<h1>Next</h1>"), ("look.css", b"p {}")]);
    let studio = Studio::new(&files);
    let page = studio.opens(&mut s, talk, "index.html");
    let on = s.window.nova.desk.host_on("other").unwrap();
    studio.gets(&mut s, page, "look.css").unwrap();
    let old: Vec<_> = names.iter().map(|it| studio.wants(&mut s, page, it, None)).collect();
    assert_eq!(beside::asked(&s.window.nova, "other").len(), 8);
    // It is here, so it stands behind nobody.
    let look = studio.wants(&mut s, page, "look.css", None);
    assert_eq!(beside::gave(&mut s.window.nova), [(look, whole(b"p {}"))]);
    hears(&mut s, page, News::Loading);
    let next = studio.wants(&mut s, page, "next.html", None);
    // On a slow line not every place that is free is taken again. Whatever is asked for next, it is this page.
    let (before, mut came) = (beside::asked(&s.window.nova, "other"), 0);
    let is_new = |s: &Screen| beside::asked(&s.window.nova, "other").into_iter().find(|it| !before.contains(it));
    while is_new(&s).is_none() {
        let (id, name, at) = &before[came];
        s.window.nova.hear("other", vec![Down::Got { id: *id, got: studio.gives(name, *at) }]);
        came += 1;
    }
    assert!(is_new(&s).is_some_and(|it| it.1.ends_with("/next.html")), "{:?}", is_new(&s));
    assert_eq!(beside::gave(&mut s.window.nova).len(), came);
    // It stands there now, and wants a picture itself.
    hears(&mut s, page, News::Address(far_page::address(far_page::place(on, HOME), "next.html")));
    let gone = beside::gave(&mut s.window.nova);
    assert_eq!(gone, old[came..].iter().map(|no| (*no, Err(Lacks::Gone))).collect::<Vec<_>>());
    let its = studio.wants(&mut s, page, "in/59.png", None);
    hears(&mut s, page, News::Address(far_page::address(far_page::place(on, HOME), "next.html") + "#top"));
    studio.serves(&mut s);
    let mut got = beside::gave(&mut s.window.nova);
    got.sort_by_key(|it| it.0);
    assert_eq!(got, [(next, whole(b"<h1>Next</h1>")), (its, whole(b"one"))]);
}

/// A page that asks for a fresh picture each second, and its computer is asleep for an hour.
#[test]
fn of_what_a_page_wants_again_and_again_while_its_computer_is_away_only_the_newest_waits() {
    let (mut s, talk) = far();
    let studio = Studio::new(&[("index.html", b"<h1>Boats</h1>"), ("chart.png", b"chart"), ("red.mp4", b"film")]);
    let page = studio.opens(&mut s, talk, "index.html");
    let on = s.window.nova.desk.host_on("other").unwrap();
    goes_away(&mut s);
    let part = studio.wants(&mut s, page, "red.mp4", Some((0, Some(1))));
    let film = studio.wants(&mut s, page, "red.mp4", None);
    let mut all: Vec<_> = (0..50).map(|_| studio.wants(&mut s, page, "chart.png", None)).collect();
    let newest = all.pop().unwrap();
    let gone: Vec<_> = all.into_iter().map(|no| (no, Err(Lacks::Gone))).collect();
    assert_eq!(beside::gave(&mut s.window.nova), gone);
    comes_back(&mut s, on);
    s.until("it is asked for", |s| !beside::asked(&s.window.nova, "other").is_empty());
    studio.serves(&mut s);
    let mut got = beside::gave(&mut s.window.nova);
    got.sort_by_key(|it| it.0);
    let some = Ok(Part { size: 4, at: 0, bytes: b"fi".to_vec() });
    assert_eq!(got, [(part, some), (film, whole(b"film")), (newest, whole(b"chart"))]);
}

/// `history.pushState(0, '', '/about')`: no file is called so, and the page is the one that it was.
#[test]
fn a_page_far_away_that_writes_its_own_address_stays_the_file_that_it_is() {
    let (mut s, talk) = far();
    let studio = Studio::new(&[("index.html", b"<h1>Boats</h1>")]);
    let page = studio.opens(&mut s, talk, "index.html");
    let on = s.window.nova.desk.host_on("other").unwrap();
    let own = far_page::address(far_page::place(on, HOME), "index.html");
    let host = own.trim_end_matches("index.html").to_owned();
    for at in ["about", "", "?tab=2"] {
        hears(&mut s, page, News::Address(host.clone() + at));
        hears(&mut s, page, News::Title("Boats".into()));
        hears(&mut s, page, News::Loaded { ok: true });
        s.jump(30.0);
        assert_eq!(path(&s.window.nova, page).unwrap().to_string_lossy(), format!("{HOME}/index.html"), "{at}");
        assert_eq!(line(&s), "on Studio", "{at}");
    }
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
