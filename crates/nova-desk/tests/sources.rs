//! An answer with its sources: small numbers that lead there, and one line under it that says what was read.
#![allow(clippy::unwrap_used)]

use crate::sees::World;
use nova_desk::*;
use nova_model::{
    Body, Ended, RunId, ThingId, Why,
    sources::{Own, Page, Read, Unread},
};

fn page(n: u32, address: &str, title: &str, dated: &str) -> Page {
    Page { n, address: address.into(), title: title.into(), dated: dated.into(), ..Page::default() }
}

/// The first source, its copy, one that says the opposite, one that is not there and one behind a sign-in.
fn read() -> Read {
    let no = |page, status, no| Page { status, no: Some(no), ..page };
    Read {
        pages: vec![
            page(1, "https://harbour.example/ferry", "The ferry", "2026-05-14"),
            Page { same: Some(1), ..page(2, "https://copies.example/ferry", "The ferry (copy)", "") },
            page(3, "https://town.example/prices", "Prices", "2026-09-02"),
            no(page(4, "https://town.example/old/ferry", "Not found", ""), Some(404), Unread::NotThere),
            no(page(5, "https://club.example/ferry", "Sign in", ""), None, Unread::SignIn),
        ],
        against: vec![[1, 3]],
        named: vec![1, 2, 3, 4],
        ..Read::default()
    }
}

const TEXT: &str = "It runs every 20 minutes [s2]. One says 4 euros, the other one 6 [s1 vs s3].\n\n- Of all of them [s2, s1, s3]\n\
                    - The old page is gone [s4].\n- That one is made up [s9].\n\nTake `a[s1]`.";

fn answered(w: &mut World, t: ThingId, text: &str, read: Option<Read>) {
    let run = Some(RunId(w.all[0].id()));
    let ended = Ended { why: Why::Done, took: 9_000, read: read.map(Box::new), ..Ended::default() };
    for body in [Body::Words { text: text.into(), done: true }, Body::Ended(ended)] {
        let item = w.all[0].item(t, run, body);
        w.all[0].write(vec![], vec![item]);
    }
    w.rest();
}

/// The words of the answer as a window draws them.
fn drawn(w: &World, t: ThingId) -> String {
    let of = |row: Row| {
        if let Is::Words { text, .. } = row.is {
            Some(w.app.desk.with_sources(t, row.id.item, text).into_owned())
        } else {
            None
        }
    };
    w.app.desk.talk(t).filter_map(of).last().unwrap()
}

#[test]
fn an_answer_has_a_small_number_behind_what_it_has_from_a_page() {
    let mut w = World::new(1);
    let t = w.thread(0, "Ferry");
    answered(&mut w, t, TEXT, Some(read()));
    let is = "It runs every 20 minutes[1](nova:source/1). One says 4 euros, the other one 6[1](nova:source/1)[3](nova:source/3).\n\n\
              - Of all of them[1](nova:source/1)[3](nova:source/3)\n\
              - The old page is gone[4](nova:did/source/Not%20there).\n\
              - That one is made up[9](nova:did/source/Not%20read%20by%20Nova).\n\nTake `a[s1]`.";
    assert_eq!(drawn(&w, t), is, "the copy is the page that it copies, and only a source leads somewhere");
    let source = |n| w.app.desk.source(t, n).map(|it| it.address.clone());
    assert_eq!(source(3).as_deref(), Some("https://town.example/prices"));
    assert_eq!(source(9), None);
}

/// A number has no room of its own, so the words around it stand as if it was not there, and none of them becomes something
/// else for it.
#[test]
fn a_number_changes_nothing_of_the_words_around_it() {
    let one = "[1](nova:source/1)";
    for (text, is) in [
        ("It runs [s1], and well.", format!("It runs{one}, and well.")),
        ("It runs. [s1] And well.", format!("It runs.{one} And well.")),
        ("- [s1] says so", format!("- {one} says so")),
        ("1. [s1] says so", format!("1. {one} says so")),
        ("| a | [s1] |", format!("| a | {one} |")),
        ("**So.** [s1]", format!("**So.**{one}")),
        // With this sign before it, it would be a picture.
        ("At last! [s1]", format!("At last\\!{one}")),
        ("At last\\! [s1]", format!("At last\\!{one}")),
        ("C:\\ [s1]", format!("C:\\\\{one}")),
    ] {
        let mut w = World::new(1);
        let t = w.thread(0, "Ferry");
        answered(&mut w, t, text, Some(read()));
        assert_eq!(drawn(&w, t), is, "{text}");
    }
}

/// Nobody knows yet what a number stands for.
#[test]
fn while_the_answer_comes_nothing_stands_for_its_numbers() {
    let mut w = World::new(1);
    let t = w.thread(0, "Ferry");
    let run = Some(RunId(w.all[0].id()));
    let item = w.all[0].item(t, run, Body::Words { text: "It runs [s2].".into(), done: true });
    w.all[0].write(vec![], vec![item]);
    w.rest();
    assert_eq!(drawn(&w, t), "It runs.");
}

#[test]
fn one_line_under_the_answer_says_what_was_read() {
    let mut w = World::new(1);
    let t = w.thread(0, "Ferry");
    let made = vec!["file:///shop/report.md".to_owned()];
    answered(&mut w, t, TEXT, Some(read()));
    let rows = w.rows(t);
    let [Is::Words { .. }, Is::Read { read: it, open: false, rest: false }] = &rows[..] else { panic!("{rows:?}") };
    assert_eq!(sources::pages_read(it), "2 pages, 2 disagree");
    let (row, told) = (w.app.desk.row(t, 1).unwrap(), (0..2).map(|at| w.app.desk.told(t, at).is_some()));
    assert_eq!(told.collect::<Vec<_>>(), [true, false], "how long ago stands under the words, and the list under that");
    let version = row.version;
    let id = row.id;
    w.app.desk.unfold(t, id);
    w.act();
    let row = w.app.desk.row(t, 1).unwrap();
    assert!(matches!(row.is, Is::Read { open: true, .. }) && row.version != version);
    // What came out of it stands under that.
    let run = Some(RunId(w.all[0].id()));
    for body in [
        Body::Words { text: "Here [s1].".into(), done: true },
        Body::Ended(Ended { why: Why::Done, read: Some(read().into()), made, ..Ended::default() }),
    ] {
        let item = w.all[0].item(t, run, body);
        w.all[0].write(vec![], vec![item]);
    }
    w.rest();
    let rows = w.rows(t);
    assert!(matches!(&rows[2..], [Is::Words { .. }, Is::Made(_), Is::Read { .. }]), "{rows:?}");
    assert_eq!((2..5).filter(|at| w.app.desk.told(t, *at).is_some()).collect::<Vec<_>>(), [3]);
}

/// No source, no line: neither when nothing was read, nor when the answer names none of it, or only what was not there.
#[test]
fn an_answer_that_names_no_source_has_no_line() {
    let own = Own { many: 3, what: vec!["ferry prices".into()] };
    for read in [
        None,
        Some(Read { named: vec![], ..read() }),
        Some(Read { named: vec![4], ..read() }),
        Some(Read { own, ..Read::default() }),
    ] {
        let mut w = World::new(1);
        let t = w.thread(0, "Ferry");
        answered(&mut w, t, "It runs [s4].", read);
        assert!(matches!(&w.rows(t)[..], [Is::Words { .. }]), "{:?}", w.rows(t));
        assert!(drawn(&w, t).contains("(nova:did/source/Not%20"), "{}", drawn(&w, t));
    }
}

/// The pages that can be a source, a copy with the one that it copies.
#[test]
fn a_line_says_how_many_pages_and_how_many_disagree() {
    let of =
        |pages: Vec<Page>, against| sources::pages_read(&Read { pages, against, named: vec![1], ..Read::default() });
    let one = |n| page(n, &format!("https://a{n}.example/"), "A", "");
    let no = || Page { no: Some(Unread::NoAnswer), ..one(9) };
    assert_eq!(of(vec![one(1)], vec![]), "1 page");
    assert_eq!(of(vec![one(1), one(2), no()], vec![]), "2 pages");
    assert_eq!(of(vec![one(1), Page { same: Some(1), ..one(2) }], vec![]), "1 page");
    assert_eq!(of(vec![one(1), one(2), one(3), one(4)], vec![[1, 3]]), "4 pages, 2 disagree");
    assert_eq!(of(vec![one(1), one(2), one(3), one(4)], vec![[1, 3], [1, 4]]), "4 pages, 3 disagree");
    assert_eq!(["2026-05-04", "2026-13-04", ""].map(sources::day), [Some("4 May 2026".to_owned()), None, None]);
}

/// Whoever takes the answer elsewhere has its sources with it.
#[test]
fn a_copied_answer_says_its_sources_in_words() {
    let mut w = World::new(1);
    let t = w.thread(0, "Ferry");
    answered(&mut w, t, "It runs [s2]. It costs 6 [s1 vs s3]. Gone [s4], made up [s9].", Some(read()));
    let end = w.app.desk.row(t, 1).unwrap().id.item;
    let is = "It runs [1]. It costs 6 [1 vs 3]. Gone [4], made up [9].\n\n\
              [1] The ferry, 14 May 2026: https://harbour.example/ferry\n\
              [3] Prices, 2 September 2026: https://town.example/prices\n\
              [4] Not there: https://town.example/old/ferry\n\
              [9] Not read by Nova";
    assert_eq!(w.app.desk.whole_answer(t, end).as_deref(), Some(is));
}

/// On a phone the numbers lead to the pages themselves, each with what it is for whoever hears it.
#[test]
fn a_phone_has_the_same_numbers() {
    let mut w = World::new(1);
    let t = w.thread(0, "Ferry");
    answered(&mut w, t, "It runs [s2], gone [s4].", Some(read()));
    let row = w.app.desk.row(t, 0).unwrap();
    let Is::Words { text, .. } = row.is else { panic!("{row:?}") };
    let is = "It runs[1](https://harbour.example/ferry \"nova:source 1, The ferry, harbour.example, 14 May 2026, disagrees with 3\"), \
              gone[4](# \"nova:source 4, Not there\").";
    assert_eq!(w.app.desk.with_links(t, row.id.item, text), is);
}
