//! An answer with its sources, as a person has it: the numbers in it, the line under it and what a press on them does.

use nova_desk::Ground;
use nova_model::{
    Body, Ended, Kind, Said, Sent, ThingId, Who, Why,
    sources::{Own, Page, Read, Unread},
};
use stencil_ui::{NodeId, PointerButton};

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

#[test]
fn a_press_on_a_number_opens_the_page_where_it_stands() {
    let mut s = answered(TEXT, Some(read()));
    assert!(!s.text().contains("[s") && !s.text().contains("nova:"), "{}", s.text());
    let there = |s: &Screen| s.all(".answer .cites:not(.cites-not)");
    let says: Vec<_> = s.each(".answer .cites:not(.cites-not)");
    assert_eq!(says, ["1", "1", "6", "1", "3", "1"], "a copy is the page that it copies");
    let to = there(&s)[4];
    s.over(to);
    s.run(400.0);
    assert_eq!(title(&s, to), "What it costs\ntown.example, 2 September 2026");
    s.press_with(to, PointerButton::Primary);
    s.until("the page", |s| pages(s).iter().any(|it| it.1 == "https://town.example/prices"));
}

#[test]
fn a_number_that_is_no_source_leads_nowhere_and_says_why() {
    let mut s = answered(TEXT, Some(read()));
    let not = s.all(".answer .cites-not");
    let says: Vec<_> = not.iter().map(|it| (s.window.ui.text_content(*it), title(&s, *it))).collect();
    let is = [("4", "Not there"), ("5", "Needs a sign-in"), ("9", "Not read by Nova")];
    assert_eq!(says, is.map(|it| (it.0.to_owned(), it.1.to_owned())));
    for it in not {
        s.press_with(it, PointerButton::Primary);
        s.run(200.0);
    }
    assert!(pages(&s).is_empty(), "{:?}", pages(&s));
}

#[test]
fn one_press_shows_which_pages_were_read_and_two_that_disagree_are_always_seen() {
    let mut s = answered(TEXT, Some(read()));
    assert_eq!(s.each(".read-line .fades"), ["4 pages read, 2 not"]);
    let both = |s: &Screen| s.each(".read-against .read-one");
    let opposite = ["1The ferry to the islandharbour.example14 May 2026", "3What it coststown.example2 September 2026"];
    assert_eq!(both(&s), opposite, "without a press, each with its day");
    assert!(s.all(".read-all").is_empty());
    s.press(".read-line");
    s.run(400.0);
    assert_eq!(both(&s), opposite);
    assert_eq!(
        s.each(".read-all .read-one .read-when"),
        ["14 May 2026", "Same text", "2 September 2026", "Not there", "Needs a sign-in"]
    );
    assert!(s.each(".read-all .read-site").contains(&"boats.example, on Laptop, with a sign-in".into()));
    assert_eq!(
        s.each(".read-all .read-head"),
        ["Not read", "3 lookups by the agent itself. Nova did not see what came of them"]
    );
    let gone = s.all(".read-all .read-no")[0];
    s.press_with(gone, PointerButton::Primary);
    s.until("the page that is not there", |s| pages(s).iter().any(|it| it.1 == "https://town.example/old/ferry"));
    s.press(".read-line");
    s.run(400.0);
    assert!(s.all(".read-all").is_empty());
}

/// Without a source nothing stands under the answer, and it has as much room as ever.
#[test]
fn an_answer_without_a_source_has_no_line() {
    let s = answered("It runs every 20 minutes.", Some(Read { named: vec![], ..read() }));
    assert!(s.all(".read-line").is_empty() && s.all(".cites").is_empty());
}

/// Nothing of it stands beside the talk, however long a name is and however small the window.
#[test]
fn a_hundred_with_long_names_stay_in_their_talk() {
    let mut s = answered("It was built by those who go with it [s1 vs s98].", Some(many()));
    for (wide, high) in [(1440.0, 900.0), (860.0, 700.0), (crate::stood::LEAST.w, crate::stood::LEAST.h)] {
        s.window.ui.set_viewport(wide, high, 1.0);
        s.run(400.0);
        if s.all(".read-all").is_empty() {
            s.press(".read-line");
            s.run(400.0);
        }
        let [x, _, w, _] = s.rect(s.one(".read-for"));
        for it in s.all(".read-one, .read-one > span") {
            let [left, _, room, _] = s.rect(it);
            assert!(left >= x - 13.0 && left + room <= x + w + 13.0, "{wide}: {:?}", s.rect(it));
        }
        assert!(s.rect(s.one(".read-all"))[3] <= 361.0, "it scrolls by itself");
    }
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
                s.press(".read-line");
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
        s.press(".read-line");
        s.shots(&format!("least-{name}-open"), &[least], 400.0);
    }
    let mut s = super::tests::messenger();
    s.until("it rests", |s| s.window.nova.desk.running().is_empty());
    comes(&mut s, TEXT, Some(read()));
    s.shots("nova-shut", &[(1440.0, 900.0)], 1_500.0);
    s.press(".read-line");
    s.shots("nova-open", &[(1440.0, 900.0)], 400.0);
    let mut s = answered(TEXT, Some(read()));
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    for (name, what) in
        [("source", ".answer .cites:not(.cites-not)"), ("unseen", ".answer .cites-not"), ("row", ".read-one")]
    {
        let at = *s.all(what).last().unwrap();
        s.over(at);
        s.run(1_500.0);
        s.shot(&format!("pointed-{name}"));
    }
}

/// `NOVA_PICTURES=<folder>`, run with `--ignored`: the same question and the same answer as `photos_of_an_answer_with_its_sources`
/// on `naid/photos-0.0.10`, to lay beside each other. There an agent hears of no number, so its answer has none.
#[test]
#[ignore = "pictures to look at"]
fn photos_of_an_answer_with_its_sources() {
    let mut s = super::tests::talk("say Good");
    s.until("it rests", |s| s.says(".answer").contains("Good") && s.window.nova.desk.running().is_empty());
    crate::nova::WALL.set(Some(60_000));
    comes(&mut s, TEXT, Some(read()));
    for open in [false, true] {
        if open {
            s.press(".read-line");
        }
        s.over_nothing();
        for look in ["night", "ultra"] {
            s.window.nova.act(|d| _ = d.set("frame", look));
            let name = if open { "open" } else { "rest" };
            s.shots(&format!("answer-{name}-{look}"), &[(1440.0, 900.0), (860.0, 900.0)], 600.0);
        }
    }
    crate::nova::WALL.set(None);
}
