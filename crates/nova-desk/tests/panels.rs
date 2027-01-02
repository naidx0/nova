//! What is known as panels: which there are, what stands first on each, and how much sessions were given of it day by day.

use crate::sees::World;
use nova_desk::{
    panels::{DAYS, Panel},
    table::MemoryAs,
    whence::Known,
};
use nova_model::{Came, Given, GivenDay, Memory, MemoryId, Ms, Row as Fact, Sorted, SortedBy};

const DAY: Ms = 24 * 3_600_000;
/// Noon on Wednesday, 30 December 2026.
const NOW: Ms = 1_798_632_000_000;
const TODAY: i64 = NOW / DAY;

fn world(computers: usize) -> World {
    let mut w = World::new(computers);
    w.app.now = NOW;
    w.all.iter_mut().for_each(|it| it.now = NOW);
    w.rest();
    w
}

fn knows(w: &mut World, on: usize, text: &str, ago: Ms, so: impl FnOnce(&mut Memory)) -> MemoryId {
    let id = MemoryId(w.all[on].id());
    let mut it = Memory::new(id, text.into(), None, None, NOW - ago);
    so(&mut it);
    w.all[on].write(vec![Fact::Memory(it)], vec![]);
    w.rest();
    id
}

fn of(folder: &str) -> impl FnOnce(&mut Memory) + use<> {
    let folder = folder.to_owned();
    move |it| it.folder = Some(folder)
}

fn asks(w: &mut World) {
    w.app.desk.ask_given();
    w.rest();
}

/// Each with its sentences.
fn reads(w: &World) -> Vec<(String, Vec<String>)> {
    let d = &w.app.desk;
    let words = |it: &Panel| it.rows.iter().map(|(id, _)| d.sentence_of(*id).unwrap().text.clone()).collect();
    d.panels().iter().map(|it| (it.of.name().to_owned(), words(it))).collect()
}

fn names(w: &World) -> Vec<String> {
    reads(w).into_iter().map(|it| it.0).collect()
}

/// "What sessions were given most stands first", and "What waits for a yes is the first panel" (docs/ideas/memory). No panel
/// of that page is about what is new: the cards beside an open one say when each came, and the page of words begins with it.
#[test]
fn what_waits_comes_first_and_then_all_others_by_use() {
    let mut w = world(1);
    let you = knows(&mut w, 0, "Short answers", 40 * DAY, |_| ());
    let mint = knows(&mut w, 0, "Mint is out", 30 * DAY, of("/work/shop"));
    let tide = knows(&mut w, 0, "Noon is the tide", 20 * DAY, of("/work/harbour"));
    let new = knows(&mut w, 0, "Count the till twice", DAY, of("/work/shop"));
    knows(&mut w, 0, "Pay at once", DAY, |it| it.came = Came::Outside { what: "a letter".into(), instead: None });
    w.all[0].times =
        Some(Given { of: vec![(you, 1), (mint, 2), (tide, 9), (new, 3)], days: vec![], ..Given::default() });
    asks(&mut w);
    let all: Vec<(String, Vec<String>)> = [
        ("Waiting for your approval", vec!["Pay at once"]),
        ("harbour", vec!["Noon is the tide"]),
        ("shop", vec!["Count the till twice", "Mint is out"]),
        ("You", vec!["Short answers"]),
    ]
    .map(|(name, rows)| (name.to_owned(), rows.into_iter().map(str::to_owned).collect()))
    .into();
    assert_eq!(reads(&w), all);
    let used: Vec<_> = w.app.desk.panels().iter().map(|it| it.used).collect();
    assert_eq!(used, [0, 9, 5, 1]);
    // How bright one is says how often it was given, and opened they stand in the same order.
    let shop = &w.app.desk.panels()[2];
    assert_eq!(shop.rows, [(new, 3), (mint, 2)]);
    let open: Vec<_> = w.app.desk.on_panel(&shop.of).iter().map(|it| it.id).collect();
    assert_eq!(open, [new, mint]);
    let given: Vec<_> = w.app.desk.panels().iter().flat_map(|it| it.rows.clone()).collect();
    assert!([(new, 3), (you, 1), (tide, 9)].iter().all(|it| given.contains(it)), "{given:?}");
    // All of it as words begins with what is new.
    assert_eq!(w.app.desk.remembers("")[1].0, Known::New);
}

/// What is about the person is known on both of them, and what each gave to its sessions counts together.
#[test]
fn the_days_of_all_computers_count_together_and_are_asked_for_anew_when_something_was_given() {
    let mut w = world(2);
    let id = MemoryId(w.all[0].id());
    for (n, c) in w.all.iter_mut().enumerate() {
        c.write(vec![Fact::Memory(Memory::new(id, "Short answers".into(), None, None, NOW - 30 * DAY))], vec![]);
        let day = |day, times| GivenDay { folder: None, day, times };
        let days = vec![day(TODAY - 28, 50), day(TODAY - 27, 1), day(TODAY, 2 + n as u64), day(TODAY + 1, 70)];
        c.times = Some(Given { of: vec![(id, 3 + n as u64)], days, ..Given::default() });
    }
    w.rest();
    assert!(w.app.desk.given_due());
    asks(&mut w);
    let all = w.app.desk.panels();
    assert_eq!((all.len(), all[0].used), (1, 7));
    let mut days = [0; DAYS];
    (days[0], days[DAYS - 1]) = (2, 5);
    assert_eq!(all[0].days, days, "what is older, or of a clock that goes ahead, is on no day of these");
    assert!(!w.app.desk.given_due(), "nothing was given since");
    let mut it = Memory::new(id, "Short answers".into(), None, None, NOW - 30 * DAY);
    it.used = NOW;
    w.all[0].write(vec![Fact::Memory(it)], vec![]);
    w.rest();
    assert!(w.app.desk.given_due());
    asks(&mut w);
    assert!(!w.app.desk.given_due());
    w.app.now += DAY;
    w.rest();
    assert!(w.app.desk.given_due(), "another day, and the strip goes on by one");
}

/// Today is a Wednesday. The words name one day only when it has more than each other. They say "Given", as the page does.
#[test]
fn what_the_bars_are_is_said_in_words() {
    let day = |back, times| GivenDay { folder: None, day: TODAY - back, times };
    let all: [(Vec<GivenDay>, &str); 5] = [
        (vec![day(0, 1), day(5, 20), day(12, 11), day(6, 9)], "Used 41 times in the last four weeks, most on Friday"),
        (vec![day(27, 2)], "Used 2 times in the last four weeks, most on Thursday"),
        (vec![day(0, 1)], "Used once in the last four weeks, on Wednesday"),
        (vec![day(0, 2), day(1, 2)], "Used 4 times in the last four weeks"),
        (vec![], ""),
    ];
    for (days, says) in all {
        let mut w = world(1);
        let id = knows(&mut w, 0, "Short answers", 30 * DAY, |_| ());
        w.all[0].times = Some(Given { of: vec![(id, 1)], days, ..Given::default() });
        asks(&mut w);
        assert_eq!(w.app.desk.says_days(&w.app.desk.panels()[0]), says);
    }
}

/// It says nothing about days that it does not know, and is not asked again and again.
#[test]
fn an_older_engine_has_its_panels_without_days() {
    let mut w = world(1);
    w.all[0].times = None;
    knows(&mut w, 0, "Short answers", 30 * DAY, |_| ());
    asks(&mut w);
    let all = w.app.desk.panels();
    assert_eq!((names(&w), all[0].used, all[0].days), (vec!["You".to_owned()], 0, [0; DAYS]));
    assert!(!w.app.desk.given_due());
}

/// "Use" says which agents had it, on all computers of the person together.
#[test]
fn the_agents_that_were_given_it_count_together_and_most_comes_first() {
    let mut w = world(2);
    let all = [vec![("codex", 3), ("claude", 2)], vec![("claude", 4), ("later", 1)]];
    for (c, agents) in w.all.iter_mut().zip(all) {
        let agents = agents.into_iter().map(|(name, times)| (name.to_owned(), times)).collect();
        c.times = Some(Given { agents, ..Given::default() });
    }
    asks(&mut w);
    let says: Vec<_> = w.app.desk.given_agents();
    assert_eq!(says, [("Claude Code".to_owned(), 6), ("Codex".to_owned(), 3), ("later".to_owned(), 1)]);
}

/// "It goes by the one that began last among those that are counted, and one that is away is left out in silence" (#731). When
/// one of them counts since yesterday, an empty wave of last week can be work that went on there.
#[test]
fn use_knows_from_when_it_counts() {
    let mut w = world(2);
    let today = nova_desk::table::day_of(w.app.desk.now(), 0);
    let day = |day| GivenDay { folder: None, day, times: 1 };
    // The second one is of before and does not say it: so it is the first day that it knows.
    w.all[0].times = Some(Given { days: vec![day(today)], since: Some(today - 3), ..Given::default() });
    w.all[1].times = Some(Given { days: vec![day(today - 7), day(today)], ..Given::default() });
    asks(&mut w);
    assert_eq!(w.app.desk.counted_since(), Some(today - 3));
    let mut w = world(3);
    w.all[0].times = Some(Given { days: vec![day(today)], since: Some(0), ..Given::default() });
    w.all[1].times = Some(Given { days: vec![day(today)], since: Some(today - 1), ..Given::default() });
    w.all[2].times = None;
    asks(&mut w);
    assert_eq!(w.app.desk.counted_since(), Some(today - 1), "for months on the other one says nothing of this one");
    let mut w = world(1);
    w.all[0].times = Some(Given { days: vec![day(today)], since: Some(0), ..Given::default() });
    asks(&mut w);
    assert_eq!(w.app.desk.counted_since(), None, "all of these weeks are counted");
}

/// "Picture, Words, Use": as I looked at it last it stands there after the next start, and an older Nova is not lost by it.
#[test]
fn as_what_i_see_it_is_kept() {
    let mut w = world(1);
    assert_eq!(w.app.desk.memory_as(), MemoryAs::Picture);
    w.app.desk.show_memory_as(MemoryAs::Use);
    assert_eq!(w.app.desk.memory_as(), MemoryAs::Use);
    assert_eq!(serde_json::from_str::<MemoryAs>("\"later\"").unwrap(), MemoryAs::Picture);
    assert_eq!(serde_json::to_string(&MemoryAs::Words).unwrap(), "\"words\"");
}

/// Two computers, on the second one the same about the person, and three projects on the first.
fn sorted() -> World {
    let mut w = world(2);
    (0..2).for_each(|at| _ = w.all[at].make_nova());
    (0..2).for_each(|at| w.app.link_anew(&mut w.all, at));
    w.rest();
    let all = [
        knows(&mut w, 0, "Short answers", 40 * DAY, |_| ()),
        knows(&mut w, 0, "Mint is out", 20 * DAY, of("/work/shop")),
        knows(&mut w, 0, "Noon is the tide", 30 * DAY, of("/work/harbour")),
        knows(&mut w, 0, "Tea at four", 25 * DAY, of("/work/Aprons")),
    ];
    w.all[0].times = Some(Given { of: all.into_iter().zip([2, 8, 4, 6]).collect(), days: vec![], ..Given::default() });
    asks(&mut w);
    w
}

fn project(name: &str) -> Known {
    Known::Project(name.into())
}

fn puts(w: &mut World, of: Known, before: Option<Known>) {
    w.app.now += 1_000;
    w.app.desk.time(w.app.now);
    w.app.desk.put_panel(&of, before.as_ref());
    w.rest();
}

fn sorts(w: &mut World, by: SortedBy) {
    w.app.now += 1_000;
    w.app.desk.time(w.app.now);
    w.app.desk.sort_panels(by);
    w.rest();
}

/// "By used most, newest, name": and as I put them is kept beside those.
#[test]
fn they_stand_by_use_by_age_by_name_or_as_i_put_them() {
    let mut w = sorted();
    assert_eq!(names(&w), ["shop", "Aprons", "harbour", "You"]);
    assert_eq!(w.app.desk.sorted(), None, "nobody put them anywhere");
    sorts(&mut w, SortedBy::Newest);
    assert_eq!(names(&w), ["shop", "Aprons", "harbour", "You"]);
    sorts(&mut w, SortedBy::Name);
    assert_eq!(names(&w), ["Aprons", "harbour", "shop", "You"]);
    puts(&mut w, Known::You, Some(project("harbour")));
    let mine = ["Aprons", "You", "harbour", "shop"];
    assert_eq!(
        (names(&w), w.app.desk.sorted().map(|it| it.by)),
        (mine.map(str::to_owned).into(), Some(SortedBy::Hand))
    );
    puts(&mut w, project("Aprons"), None);
    assert_eq!(names(&w), ["You", "harbour", "shop", "Aprons"]);
    sorts(&mut w, SortedBy::Used);
    assert_eq!(names(&w), ["shop", "Aprons", "harbour", "You"]);
    sorts(&mut w, SortedBy::Hand);
    assert_eq!(
        names(&w),
        ["You", "harbour", "shop", "Aprons"],
        "what I did by hand is not lost by looking at it otherwise"
    );
}

/// "What waits for a yes is the first panel."
#[test]
fn what_waits_stays_on_top_and_what_comes_later_stands_behind_what_i_put() {
    let mut w = sorted();
    puts(&mut w, project("harbour"), Some(project("shop")));
    knows(&mut w, 0, "Pay at once", DAY, |it| it.came = Came::Outside { what: "a letter".into(), instead: None });
    let new = knows(&mut w, 0, "Jars are full", DAY, of("/work/honey"));
    w.all[0].times = Some(Given { of: vec![(new, 99)], days: vec![], ..Given::default() });
    asks(&mut w);
    let all = ["Waiting for your approval", "harbour", "shop", "Aprons", "You", "honey"];
    assert_eq!(names(&w), all);
    let had = w.app.desk.sorted().cloned();
    for top in [Known::Waits, Known::New] {
        puts(&mut w, top, None);
    }
    puts(&mut w, project("nobody"), None);
    puts(&mut w, project("shop"), Some(project("Aprons")));
    assert_eq!((names(&w), w.app.desk.sorted().cloned()), (all.map(str::to_owned).into(), had), "nothing moved");
    puts(&mut w, project("honey"), Some(Known::Waits));
    assert_eq!(names(&w)[..3], ["Waiting for your approval", "honey", "harbour"]);
}

/// "Stays there, on every computer of this person", and one that was off when it happened gets it when it is back.
#[test]
fn as_i_put_them_they_stand_on_all_my_computers() {
    let mut w = sorted();
    puts(&mut w, Known::You, Some(project("shop")));
    let kept = |w: &World, at: usize| {
        w.all[at].file.rows.values().find_map(|it| if let Fact::Thing(it) = &it.1 { it.panels.clone() } else { None })
    };
    let hand = |it: Option<Sorted>| it.map(|it| it.hand).unwrap_or_default();
    assert_eq!(hand(kept(&w, 0)), ["", "shop", "Aprons", "harbour"]);
    assert_eq!(kept(&w, 1), kept(&w, 0));
    // It is off, and the window comes back to it only with what follows.
    w.app.cut(&mut w.all, 1);
    w.app.now += 1_000;
    w.app.desk.time(w.app.now);
    w.app.desk.put_panel(&project("harbour"), Some(&Known::You));
    assert_eq!(hand(kept(&w, 1)), ["", "shop", "Aprons", "harbour"]);
    w.rest();
    assert_eq!(hand(kept(&w, 0)), ["harbour", "", "shop", "Aprons"]);
    assert_eq!(kept(&w, 1), kept(&w, 0));
    // Another window put them, and that one knows nothing of the computer that was off.
    for newer in [0, 1] {
        w.app.cut(&mut w.all, 1 - newer);
        w.app.now += 1_000;
        let (at, name) = (w.app.now, format!("newer on {newer}"));
        let nova = w.all[newer].me.id;
        let panels = Sorted { by: SortedBy::Hand, hand: vec![name.clone()], at, rev: 0 };
        w.all[newer].change(nova_model::ThingId(nova.0), |it| it.panels = Some(panels));
        w.rest();
        assert_eq!([0, 1].map(|at| hand(kept(&w, at))), [vec![name.clone()], vec![name]]);
    }
}

/// The projects of a computer that is away are not there, and still they have their place.
#[test]
fn what_does_not_show_keeps_its_place_while_i_put_others() {
    let mut w = sorted();
    puts(&mut w, project("harbour"), Some(project("Aprons")));
    let id = w.app.desk.panels().iter().find(|it| it.of == project("harbour")).unwrap().rows[0].0;
    w.app.desk.reword(id, "");
    w.rest();
    assert_eq!(names(&w), ["shop", "Aprons", "You"]);
    puts(&mut w, Known::You, Some(project("shop")));
    knows(&mut w, 0, "High water at six", 9 * DAY, of("/work/harbour"));
    assert_eq!(names(&w), ["You", "shop", "harbour", "Aprons"]);
}
