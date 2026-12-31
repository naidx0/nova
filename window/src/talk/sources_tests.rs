//! An answer with its sources, as a person has it: the numbers in it, the line under it and what a press on them does.

use nova_desk::Ground;
use nova_model::{
    Body, Ended, Kind, Said, Sent, ThingId, Who, Why,
    sources::{Own, Page, Read, Unread},
};
use stencil_ui::css::Property;
use stencil_ui::{InputEvent, Key, Modifiers, NodeId, Pointer, PointerButton, TextPos};

use super::tests::hears;
use crate::tests::Screen;

const TEXT: &str = "## The ferry to the island\n\nIt leaves every 20 minutes from the old pier [s1], and on Sundays the last one goes at \
    eight in the evening [s2, s6]. What it costs is not clear: the harbour says **4 euros**, the town says **6 euros** [s1 vs s3].\n\n\
    - Bicycles have a place on the lower deck [s1].\n- The old page of the town is gone [s4], and the club shows its page to members alone [s5].\n\
    - A night boat is said to be planned [s9].";

fn page(n: u32, address: &str, title: &str, dated: &str) -> Page {
    Page { n, address: address.into(), title: title.into(), dated: dated.into(), ..Page::default() }
}

/// The made-up site: the first source, its copy, one that says the opposite, one that is not there and one behind a sign-in.
fn read() -> Read {
    let no = |page, no| Page { no: Some(no), ..page };
    Read {
        pages: vec![
            page(1, "https://harbour.example/ferry", "The ferry to the island", "2026-05-14"),
            Page { same: Some(1), ..page(2, "https://copies.example/a/ferry", "The ferry to the island (copy)", "") },
            page(3, "https://town.example/prices", "What it costs", "2026-09-02"),
            no(page(4, "https://town.example/old/ferry", "Not found", ""), Unread::NotThere),
            no(page(5, "https://club.example/ferry", "Sign in", ""), Unread::SignIn),
            Page {
                on: Some("Laptop".into()),
                signed: true,
                ..page(6, "https://boats.example/sunday", "Boats on Sundays", "")
            },
        ],
        against: vec![[1, 3]],
        named: vec![1, 2, 3, 4, 5, 6],
        own: Own { many: 3, what: vec!["ferry island price".into(), "https://search.example/boats".into()] },
        ..Read::default()
    }
}

/// So many, with names that no line has room for.
fn many() -> Read {
    let long = "How the ferry to the island came to be what it is, told by those who built it and by those who go with it every day of the year";
    let one = |n: u32| {
        let site =
            if n % 3 == 0 { "a-very-long-name-of-a-site-about-boats-and-harbours.example" } else { "harbour.example" };
        let page = page(n, &format!("https://{site}/ferry/{n}"), &format!("{n}. {long}"), "2026-11-30");
        Page { no: (n % 10 == 0).then_some(Unread::NotAllowed), ..page }
    };
    Read { pages: (1..=100).map(one).collect(), named: vec![1, 98], against: vec![[1, 98]], ..Read::default() }
}

fn answered(text: &str, read: Option<Read>) -> Screen {
    let mut s = super::tests::talk("say Good");
    s.until("it rests", |s| s.says(".answer").contains("Good") && s.window.nova.desk.running().is_empty());
    comes(&mut s, text, read);
    s
}

/// A question and its answer come into the talk that is open.
fn comes(s: &mut Screen, text: &str, read: Option<Read>) {
    let ended = Ended { why: Why::Done, took: 34_000, read: read.map(Box::new), ..Ended::default() };
    let asked = Said {
        by: Who::Me,
        text: "When does the ferry go, and what does it cost?".into(),
        files: vec![],
        pick: None,
        sent: Sent::Taken,
        answers: vec![],
        left_out: false,
        chosen: vec![],
    };
    hears(s, [Body::Said(asked), Body::Words { text: text.into(), done: true }, Body::Ended(ended)]);
}

fn title(s: &Screen, at: NodeId) -> String {
    s.window.ui.attr(at, "title").and_then(|it| Some(it.text()?.into_owned())).unwrap_or_default()
}

fn pages(s: &Screen) -> Vec<(ThingId, String)> {
    let of =
        |it: &nova_model::Thing| if let Kind::Page { url, .. } = &it.kind { Some((it.id, url.clone())) } else { None };
    s.window.nova.desk.things().filter_map(of).collect()
}

/// Nine sources, two of which say the opposite, and one that is not there.
fn nine() -> (String, Read) {
    let mut text = String::from("## The ferry to the island\n\n");
    for n in 1..=9 {
        text += &format!(
            "The {n}. thing that somebody who goes there with children and bicycles wants to know is said here [s{n}], and it holds. "
        );
        text += if n % 3 == 0 {
            "\n\n- A point of its own, which is quite long and goes on for more than a line when the window is small [s1, s2].\n\n"
        } else {
            ""
        };
    }
    let mut pages: Vec<_> =
        (1..=9).map(|n| page(n, &format!("https://site{n}.example/a"), &format!("Page {n}"), "")).collect();
    pages.push(Page { no: Some(Unread::NotThere), ..page(10, "https://site10.example/a", "", "") });
    (text, Read { pages, against: vec![[2, 7]], named: (1..=9).collect(), ..Read::default() })
}

/// The same words without a mark.
fn plain(text: &str) -> String {
    let (mut out, mut done) = (String::new(), 0);
    for mark in nova_model::sources::marks(text) {
        out += text[done..mark.at.start].trim_end_matches(' ');
        done = mark.at.end;
    }
    out + &text[done..]
}

const SIZES: [(f32, f32); 3] = [(1440.0, 900.0), (860.0, 700.0), (400.0, 800.0)];

/// Where each part of the last answer stands and how high it is, and where the talk goes on.
fn stands(s: &mut Screen) -> Vec<[f32; 4]> {
    let row = *s.all(".row-answer").last().unwrap();
    let parts = s.window.ui.query_all_in(row, ".md, p, li, h2, .told").unwrap();
    let mut all: Vec<_> = std::iter::once(row).chain(parts).map(|it| s.rect(it)).collect();
    all.push(s.rect(s.one(".talk-end")));
    all.iter().map(|it| it.map(|n| (n * 10.0).round() / 10.0)).collect()
}

fn seen(s: &Screen, at: NodeId) -> bool {
    s.window.ui.node(at).style().computed.number(Property::Opacity).unwrap_or(1.0) > 0.5
}

/// The number that is drawn there.
fn number(s: &Screen, at: NodeId) -> String {
    let drawn = s.window.ui.attr(at, "data-n").and_then(|it| Some(it.text()?.into_owned()));
    drawn.unwrap_or_else(|| s.window.ui.text_content(at))
}

/// The numbers that one sees.
fn numbers(s: &Screen) -> Vec<String> {
    let all = s.all(".answer .cites").into_iter().filter(|it| seen(s, *it));
    all.map(|it| number(s, it)).collect()
}

/// The pointer goes to the first letters of these words.
fn points(s: &mut Screen, words: &str) {
    let doc = &s.window.ui;
    let mut left = s.all(".answer");
    let node = loop {
        let at = left.pop().expect("the words are there");
        if !doc.node(at).is_text() {
            left.extend(doc.children(at));
        } else if doc.text_content(at).contains(words) {
            break at;
        }
    };
    let from = doc.text_content(node).find(words).unwrap();
    let ends = [from, from + words.len()].map(|it| TextPos::new(doc, node, it));
    let it = doc.text_rects(ends[0], ends[1])[0];
    let (x, y, pointer, mods) = (it.x + 3.0, it.y + it.h * 0.6, Pointer::default(), Modifiers::default());
    s.does(InputEvent::PointerMove { x, y, pointer, mods });
    s.run(400.0);
}

/// The pointer goes out of the window.
fn leaves(s: &mut Screen) {
    s.does(InputEvent::PointerLeave);
    s.frame();
}

/// "There's lots of all these numbers": of itself an answer shows none, and stands as if it had no source at all.
#[test]
fn an_answer_with_nine_sources_is_as_high_as_without_one() {
    let (text, read) = nine();
    let (mut with, mut without) = (answered(&text, Some(read)), answered(&plain(&text), None));
    for (wide, high) in SIZES {
        for s in [&mut with, &mut without] {
            s.window.ui.set_viewport(wide, high, 1.0);
            leaves(s);
            s.run(600.0);
        }
        assert_eq!(stands(&mut with), stands(&mut without), "{wide}");
        assert_eq!(numbers(&with), [""; 0], "{wide}");
    }
    assert_eq!(with.all(".read-one").len(), 0);
}

/// Nor does a table, whose columns are as wide as their words, and which a press sorts by them.
#[test]
fn a_table_with_sources_stands_and_sorts_as_without_them() {
    let table = "| Line | Price |\n|---|---|\n| Night boat [s1, s3] | 9 [s1] |\n| Ferry [s3] | 12 [s6] |\n| Taxi | 110 [s9] |\n";
    let (mut with, mut without) = (answered(table, Some(read())), answered(&plain(table), None));
    let cells = |s: &mut Screen| -> Vec<_> {
        s.all(".answer th, .answer td").into_iter().map(|it| (s.window.ui.text_content(it), s.rect(it))).collect()
    };
    for s in [&mut with, &mut without] {
        leaves(s);
        s.run(600.0);
    }
    assert_eq!(cells(&mut with), cells(&mut without));
    points(&mut with, "Night boat");
    assert_eq!(numbers(&with), ["1", "3"]);
    for s in [&mut with, &mut without] {
        s.press(".answer th:last-child");
        s.run(600.0);
        leaves(s);
    }
    assert_eq!(cells(&mut with), cells(&mut without));
}

#[test]
fn the_line_that_is_there_says_how_many_pages_and_whether_two_disagree() {
    let mut s = answered(TEXT, Some(read()));
    assert_eq!(
        s.each(".row-newest .told .read-pages"),
        ["3 pages, 2 disagree"],
        "a copy counts with the page it copies"
    );
    let signs = s.all(".row-newest .told .read-sign").len();
    assert!((1..=3).contains(&signs), "{signs}");
    // It is as quiet as what stands beside it, and as high.
    let [line, pages, took] =
        [".row-newest .told", ".row-newest .read-pages", ".row-newest .told .digits"].map(|it| s.all(it)[0]);
    let colour = |s: &Screen, at| s.window.ui.node(at).style().computed.color(Property::Color);
    assert_eq!(colour(&s, pages), colour(&s, took));
    assert_eq!(s.rect(line)[3], 26.0);
    let s = answered("It runs every 20 minutes [s1].", Some(Read { against: vec![], ..read() }));
    assert_eq!(s.each(".row-newest .told .read-pages"), ["3 pages"]);
}

/// A round sign in this colour for each of these sites, as if one had been there.
fn signs(s: &mut Screen, all: &[(&str, [u8; 3])]) {
    let file = s.folder().join("sign.png");
    for (url, [r, g, b]) in all {
        let dot = |n: i32| if (n % 32 - 16).pow(2) + (n / 32 - 16).pow(2) < 225 { [*r, *g, *b, 255] } else { [0; 4] };
        let dots: Vec<_> = (0..32 * 32).map(|n| stencil_ui::color::Rgba8(dot(n))).collect();
        stencil_image::write_png(&file, 32, 32, &dots).unwrap();
        crate::pages::was_at(&mut s.window.nova, url, "A page");
        crate::pages::is_signed(&mut s.window.nova, url, &std::fs::read(&file).unwrap());
    }
}

const SIGNS: [(&str, [u8; 3]); 3] = [
    ("https://harbour.example/ferry", [58, 134, 255]),
    ("https://town.example/prices", [255, 159, 67]),
    ("https://boats.example/sunday", [46, 196, 138]),
];

/// Of up to three sites, one a little over the other. Those that nobody was at look alike, so one stands for all of them.
#[test]
fn the_line_has_the_signs_of_three_sites_at_the_most() {
    let mut s = super::tests::talk("say Good");
    s.until("it rests", |s| s.says(".answer").contains("Good") && s.window.nova.desk.running().is_empty());
    let (text, read) = nine();
    comes(&mut s, &text, Some(read.clone()));
    let all = |s: &mut Screen| -> Vec<_> { s.all(".row-newest .read-sign").into_iter().map(|it| s.rect(it)).collect() };
    assert_eq!(all(&mut s).len(), 1);
    signs(&mut s, &[1, 3, 5, 8].map(|n| (&*format!("https://site{n}.example/a").leak(), [200, 80, 80])));
    comes(&mut s, &text, Some(read));
    let three = all(&mut s);
    assert_eq!(three.len(), 3);
    assert!(three.windows(2).all(|it| it[1][0] > it[0][0] && it[1][0] < it[0][0] + it[0][2]), "{three:?}");
}

#[test]
fn a_statement_under_the_pointer_shows_its_number_and_nothing_moves() {
    let mut s = answered(TEXT, Some(read()));
    let was = stands(&mut s);
    for (words, shows) in [
        ("It leaves every", &["1"][..]),
        ("on Sundays", &["1", "6"]),
        ("What it costs", &["1", "3"]),
        ("6 euros", &["1", "3"]),
        ("Bicycles", &["1"]),
        ("The ferry to the island", &[]),
        ("the club shows", &["5"]),
        ("A night boat", &["9"]),
    ] {
        points(&mut s, words);
        assert_eq!(numbers(&s), shows, "{words}");
        assert_eq!(stands(&mut s), was, "nothing moves for it: {words}");
    }
    leaves(&mut s);
    s.run(400.0);
    assert_eq!((numbers(&s), stands(&mut s)), (vec![], was));
}

/// It stands behind the last word of its statement, a little over the line, and two of them beside each other.
#[test]
fn a_number_stands_raised_behind_its_statement() {
    let mut s = answered(TEXT, Some(read()));
    for (larger, (wide, high)) in [100, 100, 100, 125].into_iter().zip(SIZES.into_iter().chain([SIZES[0]])) {
        s.window.nova.act(|d| d.show_size(larger));
        s.window.ui.set_viewport(wide, high, 1.0);
        s.run(600.0);
        points(&mut s, "What it costs");
        let two: Vec<_> = s.all(".answer .cites").into_iter().filter(|it| seen(&s, *it)).collect();
        let [a, b] = [s.rect(two[0]), s.rect(two[1])];
        let words = s.all(".answer strong")[1];
        let [x, y, w, h] = s.rect(words);
        assert!((a[0] - x - w).abs() < 4.0, "{wide}: {a:?} behind {:?}", [x, y, w, h]);
        assert!(a[1] < y + h * 0.4 && a[1] > y - 12.0, "{wide}: raised, {a:?} {:?}", [x, y, w, h]);
        assert!(b[0] >= a[0] + a[2] - 1.0 && b[1] == a[1], "{wide}: beside each other, {a:?} {b:?}");
        leaves(&mut s);
        s.run(300.0);
    }
}

#[test]
fn a_press_on_a_number_opens_the_page_where_it_stands() {
    let mut s = answered(TEXT, Some(read()));
    assert!(!s.text().contains("[s") && !s.text().contains("nova:"), "{}", s.text());
    let says: Vec<_> = s.all(".answer .cites:not(.cites-not)").into_iter().map(|it| number(&s, it)).collect();
    assert_eq!(says, ["1", "1", "6", "1", "3", "1"], "a copy is the page that it copies");
    points(&mut s, "What it costs");
    let to = s.all(".answer .cites:not(.cites-not)")[4];
    s.over(to);
    s.run(400.0);
    assert_eq!(numbers(&s), ["1", "3"], "on the way to it, it stays");
    assert_eq!(title(&s, to), "What it costs\ntown.example, 2 September 2026");
    s.press_with(to, PointerButton::Primary);
    s.until("the page", |s| pages(s).iter().any(|it| it.1 == "https://town.example/prices"));
}

#[test]
fn a_number_that_is_no_source_leads_nowhere_and_says_why() {
    let mut s = answered(TEXT, Some(read()));
    let not = s.all(".answer .cites-not");
    let says: Vec<_> = not.iter().map(|it| (number(&s, *it), title(&s, *it))).collect();
    let is = [("4", "Not there"), ("5", "Needs a sign-in"), ("9", "Not read by Nova")];
    assert_eq!(says, is.map(|it| (it.0.to_owned(), it.1.to_owned())));
    for it in not {
        s.press_with(it, PointerButton::Primary);
        s.run(200.0);
    }
    assert!(pages(&s).is_empty(), "{:?}", pages(&s));
}

/// One line each. Two that disagree stand next to each other and say so, and the numbers stand in the text as long.
#[test]
fn one_press_shows_which_pages_and_one_more_which_could_not_be_read() {
    let mut s = answered(TEXT, Some(read()));
    let was = stands(&mut s);
    assert!(s.all(".read-one").is_empty());
    s.press(".row-newest .read-pages");
    leaves(&mut s);
    s.run(600.0);
    assert_eq!(s.each(".read-one .read-name"), ["The ferry to the island", "What it costs", "Boats on Sundays"]);
    assert_eq!(s.each(".read-one .read-site"), ["harbour.example", "town.example", "boats.example"]);
    assert_eq!(s.each(".read-one .read-against"), ["Disagrees, 14 May 2026", "Disagrees, 2 September 2026"]);
    assert_eq!(numbers(&s).len(), 9, "{:?}", numbers(&s));
    let now = stands(&mut s);
    assert_eq!(now[..now.len() - 1], was[..was.len() - 1], "it opens under the line, and the words stay");
    assert!(now.last().unwrap()[1] > was.last().unwrap()[1] + 80.0);
    let highs: Vec<_> = s.all(".read-one").into_iter().map(|it| s.rect(it)[3]).collect();
    assert!(highs.iter().all(|it| *it <= 28.0), "{highs:?}");
    // What was not read.
    assert_eq!(s.each(".read-rest"), ["2 could not be read, 3 looked up by the agent itself"]);
    assert!(s.all(".read-no").is_empty());
    s.press(".read-rest");
    s.run(600.0);
    assert_eq!(s.each(".read-no"), ["town.example/old/ferryNot there", "club.example/ferryNeeds a sign-in"]);
    assert_eq!(s.each(".read-own"), ["ferry island price", "https://search.example/boats"]);
    let last = *s.all(".read-one").last().unwrap();
    s.press_with(last, PointerButton::Primary);
    s.until("the page", |s| pages(s).iter().any(|it| it.1 == "https://boats.example/sunday"));
    s.press(".row-newest .read-pages");
    leaves(&mut s);
    s.run(600.0);
    assert_eq!((s.all(".read-one").len(), numbers(&s)), (0, vec![]));
}

/// Without a source nothing stands under the answer, and it has as much room as ever.
#[test]
fn an_answer_without_a_source_has_no_line() {
    let s = answered("It runs every 20 minutes.", Some(Read { named: vec![], ..read() }));
    assert!(s.all(".read-pages").is_empty() && s.all(".cites").is_empty());
}

/// With the keys alone: a number shows while it has them, opens its page, and so does the list.
#[test]
fn the_keys_alone_reach_a_number_and_the_list() {
    let mut s = answered(TEXT, Some(read()));
    let none = Modifiers::default();
    s.window.ui.focus(*s.all(".row-mine button, .row-mine").last().unwrap());
    let mut met = vec![];
    for _ in 0..60 {
        s.key(Key::Tab, none);
        s.run(200.0);
        let Some(at) = s.window.ui.focused() else { continue };
        if s.window.ui.has_class(at, "cites") {
            assert!(seen(&s, at), "it shows while it has the keys");
            met.push(number(&s, at));
        } else if s.window.ui.has_class(at, "read-pages") {
            break;
        }
    }
    assert_eq!(met, ["1", "1", "6", "1", "3", "1"]);
    assert_eq!(numbers(&s), [""; 0], "and goes with them");
    s.key(Key::Enter, none);
    s.run(600.0);
    assert_eq!(s.all(".read-one").len(), 3);
    s.key(Key::Tab, none);
    s.run(200.0);
    let at = s.window.ui.focused().unwrap();
    assert!(s.window.ui.has_class(at, "read-one"), "the list is the next");
    s.key(Key::Enter, none);
    s.until("the page", |s| pages(s).iter().any(|it| it.1 == "https://harbour.example/ferry"));
}

/// Whoever hears the window hears what each number is and how many there are, with nothing opened.
#[test]
fn a_screen_reader_has_the_sources_without_opening_anything() {
    use stencil_ui::a11y;
    let mut s = answered(TEXT, Some(read()));
    let tree = s.window.ui.accessibility_tree(None);
    let hears = |at: NodeId| {
        let (_, node) = tree.nodes.iter().find(|it| it.0 == a11y::node_id(at)).expect("the system has it");
        node.label().unwrap_or_default().to_owned()
    };
    let says: Vec<_> = s.all(".answer .cites").into_iter().map(hears).collect();
    assert_eq!(says[2], "Source 6, Boats on Sundays, boats.example");
    assert_eq!(says[3], "Source 1, The ferry to the island, harbour.example, 14 May 2026, disagrees with 3");
    assert_eq!(says[4], "Source 3, What it costs, town.example, 2 September 2026, disagrees with 1");
    assert_eq!(says[6], "Source 4, Not there");
    assert_eq!(hears(s.one(".row-newest .read-pages")), "3 pages, 2 disagree");
}

/// Words that somebody chose are those that they see.
#[test]
fn chosen_words_have_no_number_that_nobody_sees() {
    let mut s = answered("It leaves every 20 minutes [s1], also on Sundays [s6].", Some(read()));
    s.press(".row-newest .answer p");
    assert_eq!(s.copies_all().trim(), "It leaves every 20 minutes, also on Sundays.");
}

/// Nothing of it stands beside the talk, however long a name is and however small the window.
#[test]
fn a_hundred_with_long_names_stay_in_their_talk() {
    let mut s = answered("It was built by those who go with it [s1 vs s98].", Some(many()));
    assert_eq!(s.each(".row-newest .read-pages"), ["90 pages, 2 disagree"]);
    for (wide, high) in SIZES.into_iter().chain([(crate::stood::LEAST.w, crate::stood::LEAST.h)]) {
        s.window.ui.set_viewport(wide, high, 1.0);
        s.run(400.0);
        if s.all(".read-all").is_empty() {
            s.press(".row-newest .read-pages");
            s.run(600.0);
        }
        assert_eq!(s.each(".read-one .read-name")[1][..4], *"98. ", "next to the one that it disagrees with");
        let [x, _, w, _] = s.rect(s.one(".read-for"));
        for it in s.all(".read-one, .read-one > span, .read-rest") {
            let [left, _, room, _] = s.rect(it);
            assert!(left >= x - 13.0 && left + room <= x + w + 13.0, "{wide}: {:?}", s.rect(it));
        }
        assert!(s.rect(s.one(".read-all"))[3] <= 361.0, "it scrolls by itself");
    }
}

/// In Nova's own talk it is the same.
#[test]
fn in_the_talk_of_nova_it_is_the_same() {
    let mut s = super::tests::messenger();
    s.until("it rests", |s| s.window.nova.desk.running().is_empty());
    comes(&mut s, TEXT, Some(read()));
    s.run(1_500.0);
    assert_eq!(numbers(&s), [""; 0]);
    points(&mut s, "Bicycles");
    assert_eq!(numbers(&s), ["1"]);
    s.press(".row-newest .read-pages");
    s.run(600.0);
    assert_eq!(s.all(".read-one").len(), 3);
}

/// `NOVA_PICTURES=<folder>`, run with `--ignored`: in the four looks, wide and narrow, shut and open, a hundred with long names.
#[test]
#[ignore = "it makes pictures"]
fn pictures_of_an_answer_with_its_sources() {
    for (name, text, read) in
        [("site", TEXT, read()), ("hundred", "It was built by those who go with it every day [s1 vs s98].", many())]
    {
        let mut s = answered(text, Some(read));
        for open in [false, true] {
            if open {
                s.press(".row-newest .read-pages");
                s.run(400.0);
            }
            s.over_nothing();
            for look in Ground::ALL {
                s.window.nova.act(|d| _ = d.set("frame", look.key()));
                s.run(400.0);
                s.shots(
                    &format!("sources-{name}-{}-{look:?}", if open { "open" } else { "shut" }),
                    &[(1440.0, 900.0), (860.0, 700.0)],
                    400.0,
                );
            }
        }
    }
}

/// `NOVA_PICTURES=<folder>`, run with `--ignored`: the smallest window, Nova's own talk, and a number under the pointer.
#[test]
#[ignore = "it makes pictures"]
fn pictures_of_sources_in_the_smallest_window_and_under_the_pointer() {
    let least = (crate::stood::LEAST.w, crate::stood::LEAST.h);
    for (name, text, read) in [("site", TEXT, read()), ("hundred", "It was built by them [s1 vs s98].", many())] {
        let mut s = answered(text, Some(read));
        s.shots(&format!("least-{name}-shut"), &[least], 400.0);
        s.press(".row-newest .read-pages");
        s.shots(&format!("least-{name}-open"), &[least], 400.0);
    }
    let mut s = super::tests::messenger();
    s.until("it rests", |s| s.window.nova.desk.running().is_empty());
    comes(&mut s, TEXT, Some(read()));
    s.shots("nova-shut", &[(1440.0, 900.0)], 1_500.0);
    s.press(".row-newest .read-pages");
    s.shots("nova-open", &[(1440.0, 900.0)], 400.0);
    let mut s = answered(TEXT, Some(read()));
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    for (name, words, what) in [
        ("source", "What it costs", ".answer .cites:not(.cites-not)"),
        ("unseen", "A night boat", ".answer .cites-not"),
    ] {
        points(&mut s, words);
        s.shot(&format!("pointed-{name}"));
        let at = s.all(what).into_iter().filter(|it| seen(&s, *it)).next_back().unwrap();
        s.over(at);
        s.run(1_500.0);
        s.shot(&format!("pointed-{name}-number"));
    }
    s.press(".row-newest .read-pages");
    s.press(".read-rest");
    s.over(s.all(".read-one")[1]);
    s.run(1_500.0);
    s.shot("pointed-row");
}

/// `NOVA_PICTURES=<folder>`, run with `--ignored`: the same question and the same answer as `photos_of_an_answer_with_its_sources`
/// on `naid/photos-0.0.10`, to lay beside each other. There an agent hears of no number, so its answer has none.
#[test]
#[ignore = "pictures to look at"]
fn photos_of_an_answer_with_its_sources() {
    let mut s = super::tests::talk("say Good");
    s.until("it rests", |s| s.says(".answer").contains("Good") && s.window.nova.desk.running().is_empty());
    crate::nova::WALL.set(Some(60_000));
    signs(&mut s, &SIGNS);
    comes(&mut s, TEXT, Some(read()));
    for open in [false, true] {
        if open {
            s.press(".row-newest .read-pages");
        }
        s.over_nothing();
        for look in ["night", "ultra"] {
            s.window.nova.act(|d| _ = d.set("frame", look));
            let name = if open { "open" } else { "rest" };
            s.shots(&format!("answer-{name}-{look}"), &[(1440.0, 900.0), (400.0, 900.0)], 600.0);
        }
    }
    crate::nova::WALL.set(None);
}

/// `NOVA_PICTURES=<folder>`, run with `--ignored`: sixty pictures a second of a statement under the pointer, the list that
/// opens and what could not be read. `ffmpeg -framerate 60 -i sources-film-%04d.png -pix_fmt yuv420p sources-film.mp4`.
#[test]
#[ignore = "a film"]
fn film_of_an_answer_with_its_sources() {
    let mut s = super::tests::talk("say Good");
    s.until("it rests", |s| s.says(".answer").contains("Good") && s.window.nova.desk.running().is_empty());
    crate::nova::WALL.set(Some(60_000));
    signs(&mut s, &SIGNS);
    comes(&mut s, TEXT, Some(read()));
    s.window.ui.set_viewport(1100.0, 700.0, 1.5);
    leaves(&mut s);
    s.run(1_500.0);
    let n = std::cell::Cell::new(0);
    let rolls = |s: &mut Screen, ms: f64| {
        for _ in 0..(ms * 0.06).round() as usize {
            s.frame_at(s.now + 1000.0 / 60.0);
            s.shot(&format!("sources-film-{:04}", n.replace(n.get() + 1)));
        }
    };
    let goes = |s: &mut Screen, at: NodeId, press: bool| {
        let ((x, y), button, pointer, mods) =
            (s.middle(at), PointerButton::Primary, Pointer::default(), Modifiers::default());
        s.does(InputEvent::PointerMove { x, y, pointer, mods });
        rolls(s, 250.0);
        if press {
            s.does(InputEvent::PointerDown { x, y, button, clicks: 1, pointer, mods });
            s.does(InputEvent::PointerUp { x, y, button, pointer, mods });
        }
    };
    rolls(&mut s, 300.0);
    let price = s.all(".answer strong")[1];
    goes(&mut s, price, false);
    rolls(&mut s, 500.0);
    for (what, ms) in [(".row-newest .read-pages", 800.0), (".read-rest", 700.0), (".row-newest .read-pages", 600.0)] {
        let at = s.one(what);
        goes(&mut s, at, true);
        rolls(&mut s, ms);
    }
    crate::nova::WALL.set(None);
}
