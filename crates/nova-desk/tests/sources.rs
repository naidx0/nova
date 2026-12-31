//! What agents read for an answer is written down, and nobody sees it: an answer with it stands as one without.
#![allow(clippy::unwrap_used)]

use crate::sees::World;
use nova_desk::*;
use nova_model::{
    Body, Ended, RunId, ThingId, Why,
    sources::{Own, Page, Read, Unread},
};

/// Two that disagree, one that is not there, and what the agent looked up by itself.
fn read() -> Read {
    let page = |n: u32, no| Page { n, no, address: format!("https://site{n}.example/ferry"), ..Page::default() };
    Read {
        pages: vec![page(1, None), page(2, None), page(3, Some(Unread::NotThere))],
        against: vec![[1, 2]],
        named: vec![1, 2, 3],
        own: Own { many: 3, what: vec!["ferry prices".into()] },
        ..Read::default()
    }
}

fn answered(w: &mut World, t: ThingId, read: Option<Read>) {
    let run = Some(RunId(w.all[0].id()));
    let ended = Ended { why: Why::Done, took: 9_000, read: read.map(Box::new), ..Ended::default() };
    for body in [Body::Words { text: "One says 4 euros, the other one 6.".into(), done: true }, Body::Ended(ended)] {
        let item = w.all[0].item(t, run, body);
        w.all[0].write(vec![], vec![item]);
    }
    w.rest();
}

#[test]
fn an_answer_with_what_was_read_for_it_stands_as_one_without() {
    let stands = |read| {
        let mut w = World::new(1);
        let t = w.thread(0, "Ferry");
        answered(&mut w, t, read);
        let rows = w.app.desk.talk(t).map(|row| (row.id.part, format!("{:?}", row.is))).collect::<Vec<_>>();
        let told = (0..rows.len()).map(|at| w.app.desk.told(t, at).map(|it| (it.took, it.newest, it.end))).collect();
        let copied = w.app.desk.whole_answer(t, w.app.desk.talk(t).last().unwrap().id.item);
        (rows, told, copied)
    };
    let (rows, told, copied): (_, Vec<_>, _) = stands(None);
    assert!(!rows.is_empty() && told.iter().any(Option::is_some));
    assert_eq!(stands(Some(read())), (rows, told, copied));
}

/// What the engine wrote down with the end of a turn that looked something up.
fn stands() -> Read {
    let own = ["ferry prices", "https://sea.example/a", "https://site1.example/ferry/", "bus prices"];
    Read { own: Own { many: 6, what: own.map(String::from).into() }, stands: true, ..read() }
}

#[test]
fn an_answer_that_was_looked_up_has_one_more_thing_in_its_line_and_a_list_that_is_shut() {
    let mut w = World::new(1);
    let t = w.thread(0, "Ferry");
    answered(&mut w, t, Some(stands()));
    let rows = w.rows(t);
    let [Is::Words { .. }, Is::Read { read, open: false, rest: false }] = &rows[..] else { panic!("{rows:?}") };
    assert_eq!(sources::says(read), "3 pages", "one that both read is one");
    let list: Vec<_> = sources::list(read).iter().map(|it| (it.name, it.site, it.page.is_some())).collect();
    let is = [("site1.example/ferry", "site1.example", true), ("site2.example/ferry", "site2.example", true)];
    assert_eq!(list, [is[0], is[1], ("sea.example/a", "sea.example", false)]);
    assert_eq!(sources::rest(read).as_deref(), Some("1 could not be read, 2 searches"));
    let (_, id, open) = w.app.desk.looked_up(t, 0).unwrap();
    assert!(!open);
    assert!(w.app.desk.looked_up(t, 1).is_none() && w.app.desk.told(t, 1).is_none(), "the list has no line of its own");
    assert_eq!(w.app.desk.row(t, 1).unwrap().id, id);
    w.app.desk.unfold(t, id);
    w.act();
    assert!(matches!(w.rows(t)[1], Is::Read { open: true, rest: false, .. }));
    w.app.desk.unfold(t, RowId { part: Part::Unread, ..id });
    w.act();
    assert!(matches!(w.rows(t)[1], Is::Read { open: true, rest: true, .. }));
    assert!(w.app.desk.looked_up(t, 0).unwrap().2);
    let end = w.app.desk.row(t, 1).unwrap().id.item;
    let copied = w.app.desk.whole_answer(t, end);
    assert_eq!(copied.as_deref(), Some("One says 4 euros, the other one 6."), "it is copied as it was written");
}

#[test]
fn where_nobody_knows_a_page_the_line_says_how_often_it_was_searched() {
    let own = |many, what: &[&str]| Read {
        own: Own { many, what: what.iter().map(|it| (*it).into()).collect() },
        stands: true,
        ..Read::default()
    };
    let says = |it: Read| (sources::says(&it), sources::list(&it).len(), sources::rest(&it));
    assert_eq!(says(own(3, &["a", "b"])), ("2 searches".into(), 0, Some("2 searches".into())));
    assert_eq!(says(own(1, &[])), ("1 search".into(), 0, None));
    assert_eq!(says(own(1, &["https://a.example"])), ("1 page".into(), 1, None));
    assert_eq!(["2026-05-04", "2026-13-04", ""].map(sources::day), [Some("4 May 2026".to_owned()), None, None]);
    assert_eq!(
        ["1", "[12]", "2026", "[s1]", "a", "", "[]"].map(sources::number),
        [Some("1"), Some("12"), None, None, None, None, None]
    );
}
