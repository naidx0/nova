//! The lists of sessions are made anew only when something in them can be another one, and then they are what one gets who
//! makes them after every single word of an engine.
//!
//! `NOVA_ROUNDS` and `NOVA_SEED` choose the rounds of the storm.
#![allow(clippy::unwrap_used)]

use crate::world::{App, Engine, Rng};
use nova_desk::{Desk, Left, Out, Shape, Show, Sign, TabId, View};
use nova_model::*;
use std::collections::BTreeMap;
use uuid::Uuid;

const T: Ms = 1_790_000_000_000;
const ROADS: [&str; 2] = ["here", "there"];
const KINDS: [Work; 5] = [Work::Read, Work::Write, Work::Run, Work::Help, Work::Think];

fn id(n: u128) -> Uuid {
    Uuid::from_u128((T as u128) << 80 | 7 << 76 | 2 << 62 | n)
}

fn of(n: u128) -> ThingId {
    ThingId(id(n))
}

fn nova(on: usize) -> ThingId {
    of(900 + on as u128)
}

fn works(work: Work) -> Mark {
    Mark::Working { work }
}

fn thing(n: u128, name: &str, mark: Mark) -> Thing {
    let kind = Kind::Thread { pick: None };
    Thing {
        mark,
        line: "Looks at it".into(),
        ..Thing::new(of(n), WorkspaceId(id(800)), kind, name.into(), T + n as Ms)
    }
}

/// A window that knows computers. What it asks of them stays without an answer, but for the talks that it opens.
struct Seat {
    desk: Desk,
    shows: Vec<Show>,
    /// Nobody said anything in any talk.
    silent: bool,
}

impl Seat {
    fn new(computers: usize) -> Self {
        let mut it = Self { desk: Desk::open([], T, [7; 16]), shows: vec![], silent: false };
        for (on, road) in ROADS.iter().enumerate().take(computers) {
            let host = Host {
                id: HostId(id(700 + on as u128)),
                name: format!("PC {on}"),
                system: "windows".into(),
                laptop: false,
                made: None,
                version: "1".into(),
            };
            it.desk.link(road);
            let start = StartId(id(710 + on as u128));
            it.desk.hear(road, Down::Welcome { protocol: PROTOCOL, host, start, nova: nova(on) });
        }
        it
    }

    fn rows(&mut self, on: usize, rev: Rev, rows: Vec<Row>, anew: bool) {
        self.desk.hear(ROADS[on], Down::Rows { rev, rows, anew });
    }

    fn act(&mut self) {
        loop {
            let (mut opened, mut lists) = (vec![], vec![]);
            for out in self.desk.take() {
                match out {
                    Out::Show(show) => self.shows.push(show),
                    Out::Say { road, up: Up::Open { thing, .. } } => opened.push((road, thing)),
                    // It asks for nothing, to hear when all of the list is there.
                    Out::Say { road, up: Up::Get { id, get: Get::Older { thing, .. } } } if thing.0.is_nil() => {
                        lists.push((road, id));
                    }
                    _ => {}
                }
            }
            if opened.is_empty() && lists.is_empty() {
                return;
            }
            for (road, id) in lists {
                let got = Err(No { code: NoCode::Failed, words: String::new() });
                self.desk.hear(&road, Down::Got { id, got });
            }
            for (road, thing) in opened {
                // The person said something there at the beginning.
                let said = Said {
                    by: Who::Me,
                    text: "Look at it".into(),
                    files: vec![],
                    chosen: vec![],
                    pick: None,
                    sent: Sent::Taken,
                    answers: vec![],
                    left_out: false,
                };
                let at = T + 5_000;
                let item = ItemId(Uuid::from_u128(thing.0.as_u128() ^ 1 << 40));
                let item = Item { id: item, thing, n: 1, rev: 1, at, run: None, stands: None, body: Body::Said(said) };
                let items = if self.silent { vec![] } else { vec![item] };
                self.desk.hear(&road, Down::Items { thing, rev: 1, items, older: Some(false), anew: true });
            }
        }
    }
}

fn space() -> Row {
    let folder = Some("C:/shop".into());
    let id = WorkspaceId(id(800));
    Row::Workspace(Workspace { id, rev: 1, name: "Shop".into(), folder, closed: false, made: T, skills_off: vec![] })
}

/// One computer with these sessions, and a way to tell one of them anew.
struct One {
    seat: Seat,
    rev: Rev,
}

impl One {
    fn new(things: &[Thing]) -> Self {
        let mut seat = Seat::new(1);
        let rows = [space()].into_iter().chain(things.iter().cloned().map(Row::Thing)).collect();
        seat.rows(0, 1, rows, true);
        seat.act();
        seat.shows.clear();
        Self { seat, rev: 1 }
    }

    /// What was shown for it, and how often the lists were made anew.
    fn tell(&mut self, it: &Thing) -> (Vec<Show>, u64) {
        self.rev += 1;
        let before = self.seat.desk.lists_made();
        self.seat.rows(0, self.rev, vec![Row::Thing(Thing { rev: self.rev, ..it.clone() })], false);
        self.seat.act();
        (std::mem::take(&mut self.seat.shows), self.seat.desk.lists_made() - before)
    }
}

/// As the engine told a turn of ten commands, ten files read, ten thoughts and ten answers: what it was at in each row, and
/// a `+` before one that has a new time.
const TURN: [(&str, usize); 4] =
    [("+think think think", 1), ("run think think think", 10), ("think", 1), ("+fresh", 1)];

#[test]
fn a_whole_turn_makes_the_lists_anew_only_where_it_begins_and_ends() {
    let mut it = thing(1, "Make the upload page work", Mark::Seen);
    let mut one = One::new(&[it.clone(), thing(2, "Another", Mark::Seen)]);
    let (mut told, mut made) = (0, 0);
    let rows = TURN.iter().flat_map(|(rows, times)| std::iter::repeat_n(rows.split_whitespace(), *times).flatten());
    for row in rows {
        if row.starts_with('+') {
            it.touched += 1_000;
        }
        it.mark = match row.trim_start_matches('+') {
            "think" => works(Work::Think),
            "run" => works(Work::Run),
            "fresh" => Mark::Fresh,
            other => panic!("{other}"),
        };
        it.line = format!("Step {told}");
        made += one.tell(&it).1;
        told += 1;
    }
    assert_eq!((told, made), (45, 2), "rows of the turn, and how often the lists were made for them");
}

/// Its own line says what it does, so that is drawn each time, and so is that of whoever it helps.
#[test]
fn another_kind_of_work_is_drawn_and_moves_nothing() {
    let main = thing(1, "Make the upload page work", works(Work::Help));
    let mut helper = thing(2, "Look for the fault", works(Work::Read));
    helper.from = Some(main.id);
    let mut alone = thing(3, "Write the letter", works(Work::Read));
    let mut one = One::new(&[main.clone(), helper.clone(), alone.clone()]);
    let shapes = [(Work::Write, Shape::Write), (Work::Run, Shape::Run), (Work::Think, Shape::Think)];
    for (work, shape) in shapes.into_iter().chain([(Work::Read, Shape::Read), (Work::Help, Shape::Helpers)]) {
        alone.mark = works(work);
        let (shows, _) = one.tell(&alone);
        assert_eq!(shows, [Show::Thing(alone.id)], "{work:?}");
        assert_eq!(one.seat.desk.entry(alone.id).unwrap().sign, Sign::Works(shape));
        helper.mark = works(work);
        let (shows, _) = one.tell(&helper);
        assert!(shows.contains(&Show::Thing(helper.id)) && shows.contains(&Show::Thing(main.id)), "{work:?} {shows:?}");
        assert!(!shows.contains(&Show::List) && !shows.contains(&Show::Control), "{work:?} {shows:?}");
    }
}

/// The newest of what works stands first: sessions and helpers with a session of their own. One within a program is not there.
#[test]
fn what_runs_stands_in_the_order_of_its_last_word() {
    let first = thing(1, "Make the upload page work", works(Work::Think));
    let mut other = thing(2, "Write the letter", works(Work::Run));
    let mut own = thing(3, "Look for the fault", works(Work::Read));
    own.from = Some(first.id);
    let mut inside = thing(4, "Read the log", works(Work::Read));
    (inside.from, inside.inside) = (Some(first.id), true);
    let mut one = One::new(&[first.clone(), other.clone(), own.clone(), inside.clone()]);
    let runs = |one: &One| one.seat.desk.running().to_vec();
    assert_eq!(runs(&one), [own.id, other.id, first.id]);
    // Another kind of work is no word of it.
    other.mark = works(Work::Write);
    one.tell(&other);
    assert_eq!(runs(&one), [own.id, other.id, first.id]);
    // A word is, also when it comes with another kind of work, of a session and of such a helper.
    (other.touched, other.mark) = (T + 10_000, works(Work::Read));
    one.tell(&other);
    assert_eq!(runs(&one), [other.id, own.id, first.id]);
    (own.touched, own.mark) = (T + 20_000, works(Work::Write));
    one.tell(&own);
    assert_eq!(runs(&one), [own.id, other.id, first.id]);
    (inside.touched, inside.mark) = (T + 30_000, works(Work::Run));
    one.tell(&inside);
    assert_eq!(runs(&one), [own.id, other.id, first.id]);
    assert_eq!(one.seat.desk.helpers(first.id), 2);
    inside.mark = Mark::Seen;
    one.tell(&inside);
    assert_eq!(one.seat.desk.helpers(first.id), 1, "one that is done is counted no more");
    other.mark = Mark::Fresh;
    one.tell(&other);
    assert_eq!(runs(&one), [own.id, first.id]);
}

/// It stands in no list, and nobody has to sort one for its steps.
#[test]
fn a_step_of_a_helper_within_a_program_makes_no_list_anew() {
    let main = thing(1, "Make the upload page work", works(Work::Help));
    let mut inside = thing(2, "Read the log", works(Work::Read));
    (inside.from, inside.inside) = (Some(main.id), true);
    let mut one = One::new(&[main.clone(), inside.clone()]);
    for (step, work) in KINDS.into_iter().enumerate() {
        (inside.mark, inside.touched) = (works(work), T + 1_000 * (step as Ms + 1));
        let (shows, made) = one.tell(&inside);
        assert_eq!(made, 0, "{work:?}");
        assert!(shows.contains(&Show::Thing(main.id)), "{work:?} {shows:?}");
    }
    inside.mark = Mark::Seen;
    assert_eq!(one.tell(&inside).1, 1, "its end is one helper less");
}

/// What one looks for is also looked for in what a session does now.
#[test]
fn what_a_session_does_now_is_found() {
    let mut it = thing(1, "Make the upload page work", works(Work::Think));
    let mut one = One::new(&[it.clone()]);
    one.seat.desk.find("invoice");
    one.seat.act();
    assert_eq!(one.seat.desk.hits().count(), 0);
    (it.mark, it.line) = (works(Work::Read), "Reads the invoice".into());
    one.tell(&it);
    assert_eq!(one.seat.desk.hits().count(), 1);
}

/// One that failed before the person said something new there counts no more. When they said it stands in the talk, and that
/// comes later than the list.
#[test]
fn a_helper_that_failed_before_the_last_wish_is_not_counted_once_that_is_read() {
    let mut main = thing(1, "Make the upload page work", works(Work::Think));
    main.times.note(&main.mark, T + 1_000);
    let mut helper = thing(2, "Look for the fault", Mark::Stopped);
    (helper.from, helper.made) = (Some(main.id), T + 2_000);
    let mut one = One::new(&[main.clone(), helper]);
    assert_eq!(one.seat.desk.who_helps(main.id), "1 failed");
    // The last wish was at five seconds.
    one.seat.desk.go(View::Thing(main.id));
    one.seat.act();
    assert_eq!(one.seat.desk.who_helps(main.id), "");
}

/// Their signs stand in the list: who needs the person first, then who failed, then who works, each as they were sent. Who is
/// done has none, and there are as many as the words beside them say.
#[test]
fn those_who_help_come_one_by_one_and_who_needs_the_person_is_the_first() {
    let mut main = thing(1, "Make the upload page work", works(Work::Help));
    main.times.note(&main.mark, T);
    let helper = |n: u128, mark| Thing { from: Some(main.id), inside: true, ..thing(n, "Part", mark) };
    let mut all = vec![
        helper(2, works(Work::Read)),
        helper(3, Mark::Stopped),
        helper(4, works(Work::Run)),
        helper(5, Mark::Asks),
        helper(6, Mark::Seen),
    ];
    all.push(Thing { from: None, ..thing(7, "Another", works(Work::Read)) });
    all.push(main.clone());
    let mut one = One::new(&all);
    one.seat.silent = true;
    let crew = |one: &One| one.seat.desk.crew(main.id);
    let failed = Fares::Stopped { failed: true };
    assert_eq!(crew(&one), [(of(5), Fares::Needs), (of(3), failed), (of(2), Fares::Works), (of(4), Fares::Works)]);
    // One takes the place of another, and the row of the session is drawn again though there are as many as before.
    one.tell(&helper(2, Mark::Seen));
    let (shows, _) = one.tell(&helper(8, works(Work::Read)));
    assert!(shows.contains(&Show::Thing(main.id)), "{shows:?}");
    assert_eq!(crew(&one)[2..], [(of(4), Fares::Works), (of(8), Fares::Works)]);
    assert!(one.seat.desk.crew(of(7)).is_empty());
}

/// A session also begins terminals and pages. What stands there with who helps is who helps: a terminal that ended with an error
/// is none that failed.
#[test]
fn a_terminal_or_a_page_of_a_session_is_none_that_helps_it() {
    let mut main = thing(1, "Make the upload page work", works(Work::Run));
    main.times.note(&main.mark, T);
    let its = |n: u128, kind, mark| Thing { from: Some(main.id), kind, ..thing(n, "Its own", mark) };
    let terminal = || Kind::Terminal { shell: Some("sh".into()) };
    let one = One::new(&[main.clone(), its(2, terminal(), Mark::Stopped), its(3, terminal(), works(Work::Run))]);
    let desk = &one.seat.desk;
    assert_eq!((desk.crew(main.id), desk.who_helps(main.id), desk.helpers(main.id)), (vec![], String::new(), 0));
}

/// It waited for its command, and somebody stopped it. Its command can still be told of, and how it stands is as before: only its
/// line says that it ended. The session went on saying "1 helper".
#[test]
fn a_helper_that_was_stopped_while_it_waited_for_a_command_helps_no_more() {
    let main = thing(1, "Make the upload page work", Mark::Seen);
    let mut helper = Thing { from: Some(main.id), ..thing(2, "Look for the fault", Mark::Seen) };
    helper.commands = vec!["npm test".into()];
    let mut one = One::new(&[main.clone(), helper.clone()]);
    assert_eq!(one.seat.desk.who_helps(main.id), "1 helper");
    helper.line = nova_model::STOPPED.into();
    let (shows, _) = one.tell(&helper);
    assert_eq!(one.seat.desk.who_helps(main.id), "");
    assert!(shows.contains(&Show::Thing(main.id)), "{shows:?}");
}

/// All that the lists say. What was found is none of them: a new line alone never looked for the words again.
fn says(d: &Desk, all: &[ThingId]) -> Vec<String> {
    let groups: Vec<_> = (0..).map_while(|at| d.group(at)).collect();
    let mut says = vec![
        format!("threads {:?}", d.threads()),
        format!("settled {:?}", d.settled()),
        format!("runs {:?}", d.running()),
        format!("needs {:?} away {:?}", d.needs(), d.put_away()),
        format!("agents {:?}", d.all_agents()),
        format!("left {:?} of {}", d.left(), d.in_default()),
        format!("groups {groups:?}"),
        format!("due {:?}", d.due()),
    ];
    for &it in all {
        let Some(entry) = d.entry(it) else { continue };
        let end = d.name_and_end(it, entry.name).1;
        let works = d.crew(it).iter().filter(|it| it.1 == Fares::Works).count();
        assert_eq!(works, d.helpers(it) as usize, "a sign for each that works");
        says.push(format!("{entry:?} waits {} helped by {} {}", d.waits(it), d.helpers(it), d.who_helps(it)));
        says.push(format!("end of {it}: {end:?}"));
    }
    says
}

/// What the heads count, all of them together and in each group of the person. Which folder one is in nobody else can know.
fn counts(d: &Desk) -> Vec<String> {
    let groups: Vec<_> = (0..).map_while(|at| d.group(at)).collect();
    let (mut asks, mut works, mut all) = (0, 0, d.in_default() as usize);
    for line in d.left() {
        if let Left::Default { asks: a, works: w, .. } = line {
            (asks, works) = (asks + a, works + w);
        }
    }
    groups.iter().for_each(|it| (asks, works, all) = (asks + it.asks, works + it.works, all + it.count));
    let own = groups.iter().filter(|it| it.own).map(|it| format!("{} {} {} {}", it.name, it.count, it.asks, it.works));
    own.chain([format!("{asks} ask, {works} work, {all} are there")]).collect()
}

/// What the engines know.
struct World {
    rows: [BTreeMap<Uuid, Row>; 2],
    rev: Rev,
    next: u128,
    now: Ms,
}

impl World {
    fn things(&self) -> Vec<(usize, Thing)> {
        let of = |on: usize| {
            self.rows[on]
                .values()
                .filter_map(move |it| if let Row::Thing(it) = it { Some((on, it.clone())) } else { None })
        };
        of(0).chain(of(1)).collect()
    }

    /// Which sessions there are, and where the person has put them. Nothing else moves a row (decided 88).
    fn stand(&self) -> Vec<String> {
        let is = |it: Thing| format!("{} {} {} {:?} {:?}", it.id, it.settled, it.pinned, it.group, it.from);
        self.things().into_iter().map(|it| is(it.1)).collect()
    }

    fn put(&mut self, on: usize, mut it: Thing) -> (usize, Row) {
        it.rev = self.rev;
        it.times.note(&it.mark, self.now);
        self.rows[on].insert(it.id.0, Row::Thing(it.clone()));
        (on, Row::Thing(it))
    }

    fn new_one(&mut self, rng: &mut Rng) -> (usize, Row) {
        self.next += 1;
        let (all, n) = (self.things(), self.next);
        let named = ["Make the upload page work on phones", "Make the upload page work on tablets", "Letter"];
        let mut it = thing(n, named[rng.to(3)], mark(rng));
        (it.made, it.touched) = (self.now, self.now);
        let mut on = rng.to(2);
        if let Some((there, of)) = rng.of(&all).filter(|it| it.1.is_thread() && !rng.one_in(3)) {
            (on, it.from) = (there, Some(of.id));
            match rng.to(5) {
                0 | 1 => it.inside = true,
                2 => it.kind = Kind::Terminal { shell: Some("sh".into()) },
                _ => {}
            }
        }
        if rng.one_in(12) {
            it.routine = Some(RoutineId(id(600)));
        }
        self.put(on, it)
    }

    /// Something that an engine tells. Most of it is a step of one that works.
    fn event(&mut self, rng: &mut Rng) -> Vec<(usize, Row)> {
        self.rev += 1;
        let things = self.things();
        let at_work: Vec<_> = things.iter().filter(|it| matches!(it.1.mark, Mark::Working { .. })).cloned().collect();
        let Some((on, mut it)) = (if rng.one_in(4) { rng.of(&things) } else { rng.of(&at_work) }) else {
            return vec![self.new_one(rng)];
        };
        let later = |rng: &mut Rng, now: Ms| rng.one_in(3).then_some(now + rng.to(60_000) as Ms);
        match rng.to(40) {
            0..18 => {
                if it.busy() {
                    it.mark = works(KINDS[rng.to(5)]);
                }
                it.line = ["Reads the invoice", "Runs the tests", nova_model::STOPPED, ""][rng.to(4)].into();
                if rng.one_in(4) {
                    it.touched = self.now;
                }
                it.steps += 1;
            }
            18..23 => (it.mark, it.touched) = (mark(rng), self.now),
            23 | 24 => return vec![self.new_one(rng)],
            25 => it.pinned = !it.pinned,
            26 => it.group = [None, Some("Mine".to_owned()), Some("Shop".to_owned())][rng.to(3)].clone(),
            27 | 28 => it.settle(!it.settled),
            29 => it.waits = !it.waits,
            30 => {
                let serves = rng.one_in(2);
                it.background =
                    (!rng.one_in(3)).then(|| Background { count: 1, names: vec!["npm start".into()], serves });
            }
            31 => {
                it.mark = Mark::Stopped;
                it.limit = rng.one_in(2).then(|| AtLimit { until: later(rng, self.now) });
            }
            32 if it.mark == Mark::Asks => it.times.later = later(rng, self.now),
            33 => it.name = ["Letter to the shop", "Make the upload page work on phones"][rng.to(2)].into(),
            34 => {
                let made = self.now;
                let mut card = Decision::new(
                    DecisionId(id(500 + (10 * on + rng.to(4)) as u128)),
                    "trouble",
                    "Which one?",
                    "",
                    made,
                );
                (card.rev, card.about, card.holds) = (self.rev, Some((it.id, None)), rng.one_in(2));
                card.later = later(rng, self.now);
                if rng.one_in(3) {
                    card.state = Decided::Passed { at: made };
                }
                let row = Row::Decision(card.clone());
                self.rows[on].insert(card.id.0, row.clone());
                return vec![(on, row)];
            }
            35 if things.len() > 6 && !it.id.0.is_nil() && it.id != nova(on) => {
                self.rows[on].remove(&it.id.0);
                return vec![(on, Row::Gone(Gone::Thing(it.id)))];
            }
            // Many at once, as from a crowd of helpers.
            _ => {
                let mut rows = vec![];
                for (on, mut it) in at_work {
                    it.mark = works(KINDS[rng.to(5)]);
                    it.line = format!("Step {}", self.rev);
                    rows.push(self.put(on, it));
                }
                return rows;
            }
        }
        vec![self.put(on, it)]
    }
}

fn mark(rng: &mut Rng) -> Mark {
    let rests = [Mark::Asks, Mark::Fresh, Mark::Seen, Mark::Idle, Mark::Stopped];
    if rng.one_in(2) { works(KINDS[rng.to(5)]) } else { rests[rng.to(5)] }
}

/// The person does the same at each of these windows.
fn person(rng: &mut Rng, seats: &mut [Seat], all: &[ThingId], hold: &mut bool) {
    let (what, it, tab) = (rng.to(7), rng.of(all), rng.to(4));
    if what == 5 {
        *hold = !*hold;
    }
    let words = ["", "invoice", "tests", "upload"][rng.to(4)];
    for Seat { desk, .. } in seats {
        let tabs: Vec<TabId> = desk.tabs().iter().map(|it| it.id).collect();
        match (what, it) {
            (0..3, Some(it)) => desk.go(View::Thing(it)),
            (3, _) => tabs.get(tab).into_iter().for_each(|it| desk.close_tab(*it)),
            (4, _) => desk.go(View::Control),
            (5, _) => desk.hold(*hold),
            (6, _) => desk.find(words),
            _ => {}
        }
    }
}

/// A window that lives through it, one beside it that makes its lists anew after every single event, and, as long as nobody
/// touches them, one that has just been opened.
#[test]
fn after_each_event_of_a_storm_the_lists_are_those_made_from_nothing() {
    let number = |name: &str, usual: u64| std::env::var(name).ok().and_then(|n| n.parse().ok()).unwrap_or(usual);
    let (rounds, first) =
        (number("NOVA_ROUNDS", if cfg!(debug_assertions) { 40 } else { 1_000 }), number("NOVA_SEED", 1));
    let (mut events, mut made, mut each) = (0, 0, 0);
    for seed in first..first + rounds {
        let mut rng = Rng(seed);
        let mut world = World { rows: Default::default(), rev: 1, next: 0, now: T + 100_000 };
        for on in 0..2 {
            world.rows[on].insert(id(800), space());
            let mut it = thing(900 + on as u128, "Nova", Mark::Idle);
            it.id = nova(on);
            world.put(on, it);
        }
        // More than have a place in Default, in some of them.
        let many = 6 + rng.to(8) + if rng.one_in(4) { 24 } else { 0 };
        for _ in 0..many {
            world.now += 1_000;
            // The newest is not always the one that was used last.
            let (on, Row::Thing(mut it)) = world.new_one(&mut rng) else { unreachable!() };
            it.touched -= rng.to(40_000) as Ms;
            world.put(on, it);
        }
        let mut seats = [Seat::new(2), Seat::new(2)];
        let (alone, mut hold) = (seed.is_multiple_of(2), false);
        for seat in &mut seats {
            // What was said in a talk only a window knows that has read it.
            seat.silent = alone;
            (0..2).for_each(|on| seat.rows(on, 1, world.rows[on].values().cloned().collect(), true));
            seat.act();
        }
        for step in 0..60 {
            world.now += rng.to(20_000) as Ms;
            let (stood, rows) = (world.stand(), seats[0].desk.left().to_vec());
            let what = if !alone && rng.one_in(4) {
                let all: Vec<_> = world.things().into_iter().map(|it| it.1.id).collect();
                person(&mut rng, &mut seats, &all, &mut hold);
                "the person".to_owned()
            } else {
                let rows = world.event(&mut rng);
                for seat in &mut seats {
                    for on in 0..2 {
                        let its: Vec<_> = rows.iter().filter(|it| it.0 == on).map(|it| it.1.clone()).collect();
                        if !its.is_empty() {
                            seat.rows(on, world.rev, its, false);
                        }
                    }
                }
                format!("{rows:?}")
            };
            for seat in &mut seats {
                seat.desk.time(world.now);
            }
            let [lives, twin] = &mut seats;
            lives.act();
            twin.desk.hold(hold);
            twin.act();
            events += 1;
            let mut all: Vec<_> = world.things().into_iter().map(|it| it.1.id).collect();
            all.sort_unstable();
            let is = says(&lives.desk, &all);
            for (is, new) in is.iter().zip(&says(&twin.desk, &all)) {
                assert_eq!(is, new, "NOVA_SEED={seed} NOVA_ROUNDS=1, step {step}, after {what}");
            }
            if alone && stood == world.stand() {
                // One that is settled, or helps one that is, stands there only as long as it needs the person, and a Nova while it works.
                let comes = |it: &Thing| it.settled || it.from.is_some() || [nova(0), nova(1)].contains(&it.id);
                let passes = |id: &ThingId| lives.desk.thing(*id).is_none_or(comes);
                let ones = |all: &[Left]| -> Vec<ThingId> {
                    let id = |it: &Left| if let Left::One(id) = it { Some(*id) } else { None };
                    all.iter().filter_map(id).filter(|it| !passes(it)).collect()
                };
                let (was, mut is) = (ones(&rows), ones(lives.desk.left()));
                is.retain(|it| was.contains(it));
                assert_eq!(is, was, "nobody moved one, NOVA_SEED={seed} NOVA_ROUNDS=1, step {step}, after {what}");
            }
            if alone {
                let mut fresh = Seat { silent: true, ..Seat::new(2) };
                fresh.desk.time(world.now);
                (0..2).for_each(|on| fresh.rows(on, world.rev, world.rows[on].values().cloned().collect(), true));
                fresh.act();
                // When it asks a computer again follows from when it began.
                let new = says(&fresh.desk, &all);
                // Who was shown stays shown until the next start (decided 88), so one that was there before may show more. In which
                // letters two names differ is said of those that show.
                let kept = |it: &str| ["due", "left", "groups", "end of"].iter().any(|kind| it.starts_with(kind));
                for (is, new) in is.iter().zip(&new).filter(|it| !kept(it.0)) {
                    assert_eq!(is, new, "a new window, NOVA_SEED={seed} NOVA_ROUNDS=1, step {step}, after {what}");
                }
                let shown = |d: &Desk| -> Vec<_> {
                    d.left().iter().filter_map(|l| if let Left::One(id) = l { Some(*id) } else { None }).collect()
                };
                let (mut is, mut new) = (shown(&lives.desk), shown(&fresh.desk));
                is.retain(|it| new.contains(it));
                new.retain(|it| is.contains(it));
                assert_eq!(is, new, "shown by a new window, NOVA_SEED={seed} NOVA_ROUNDS=1, step {step}, after {what}");
                let (is, new) = (counts(&lives.desk), counts(&fresh.desk));
                assert_eq!(
                    is, new,
                    "counted by a new window, NOVA_SEED={seed} NOVA_ROUNDS=1, step {step}, after {what}"
                );
            }
        }
        made += seats[0].desk.lists_made();
        each += seats[1].desk.lists_made();
    }
    println!("{events} events, lists made {made} times, and {each} times by the window that always does");
}

/// Decided 131: a row stands where its last moment with the person puts it, the newest on top. They wrote there, or it asked
/// them something. Sessions begin, end, fail, ask and are written to in any order, and rows move at those two things only, for
/// one window that lives through it, for one that was just opened, and in a group as in Default. Not under the pointer.
#[test]
fn in_a_storm_a_row_moves_only_when_it_asks_or_somebody_writes_there() {
    let number = |name: &str, usual: u64| std::env::var(name).ok().and_then(|n| n.parse().ok()).unwrap_or(usual);
    let (rounds, first) =
        (number("NOVA_ROUNDS", if cfg!(debug_assertions) { 40 } else { 1_000 }), number("NOVA_SEED", 1));
    let (mut moved, mut kept, mut held) = (0, 0, 0);
    for seed in first..first + rounds {
        let mut rng = Rng(seed);
        let mut world = World { rows: Default::default(), rev: 1, next: 0, now: T + 100_000 };
        // What this test knows of each: when it was begun, asked, or was written to last.
        let mut moments = std::collections::HashMap::new();
        for n in 1..=5 + rng.to(12) {
            world.now += 1 + rng.to(5_000) as Ms;
            let mut it = thing(n as u128, "Letter", Mark::Seen);
            (it.made, it.touched) = (world.now, world.now + rng.to(90_000) as Ms);
            it.group = rng.one_in(3).then(|| "Mine".to_owned());
            moments.insert(it.id, it.made);
            world.put(rng.to(2), it);
        }
        let mut lives = Seat { silent: true, ..Seat::new(2) };
        (0..2).for_each(|on| lives.rows(on, 1, world.rows[on].values().cloned().collect(), true));
        lives.act();
        lives.desk.fold_group("Mine");
        lives.act();
        let rows = |d: &Desk| -> [Vec<ThingId>; 2] {
            let (mut one, mut group) = (vec![], vec![]);
            for it in d.left() {
                match it {
                    Left::One(id) => one.push(*id),
                    Left::In(id) => group.push(*id),
                    _ => {}
                }
            }
            [one, group]
        };
        let mut hold = false;
        for step in 0..60 {
            world.now += 1 + rng.to(20_000) as Ms;
            world.rev += 1;
            let was = rows(&lives.desk);
            let all = world.things();
            let (on, mut it) = rng.of(&all).unwrap();
            let what = match rng.to(9) {
                0 => {
                    let mut new = thing(100 + step as u128, "Letter", works(Work::Think));
                    (new.made, new.touched) = (world.now, world.now);
                    moments.insert(new.id, world.now);
                    it = new;
                    "a new one"
                }
                1 => {
                    (it.mark, it.touched, it.moment) = (Mark::Asks, world.now, Some(world.now));
                    moments.insert(it.id, world.now);
                    "it asks"
                }
                2 => {
                    (it.mark, it.touched) = (works(Work::Think), world.now);
                    (it.spoke, it.moment) = (Some(world.now), Some(world.now));
                    moments.insert(it.id, world.now);
                    "they write"
                }
                3 => {
                    hold = !hold;
                    lives.desk.hold(hold);
                    "the pointer"
                }
                at => {
                    // Also one that asked: somebody answered it elsewhere.
                    it.mark = [works(Work::Run), Mark::Fresh, Mark::Seen, Mark::Stopped, Mark::Idle][at - 4].clone();
                    it.touched = world.now;
                    "its agent"
                }
            };
            let (on, row) = world.put(on, it);
            lives.rows(on, world.rev, vec![row], false);
            lives.desk.time(world.now);
            lives.act();
            let is = rows(&lives.desk);
            let says = format!("NOVA_SEED={seed} NOVA_ROUNDS=1, step {step}, after {what}");
            for (was, is) in was.iter().zip(&is) {
                let stood: Vec<_> = is.iter().filter(|it| was.contains(it)).collect();
                let before: Vec<_> = was.iter().filter(|it| is.contains(it)).collect();
                if hold || !["it asks", "they write", "the pointer"].contains(&what) {
                    assert_eq!(stood, before, "nothing moves a row, {says}");
                    kept += 1;
                    held += usize::from(hold);
                } else {
                    moved += usize::from(stood != before);
                }
            }
            let newest_first = |rows: &[Vec<ThingId>; 2]| {
                for rows in rows {
                    assert!(rows.is_sorted_by_key(|it| -moments[it]), "the last moment is on top, {says}: {rows:?}");
                }
            };
            if !hold {
                newest_first(&is);
            }
            let mut fresh = Seat { silent: true, ..Seat::new(2) };
            (0..2).for_each(|on| fresh.rows(on, world.rev, world.rows[on].values().cloned().collect(), true));
            fresh.act();
            fresh.desk.fold_group("Mine");
            fresh.act();
            newest_first(&rows(&fresh.desk));
        }
    }
    assert!(moved > 100 && kept > 1_000 && held > 500, "{moved} {kept} {held}");
}

/// It is a session of its own. Nobody closed it, and nobody would find it again.
#[test]
fn a_session_that_was_begun_from_a_page_stays_in_the_list_when_the_page_is_closed() {
    let mut host = Engine::new("PC", 7);
    host.calm = true;
    let space = host.space("Shop");
    host.make_nova();
    let site = Kind::Page { url: "https://shop.example".into(), profile: Profile::Mine };
    let (page, talk) = (ThingId(host.id()), host.thread(space, "Prices"));
    host.put(Thing::new(page, space, site, "Shop".into(), host.now));
    host.change(talk, |it| it.from = Some(page));
    let (mut app, mut all) = (App::new(1, 1), [host]);
    app.settle(&mut all, &mut Rng(1));
    assert!(app.desk.threads().contains(&talk));
    all[0].change(page, |it| it.settle(true));
    app.settle(&mut all, &mut Rng(1));
    assert!(app.desk.threads().contains(&talk));
}
