//! The pictures that an agent read belong to the line that says so.
#![allow(clippy::unwrap_used)]

#[allow(unused_macros)]
macro_rules! soft { ($c:expr $(,$($t:tt)*)?) => { if !$c { BAD.store(true, std::sync::atomic::Ordering::SeqCst); eprintln!("SOFT {}:{} {}", module_path!(), line!(), stringify!($c));  } } }
#[allow(unused_macros)]
macro_rules! soft_eq { ($a:expr, $b:expr $(,$($t:tt)*)?) => { match (&$a,&$b) { (a,b) => if !(*a==*b) { eprintln!("SOFTEQ {}\n   is {:?}\n want {:?}", line!(), a, b); BAD.store(true, std::sync::atomic::Ordering::SeqCst); } } } }
static BAD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
struct AtEnd; impl Drop for AtEnd { fn drop(&mut self) { if !std::thread::panicking() && BAD.load(std::sync::atomic::Ordering::SeqCst) { panic!("soft"); } } }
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
    let _end = AtEnd;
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

    soft!(matches!(w.rows(t)[..], [Is::Live { .. }]), "the newest are only words: {:?}", w.rows(t));
    let word = w.all[0].item(t, run, Body::Words { text: "I see.".into(), done: true });
    w.all[0].write(vec![], vec![word]);
    w.rest();
    let rows = w.rows(t);
    let [Is::Quiet { reads, says, open: false, .. }, Is::Words { .. }] = &rows[..] else { panic!("{rows:?}") };
    soft_eq!((kept(reads), *says), (three.map(String::from).to_vec(), "Read 3 files"), "one line once it speaks");
    let id = w.app.desk.row_ids(t).next().unwrap().0;
    w.app.desk.unfold(t, id);
    w.rest();
    let rows = w.rows(t);
    soft!(
        matches!(&rows[0], Is::Quiet { reads, open: true, .. } if reads.is_empty()),
        "the lines under it have them"
    );
    let own = |it: &Is| if let Is::Work(it) = it { kept(&it.reads) } else { vec![] };
    soft_eq!(rows.iter().flat_map(own).collect::<Vec<_>>(), three, "{rows:?}");
    soft_eq!(kept(&w.app.desk.seen_with(t, "1")), three, "those of its turn, while that goes on");
    w.app.desk.unfold(t, id);

    let end = w.all[0].item(t, run, Body::Ended(Ended { why: Why::Done, ..Ended::default() }));
    w.all[0].write(vec![], vec![end]);
    let other = Some(RunId(w.all[0].id()));
    let next = w.all[0].item(t, other, read("b.png", Some("4")));
    w.all[0].write(vec![], vec![next]);
    w.rest();
    soft_eq!(kept(&w.app.desk.seen_with(t, "1")), three, "and not those of the next one");
    let fold = w.app.desk.row_ids(t).next().unwrap().0;
    w.app.desk.unfold(t, fold);
    w.rest();
    let rows = w.rows(t);
    let kind = rows.iter().position(|it| matches!(it, Is::Quiet { reads, .. } if kept(reads) == three));
    let kind = kind.unwrap_or_else(|| panic!("closed it has them: {rows:?}"));
    let id = w.app.desk.row_ids(t).nth(kind).unwrap().0;
    w.app.desk.unfold(t, id);
    w.rest();
    let under = |it: &Is| if let Is::Work(it) = it { Some((it.reads.len(), it.shown)) } else { None };
    let under: Vec<_> = w.rows(t)[kind + 1..].iter().filter_map(under).take(3).collect();
    soft_eq!(under, [(1, true), (0, false), (2, true)], "open its lines do not show them once more");
}

/// A tool of a server gives one, and a look at a page is one: whoever goes through the turn comes past all of them.
#[test]
fn what_a_tool_gave_stands_at_its_line_too() {
    let _end = AtEnd;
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
    let rows = w.rows(t);
    let small = rows.iter().filter_map(|it| if let Is::Quiet { reads, .. } = it { Some(reads) } else { None });
    let small: Vec<_> = small.flatten().map(|it| it.kept).collect();
    soft_eq!(small, ["1", "2"], "{rows:?}");
    let look = rows.iter().find_map(|it| if let Is::Work(it) = it { Some(&it.pictures) } else { None });
    soft_eq!(look.map(|it| it[0].0), Some("3"), "that of a browser stays a look at it: {rows:?}");
    for kept in ["1", "2", "3"] {
        let all = w.app.desk.seen_with(t, kept);
        soft_eq!(all.iter().map(|it| it.kept).collect::<Vec<_>>(), ["1", "2", "3"]);
        soft!(all[0].name.is_empty() && !all[1].name.is_empty() && all[1].path.is_empty());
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
