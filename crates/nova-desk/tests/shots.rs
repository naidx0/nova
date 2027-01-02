//! The pictures that an agent read belong to the line that says so.
#![allow(clippy::unwrap_used)]

use nova_desk::*;
use nova_model::*;

use crate::sees::World;

fn read(target: &str, kept: Option<&str>) -> Body {
    let picture = kept.map(Into::into);
    Body::Call(Call { tool: Tool::Read, target: target.into(), state: CallState::Done, picture, ..Call::default() })
}

fn kept(all: &[Shot]) -> Vec<String> {
    all.iter().map(|it| format!("{} {}", it.path, it.kept)).collect()
}

#[test]
fn what_was_read_stands_at_its_line_while_it_works_and_after() {
    let mut w = World::new(1);
    w.app.die();
    let t = w.thread(0, "Drawings");
    let run = Some(RunId(w.all[0].id()));
    w.all[0].change(t, |it| it.mark = Mark::Working { work: Work::Read });
    let all = [("a.png", Some("1")), ("notes.md", None), ("live.png", Some("2")), ("live.png", Some("3"))];
    let items: Vec<_> = all.iter().map(|it| w.all[0].item(t, run, read(it.0, it.1))).collect();
    let three = ["a.png 1", "live.png 2", "live.png 3"];
    w.all[0].write(vec![], items);
    w.rest();

    let small = |w: &World| -> Vec<Vec<String>> {
        w.rows(t)
            .iter()
            .filter_map(|it| if let Is::Live { reads, .. } = it { Some(kept(reads)) } else { None })
            .collect()
    };
    // The line that counts opens into them (99, #743), and until then the last three have their own.
    let own = [vec![three[0].to_owned()], vec![], vec![three[1].into()], vec![three[2].into()]];
    assert_eq!(small(&w), own[1..]);
    let line = w.app.desk.row_ids(t).next().unwrap().0;
    w.app.desk.unfold(t, line);
    w.rest();
    assert_eq!(small(&w), own, "each at its step");
    let word = w.all[0].item(t, run, Body::Words { text: "I see.".into(), done: true });
    w.all[0].write(vec![], vec![word]);
    w.rest();
    assert_eq!(small(&w), own, "and stay there once it speaks (#730)");
    assert_eq!(kept(&w.app.desk.seen_with(t, "1")), three, "those of its turn, while that goes on");

    let end = w.all[0].item(t, run, Body::Ended(Ended { why: Why::Done, ..Ended::default() }));
    w.all[0].write(vec![], vec![end]);
    let other = Some(RunId(w.all[0].id()));
    let next = w.all[0].item(t, other, read("b.png", Some("4")));
    w.all[0].write(vec![], vec![next]);
    w.rest();
    assert_eq!(kept(&w.app.desk.seen_with(t, "1")), three, "and not those of the next one");
    let fold = w.app.desk.row_ids(t).next().unwrap().0;
    w.app.desk.unfold(t, fold);
    w.rest();
    // Several of a kind are one line (LEAD, #755). It is open, for somebody opened the first of them, and each has its own as it had
    // while it went on.
    let next = vec!["b.png 4".to_owned()];
    let bunch = |w: &World| {
        let ids: Vec<_> = w.app.desk.row_ids(t).map(|it| it.0).collect();
        let at = ids.iter().position(|it| it.part == Part::Bunch).unwrap();
        let Is::Quiet { reads, .. } = &w.rows(t)[at] else { panic!("{:?}", w.rows(t)) };
        (ids[at], kept(reads))
    };
    let opened = ([&own[..], std::slice::from_ref(&next)].concat(), vec![]);
    assert_eq!((small(&w), bunch(&w).1), opened, "{:?}", w.rows(t));
    w.app.desk.unfold(t, bunch(&w).0);
    w.rest();
    assert_eq!((small(&w), bunch(&w).1), (vec![next], three.map(String::from).to_vec()), "shut it has all of them");
    w.app.desk.unfold(t, bunch(&w).0);
    w.rest();
    assert_eq!((small(&w), bunch(&w).1), opened);
}

/// A tool of a server gives one, and a look at a page is one: whoever goes through the turn comes past all of them.
#[test]
fn what_a_tool_gave_stands_at_its_line_too() {
    let mut w = World::new(1);
    w.app.die();
    let t = w.thread(0, "Drawings");
    let run = Some(RunId(w.all[0].id()));
    w.all[0].change(t, |it| it.mark = Mark::Working { work: Work::Read });
    let gave = |tool: &str, kept: &str| {
        let (tool, picture) = (Tool::Other(tool.into()), Some(kept.to_owned()));
        Body::Call(Call { tool, state: CallState::Done, picture, ..Call::default() })
    };
    let all = [read("a.png", Some("1")), gave("cupshop draw", "2"), gave("Chrome", "3")];
    let items = all.into_iter().map(|it| w.all[0].item(t, run, it)).collect();
    w.all[0].write(vec![], items);
    let word = w.all[0].item(t, run, Body::Words { text: "I see.".into(), done: true });
    w.all[0].write(vec![], vec![word]);
    w.rest();
    let line = w.app.desk.row_ids(t).next().unwrap().0;
    w.app.desk.unfold(t, line);
    w.rest();
    let rows = w.rows(t);
    let small = rows.iter().filter_map(|it| if let Is::Live { reads, .. } = it { Some(reads) } else { None });
    let small: Vec<_> = small.flatten().map(|it| it.kept).collect();
    assert_eq!(small, ["1", "2"], "{rows:?}");
    let look = rows.iter().find_map(|it| if let Is::Work(it) = it { Some(&it.pictures) } else { None });
    assert_eq!(look.map(|it| it[0].0), Some("3"), "that of a browser stays a look at it: {rows:?}");
    for kept in ["1", "2", "3"] {
        let all = w.app.desk.seen_with(t, kept);
        assert_eq!(all.iter().map(|it| it.kept).collect::<Vec<_>>(), ["1", "2", "3"]);
        assert!(all[0].name.is_empty() && !all[1].name.is_empty() && all[1].path.is_empty());
    }
}

/// In a turn that is over what a service gave stands where it came, as it did while the turn went on.
#[test]
fn what_a_service_gave_has_its_small_picture_once_the_turn_is_over() {
    let mut w = World::new(1);
    let t = w.thread(0, "Drawings");
    let run = Some(RunId(w.all[0].id()));
    let gave = Body::Call(Call {
        tool: Tool::Other("cupshop draw".into()),
        state: CallState::Done,
        picture: Some("2".into()),
        ..Call::default()
    });
    let ended = Body::Ended(Ended { why: Why::Done, took: 9_000, ..Ended::default() });
    let all = [gave, Body::Words { text: "Done.".into(), done: true }, ended];
    let items = all.into_iter().map(|it| w.all[0].item(t, run, it)).collect();
    w.all[0].write(vec![], items);
    w.rest();
    let press = |w: &mut World, at: usize| {
        let id = w.app.desk.row_ids(t).nth(at).unwrap().0;
        w.app.desk.unfold(t, id);
        w.rest();
    };
    press(&mut w, 0);
    let small = |w: &World| -> Vec<String> {
        let rows = w.rows(t);
        let of = |it: &Is| if let Is::Live { reads, .. } = it { kept(reads) } else { vec![] };
        rows.iter().flat_map(of).collect()
    };
    assert_eq!(small(&w), [" 2"], "{:?}", w.rows(t));
}

/// The page that shows one has its address, and Windows writes the path in another way than that.
#[test]
fn a_page_finds_the_others_by_its_address_on_windows_too() {
    let mut w = World::new(1);
    let t = w.thread(0, "Drawings");
    let run = Some(RunId(w.all[0].id()));
    let all = [r"C:\Users\ada\seen\1.png", r"C:\Users\ada\seen\2.png"];
    let items = all.iter().map(|it| w.all[0].item(t, run, read("a.png", Some(it)))).collect();
    w.all[0].write(vec![], items);
    w.app.desk.go(View::Thing(t));
    w.rest();
    let page = files::file_path(&files::file_url(all[1])).unwrap();
    assert_eq!(w.app.desk.seen_with(t, &page).iter().map(|it| it.kept).collect::<Vec<_>>(), all, "{page}");
}
