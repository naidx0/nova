//! What agents made for the person: one entry for each thing, however often it was made, found by its words.
#![allow(clippy::unwrap_used)]

use nova_model::*;
use nova_store::{Keep, Store};
use std::time::Instant;

const DAY: Ms = 86_400_000;
const NOVA: ThingId = ThingId(uuid::Uuid::nil());

fn new(name: &str, line: &str, at: Ms) -> Piece {
    Piece {
        id: PieceId::new(),
        at,
        thing: ThingId::new(),
        item: ItemId::new(),
        from: "Shop".into(),
        is: Made::File(at_shop(name)),
        name: name.into(),
        line: line.into(),
        topics: vec!["Shop".into()],
        project: None,
        wish: None,
        outside: None,
        own: false,
        better: false,
        before: vec![],
        on: None,
        changed: 0,
        gone: false,
    }
}

fn at_shop(name: &str) -> String {
    format!("file:///home/ada/shop/{name}")
}

fn place() -> (tempfile::TempDir, Store) {
    let folder = tempfile::tempdir().unwrap();
    let store = Store::open(&folder.path().join("nova.db")).unwrap();
    (folder, store)
}

fn makes(store: &mut Store, mark: &str, it: &Piece) {
    store.write(Keep::Soon, |w| w.makes(mark, it.clone())).unwrap();
}

fn all(store: &Store) -> Vec<Piece> {
    store.finder().unwrap().library(NOVA, 100).unwrap()
}

fn finds(store: &Store, words: &str) -> Vec<String> {
    store.finder().unwrap().finds_made(words, NOVA, 10).unwrap().into_iter().map(|it| it.name).collect()
}

#[test]
fn made_again_it_is_the_same_entry_with_one_version_more() {
    let (_folder, mut store) = place();
    let (first, again) =
        (new("report.md", "What sold in October", DAY), new("report.md", "What sold in November", 2 * DAY));
    makes(&mut store, "1", &first);
    makes(&mut store, "2", &again);
    // The end of the same turn told twice is no version, nor is naming it again as it is.
    makes(&mut store, "2", &again);
    makes(&mut store, "2", &new("report.md", "What sold in November", 3 * DAY));
    let it = &all(&store)[..];
    assert!(
        it.len() == 1
            && it[0].line == "What sold in November"
            && (it[0].id, it[0].thing, it[0].at) == (first.id, again.thing, 2 * DAY),
        "{it:?}"
    );
    assert!(
        it[0].before.len() == 1
            && it[0].before[0].thing == first.thing
            && it[0].before[0].line == "What sold in October"
    );
    // One that is only heard of now goes where it belongs.
    makes(&mut store, "", &new("report.md", "", DAY / 2));
    let it = all(&store).remove(0);
    assert_eq!((it.at, it.before.iter().map(|it| it.at).collect::<Vec<_>>()), (2 * DAY, vec![DAY / 2, DAY]));
}

#[test]
fn a_moved_file_is_the_same_entry_and_a_copy_is_one_of_its_own() {
    let (_folder, mut store) = place();
    let first = new("report.md", "What sold", DAY);
    makes(&mut store, "7", &first);
    assert_eq!(store.write(Keep::Soon, |w| w.same("7")).unwrap().0, [at_shop("report.md")]);
    store.write(Keep::Soon, |w| w.lies(&at_shop("report.md"), false)).unwrap();
    assert!(all(&store).is_empty() && finds(&store, "report").is_empty(), "out of sight");
    makes(&mut store, "7", &new("october.md", "What sold", 2 * DAY));
    let it = all(&store);
    assert!(
        it.len() == 1 && it[0].id == first.id && it[0].name == "october.md" && it[0].before.is_empty(),
        "not out of the record: {it:?}"
    );
    assert_eq!((finds(&store, "october").len(), finds(&store, "report").len()), (1, 0));
    makes(&mut store, "7", &new("copy.md", "What sold", 3 * DAY));
    assert_eq!(all(&store).len(), 2);
}

#[test]
fn an_agent_may_better_its_words_and_never_its_history() {
    let (_folder, mut store) = place();
    makes(&mut store, "1", &new("x1.md", "Lines", DAY));
    let before = all(&store).remove(0);
    let better = Piece {
        name: "Prices of winter".into(),
        line: "What tea costs".into(),
        at: 9 * DAY,
        is: Made::File(at_shop("other")),
        ..before.clone()
    };
    store.write(Keep::Soon, |w| w.betters(&better)).unwrap();
    makes(&mut store, "2", &new("x1.md", "Lines", 2 * DAY));
    let now = all(&store).remove(0);
    assert_eq!((&*now.name, &*now.line, now.at, &now.is), ("Prices of winter", "What tea costs", 2 * DAY, &before.is));
    assert_eq!((now.before.len(), now.before[0].at), (1, DAY), "what was, was");
    assert_eq!((finds(&store, "winter tea").len(), finds(&store, "x1").len()), (1, 0));
}

#[test]
fn it_is_found_by_name_line_and_topic_and_nothing_is_when_nothing_fits() {
    let (_folder, mut store) = place();
    makes(&mut store, "1", &new("report.md", "What sold in October", DAY));
    makes(&mut store, "2", &new("report.md", "What sold in November", 3 * DAY));
    makes(&mut store, "3", &new("till.html", "A page for the till", 2 * DAY));
    assert_eq!((finds(&store, "report"), finds(&store, "Novem")), (vec!["report.md".into()], vec!["report.md".into()]));
    assert_eq!(finds(&store, "shop"), ["report.md", "till.html"], "the newest first");
    assert!(finds(&store, "october").is_empty(), "the words of an older version do not say what it is");
    assert!(finds(&store, "snow").is_empty() && finds(&store, " \" ").is_empty());
}

#[test]
fn what_was_only_shown_goes_with_its_talk_and_a_file_stays() {
    let (_folder, mut store) = place();
    let talk = Thing::new(ThingId::new(), WorkspaceId::new(), Kind::Thread { pick: None }, "Hotels".into(), 1);
    store.write(Keep::Soon, |w| w.put_thing(talk.clone())).unwrap();
    let file = Piece { thing: talk.id, ..new("report.md", "", DAY) };
    let table = Piece {
        id: PieceId::new(),
        is: Made::Shown { shape: tools::Shape::Table, title: "Hotels in Oslo".into() },
        name: "Hotels in Oslo".into(),
        ..file.clone()
    };
    makes(&mut store, "1", &file);
    makes(&mut store, "2", &table);
    assert_eq!(all(&store).iter().filter(|it| it.from == "Hotels" && it.project == Some(talk.workspace)).count(), 2);
    store.write(Keep::Soon, |w| w.delete_thing(talk.id)).unwrap();
    assert_eq!((all(&store).len(), finds(&store, "oslo").len(), finds(&store, "report").len()), (1, 0, 1));
}

/// What one computer has the other finds too, each change once, also when a thing or the talk that showed it goes.
#[test]
fn another_computer_hears_of_each_change_once() {
    let ((_a, mut here), (_b, mut there)) = (place(), place());
    let on = (HostId::new(), "Mac".to_string());
    let talk = Thing::new(ThingId::new(), WorkspaceId::new(), Kind::Thread { pick: None }, "Hotels".into(), 1);
    here.write(Keep::Soon, |w| w.put_thing(talk.clone())).unwrap();
    for n in 0..250 {
        makes(&mut here, &n.to_string(), &new(&format!("sheet {n}.md"), "", n));
    }
    let shown = Piece {
        thing: talk.id,
        is: Made::Shown { shape: tools::Shape::Table, title: "Oslo".into() },
        name: "Oslo".into(),
        ..new("", "", 300)
    };
    makes(&mut here, "x", &shown);
    let carry = |here: &Store, there: &mut Store| {
        let (mut far, mut many) = (there.write(Keep::Soon, |w| w.shelves(&on, vec![])).unwrap().0, 0);
        loop {
            let all = here.finder().unwrap().changed_since(far, NOVA).unwrap();
            many += all.len();
            if all.is_empty() {
                return many;
            }
            far = there.write(Keep::Soon, |w| w.shelves(&on, all)).unwrap().0;
        }
    };
    assert_eq!((carry(&here, &mut there), carry(&here, &mut there)), (251, 0));
    let it = there.finder().unwrap().finds_made("oslo", NOVA, 10).unwrap().remove(0);
    assert_eq!((it.on.as_ref(), it.id, &*it.from), (Some(&on), shown.id, "Hotels"));
    here.write(Keep::Soon, |w| w.lies(&at_shop("sheet 77.md"), false)).unwrap();
    here.write(Keep::Soon, |w| w.delete_thing(talk.id)).unwrap();
    makes(&mut here, "new", &new("sheet 8.md", "Snow", 400));
    assert_eq!(carry(&here, &mut there), 3);
    assert_eq!((finds(&there, "oslo").len(), finds(&there, "sheet 77").len(), finds(&there, "snow").len()), (0, 0, 1));
    // Nothing goes back to where it came from, and what is there is no file of this one.
    assert!(there.finder().unwrap().changed_since(0, NOVA).unwrap().is_empty());
    assert!(there.write(Keep::Soon, |w| w.same("")).unwrap().0.is_empty());
}

/// The person looks for it by what is in the file, by its name or by its talk, and by several of these together. An agent
/// finds it by what is said of it.
#[test]
fn the_person_finds_a_file_by_the_words_in_it_and_by_its_talk() {
    let (_folder, mut store) = place();
    let talk = Thing::new(ThingId::new(), WorkspaceId::new(), Kind::Thread { pick: None }, "Hotels".into(), 1);
    store.write(Keep::Soon, |w| w.put_thing(talk.clone())).unwrap();
    makes(&mut store, "a", &Piece { thing: talk.id, ..new("oslo.md", "Three nights", DAY) });
    makes(&mut store, "b", &new("tea.md", "What sold", 2 * DAY));
    let after = |store: &Store, before, count| store.finder().unwrap().unread(before, count).unwrap();
    let unread = |store: &Store| after(store, i64::MAX, 10).into_iter().map(|it| it.1).collect::<Vec<_>>();
    assert_eq!(unread(&store), [at_shop("tea.md"), at_shop("oslo.md")]);
    // One that cannot be read now is passed, and the next one is asked for.
    let (first, _) = after(&store, i64::MAX, 1).remove(0);
    let next = after(&store, first, 1).remove(0);
    assert_eq!((&*next.1, after(&store, next.0, 1).len()), (&*at_shop("oslo.md"), 0));
    store.write(Keep::Soon, |w| w.reads(&at_shop("oslo.md"), "Near the harbour, with breakfast")).unwrap();
    store.write(Keep::Soon, |w| w.reads(&at_shop("tea.md"), "")).unwrap();
    assert!(unread(&store).is_empty());
    let looks = |store: &Store, words: &str| {
        let all = store.finder().unwrap().searches_made(words, NOVA, 10, |_| true).unwrap();
        all.into_iter().map(|it| it.name).collect::<Vec<_>>()
    };
    for words in ["harbour", "BREAK", "hotels", "hotels harb", "oslo breakfast", "nights hotel"] {
        assert_eq!(looks(&store, words), ["oslo.md"], "{words}");
    }
    assert_eq!((looks(&store, "md").len(), looks(&store, "harbour sold").len(), looks(&store, "").len()), (2, 0, 0));
    // A word of a script whose vowels are signs of their own.
    makes(&mut store, "c", &new("हिन्दी चाय.md", "", 3 * DAY));
    assert_eq!(
        (looks(&store, "हिन्दी"), looks(&store, "harbour")),
        (vec!["हिन्दी चाय.md".to_owned()], vec!["oslo.md".to_owned()])
    );
    assert!(finds(&store, "harbour").is_empty(), "an agent hears nothing of what is in it");
}

/// However many files of code hold the word, too.
#[test]
fn what_the_person_does_not_see_takes_no_place_among_what_is_found() {
    let (_folder, mut store) = place();
    makes(&mut store, "tea", &new("tea.md", "", DAY));
    for n in 0..20 {
        makes(&mut store, &n.to_string(), &new(&format!("tea {n}.py"), "", 2 * DAY + n));
    }
    let shows = |it: &Piece| matches!(&it.is, Made::File(url) if !files::is_code(url));
    let all = store.finder().unwrap().searches_made("tea", NOVA, 10, shows).unwrap();
    assert_eq!(all.into_iter().map(|it| it.name).collect::<Vec<_>>(), ["tea.md"]);
}

/// In parts, each once and in the order of the whole, also when many are of one moment and one of them is gone.
#[test]
fn what_is_more_than_a_window_gets_at_once_comes_in_parts() {
    let (_folder, mut store) = place();
    for n in 0..70 {
        makes(&mut store, &n.to_string(), &new(&format!("sheet {n}.md"), "", n / 20));
    }
    let ids = |all: &[Piece]| all.iter().map(|it| (it.at, it.id)).collect::<Vec<_>>();
    let whole = ids(&all(&store));
    let mut parts = ids(&store.finder().unwrap().library(NOVA, 15).unwrap());
    assert_eq!(parts.len(), 15);
    loop {
        let next = ids(&store.finder().unwrap().library_after(NOVA, *parts.last().unwrap(), 15).unwrap());
        if next.is_empty() {
            break;
        }
        parts.extend(next);
    }
    assert_eq!(parts, whole);
    // One that is not in the list at all any more: all of that moment are given, and none is left out.
    let after = ids(&store.finder().unwrap().library_after(NOVA, (1, PieceId::new()), 70).unwrap());
    assert_eq!(after, whole.iter().copied().filter(|it| it.0 <= 1).collect::<Vec<_>>());
    let gone = all(&store)[14].clone();
    store.write(Keep::Soon, |w| w.lies(&at_shop(&gone.name), false)).unwrap();
    assert_eq!(ids(&store.finder().unwrap().library_after(NOVA, (gone.at, gone.id), 15).unwrap()), whole[15..30]);
}

/// Every Nova so far wrote down what a turn made, and in any talk, not only one of Nova.
#[test]
fn what_was_made_before_is_known_from_the_talks() {
    let (_folder, mut store) = place();
    let talk = Thing::new(ThingId::new(), WorkspaceId::new(), Kind::Thread { pick: None }, "Shop".into(), 1);
    let end = Body::Ended(Ended {
        why: Why::Done,
        took: 1,
        spent: None,
        model: None,
        agent: String::new(),
        wrote: vec![],
        offers: None,
        read: None,
        goes_on: None,
        steered: None,
        pays: false,
        gave_up: None,
        plan: None,
        made: vec![at_shop("before.md"), "http://localhost:3000/".into()],
        shown: None,
        listed: vec![],
        sites: vec![],
        changed_at: None,
        reason: None,
        seen: None,
        numbers: vec![],
    });
    store
        .write(Keep::Soon, |w| {
            w.put_thing(Thing { touched: w.now, ..talk.clone() })?;
            w.add(talk.id, ItemId::new(), None, end)
        })
        .unwrap();
    let finder = store.finder().unwrap();
    let was = finder.made_since(0, NOVA).unwrap();
    assert!(was.len() == 1 && was[0].0 == talk.id && was[0].3 == Made::File(at_shop("before.md")), "{was:?}");
    assert!(finder.made_since(was[0].2 + 1, NOVA).unwrap().is_empty());
}

/// The rule was there before the number: under 10 ms, built as people have it.
#[test]
fn one_word_in_ten_thousand_is_found_at_once() {
    let (_folder, mut store) = place();
    // Only the clock needs all of them, and a debug build does not ask it. Week 77 is older than the 200 a window has.
    let many = if cfg!(debug_assertions) { 300 } else { 10_000 };
    store
        .write(Keep::Soon, |w| {
            (0..many).try_for_each(|n| {
                w.makes(
                    &n.to_string(),
                    new(&format!("sheet {n}.md"), &format!("Prices of week {n} for tea and cups"), n),
                )
            })
        })
        .unwrap();
    // One more, as at the end of a turn that made something.
    let began = Instant::now();
    makes(&mut store, "new", &new("sheet 9.md", "Prices of tea", 20_000));
    eprintln!("one more: {:?}", began.elapsed());
    let finder = store.finder().unwrap();
    let mut took = vec![];
    for words in ["prices", "week 77", "tea cu", "s"] {
        let began = Instant::now();
        assert!(!finder.finds_made(words, NOVA, 10).unwrap().is_empty(), "{words}");
        took.push(began.elapsed());
    }
    eprintln!("{took:?}");
    if !cfg!(debug_assertions) {
        assert!(took.iter().all(|it| it.as_millis() < 10), "{took:?}");
    }
}

/// Every text of this repository, cut into 2,000 files of 20 KB, as words that differ as much as those of real work.
/// `cargo test --release -p nova-store --test library -- --ignored --nocapture how_large`
#[test]
#[ignore = "a measure"]
fn how_large_the_index_of_the_words_in_files_gets() {
    let mut texts = String::new();
    let mut folders = vec![std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))];
    while let Some(folder) = folders.pop() {
        let mut all: Vec<_> = std::fs::read_dir(folder).unwrap().map(|it| it.unwrap()).collect();
        all.sort_by_key(|it| it.file_name());
        for it in all {
            let (path, name) = (it.path(), it.file_name().to_string_lossy().into_owned());
            if it.file_type().unwrap().is_dir() {
                if !name.starts_with('.') && name != "target" && name != "node_modules" {
                    folders.push(path);
                }
            } else if [".rs", ".md", ".css", ".py"].iter().any(|end| name.ends_with(end)) {
                texts += &String::from_utf8_lossy(&std::fs::read(path).unwrap());
            }
        }
    }
    let letters: Vec<char> = texts.chars().collect();
    let files: Vec<String> = letters.chunks_exact(20_000).cycle().take(2_000).map(|it| it.iter().collect()).collect();
    eprintln!("{} different ones of 2000", files.len().min(letters.len() / 20_000));
    for most in [20_000, 10_000, 8_000, 4_000] {
        let (folder, mut store) = place();
        let size = |store: Store| {
            drop(store);
            let db = rusqlite::Connection::open(folder.path().join("nova.db")).unwrap();
            db.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(())).unwrap();
            let own = db.query_row("SELECT coalesce(sum(length(block)), 0) FROM made_in_data", [], |row| row.get(0));
            (std::fs::metadata(folder.path().join("nova.db")).unwrap().len(), own.unwrap())
        };
        store
            .write(Keep::Soon, |w| {
                (0..2_000).try_for_each(|n| w.makes(&n.to_string(), new(&format!("{n}.md"), "A line", n)))
            })
            .unwrap();
        let (was, _): (u64, i64) = size(store);
        let mut store = Store::open(&folder.path().join("nova.db")).unwrap();
        let cut: Vec<String> = files.iter().map(|it| it.chars().take(most).collect()).collect();
        let (began, mut longest) = (Instant::now(), std::time::Duration::ZERO);
        // As many at a time as after an update.
        for (n, all) in cut.chunks(200).enumerate() {
            let one = Instant::now();
            store
                .write(Keep::Soon, |w| {
                    let mut names = (n * 200..).map(|n| at_shop(&format!("{n}.md")));
                    all.iter().try_for_each(|words| w.reads(&names.next().unwrap(), words))
                })
                .unwrap();
            longest = longest.max(one.elapsed());
        }
        let took = began.elapsed();
        let finds = Instant::now();
        let found = store.finder().unwrap().searches_made("sentence memory", NOVA, 50, |_| true).unwrap().len();
        let finds = finds.elapsed();
        let (now, own) = size(store);
        let (more, own) = ((now - was) as f64 / 1e6, own as f64 / 1e6);
        eprintln!(
            "{most} letters: {more:.1} MB, {own:.1} of it the words, filled in {took:.1?}, at most {longest:.0?} at once, {found} found in {finds:.1?}"
        );
    }
}
