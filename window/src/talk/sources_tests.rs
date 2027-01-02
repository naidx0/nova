//! Where an answer comes from, as a person has it: one small thing in the line under it, and a press that says which pages.

use nova_model::{
    AgentInfo, Body, DoAccount, Down, Ended, Get, Got, Item, ItemId, Kind, ModelInfo, Pick, Row, RunId, Said, Sent, Up,
    Who, Why,
    sources::{Own, Page, Read, Unread},
};
use stencil_ui::css::Property;
use stencil_ui::{InputEvent, Key, Modifiers, NodeId, PointerButton, TextPos};

use super::tests::hears;
use crate::tests::Screen;

const TEXT: &str = "## The ferry to the island\n\nIt leaves every 20 minutes from the old pier, and on Sundays the last one goes at \
    eight in the evening. The harbour says **4 euros**, the town says **6 euros**.\n\n\
    - Bicycles have a place on the lower deck.\n- The club shows its page to members alone.";

fn page(n: u32, address: &str, title: &str, dated: &str) -> Page {
    Page { n, address: address.into(), title: title.into(), dated: dated.into(), ..Page::default() }
}

/// The made-up site: the first page, its copy, two more, one that is not there, one behind a sign-in, and what the agent
/// looked up with tools of its own.
fn read() -> Read {
    let no = |page, no| Page { no: Some(no), ..page };
    let own = ["ferry island price", "https://sea.example/boats", "last boat on sundays"];
    Read {
        pages: vec![
            page(1, "https://harbour.example/ferry", "The ferry to the island", "2026-05-14"),
            Page { same: Some(1), ..page(2, "https://copies.example/a/ferry", "The ferry to the island (copy)", "") },
            page(3, "https://town.example/prices", "What it costs", "2026-09-02"),
            no(page(4, "https://town.example/old/ferry", "Not found", ""), Unread::NotThere),
            no(page(5, "https://club.example/ferry", "Sign in", ""), Unread::SignIn),
            Page { on: Some("Laptop".into()), ..page(6, "https://boats.example/sunday", "Boats on Sundays", "") },
        ],
        own: Own { many: 3, what: own.map(String::from).into() },
        stands: true,
        ..Read::default()
    }
}

/// As its agent wrote it, with a number behind what it has from a page, and a word that leads to one.
const CITED: &str = "## The ferry to the island\n\nIt leaves every 20 minutes from the old pier. Grown-ups pay **6 euros**, children \
    half of that [1](https://town.example/prices#adults). On Sundays the last one goes at eight in the evening, and the [harbour](https://harbour.example/ferry) \
    says so too.\n\n- Bicycles have a place on the lower deck [2](https://boats.example/sunday).";

/// With when each was read: so many minutes ago.
fn read_then() -> Read {
    let mut all = read();
    for (page, ago) in all.pages.iter_mut().zip([5, 5, 64, 65, 65, 3_000]) {
        page.at = crate::nova::now() - ago * 60_000;
    }
    all
}

/// So many, with names that no line has room for.
fn many() -> Read {
    let long = "How the ferry to the island came to be what it is, told by those who built the project and by those who go with it every day of the year";
    let one = |n: u32| {
        let site =
            if n % 3 == 0 { "a-very-long-name-of-a-site-about-boats-and-harbours.example" } else { "harbour.example" };
        let page = page(n, &format!("https://{site}/ferry/{n}"), &format!("{n}. {long}"), "2026-11-30");
        Page { no: (n % 10 == 0).then_some(Unread::NotAllowed), ..page }
    };
    Read { pages: (1..=100).map(one).collect(), stands: true, ..Read::default() }
}

fn answered(text: &str, read: Option<Read>) -> Screen {
    let mut s = super::tests::talk("say Good");
    s.until("it rests", |s| s.says(".answer").contains("Good") && s.window.nova.desk.running().is_empty());
    comes(&mut s, text, read);
    s
}

/// A question and its answer come into the talk that is open, and one more question behind them.
fn comes(s: &mut Screen, text: &str, read: Option<Read>) {
    hears(s, bodies(text, read));
}

fn bodies(text: &str, read: Option<Read>) -> [Body; 3] {
    let ended = Ended { why: Why::Done, took: 34_000, read: read.map(Box::new), ..Ended::default() };
    [
        asks("When does the ferry go, and what does it cost?"),
        Body::Words { text: text.into(), done: true },
        Body::Ended(ended),
    ]
}

fn asks(text: &str) -> Body {
    Body::Said(Said {
        by: Who::Me,
        text: text.into(),
        files: vec![],
        pick: None,
        sent: Sent::Taken,
        answers: vec![],
        left_out: false,
        chosen: vec![],
    })
}

fn title(s: &Screen, at: NodeId) -> String {
    s.window.ui.attr(at, "title").and_then(|it| Some(it.text()?.into_owned())).unwrap_or_default()
}

fn pages(s: &Screen) -> Vec<String> {
    let of = |it: &nova_model::Thing| if let Kind::Page { url, .. } = &it.kind { Some(url.clone()) } else { None };
    s.window.nova.desk.things().filter_map(of).collect()
}

const SIZES: [(f32, f32); 3] = [(1440.0, 900.0), (860.0, 700.0), (480.0, 800.0)];

/// Where each part of all answers and questions stands and how high it is, and where the talk goes on.
fn stands(s: &mut Screen) -> Vec<[f32; 4]> {
    let parts = s.all(".row-answer, .row-mine, .answer .md, .answer p, .answer li, .answer h2, .told, .talk-end");
    parts.iter().map(|it| s.rect(*it).map(|n| (n * 10.0).round() / 10.0)).collect()
}

/// The pointer goes out of the window.
fn leaves(s: &mut Screen) {
    s.does(InputEvent::PointerLeave);
    s.frame();
}

/// Shut it has no room: an old talk is as high as it was, with one more question behind the answer too, and in Nova's own talk.
#[test]
fn a_talk_with_answers_that_were_looked_up_is_as_high_as_without() {
    let all = |read: Option<Read>| [bodies(TEXT, read.clone()), bodies("4 euros.", read)].concat();
    for of_nova in [false, true] {
        let mut two = [Some(read()), None].map(|read| {
            let mut s = if of_nova { super::tests::messenger() } else { answered("Good.", None) };
            s.until("it rests", |s| s.window.nova.desk.running().is_empty());
            hears(&mut s, all(read));
            s
        });
        for (wide, high) in SIZES {
            let [with, without] = two.each_mut().map(|s| {
                s.window.ui.set_viewport(wide, high, 1.0);
                leaves(s);
                s.run(1_500.0);
                stands(s)
            });
            assert_eq!(with, without, "{wide}");
        }
        assert_eq!((two[0].all(".read-pages").len(), two[1].all(".read-pages").len()), (2, 0));
    }
}

#[test]
fn the_line_that_is_there_says_how_many_pages_as_quietly_as_the_rest_of_it() {
    let mut s = answered(TEXT, Some(read()));
    assert_eq!(s.each(".row-newest .told .read-pages"), ["4 pages"], "a copy counts with the page it copies");
    let signs = s.all(".row-newest .told .read-sign").len();
    assert!((1..=3).contains(&signs), "{signs}");
    let [line, pages, took] =
        [".row-newest .told", ".row-newest .read-pages", ".row-newest .told .digits"].map(|it| s.all(it)[0]);
    let colour = |at| s.window.ui.node(at).style().computed.color(Property::Color);
    assert_eq!(colour(pages), colour(took));
    assert_eq!(s.rect(line)[3], 26.0);
    // Of searches alone nobody knows a page, and the line does not claim one.
    let own = Own { many: 2, what: vec!["ferry price".into(), "last boat".into()] };
    let mut s = answered("4 euros.", Some(Read { own, stands: true, ..Read::default() }));
    assert_eq!(s.each(".row-newest .told .read-pages"), ["2 searches"]);
    s.press(".row-newest .read-pages");
    s.run(600.0);
    assert_eq!(s.each(".read-own"), ["ferry price", "last boat"], "one press says which");
    assert!(s.all(".read-rest").is_empty());
}

#[test]
fn work_on_code_has_no_such_line() {
    let s = answered("It pays now.", Some(Read { stands: false, ..read() }));
    assert!(s.all(".row-newest .told").len() == 1 && s.all(".read-pages").is_empty(), "{}", s.text());
}

/// A round sign in this colour for each of these sites, as if one had been there.
pub(super) fn signs(s: &mut Screen, all: &[(&str, [u8; 3])]) {
    let file = s.folder().join("sign.png");
    for (url, [r, g, b]) in all {
        let dot = |n: i32| if (n % 32 - 16).pow(2) + (n / 32 - 16).pow(2) < 225 { [*r, *g, *b, 255] } else { [0; 4] };
        let dots: Vec<_> = (0..32 * 32).map(|n| stencil_ui::color::Rgba8(dot(n))).collect();
        stencil_image::write_png(&file, 32, 32, &dots).unwrap();
        crate::pages::was_at(&mut s.window.nova, url, "A page");
        crate::pages::is_signed(&mut s.window.nova, url, &std::fs::read(&file).unwrap());
    }
}

const SIGNS: [(&str, [u8; 3]); 4] = [
    ("https://harbour.example/ferry", [58, 134, 255]),
    ("https://town.example/prices", [255, 159, 67]),
    ("https://boats.example/sunday", [46, 196, 138]),
    ("https://sea.example/boats", [200, 80, 80]),
];

/// Of up to three sites, one a little over the other. Those that nobody was at look alike, so one stands for all of them.
#[test]
fn the_line_has_the_signs_of_three_sites_at_the_most() {
    let mut s = answered(TEXT, Some(read()));
    let all = |s: &mut Screen| -> Vec<_> { s.all(".row-newest .read-sign").into_iter().map(|it| s.rect(it)).collect() };
    assert_eq!(all(&mut s).len(), 1);
    signs(&mut s, &SIGNS);
    comes(&mut s, TEXT, Some(read()));
    let three = all(&mut s);
    assert_eq!(three.len(), 3);
    assert!(three.windows(2).all(|it| it[1][0] > it[0][0] && it[1][0] < it[0][0] + it[0][2]), "{three:?}");
}

/// One line each, and one more press for what is no page of that list.
#[test]
fn one_press_shows_which_pages_and_one_more_what_could_not_be_read() {
    let mut s = answered(TEXT, Some(read()));
    let was = stands(&mut s);
    assert!(s.all(".read-one").is_empty());
    s.press(".row-newest .read-pages");
    leaves(&mut s);
    s.run(600.0);
    let is = ["The ferry to the island", "What it costs", "Boats on Sundays", "sea.example/boats"];
    assert_eq!(s.each(".read-one .read-name"), is);
    assert_eq!(s.each(".read-one .read-site"), ["harbour.example", "town.example", "boats.example"]);
    let tips: Vec<_> = s.all(".read-one").into_iter().map(|it| title(&s, it)).collect();
    assert_eq!(tips[0], "https://harbour.example/ferry\n14 May 2026\nSame text: https://copies.example/a/ferry");
    assert_eq!(tips[2], "https://boats.example/sunday\non Laptop");
    assert_eq!(tips[3], "https://sea.example/boats\nOpened by the agent");
    let now = stands(&mut s);
    assert_eq!(now[..now.len() - 1], was[..was.len() - 1], "it opens under the line, and the words stay");
    assert!(now.last().unwrap()[1] > was.last().unwrap()[1] + 80.0);
    let highs: Vec<_> = s.all(".read-one").into_iter().map(|it| s.rect(it)[3]).collect();
    assert!(highs.iter().all(|it| *it <= 30.0), "{highs:?}");
    assert_eq!(s.each(".read-rest"), ["Couldn't read 2, 2 searches"]);
    assert!(s.all(".read-no").is_empty());
    s.press(".read-rest");
    s.run(600.0);
    assert_eq!(s.each(".read-no"), ["town.example/old/ferryNot found", "club.example/ferrySign-in required"]);
    assert_eq!(s.each(".read-own"), ["ferry island price", "last boat on sundays"]);
    let last = s.all(".read-one")[2];
    s.press_with(last, PointerButton::Primary);
    s.until("the page", |s| pages(s).iter().any(|it| it == "https://boats.example/sunday"));
    s.press(".row-newest .read-pages");
    leaves(&mut s);
    s.run(600.0);
    assert_eq!(s.all(".read-one").len(), 0);
}

/// "Proper citations on that when you expand as well is very important": the number of the answer, the title, the site, when it
/// was read, and what the answer has from it. A press opens the page where the answer says.
#[test]
fn opened_each_page_has_its_number_its_time_and_the_sentence_that_rests_on_it() {
    let mut s = answered(CITED, Some(read_then()));
    let line = s.rect(s.one(".row-newest .told"));
    s.press(".row-newest .read-pages");
    leaves(&mut s);
    s.run(600.0);
    assert_eq!(s.each(".read-one .read-n"), ["1", "2", "3", "4"]);
    assert_eq!(
        s.each(".read-one .read-name"),
        ["What it costs", "Boats on Sundays", "The ferry to the island", "sea.example/boats"]
    );
    assert_eq!(s.each(".read-one .read-site"), ["town.example", "boats.example", "harbour.example"]);
    let tips: Vec<_> = s.all(".read-one").into_iter().map(|it| title(&s, it)).collect();
    let when = ["Read 1 h ago", "Read 2 days ago", "Read 5 min ago"];
    assert!(tips.iter().zip(when).all(|(tip, when)| tip.contains(when)), "the pointer is told when: {tips:?}");
    assert!(!tips[3].contains("Read "), "nobody knows when of the last one");
    assert_eq!(
        s.each(".read-one .read-says"),
        [
            "Grown-ups pay 6 euros, children half of that.",
            "Bicycles have a place on the lower deck.",
            "On Sundays the last one goes at eight in the evening, and the harbour says so too.",
        ]
    );
    // The first one is as far under the line of the answer as one is from the next: from letters to letters.
    let tops: Vec<_> = s.all(".read-one .read-name").into_iter().map(|it| s.rect(it)).collect();
    let middle = |it: [f32; 4]| it[1] + it[3] / 2.0;
    assert!((middle(tops[0]) - middle(line) - 30.0).abs() <= 1.0, "{line:?} {:?}", tops[0]);
    let first = s.all(".read-one")[0];
    s.press_with(first, PointerButton::Primary);
    s.until("the page", |s| pages(s).iter().any(|it| it == "https://town.example/prices#adults"));
}

/// Without a sentence they are one line each, as far from each other as the first from the line over it.
#[test]
fn the_first_line_is_as_far_under_its_row_as_the_others_from_each_other() {
    let mut s = answered(TEXT, Some(read()));
    s.press(".row-newest .read-pages");
    leaves(&mut s);
    s.run(600.0);
    let mut all = vec![s.one(".row-newest .told .read-pages")];
    all.extend(s.all(".read-one .read-name"));
    all.push(s.one(".read-rest"));
    let middles: Vec<_> = all.into_iter().map(|it| s.rect(it)).map(|it| it[1] + it[3] / 2.0).collect();
    let far: Vec<_> = middles.windows(2).map(|it| it[1] - it[0]).collect();
    let (rest, far) = far.split_last().unwrap();
    assert!(far.len() == 4 && far.iter().all(|it| (it - 30.0).abs() <= 0.6), "{far:?}");
    assert!((40.0..=42.0).contains(rest), "what is no source is a group of its own: {rest}");
}

/// Where the words of each row of the list begin, from the left edge of the answer: its sign, its title, its site.
fn edges(s: &mut Screen, rows: &str, part: &str) -> Vec<f32> {
    let left = s.rect(s.one(".row-newest .answer .md"))[0];
    s.all(&format!("{rows} {part}")).into_iter().map(|it| s.rect(it)[0] - left).collect()
}

/// Where the last letter of this stands.
fn words_end(s: &mut Screen, from: NodeId) -> f32 {
    let text = s.window.ui.children(from).to_vec().into_iter().find(|it| s.window.ui.node(*it).is_text());
    let text = text.expect("words");
    let long = s.window.ui.text_content(text).len();
    let [a, b] = [0, long].map(|at| TextPos::new(&s.window.ui, text, at));
    s.window.ui.text_rects(a, b).into_iter().map(|it| it.x + it.w).fold(0.0, f32::max)
}

/// "Spacing of those is a little off": whatever a source has, its sign and its title stand under those of the one before,
/// and from the last line of one to the first of the next it is always as far.
#[test]
fn sources_stand_on_one_grid_however_long_a_title_is() {
    let mut read = read_then();
    read.pages[2].title = "What it costs to go to the island and back: ".repeat(4);
    let mut s = answered(CITED, Some(read));
    for (wide, high) in SIZES {
        s.window.ui.set_viewport(wide, high, 1.0);
        s.run(400.0);
        if s.all(".read-one").is_empty() {
            s.press(".row-newest .read-pages");
            s.run(600.0);
        }
        if s.all(".read-no").is_empty() {
            s.press(".read-rest");
            s.run(600.0);
        }
        leaves(&mut s);
        // What stands at the end of a line ends where the words may end (decided 64).
        let right = s.rect(s.one(".row-newest .answer .md"));
        let sites: Vec<_> = s.all(".read-line .read-site").into_iter().map(|it| words_end(&mut s, it)).collect();
        assert!(
            sites.len() > 4 && sites.iter().all(|it| (it - right[0] - right[2]).abs() < 1.0),
            "{wide}: {sites:?} {right:?}"
        );
        for part in [".read-sign", ".read-name"] {
            let all = [edges(&mut s, ".read-one", part), edges(&mut s, ".read-no", part)].concat();
            assert!(all.len() > 4 && all.iter().all(|it| (it - all[0]).abs() < 0.6), "{wide} {part}: {all:?}");
        }
        assert!(edges(&mut s, ".read-one", ".read-n")[0].abs() < 0.6, "the numbers begin where the answer does");
        let own = edges(&mut s, ".read-own", ".read-name");
        let names = edges(&mut s, ".read-one", ".read-name")[0];
        assert!(own.len() == 2 && own.iter().all(|it| (it - names).abs() < 0.6), "{own:?}");
        let long = s.rect(s.all(".read-one .read-name")[0]);
        assert!((18.0..=54.5).contains(&long[3]) && (wide > 1000.0 || long[3] > 30.0), "{wide}: {long:?}");
        // From the last words of one to the first of the next.
        let firsts: Vec<_> = s.all(".read-one .read-name").into_iter().map(|it| s.rect(it)).collect();
        let words: Vec<_> =
            s.all(".read-one .read-name, .read-one .read-says").into_iter().map(|it| s.rect(it)).collect();
        let over = |y: f32| words.iter().map(|it| it[1] + it[3]).filter(|it| *it <= y + 0.1).fold(0.0, f32::max);
        let gaps: Vec<_> = firsts.iter().skip(1).map(|it| it[1] - over(it[1])).collect();
        assert!(gaps.iter().all(|it| (it - 12.0).abs() < 0.6), "{wide}: {gaps:?}");
    }
}

/// Numbers that the answer does not have say nothing: then the signs begin where the answer does.
#[test]
fn sources_have_a_number_only_where_the_answer_has_one() {
    let mut s = answered(TEXT, Some(read()));
    s.press(".row-newest .read-pages");
    s.run(600.0);
    assert_eq!((s.all(".read-one").len(), s.all(".read-n").len()), (4, 0));
    assert!(edges(&mut s, ".read-one", ".read-sign").iter().all(|it| it.abs() < 0.6));
}

/// Two are told from each other without one. From three on the number says which is meant.
#[test]
fn two_sources_have_no_number_and_three_have() {
    for many in [2, 3] {
        let pages = [1, 2, 3].map(|n| page(n, &format!("https://harbour.example/{n}"), &format!("Ferry {n}"), ""));
        let read = Read { pages: pages.into_iter().take(many).collect(), stands: true, ..Read::default() };
        let text = "It leaves every 20 minutes [1](https://harbour.example/1), on Sundays until eight [2](https://harbour.example/2).";
        let mut s = answered(text, Some(read));
        s.press(".row-newest .read-pages");
        s.run(600.0);
        assert_eq!((s.all(".read-one").len(), s.all(".read-n").len()), (many, if many < 3 { 0 } else { 3 }));
    }
}

/// The answer names it, and nobody saw that it was opened.
#[test]
fn a_source_that_nobody_opened_says_so() {
    let pages = vec![page(1, "https://harbour.example/1", "Ferry", "")];
    let text = "It leaves every 20 minutes [1](https://harbour.example/1), and it costs 4 euros [2](https://town.example/prices).";
    let mut s = answered(text, Some(Read { pages, stands: true, ..Read::default() }));
    s.press(".row-newest .read-pages");
    s.run(600.0);
    assert_eq!(s.each(".read-one .read-site"), ["harbour.example", "Not opened"]);
}

/// A word of the answer that leads to the web has the small sign of its site before it, as soon as that is known.
#[test]
fn a_link_in_the_text_has_the_sign_of_its_site() {
    let mut s = answered("Good.", None);
    signs(&mut s, &SIGNS);
    comes(&mut s, CITED, Some(read_then()));
    s.run(300.0);
    let sign = s.one(".row-newest .answer .link-to .link-pic");
    assert!(s.window.ui.children(sign).is_empty(), "its own in place of the globe");
    assert_eq!(s.rect(sign)[2], 14.0);
}

#[test]
fn the_keys_alone_reach_the_list() {
    let mut s = answered(TEXT, Some(read()));
    let none = Modifiers::default();
    s.window.ui.focus(*s.all(".row-mine button, .row-mine").last().unwrap());
    let has = |s: &Screen, class: &str| s.window.ui.focused().is_some_and(|it| s.window.ui.has_class(it, class));
    for _ in 0..60 {
        if !has(&s, "read-pages") {
            s.key(Key::Tab, none);
            s.run(200.0);
        }
    }
    assert!(has(&s, "read-pages"));
    s.key(Key::Enter, none);
    s.run(600.0);
    assert_eq!(s.all(".read-one").len(), 4);
    s.key(Key::Tab, none);
    s.run(200.0);
    assert!(has(&s, "read-one"), "the list is the next");
    s.key(Key::Enter, none);
    s.until("the page", |s| pages(s).iter().any(|it| it == "https://harbour.example/ferry"));
}

/// Nothing of it stands beside the talk, however long a name is and however small the window.
#[test]
fn a_hundred_with_long_names_stay_in_their_talk() {
    let mut s = answered("It was built by those who go with it.", Some(many()));
    assert_eq!(s.each(".row-newest .read-pages"), ["90 pages"]);
    for (wide, high) in SIZES.into_iter().chain([(crate::stood::LEAST.w, crate::stood::LEAST.h)]) {
        s.window.ui.set_viewport(wide, high, 1.0);
        s.run(400.0);
        if s.all(".read-all").is_empty() {
            s.press(".row-newest .read-pages");
            s.run(600.0);
        }
        let [x, _, w, _] = s.rect(s.one(".read-for"));
        for it in s.all(".read-one, .read-one > span, .read-rest") {
            let [left, _, room, _] = s.rect(it);
            assert!(left >= x - 13.0 && left + room <= x + w + 13.0, "{wide}: {:?}", s.rect(it));
        }
        assert!(s.rect(s.one(".read-all"))[3] <= 361.0, "it scrolls by itself");
    }
}

/// An agent, or its program, that names a page by a number has a small number there, and what it means by another word of its
/// own stays that word.
#[test]
fn a_number_that_an_agent_wrote_for_a_page_is_small_and_leads_there() {
    let text = "It costs 4 euros [1](https://harbour.example/ferry)[[2]](https://town.example/prices), as [S1] says. See [the town](https://town.example/).";
    let mut s = answered(text, None);
    let small = s.all(".answer .cites");
    assert_eq!(s.each(".answer .cites"), ["1", "[2]"], "as it was written");
    assert!(s.says(".row-newest .answer").contains("as [S1] says. See the town."), "{}", s.text());
    let line = s.rect(s.one(".row-newest .answer p"))[3];
    assert_eq!(line, 24.0, "the line is as high as any other");
    let word = *s.all(".answer .link-to:not(.cites)").last().unwrap();
    let [number, word] = [small[0], word].map(|it| s.rect(it));
    assert!(number[3] < word[3], "smaller than a word");
    assert!(number[1] + number[3] < word[1] + word[3] - 4.0, "and raised: {number:?} {word:?}");
    assert!(s.all(".answer .cites .link-sign").is_empty(), "it has no sign before it");
    s.press_with(small[1], PointerButton::Primary);
    s.until("the page", |s| pages(s).iter().any(|it| it == "https://town.example/prices"));
}

/// `NOVA_PICTURES=<folder>`, run with `--ignored`: in the four looks, wide and narrow, shut and open, a hundred with long names.
#[test]
#[ignore = "it makes pictures"]
fn pictures_of_where_an_answer_comes_from() {
    let named = TEXT.replace("**6 euros**", "**6 euros** [1](https://town.example/prices)");
    for (name, text, read) in [
        ("cited", CITED, read_then()),
        ("site", &*named, read()),
        ("hundred", "It was built by those who go with it every day.", many()),
    ] {
        let mut s = super::tests::talk("say Good");
        s.until("it rests", |s| s.says(".answer").contains("Good") && s.window.nova.desk.running().is_empty());
        crate::nova::WALL.set(Some(60_000));
        signs(&mut s, &SIGNS);
        comes(&mut s, text, Some(read));
        for open in [false, true] {
            if open {
                s.press(".row-newest .read-pages");
                s.run(400.0);
            }
            s.over_nothing();
            for look in nova_desk::Ground::ALL {
                s.window.nova.act(|d| _ = d.set("frame", look.key()));
                let name = format!("60-{name}-{}-{look:?}", if open { "open" } else { "shut" });
                s.shots(&name, &[(1440.0, 900.0), (860.0, 700.0), (480.0, 800.0)], 500.0);
            }
        }
        crate::nova::WALL.set(None);
    }
}

/// An answer of a real agent from real pages, with the signs of their sites from `NOVA_SIGNS`: `<site>.png`.
fn a_person_reads(s: &mut Screen, signs: &std::path::Path, asked: &str, text: &str, read: Read) {
    let thing = super::tests::thing(s);
    for url in read.pages.iter().filter(|it| it.no.is_none()).map(|it| &it.address) {
        let site = url.split('/').nth(2).unwrap();
        let sign = std::fs::read(signs.join(format!("{site}.png"))).unwrap();
        crate::pages::was_at(&mut s.window.nova, url, "A page");
        crate::pages::is_signed(&mut s.window.nova, url, &sign);
    }
    crate::nova::WALL.set(Some(60_000));
    let run = Some(RunId::new());
    let ended = Ended { why: Why::Done, took: 34_000, read: Some(read.into()), ..Ended::default() };
    let all = [asks(asked), Body::Words { text: text.into(), done: true }, Body::Ended(ended)];
    let rev = s.window.nova.desk.thing(thing).unwrap().rev + 1_000;
    let item = |(body, n)| Item { id: ItemId::new(), thing, n, rev, at: crate::nova::now(), run, stands: None, body };
    let items = all.into_iter().zip(1..).map(item).collect();
    let pick = Pick { agent: "codex".into(), model: Some("gpt-6.3-astra".into()), effort: Some("high".into()) };
    let mut row = s.window.nova.desk.thing(thing).unwrap().clone();
    (row.rev, row.name, row.kind) = (rev, "Clocks in 2027".into(), Kind::Thread { pick: Some(pick) });
    // The box has the name of the model as its program says it.
    let label = "GPT-6.3 Astra".into();
    let model = ModelInfo { id: "gpt-6.3-astra".into(), label, efforts: vec!["high".into()], usual: None, is: None };
    let codex = AgentInfo {
        name: "codex".into(),
        label: "Codex".into(),
        version: Some("1.0".into()),
        signed_in: Some(true),
        models: vec![model],
        ..AgentInfo::default()
    };
    let desk = &mut s.window.nova.desk;
    desk.do_account(0, DoAccount::Use { agent: "pretend".into(), account: String::new() });
    let asked = desk.take().into_iter().find_map(|out| match out {
        nova_desk::Out::Say { up: Up::Get { id, get: Get::Agents }, .. } => Some(id),
        _ => None,
    });
    desk.hear(nova_desk::HERE, Down::Got { id: asked.unwrap(), got: Ok(Got::Agents(vec![codex])) });
    let rows = vec![Row::Thing(row)];
    s.window.nova.act(|d| d.hear(nova_desk::HERE, Down::Rows { rev, rows, anew: false }));
    let items = Down::Items { thing, rev, items, older: Some(false), anew: true };
    s.window.nova.act(|d| d.hear(nova_desk::HERE, items));
    s.run(400.0);
}

/// The same as a person has it, with real pages: `NOVA_SIGNS=<folder>` has the sign of each site as `<site>.png`. They belong
/// to those sites and never come into the repository.
#[test]
#[ignore = "it makes pictures, with the signs of real sites"]
fn pictures_of_a_real_answer_from_the_web() {
    let Some(folder) = std::env::var_os("NOVA_SIGNS").map(std::path::PathBuf::from) else { return };
    let mut s = super::tests::talk("say Good");
    s.until("it rests", |s| s.says(".answer").contains("Good") && s.window.nova.desk.running().is_empty());
    let (gov, wiki, dates) = (
        "https://www.gov.uk/when-do-the-clocks-change",
        "https://en.wikipedia.org/wiki/Summer_time_in_Europe",
        "https://www.timeanddate.com/time/change/germany",
    );
    let gone = "https://www.rmg.co.uk/stories/time/when-do-clocks-change-spring-forward-fall-back";
    let own = ["clocks change 2027 Berlin London", "summer time 2027 dates"];
    let read = Read {
        pages: vec![
            page(1, gov, "When do the clocks change?", ""),
            page(2, wiki, "Summer time in Europe", ""),
            page(3, dates, "Daylight Saving Time in Germany", ""),
            Page { no: Some(Unread::NotThere), ..page(4, gone, "Page not found", "") },
        ],
        own: Own { many: 2, what: own.map(String::from).into() },
        stands: true,
        ..Read::default()
    };
    let text = "In 2027 the clocks change on the same two nights in both cities:\n\n\
        - **28 March**, one hour forward. In Berlin 2:00 becomes 3:00, in London 1:00 becomes 2:00.\n\
        - **31 October**, one hour back. In Berlin 3:00 becomes 2:00, in London 2:00 becomes 1:00.\n\n\
        Both change at the same moment, so a call between them stays at its time.";
    a_person_reads(&mut s, &folder, "When do the clocks change in 2027, here in Berlin and in London?", text, read);
    for (name, press) in [("shut", ""), ("open", ".row-newest .read-pages"), ("all", ".read-rest")] {
        if !press.is_empty() {
            s.press(press);
            s.run(600.0);
        }
        s.over_nothing();
        for look in [nova_desk::Ground::Black, nova_desk::Ground::Night] {
            s.window.nova.act(|d| _ = d.set("frame", look.key()));
            s.shots(&format!("60-clocks-{name}-{look:?}"), &[(1440.0, 900.0)], 500.0);
        }
    }
    crate::nova::WALL.set(None);
}

/// Two sources, fifteen with a title that is three lines long, and one that nobody quotes: shut and open, wide and narrow.
#[test]
#[ignore = "it makes pictures, with the signs of real sites"]
fn pictures_of_sources_on_one_grid() {
    let Some(folder) = std::env::var_os("NOVA_SIGNS").map(std::path::PathBuf::from) else { return };
    let all = [
        ("https://www.gov.uk/when-do-the-clocks-change", "When do the clocks change?"),
        ("https://en.wikipedia.org/wiki/Summer_time_in_Europe", "Summer time in Europe"),
        (
            "https://www.timeanddate.com/time/change/germany",
            "Daylight Saving Time Changes in Germany: when the clocks go forward and back in Berlin, Hamburg and Munich in every year from 1916 until 2030, with sunrise and sunset on each of these days",
        ),
        ("https://www.ptb.de/cms/en/summertime", "Summer time"),
        ("https://www.bbc.co.uk/news/uk-clocks-change", "Clocks change: why do we do it?"),
        ("https://www.britannica.com/science/Daylight-Saving-Time", "Daylight Saving Time"),
        ("https://www.nist.gov/pml/daylight-saving-time-rules", "Daylight Saving Time Rules"),
        ("https://www.rmg.co.uk/stories/time/clocks-change", "When do the clocks change?"),
        ("https://www.iana.org/time-zones", "Time Zone Database"),
        ("https://developer.mozilla.org/docs/Intl", "Intl"),
        ("https://de.wikipedia.org/wiki/Sommerzeit", "Sommerzeit"),
        ("https://www.metoffice.gov.uk/weather/clocks-change", "When do the clocks change?"),
        ("https://www.theguardian.com/clock-changes", "Clock changes"),
        ("https://www.nationalgeographic.com/daylight-saving", "Why daylight saving time exists"),
        ("https://www.reuters.com/world/europe/clock-changes", "Europe and its clock changes"),
    ];
    let says = [
        "In 2027 the clocks go forward on **28 March** [1](https://www.gov.uk/when-do-the-clocks-change).",
        "They go back on **31 October** at the same moment in both cities, so a call between Berlin and London stays at its time [2](https://en.wikipedia.org/wiki/Summer_time_in_Europe).",
        "In Berlin 2:00 becomes 3:00, in London 1:00 becomes 2:00 [3](https://www.timeanddate.com/time/change/germany).",
    ];
    let read = |many: usize| Read {
        pages: all.iter().take(many).zip(1..).map(|((url, name), n)| page(n, url, name, "")).collect(),
        stands: true,
        ..Read::default()
    };
    for (name, many, text) in [
        ("two", 2, says[..2].join("\n\n")),
        ("fifteen", 15, says.join("\n\n")),
        ("plain", 4, "On 28 March and on 31 October.".into()),
    ] {
        let mut s = super::tests::talk("say Good");
        s.until("it rests", |s| s.says(".answer").contains("Good") && s.window.nova.desk.running().is_empty());
        a_person_reads(&mut s, &folder, "When do the clocks change in 2027?", &text, read(many));
        s.press(".row-newest .read-pages");
        s.run(600.0);
        s.over_nothing();
        for look in [nova_desk::Ground::Black, nova_desk::Ground::Night] {
            s.window.nova.act(|d| _ = d.set("frame", look.key()));
            s.shots(
                &format!("sources-{name}-{}", look.key()),
                &[(1440.0, 900.0), (860.0, 900.0), (480.0, 800.0)],
                500.0,
            );
        }
        crate::nova::WALL.set(None);
    }
}
