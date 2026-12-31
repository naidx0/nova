//! When something came into what is remembered, and the way back from it.
#![allow(clippy::unwrap_used)]

use nova_model::{Memory, MemoryId, Moment, MomentBy, MomentChange, MomentId, MomentLine, ThingId, WANTS};
use nova_store::{Keep, Store};
use std::path::PathBuf;

/// A folder that is deleted at the end, and the file in it.
struct Place(tempfile::TempDir, PathBuf);

fn place() -> Place {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("nova.db");
    Place(folder, file)
}

/// The lines of the newest moment as one reads them, and which were taken back.
fn reads(store: &mut Store, folder: Option<&str>) -> Vec<Vec<String>> {
    let all = store.write(Keep::Soon, |w| w.moments(folder, None, 50)).unwrap().0;
    let line = |it: &MomentLine| {
        let says = match &it.change {
            MomentChange::Added { text, .. } => format!("+ {text}"),
            MomentChange::Changed { was, text, .. } => format!("{was} > {text}"),
            MomentChange::Gone { text, .. } => format!("- {text}"),
            MomentChange::Unknown(it) => panic!("{it}"),
        };
        if it.back { format!("({says})") } else { says }
    };
    all.iter().map(|it| it.did.iter().map(line).collect()).collect()
}

/// The newest moment, and the number of this line in it.
fn line(store: &mut Store, at: usize) -> (MomentId, Option<i64>) {
    let it = store.write(Keep::Soon, |w| w.moments(None, None, 9)).unwrap().0.swap_remove(0);
    (it.id, Some(it.did[at].n))
}

/// The person forgets the sentence that says this.
fn forgets(store: &mut Store, text: &str) {
    let all = store.write(Keep::Soon, |w| w.all_memories()).unwrap().0;
    let id = all.into_iter().find(|it| it.text == text).unwrap().id;
    store.write(Keep::Disk, |w| w.delete_memory(id).and_then(|()| w.unsays_memory(id))).unwrap();
}

/// So many days go by, and Nova is started again.
fn later(store: Store, file: &std::path::Path, days: i64) -> Store {
    drop(store);
    let db = rusqlite::Connection::open(file).unwrap();
    db.execute("UPDATE moments SET at = at - ?", [days * 24 * 3_600_000]).unwrap();
    drop(db);
    Store::open(file).unwrap()
}

fn note(store: &mut Store, text: &str, from: Option<ThingId>, over: Option<&Memory>) -> Memory {
    let id = MemoryId::new();
    store
        .write(Keep::Soon, |w| {
            if let Some(old) = over {
                w.delete_memory(old.id)?;
            }
            let over = over.map(|old| Box::new(old.clone()));
            w.put_memory(Memory { over, ..Memory::new(id, text.into(), None, from, w.now) })?;
            Ok(w.memory(id)?.unwrap())
        })
        .unwrap()
        .0
}

fn texts(store: &mut Store) -> Vec<String> {
    store.write(Keep::Soon, |w| Ok(w.all_memories()?.into_iter().map(|it| it.text).collect())).unwrap().0
}

#[test]
fn what_was_learned_stands_by_who_did_it_and_is_taken_back_whole_or_line_by_line() {
    let Place(_folder, file) = place();
    let mut store = Store::open(&file).unwrap();
    let (one, two) = (ThingId::new(), ThingId::new());
    let tea = note(&mut store, "Tea is green", Some(one), None);
    let cup = note(&mut store, "Cups are blue", Some(one), Some(&tea));
    note(&mut store, "Never on Sundays", Some(two), None);
    let mine = note(&mut store, "Short answers", None, None);
    store.write(Keep::Soon, |w| w.put_memory(Memory { text: "Long answers".into(), ..mine.clone() })).unwrap();
    // That an agent was given it is no change.
    store.write(Keep::Soon, |w| w.put_memory(Memory { used: 7, ..w.memory(cup.id)?.unwrap() })).unwrap();
    let mut all = reads(&mut store, None);
    all.sort();
    assert_eq!(all.len(), 3, "each has its own: {all:?}");
    assert_eq!(all[0], ["+ Never on Sundays"]);
    assert_eq!(all[2], ["+ Tea is green", "Tea is green > Cups are blue"]);
    assert_eq!(all[1], ["+ Short answers", "Short answers > Long answers"]);
    assert_eq!(reads(&mut store, Some("/shop")), Vec::<Vec<String>>::new());

    let moments = store.write(Keep::Soon, |w| w.moments(None, None, 50)).unwrap().0;
    let of = |by| moments.iter().find(|it| it.by == by).unwrap().id;
    let before = store.write(Keep::Soon, |w| w.moments(None, Some((moments[0].at, moments[0].id)), 1)).unwrap().0;
    assert_eq!(before, moments[1..2], "and so on, a few at a time");
    // One line: what was there before is there again.
    let mut back = |id, line| store.write(Keep::Disk, |w| w.take_back_moment(id, line)).map(drop);
    let second = |by| Some(moments.iter().find(|it| it.by == by).unwrap().did[1].n);
    back(of(MomentBy::Session(one)), second(MomentBy::Session(one))).unwrap();
    assert!(back(of(MomentBy::Session(one)), second(MomentBy::Session(one))).is_err(), "only once");
    assert!(back(of(MomentBy::Session(one)), Some(7)).is_err());
    back(of(MomentBy::Person), second(MomentBy::Person)).unwrap();
    let mut left = texts(&mut store);
    left.sort();
    assert_eq!(left, ["Never on Sundays", "Short answers", "Tea is green"]);
    // The rest of it: the sentence has another id by now, and it is still the one that this line is about.
    store.write(Keep::Disk, |w| w.take_back_moment(of(MomentBy::Session(one)), None)).unwrap();
    assert!(!texts(&mut store).contains(&"Tea is green".into()));
    let all = reads(&mut store, None);
    assert!(all.contains(&vec!["(+ Tea is green)".into(), "(Tea is green > Cups are blue)".into()]), "{all:?}");
}

#[test]
fn of_a_whole_moment_goes_what_did_not_change_since_and_one_press_brings_it_back() {
    let Place(_folder, file) = place();
    let mut store = Store::open(&file).unwrap();
    let one = Some(ThingId::new());
    let tea = note(&mut store, "Tea is green", one, None);
    let cup = note(&mut store, "Cups are blue", one, None);
    note(&mut store, "Cups are red", one, Some(&cup));
    let salt = note(&mut store, "Salt is white", one, None);
    store.write(Keep::Soon, |w| w.drops_memory(&salt, MomentBy::Session(one.unwrap()))).unwrap();
    store.write(Keep::Soon, |w| w.put_memory(Memory { text: "Tea is black".into(), ..tea.clone() })).unwrap();
    let of = |store: &mut Store| {
        let all = store.write(Keep::Soon, |w| w.moments(None, None, 9)).unwrap().0;
        all.into_iter().find(|it| it.by == MomentBy::Session(one.unwrap())).unwrap()
    };
    let id = of(&mut store).id;
    let before = texts(&mut store);
    for _ in 0..2 {
        store.write(Keep::Disk, |w| w.take_back_moment(id, None)).unwrap();
        assert_eq!(texts(&mut store), ["Tea is black"], "the person's own words stay");
        let back: Vec<_> = of(&mut store).did.iter().map(|it| it.back).collect();
        assert_eq!(back, [false, true, true, true, true], "and one sees what stayed");
        store.write(Keep::Disk, |w| w.moment_again(id, None)).unwrap();
        assert_eq!(texts(&mut store), before);
        assert!(of(&mut store).did.iter().all(|it| !it.back));
    }
    let first = Some(of(&mut store).did[0].n);
    let no = store.write(Keep::Disk, |w| w.take_back_moment(id, first)).unwrap_err().to_string();
    assert!(no.contains("Tea is green"), "{no}");
    assert!(store.write(Keep::Disk, |w| w.moment_again(id, None)).is_err(), "nothing was taken back");
}

/// After it was taken back, a line still has the words of what stands there again.
#[test]
fn what_the_person_forgets_is_not_in_a_line_that_was_taken_back_either() {
    let Place(_folder, file) = place();
    let mut store = Store::open(&file).unwrap();
    let one = Some(ThingId::new());
    let old = note(&mut store, "Plums are sour", one, None);
    note(&mut store, "Plums are sweet", one, Some(&old));
    let (id, second) = line(&mut store, 1);
    store.write(Keep::Disk, |w| w.take_back_moment(id, second)).unwrap();
    assert_eq!(reads(&mut store, None), [["+ Plums are sour", "(Plums are sour > Plums are sweet)"]]);
    forgets(&mut store, "Plums are sour");
    assert!(reads(&mut store, None).is_empty(), "{:?}", reads(&mut store, None));
}

#[test]
fn after_a_month_nothing_is_done_once_more() {
    let Place(_folder, file) = place();
    let mut store = Store::open(&file).unwrap();
    let old = note(&mut store, "Tea is green", None, None);
    store.write(Keep::Disk, |w| w.put_memory(Memory { text: "Tea is black".into(), ..old.clone() })).unwrap();
    let (id, second) = line(&mut store, 1);
    store.write(Keep::Disk, |w| w.take_back_moment(id, second)).unwrap();
    let mut store = later(store, &file, 40);
    assert!(store.write(Keep::Disk, |w| w.moment_again(id, second)).is_err());
    assert_eq!(texts(&mut store), ["Tea is green"]);
}

/// The window that asks still has the list from before.
#[test]
fn a_line_keeps_its_number_when_another_one_goes() {
    let Place(_folder, file) = place();
    let mut store = Store::open(&file).unwrap();
    let one = Some(ThingId::new());
    for text in ["Tea is green", "Cups are blue", "Salt is white"] {
        note(&mut store, text, one, None);
    }
    let (id, cups) = line(&mut store, 1);
    let (_, salt) = line(&mut store, 2);
    forgets(&mut store, "Tea is green");
    store.write(Keep::Disk, |w| w.take_back_moment(id, cups)).unwrap();
    assert_eq!(texts(&mut store), ["Salt is white"]);
    forgets(&mut store, "Salt is white");
    std::thread::sleep(std::time::Duration::from_millis(5));
    note(&mut store, "Rice is dry", one, None);
    assert!(store.write(Keep::Disk, |w| w.take_back_moment(id, salt)).is_err(), "no other line has its number");
    assert_eq!(texts(&mut store), ["Rice is dry"]);
}

/// A project has it otherwise, and for all others the sentence about everything stays.
#[test]
fn what_did_not_go_does_not_come_back_a_second_time() {
    let Place(_folder, file) = place();
    let mut store = Store::open(&file).unwrap();
    let all = note(&mut store, "Answer in French", None, None);
    let shop = Some("/shop".to_owned());
    let own = Memory {
        over: Some(Box::new(all.clone())),
        ..Memory::new(MemoryId::new(), "Answer in German".into(), shop, Some(ThingId::new()), all.made)
    };
    store.write(Keep::Disk, |w| w.put_memory(own)).unwrap();
    let id = store.write(Keep::Soon, |w| w.moments(Some("/shop"), None, 9)).unwrap().0[0].id;
    let has = |store: &mut Store| {
        let mut has = texts(store);
        has.sort();
        has
    };
    for _ in 0..2 {
        store.write(Keep::Disk, |w| w.take_back_moment(id, None)).unwrap();
        assert_eq!(has(&mut store), ["Answer in French"]);
        assert!(store.write(Keep::Soon, |w| w.memory(all.id)).unwrap().0.is_some(), "it is the same one");
        store.write(Keep::Disk, |w| w.moment_again(id, None)).unwrap();
        assert_eq!(has(&mut store), ["Answer in French", "Answer in German"]);
    }
    forgets(&mut store, "Answer in German");
    assert_eq!(reads(&mut store, None), [["+ Answer in French"]], "that one holds, and so does its line");
    assert_eq!(reads(&mut store, Some("/shop")), Vec::<Vec<String>>::new());
}

/// The one that stays was there already, also with other words, and the other one had to go for it.
#[test]
fn both_stand_again_when_one_had_to_go_for_the_other() {
    for words in ["We ship on Mondays", "We only ship on Mondays"] {
        let Place(_folder, file) = place();
        let mut store = Store::open(&file).unwrap();
        let mine = note(&mut store, "We only ship on Mondays", None, None);
        let other = note(&mut store, "They ship on Sundays", Some(ThingId::new()), None);
        let over = Some(Box::new(other.clone()));
        let now = Memory { over, text: words.into(), ..mine.clone() };
        store.write(Keep::Disk, |w| w.delete_memory(other.id).and_then(|()| w.put_memory(now))).unwrap();
        let all = store.write(Keep::Soon, |w| w.moments(None, None, 9)).unwrap().0;
        let its = |it: &&Moment| it.did.iter().any(|it| matches!(it.change, MomentChange::Changed { .. }));
        let it = all.iter().find(its).unwrap();
        let line = it.did.iter().find(|it| matches!(it.change, MomentChange::Changed { .. })).map(|it| it.n);
        let both = store.write(Keep::Disk, |w| w.take_back_moment(it.id, line)).unwrap().0;
        assert_eq!((both.len(), &both[0].1.text), (1, &other.text));
        let mut has = texts(&mut store);
        has.sort();
        assert_eq!(has, ["They ship on Sundays", "We only ship on Mondays"], "{words}");
        let mine = store.write(Keep::Soon, |w| w.memory(mine.id)).unwrap().0.unwrap();
        assert!(mine.over.is_none(), "{mine:?}");
    }
}

#[test]
fn what_was_removed_is_not_put_over_what_stands_there_now_and_not_after_a_month() {
    let Place(_folder, file) = place();
    let mut store = Store::open(&file).unwrap();
    let tea = note(&mut store, "Tea is green", None, None);
    let (id, first) = line(&mut store, 0);
    store.write(Keep::Disk, |w| w.take_back_moment(id, first)).unwrap();
    store.write(Keep::Disk, |w| w.put_memory(Memory { text: "Tea is black".into(), ..tea.clone() })).unwrap();
    assert!(store.write(Keep::Disk, |w| w.moment_again(id, first)).is_err());
    assert_eq!(texts(&mut store), ["Tea is black"]);
    store.write(Keep::Disk, |w| w.delete_memory(tea.id)).unwrap();
    let mut store = later(store, &file, 40);
    assert!(store.write(Keep::Disk, |w| w.moment_again(id, first)).is_err());
    assert_eq!(texts(&mut store), Vec::<String>::new());
}

/// Whatever took its place names it, also in a line about something else.
#[test]
fn no_word_of_what_is_forgotten_is_left_anywhere_in_the_file() {
    let Place(_folder, file) = place();
    let mut store = Store::open(&file).unwrap();
    let all = note(&mut store, "Plums are sour", None, None);
    let over = Some(Box::new(all.clone()));
    let own =
        Memory { over, ..Memory::new(MemoryId::new(), "Tea is green".into(), Some("/shop".into()), None, all.made) };
    store.write(Keep::Disk, |w| w.put_memory(own.clone())).unwrap();
    let text = "Tea is black".to_owned();
    store.write(Keep::Disk, |w| w.put_memory(Memory { text, ..w.memory(own.id)?.unwrap() })).unwrap();
    forgets(&mut store, "Plums are sour");
    let is = store.write(Keep::Soon, |w| w.memory(own.id)).unwrap().0.unwrap();
    assert!(is.over.is_none() && is.text == "Tea is black", "{is:?}");
    drop(store);
    let db = rusqlite::Connection::open(&file).unwrap();
    let many = "SELECT (SELECT count(*) FROM rows WHERE instr(json, 'Plums'))
                + (SELECT count(*) FROM moment_lines WHERE instr(json || coalesce(was, '') || coalesce(after, ''), 'Plums'))";
    assert_eq!(db.query_row(many, [], |r| r.get::<_, i64>(0)).unwrap(), 0);
}

#[test]
fn what_the_person_forgets_leaves_no_word_and_what_an_agent_forgot_can_come_back() {
    let Place(_folder, file) = place();
    let mut store = Store::open(&file).unwrap();
    let one = ThingId::new();
    let old = note(&mut store, "Plums are sour", Some(one), None);
    let new = note(&mut store, "Plums are sweet", Some(one), Some(&old));
    let tea = note(&mut store, "Tea is green", Some(one), None);
    store.write(Keep::Disk, |w| w.drops_memory(&tea, MomentBy::Session(one))).unwrap();
    assert_eq!(reads(&mut store, None)[0].last().unwrap(), "- Tea is green");
    assert!(store.write(Keep::Disk, |w| w.delete_memory(new.id).and_then(|()| w.unsays_memory(new.id))).unwrap().0);
    assert_eq!(reads(&mut store, None), [["+ Tea is green", "- Tea is green"]], "nor of what it took the place of");
    let (id, gone) = line(&mut store, 1);
    store.write(Keep::Disk, |w| w.take_back_moment(id, gone)).unwrap();
    assert_eq!(texts(&mut store), ["Tea is green"]);
    drop(store);
    let all = [file.clone(), file.with_file_name(format!("{}-wal", file.file_name().unwrap().display()))];
    for file in all.iter().filter_map(|it| std::fs::read(it).ok()) {
        assert!(!file.windows(5).any(|it| it == b"Plums"), "not in the file either");
    }
    // What finds words has them in small letters and in parts, so it is asked which it knows.
    let db = rusqlite::Connection::open(&file).unwrap();
    let all = "SELECT name FROM sqlite_schema WHERE sql LIKE 'CREATE VIRTUAL TABLE % USING fts5 %'";
    let all: Vec<String> =
        db.prepare(all).unwrap().query_map([], |row| row.get(0)).unwrap().map(|it| it.unwrap()).collect();
    assert!(all.len() >= 3, "{all:?}");
    for index in all {
        db.execute_batch(&format!("CREATE VIRTUAL TABLE temp.knows_{index} USING fts5vocab('main', '{index}', 'row')"))
            .unwrap();
        let sql = format!("SELECT count(*) FROM temp.knows_{index} WHERE term LIKE 'plum%'");
        assert_eq!(db.query_row(&sql, [], |row| row.get::<_, i64>(0)).unwrap(), 0, "in {index}");
    }
}

/// A store of a version that knew of no moments, and one whose moments are old.
#[test]
fn older_sentences_have_their_moments_and_old_ones_go() {
    let Place(_folder, file) = place();
    let mut store = Store::open(&file).unwrap();
    let (one, day) = (ThingId::new(), 86_400_000);
    let mut at = |text: &str, ago: i64, from| {
        let new = |now| Memory::new(MemoryId::new(), text.into(), None, from, now - ago * day);
        store.write(Keep::Soon, |w| w.put_memory(new(w.now))).unwrap();
    };
    at("Cups are blue", 40, Some(one));
    at("Tea is green", 40, Some(one));
    at("Never on Sundays", 3, Some(one));
    at("Short answers", 400, None);
    store.write(Keep::Soon, |w| w.put_memory(Memory::new(WANTS, "Be kind".into(), None, None, w.now))).unwrap();
    drop(store);
    let db = rusqlite::Connection::open(&file).unwrap();
    db.execute_batch("DROP TABLE moments; DROP TABLE moment_lines;").unwrap();
    drop(db);
    let mut store = Store::open(&file).unwrap();
    assert_eq!(reads(&mut store, None), [vec!["+ Never on Sundays"], vec!["+ Cups are blue", "+ Tea is green"]]);
    let all = store.write(Keep::Soon, |w| w.moments(None, None, 9)).unwrap().0;
    assert!(all[0].until.is_some() && all[1].until.is_none(), "a month, and not for ever");
    assert_eq!(texts(&mut store).len(), 4, "a sentence stays when its moment goes");
    // What was added can be removed whole, however old. After an hour no word of it is left.
    store.write(Keep::Soon, |w| w.take_back_moment(all[1].id, None)).unwrap();
    assert_eq!((texts(&mut store).len(), reads(&mut store, None).len()), (2, 2));
    rusqlite::Connection::open(&file).unwrap().execute("UPDATE moment_lines SET back = back - 3700000", []).unwrap();
    assert_eq!(reads(&mut store, None), [["+ Never on Sundays"]]);
}

/// Taken away and brought back it has another id, and it is still the one that sessions were given so often.
#[test]
fn what_comes_back_was_given_as_often_as_before() {
    let Place(_folder, file) = place();
    let mut store = Store::open(&file).unwrap();
    let tea = note(&mut store, "Tea is green", None, None);
    store.write(Keep::Soon, |w| (0..3).try_for_each(|_| w.gave(tea.id, 20_000, "a"))).unwrap();
    let (id, first) = line(&mut store, 0);
    store.write(Keep::Disk, |w| w.take_back_moment(id, first)).unwrap();
    store.write(Keep::Disk, |w| w.moment_again(id, first)).unwrap();
    let now = store.write(Keep::Soon, |w| w.all_memories()).unwrap().0.remove(0);
    assert_ne!(now.id, tea.id, "what is gone stays gone on every computer");
    assert_eq!(store.write(Keep::Soon, |w| w.given(now.id)).unwrap().0, [(20_000, "a".into(), 3)]);
}

/// The older one had a day of its own and one in common with the other.
#[test]
fn what_two_names_were_given_counts_together_under_the_one_that_stays() {
    let Place(_folder, file) = place();
    let mut store = Store::open(&file).unwrap();
    let [one, two] = ["Tea is green", "Tea is green"].map(|text| note(&mut store, text, None, None).id);
    let gave = |w: &mut nova_store::Write| {
        w.gave(one, 20_000, "a")?;
        w.gave(two, 20_000, "a")?;
        w.gave(two, 20_001, "b")?;
        w.renames_memory(two, one)
    };
    store.write(Keep::Soon, gave).unwrap();
    let of = |store: &mut Store, id| store.write(Keep::Soon, |w| w.given(id)).unwrap().0;
    assert_eq!(of(&mut store, one), [(20_000, "a".into(), 2), (20_001, "b".into(), 1)]);
    assert_eq!(of(&mut store, two), []);
}

#[test]
fn one_damaged_line_costs_only_itself() {
    let Place(_folder, file) = place();
    let mut store = Store::open(&file).unwrap();
    ["Tea is green", "Cups are blue", "Never on Sundays"].map(|text| note(&mut store, text, None, None));
    drop(store);
    let db = rusqlite::Connection::open(&file).unwrap();
    db.execute("UPDATE moment_lines SET json = '{\"added\":' WHERE json LIKE '%blue%'", []).unwrap();
    drop(db);
    let mut store = Store::open(&file).unwrap();
    assert_eq!(reads(&mut store, None), [["+ Tea is green", "+ Never on Sundays"]]);
    let (id, first) = line(&mut store, 0);
    store.write(Keep::Disk, |w| w.take_back_moment(id, first)).unwrap();
    assert_eq!(reads(&mut store, None), [["(+ Tea is green)", "+ Never on Sundays"]]);
}

/// Back to a version without these cards, a sentence is forgotten there, and then this one again. What went by itself, for
/// another one, by an agent or by "Remove", still says so.
#[test]
fn what_was_forgotten_by_an_older_version_takes_its_words_along() {
    let Place(_folder, file) = place();
    let mut store = Store::open(&file).unwrap();
    let one = Some(ThingId::new());
    let shop = Memory::new(MemoryId::new(), "Mint is out".into(), Some("/shop".into()), None, nova_store::now());
    store.write(Keep::Soon, |w| w.put_memory(shop.clone())).unwrap();
    let mine = note(&mut store, "Short answers", None, None);
    let old = note(&mut store, "Tea is green", one, None);
    note(&mut store, "Tea is black", one, Some(&old));
    let agents = note(&mut store, "Never on Sundays", one, None);
    store.write(Keep::Soon, |w| w.drops_memory(&agents, MomentBy::Session(one.unwrap()))).unwrap();
    let removed = note(&mut store, "Cups are blue", None, None);
    let mut all = store.write(Keep::Soon, |w| w.moments(None, None, 9)).unwrap().0;
    let mut lines = all.iter_mut().flat_map(|it| it.did.iter().map(|line| (it.id, line.clone())));
    let is = |it: &MomentLine| matches!(&it.change, MomentChange::Added { id, .. } if *id == removed.id);
    let (moment, line) = lines.find(|it| is(&it.1)).unwrap();
    store.write(Keep::Disk, |w| w.take_back_moment(moment, Some(line.n))).unwrap();
    // That version knows of no cards.
    store.write(Keep::Disk, |w| w.delete_memory(shop.id).and_then(|()| w.delete_memory(mine.id))).unwrap();
    drop(store);
    let mut store = Store::open(&file).unwrap();
    assert_eq!(reads(&mut store, Some("/shop")), Vec::<Vec<String>>::new());
    let mut all = reads(&mut store, None);
    all.sort();
    let kept = ["+ Tea is green", "Tea is green > Tea is black", "+ Never on Sundays", "- Never on Sundays"];
    assert_eq!(all, [vec!["(+ Cups are blue)"], kept.to_vec()]);
}
