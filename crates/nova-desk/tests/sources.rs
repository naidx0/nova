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
