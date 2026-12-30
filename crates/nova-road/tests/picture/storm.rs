//! Random news, breaks, restarts and presses, and after each of them: the picture that is kept is the one that is made from
//! nothing, and a page that heard every piece of news has the same.
//!
//! `NOVA_ROUNDS` and `NOVA_SEED` choose the rounds.
use super::{tab, world::*};
use nova_desk::{Command, Desk, Is, Side, Strip, View, With};
use nova_model::{
    Row as Fact,
    rooms::{Guest, May, Person, Room, See},
    *,
};
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// What the page has, as `client.mjs` puts it together.
#[derive(Default)]
struct Page(serde_json::Map<String, Value>);

impl Page {
    fn hears(&mut self, news: &str) {
        let Value::Object(news) = serde_json::from_str(news).unwrap() else { panic!("no object") };
        for (key, value) in news {
            let value = if let Value::Object(splice) = &value
                && matches!(&*key, "rows" | "threads")
            {
                let mut all = self.0.remove(&key).unwrap_or(json!([]));
                let [from, gone] = ["from", "gone"].map(|it| splice[it].as_u64().unwrap() as usize);
                all.as_array_mut().unwrap().splice(from..from + gone, splice["fresh"].as_array().unwrap().clone());
                all
            } else {
                value
            };
            self.0.insert(key, value);
        }
    }
}

struct Phone {
    app: App,
    last: tab::Pictures,
    shown: Option<tab::Picture>,
    page: Page,
    /// What is kept to read without a computer. It outlives the worker.
    copy: Vec<u8>,
    splices: bool,
    /// How many lines and rows were made, and how many there were.
    made: [usize; 4],
}

impl Phone {
    /// The worker begins, and so does the page.
    fn begins(&mut self) {
        (self.last, self.shown, self.page) = Default::default();
    }

    fn looks(&mut self, after: &str) {
        // As the worker: it does what the desk wants, and then makes the picture.
        let mut copy = self.copy.clone();
        let (fresh, fresh_new) = tab::with_saved(&self.app.desk, &mut tab::Pictures::default(), &mut copy);
        tab::MADE.set((0, 0));
        let (kept, new) = tab::with_saved(&self.app.desk, &mut self.last, &mut self.copy);
        let (lines, rows) = tab::MADE.get();
        let whole = fresh.clone().whole();
        let kept_whole = kept.clone().whole();
        for (key, value) in whole.as_object().unwrap() {
            if let (Value::Array(a), Value::Array(b)) = (value, &kept_whole[key]) {
                for (at, (a, b)) in a.iter().zip(b).enumerate() {
                    assert_eq!(a, b, "{key} {at} after {after}: made from nothing, and as it was kept");
                }
            }
            assert_eq!(*value, kept_whole[key], "{key} after {after}: made from nothing, and as it was kept");
        }
        assert_eq!((whole, fresh_new, &copy), (kept_whole, new, &self.copy), "after {after}");
        for (sum, one) in self.made.iter_mut().zip([lines, rows, kept.threads.len(), kept.rows.len()]) {
            *sum += one;
        }
        self.page.hears(&tab::news(&mut self.shown, kept, self.splices).to_string());
        let mut page = Page::default();
        page.hears(&tab::news(&mut None, fresh, true).to_string());
        // What went away for good, as the sign of a saved copy, stays on the page: that is so since before this.
        self.page.0.remove("saved");
        page.0.remove("saved");
        assert!(self.page.0 == page.0, "the page after {after}: {:#?}\nand not {:#?}", self.page.0, page.0);
    }
}

fn number(name: &str, usual: u64) -> u64 {
    std::env::var(name).ok().and_then(|n| n.parse().ok()).unwrap_or(usual)
}

#[test]
fn after_any_storm_the_kept_picture_is_the_one_made_from_nothing() {
    let (rounds, first) = (number("NOVA_ROUNDS", 100), number("NOVA_SEED", 1));
    let threads = 4;
    let sums: Vec<_> = std::thread::scope(|scope| {
        let work: Vec<_> = (0..threads)
            .map(|t| {
                scope.spawn(move || {
                    let (mut made, mut all) = ([0; 4], BTreeMap::<&str, usize>::new());
                    for seed in (first..first + rounds).filter(|s| s % threads == t) {
                        match std::panic::catch_unwind(|| round(seed)) {
                            Ok((one, events)) => {
                                made.iter_mut().zip(one).for_each(|(s, d)| *s += d);
                                events.into_iter().for_each(|(name, n)| *all.entry(name).or_default() += n);
                            }
                            Err(e) => {
                                println!("seed {seed}: NOVA_ROUNDS=1 NOVA_SEED={seed}");
                                std::panic::resume_unwind(e);
                            }
                        }
                    }
                    (made, all)
                })
            })
            .collect();
        work.into_iter().map(|it| it.join().unwrap()).collect()
    });
    let mut events = BTreeMap::<&str, usize>::new();
    sums.iter().flat_map(|it| &it.1).for_each(|(name, n)| *events.entry(name).or_default() += n);
    let [lines, rows, had, stood] = [0, 1, 2, 3].map(|i| sums.iter().map(|it| it.0[i]).sum::<usize>());
    println!("{lines} of {had} sessions and {rows} of {stood} rows were made, after {events:?}");
    if rounds >= 100 {
        assert!(events.len() >= 45, "only {} kinds of events came: {:?}", events.len(), events.keys());
        assert!(events.values().all(|n| *n > 3), "{events:?}");
        assert!(lines * 2 < had && rows * 3 < stood * 2, "hardly anything is kept");
    }
}

fn round(seed: u64) -> ([usize; 4], BTreeMap<&'static str, usize>) {
    let mut rng = Rng(seed);
    let count = 1 + rng.to(3);
    let mut computers: Vec<_> = (0..count).map(|at| Engine::new(&format!("PC {at}"), seed * 8 + at as u64)).collect();
    for (at, c) in computers.iter_mut().enumerate() {
        (c.part, c.page) = (4 + rng.to(6), 4 + rng.to(12));
        // A room of somebody else has no main agent. The others mostly do.
        c.room = seed.is_multiple_of(5) && at + 1 == count;
        if !c.room && !seed.is_multiple_of(4) {
            c.make_nova();
        }
        (0..10 + rng.to(40)).for_each(|_| chance(c, &mut rng));
        // Most of what a person has is over.
        let space = c.spaces()[0];
        for n in 0..rng.to(40) {
            let id = c.thread(space, &format!("Before {n}"));
            let none = WorkspaceId(c.id());
            c.change(id, |t| {
                (t.mark, t.settled) = (Mark::Seen, n % 4 > 0);
                t.workspace = if n % 3 == 0 { none } else { space };
            });
        }
    }
    let mut phone = Phone {
        app: App::new(count, seed),
        last: tab::Pictures::default(),
        shown: None,
        page: Page::default(),
        copy: vec![],
        splices: !seed.is_multiple_of(4),
        made: [0; 4],
    };
    phone.app.look = false;
    // Of some the steps come without what they said.
    phone.app.less = seed.is_multiple_of(2);
    if phone.app.less {
        phone.app.desk.asks_for_less();
    }
    phone.app.settle(&mut computers, &mut rng);
    let mut events = BTreeMap::new();
    // A worker makes no picture as long as the page draws the last one, so some see only every third.
    let slow = seed.is_multiple_of(3);
    // For so many events more the lines stay broken.
    let mut away = 0;
    for _ in 0..60 + rng.to(80) {
        phone.app.now += rng.to(3_000) as Ms;
        let at = rng.to(count);
        away -= away.min(1);
        let what = match rng.to(100) {
            0..30 | 94.. if away > 0 => person(&mut phone.app.desk, &mut rng),
            0..30 => {
                phone.app.step(&mut computers, at, &mut rng);
                "a piece of news"
            }
            30..42 => {
                chance(&mut computers[at], &mut rng);
                "something on a computer"
            }
            42..64 => {
                let front = phone.app.desk.front().thing();
                let at = computers.iter().position(|c| c.things().iter().any(|t| Some(t.id) == front)).unwrap_or(at);
                more(&mut computers[at], front, &mut rng)
            }
            64 => {
                (0..count).for_each(|at| phone.app.cut(&mut computers, at));
                away = rng.to(40);
                "a line that broke"
            }
            65 => {
                computers[at].restart();
                "a restart of the engine"
            }
            66 => {
                computers[at].go_back();
                "an old copy of a computer"
            }
            67 if rng.one_in(3) => {
                computers[at].begin_new();
                "another computer"
            }
            68 => {
                phone.app.act(&mut computers);
                phone.app.flush();
                phone.app.die();
                phone.begins();
                "a phone that begins again"
            }
            69 => {
                phone.app.link_anew(&mut computers, at);
                "a new line"
            }
            70 => {
                phone.app.now += [3_600_000, 86_400_000, 40_000_000_000][rng.to(3)];
                "a jump of the clock"
            }
            71 => {
                phone.app.desk.wall([-3_600_000, 0, 7_200_000][rng.to(3)]);
                "another zone of time"
            }
            72 => {
                phone.app.desk.focus(rng.one_in(2));
                "a page that sleeps or wakes"
            }
            73 if rng.one_in(6) => {
                let road = phone.app.road(at);
                phone.app.desk.forget_computer(&road);
                "a computer that is forgotten"
            }
            // A talk that nobody looked at for long is let go of, and comes back from its computer.
            74 | 75 => {
                let desk = &phone.app.desk;
                let (front, all) = (desk.front(), desk.threads().iter().chain(desk.settled()).copied());
                for id in all.take(20).collect::<Vec<_>>() {
                    phone.app.desk.visit(View::Thing(id));
                    phone.app.act(&mut computers);
                }
                (0..3).for_each(|_| chance(&mut computers[at], &mut rng));
                phone.app.desk.go(front);
                "many talks, and back"
            }
            76..94 => person(&mut phone.app.desk, &mut rng),
            _ => {
                phone.app.settle(&mut computers, &mut rng);
                "all that was on its way"
            }
        };
        *events.entry(what).or_default() += 1;
        phone.app.act(&mut computers);
        if !slow || rng.one_in(3) {
            phone.looks(what);
        }
    }
    (phone.made, events)
}

/// What `chance` does not do: everything else that a line or a row can say.
fn more(c: &mut Engine, front: Option<ThingId>, rng: &mut Rng) -> &'static str {
    c.now += rng.to(5_000) as Ms;
    let now = c.now;
    let things = c.things();
    let (Some(thing), Some(other)) = (rng.of(&things), rng.of(&things)) else { return "nothing" };
    // Mostly in the talk that is seen, and with one and the same other, so that it is named, renamed and begins to help there.
    let thing = things.iter().find(|it| Some(it.id) == front && rng.one_in(2)).cloned().unwrap_or(thing);
    let other = things.iter().find(|it| it.id != thing.id && rng.one_in(2)).cloned().unwrap_or(other);
    let id = thing.id;
    let spaces = c.spaces();
    let known = things.iter().any(|it| it.id.0 == c.me.id.0);
    if rng.one_in(8) {
        // What one does in a turn, with all that a line can say of it: a service, the lines of a file, what failed.
        for _ in 0..1 + rng.to(6) {
            let tools = [Tool::Read, Tool::Write, Tool::Run, Tool::Search, Tool::Other("mcp__gmail__search".into())];
            let tool = tools[rng.to(5)].clone();
            let changes = (tool == Tool::Write).then_some(Changes { files: 1, added: 2, removed: 1 });
            let target = if tool == Tool::Run { "npm test".into() } else { format!("src/{}.rs", rng.to(5)) };
            let state = [CallState::Done, CallState::Done, CallState::Running, CallState::Failed][rng.to(4)];
            let (out, result) = ("+one\n-two".into(), ["", "2 failed", "exit 1"][rng.to(3)].into());
            let call = Call { tool, target, out, result, state, took: Some(900), changes, ..Call::default() };
            let thought = Body::Thought { text: format!("It could be line {}", rng.to(9)), took: Some(900) };
            c.add(id, if rng.one_in(6) { thought } else { Body::Call(call) });
        }
        return "steps";
    }
    match rng.to(32) {
        0 => {
            c.change(id, |t| (t.mark, t.limit) = (Mark::Stopped, Some(AtLimit { until: Some(now + 60_000) })));
            "a limit"
        }
        1 => {
            c.change(id, |t| t.group = [None, Some("Shop".into()), Some("Home".into())][rng.to(3)].clone());
            "a group"
        }
        2 => {
            let id = [id, other.id][rng.to(2)];
            c.change(id, |t| t.name = format!("Named at {now}"));
            "another name"
        }
        3 => {
            c.change(id, |t| t.pinned ^= true);
            "a pin"
        }
        4 => {
            c.change(id, |t| (t.settled, t.mark) = (!t.settled, Mark::Seen));
            "settling"
        }
        5 => {
            let space = spaces[rng.to(spaces.len())];
            let folder = [None, Some("/work/shop".into()), Some("/work/till".into())][rng.to(3)].clone();
            let mut it = Workspace::new(space, format!("Project {}", rng.to(9)), folder, now);
            it.closed = rng.one_in(4);
            c.write(vec![Fact::Workspace(it)], vec![]);
            "another name of a project"
        }
        6 => {
            c.space(&format!("New {now}"));
            "a new project"
        }
        7 => {
            c.change(id, |t| t.works = [None, Some("/work/shop".into()), Some("/work/till".into())][rng.to(3)].clone());
            "work in another folder"
        }
        8 if known => {
            let nick = [None, Some("Desk".to_owned()), Some("Shop".to_owned())][rng.to(3)].clone();
            c.change(ThingId(c.me.id.0), |t| t.nick = nick);
            "another name of a computer"
        }
        9 => {
            c.me.name = format!("Box {}", rng.to(4));
            c.me.laptop = rng.one_in(2);
            c.me.system = ["macos", "windows", "linux"][rng.to(3)].into();
            c.restart();
            "a computer that calls itself something else"
        }
        10 => {
            let (draft, on) = (DraftId(c.id()), "Another phone".to_owned());
            let text = ["", "typed there"][rng.to(2)].to_owned();
            c.write(vec![Fact::Draft(Draft { id: draft, rev: 0, thing: id, on, text, at: now })], vec![]);
            "a draft from another device"
        }
        11 | 24..28 if id != other.id => {
            let (one, of) = if rng.one_in(2) { (id, other.id) } else { (other.id, id) };
            // One within its program is always newer than who asked for it, so no two of them hold each other.
            let from = |id: ThingId| things.iter().find(|it| it.id == id).and_then(|it| it.from);
            let round = std::iter::successors(Some(of), |id| from(*id)).take(64).any(|id| id == one);
            c.change(one, |t| (t.from, t.inside) = (Some(of), rng.one_in(3) && !round));
            "a helper"
        }
        12 => {
            c.change(id, |t| {
                (t.mark, t.touched) = (Mark::Working { work: Work::Help }, now);
                t.times.last = vec![times::Stretch { from: now, until: None, waits: false }];
            });
            "work"
        }
        13 | 28.. => {
            // By the signs that agents call each other by, also of one that is no helper yet.
            let sign = other.id.0.simple().to_string();
            let text = format!("I asked {} and {} about it.", &sign[..6], &sign[sign.len() - 6..]);
            c.add(id, Body::Words { text, done: rng.one_in(2) });
            "words with a helper in them"
        }
        14 => {
            let by =
                [Who::Agent(other.id), Who::Me, Who::Person(Person { id: PersonId(c.id()), name: "Guest".into() })];
            let said = Said {
                by: by[rng.to(3)].clone(),
                text: format!("Said at {now}"),
                files: vec!["a.png".into()],
                pick: None,
                sent: Sent::Taken,
                answers: vec![],
                left_out: false,
                chosen: vec![],
            };
            c.add(id, Body::Said(said));
            "a message of somebody"
        }
        15 => {
            let me = c.room.then(|| PersonId(uuid::Uuid::from_u128(9)));
            let guest = |n: u128, may| Guest {
                workspace: false,
                who: Person { id: PersonId(uuid::Uuid::from_u128(n)), name: format!("Guest {n}") },
                may,
                see: See::All,
                came: now,
            };
            let mut guests = vec![guest(9, [May::Read, May::Write, May::Ask][rng.to(3)]), guest(8, May::Read)];
            guests.truncate(if c.room { 2 } else { rng.to(3) });
            let owner = Person { id: PersonId(id.0), name: format!("Owner {}", rng.to(3)) };
            c.write(
                vec![Fact::Room(Room {
                    id: RoomId::of(id),
                    rev: 0,
                    thing: id,
                    owner,
                    guests,
                    shared: vec![],
                    open: vec![],
                    agents: None,
                    me,
                })],
                vec![],
            );
            "a room and its guests"
        }
        16 | 21 => {
            let one = Background { count: 1, names: vec!["npm run dev".into()], serves: rng.one_in(3) };
            c.change(id, |t| (t.mark, t.background) = (Mark::Seen, [None, Some(one)][rng.to(2)].clone()));
            "a command that runs on"
        }
        22 | 23 => {
            // Then its line says what it does, or that something is typed there.
            let none = WorkspaceId(c.id());
            c.change(id, |t| (t.workspace, t.works, t.mark) = (none, None, Mark::Seen));
            "a session without a project"
        }
        17 => {
            c.change(id, |t| (t.mark, t.line) = (Mark::Seen, nova_model::STOPPED.into()));
            "one that was stopped"
        }
        18 => {
            c.change(id, |t| (t.mark, t.limit) = (Mark::Fresh, None));
            "one that is done"
        }
        19 => {
            c.change(id, |t| t.with = Some(other.id).filter(|it| *it != t.id));
            "one that stands beside another"
        }
        20 if id.0 != c.me.id.0 => {
            c.delete(id);
            "one that is gone"
        }
        _ => "nothing",
    }
}

/// The person does something on this phone.
fn person(desk: &mut Desk, rng: &mut Rng) -> &'static str {
    let tabs: Vec<_> = desk.tabs().iter().map(|t| t.id).collect();
    let all: Vec<_> = desk.threads().iter().chain(desk.settled()).copied().collect();
    let front = desk.front().thing();
    let (Some(thread), Some(tab)) = (rng.of(&all).or(front), rng.of(&tabs)) else {
        desk.new_tab(Strip::Agent);
        return "a new session";
    };
    let there = front.unwrap_or(thread);
    let act = |desk: &mut Desk, it: Value| tab::act(desk, &it.to_string());
    match rng.to(29) {
        0..6 => {
            act(desk, json!({"action":"open", "thread":thread}));
            "another talk"
        }
        6 => {
            act(desk, json!({"action":"new"}));
            "a new session"
        }
        7..10 => {
            let text = ["", "a", "words of mine"][rng.to(3)];
            act(desk, json!({"action":"edit", "thread":there, "text":text}));
            "a letter"
        }
        10..13 => {
            // Its line says so where no project stands.
            let none = |id: &ThingId| desk.project_at(*id).is_none();
            let there = all.iter().copied().find(none).filter(|_| rng.one_in(2)).unwrap_or(there);
            desk.typed(there, &format!("message{}", if rng.one_in(6) { " refuse" } else { "" }));
            desk.send(there, [None, Some(How::Now), Some(How::Next)][rng.to(3)]);
            "a message"
        }
        13 => {
            act(desk, json!({"action":"fold", "group":null}));
            "a fold of the list"
        }
        14 => {
            act(desk, json!({"action":"more", "folders":rng.one_in(2)}));
            "more of the list"
        }
        15 => {
            desk.pin(thread, rng.one_in(2));
            "a pin by the person"
        }
        16 => {
            desk.rename(thread, ["By me", "By me too"][rng.to(2)]);
            "a name by the person"
        }
        17 => {
            desk.put_in_group(thread, [None, Some("Mine")][rng.to(2)]);
            "a group by the person"
        }
        18 => {
            desk.settle(thread, rng.one_in(2));
            "settling by the person"
        }
        19 => {
            desk.stop(there);
            "Stop"
        }
        20 => {
            if let Some(ask) = desk.questions(there).first().map(|it| it.id) {
                desk.answer(there, ask, [Answer::Allow, Answer::Deny][rng.to(2)].clone());
            }
            "an answer"
        }
        21 | 22 => {
            let folds: Vec<_> =
                desk.talk(there).filter(|it| !matches!(it.is, Is::Words { .. })).map(|it| it.id).collect();
            if let Some(row) = rng.of(&folds) {
                desk.unfold(there, row);
            }
            "a row that opens"
        }
        23 => {
            desk.scrolled_up(there);
            "older rows"
        }
        24 => {
            if let Some((id, rev)) = desk.also(there).map(|it| (it.id, it.rev)) {
                desk.take_draft(there, (id, rev), [With::Take, With::Both, With::Leave][rng.to(3)]);
            }
            "a draft that is taken"
        }
        25 => {
            desk.close_tab(tab);
            "a tab that closes"
        }
        26 => {
            drop(desk.split([Side::Left, Side::Down][rng.to(2)]));
            "two at once"
        }
        27 => {
            desk.run([Command::Reopen, Command::Nova, Command::LastTab][rng.to(3)]);
            "a key"
        }
        _ => {
            if let Some(item) = desk.said_waiting(there).first().map(|it| it.item) {
                act(desk, json!({"action":"take_back", "thread":there, "item":item}));
            }
            "a message that is taken back"
        }
    }
}
