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

    let rows = w.rows(t);
    // While it works they stand at the head of that, and no step under it shows its own once more.
    let [Is::Run { reads, open: false, .. }, steps @ ..] = &rows[..] else { panic!("{rows:?}") };
    assert_eq!(kept(reads), three, "no look at a page");
    let own = |it: &Is| matches!(it, Is::Work(it) if !it.reads.is_empty() && !it.shown);
    assert!(steps.len() == 3 && !steps.iter().any(own), "{steps:?}");
    let word = w.all[0].item(t, run, Body::Words { text: "I see.".into(), done: true });
    w.all[0].write(vec![], vec![word]);
    w.rest();
    let rows = w.rows(t);
    let [Is::Rest { reads, about, open: false, .. }, Is::Words { .. }] = &rows[..] else { panic!("{rows:?}") };
    assert_eq!((kept(reads), *about), (three.map(String::from).to_vec(), "Read 3 files"), "one line once it speaks");
    let id = w.app.desk.row_ids(t).next().unwrap().0;
    w.app.desk.unfold(t, id);
    w.rest();
    let rows = w.rows(t);
    assert!(matches!(&rows[0], Is::Rest { reads, open: true, .. } if reads.is_empty()), "the lines under it have them");
    assert!(matches!(&rows[1], Is::Kind { reads, open: false, .. } if kept(reads) == three), "{rows:?}");
    assert_eq!(kept(&w.app.desk.seen_with(t, "1")), three, "those of its turn, while that goes on");
    w.app.desk.unfold(t, id);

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
    let rows = w.rows(t);
    let kind = rows.iter().position(|it| matches!(it, Is::Kind { reads, .. } if kept(reads) == three));
    let kind = kind.unwrap_or_else(|| panic!("closed it has them: {rows:?}"));
    let id = w.app.desk.row_ids(t).nth(kind).unwrap().0;
    w.app.desk.unfold(t, id);
    w.rest();
    let under = |it: &Is| if let Is::Work(it) = it { Some((it.reads.len(), it.shown)) } else { None };
    let under: Vec<_> = w.rows(t)[kind + 1..].iter().filter_map(under).take(3).collect();
    assert_eq!(under, [(1, true), (0, false), (2, true)], "open its lines do not show them once more");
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
    w.rest();
    let rows = w.rows(t);
    let small = rows.iter().filter_map(|it| if let Is::Rest { reads, .. } = it { Some(reads) } else { None });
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
