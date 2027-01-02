//! The picture that the worker keeps for the page: how much of it is made anew, counted and never timed.
#![allow(clippy::unwrap_used, dead_code, unused_imports)]
#[path = "picture/storm.rs"]
mod storm;
#[path = "../src/tab.rs"]
mod tab;
#[path = "../../nova-desk/tests/world/mod.rs"]
mod world;

use nova_desk::{Desk, Is, View};
use nova_model::*;
use serde_json::{Value, json};
use uuid::Uuid;

const T: Ms = 1_790_000_000_000;

fn id(n: usize) -> Uuid {
    Uuid::from_u128((T as u128) << 80 | 7 << 76 | 2 << 62 | (n as u128).wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 8)
}

fn session(at: usize) -> ThingId {
    ThingId(id(1_000_000 + at))
}

/// Nine of ten are settled, and three work.
fn thing(at: usize, rev: Rev, line: &str) -> Row {
    let kind = Kind::Thread { pick: None };
    let name = format!("Make the upload page work {at}");
    let it = Thing::new(session(at), WorkspaceId(id(2_000_000)), kind, name, T - at as Ms * 60_000);
    let mark = if at < 3 { Mark::Working { work: Work::Write } } else { Mark::Seen };
    let (settled, touched) = (at >= 3 && at % 10 != 0, T - at as Ms * 60_000);
    Row::Thing(Thing { rev, line: line.into(), mark, settled, touched, ..it })
}

/// The computer answers whatever was asked: then what came before that was all of it.
fn all_is_here(desk: &mut Desk) {
    for id in 1..200 {
        let no = No { code: NoCode::Missing, words: "none".into() };
        desk.hear("web", Down::Got { id, got: Err(no) });
    }
}

/// A desk with many sessions, one of them open, and what the page was told of it.
struct Phone {
    desk: Desk,
    rev: Rev,
    long: u64,
    shown: Option<tab::Picture>,
    last: tab::Pictures,
    page: Vec<u8>,
}

impl Phone {
    fn new(sessions: usize, talk: usize) -> Self {
        let mut desk = Desk::open([], T, [7; 16]);
        desk.link("web");
        let (name, system) = ("PC".to_owned(), "macos".to_owned());
        let host = Host { id: HostId(id(1)), name, system, laptop: false, made: None, version: "1".into() };
        desk.hear("web", Down::Welcome { protocol: PROTOCOL, host, start: StartId(id(2)), nova: ThingId(id(3)) });
        desk.take();
        let space = Workspace::new(WorkspaceId(id(2_000_000)), "Shop".into(), Some("/work/shop".into()), T);
        let nova = Thing::new(ThingId(id(3)), space.id, Kind::Thread { pick: None }, "Nova".into(), T);
        let first = [Row::Workspace(space), Row::Thing(nova)];
        let rows = first.into_iter().chain((0..sessions).map(|at| thing(at, 1, "Began"))).collect();
        desk.hear("web", Down::Rows { rev: 1, rows, anew: true });
        all_is_here(&mut desk);
        desk.go(View::Thing(session(0)));
        desk.focus(true);
        desk.take();
        let item = |n: usize| {
            let text = if n == talk { "So".into() } else { format!("Part {n} is **done**.") };
            let body = Body::Words { text, done: n < talk };
            let run = Some(RunId(id(4)));
            Item {
                id: ItemId(id(3_000_000 + n)),
                thing: session(0),
                n: n as u64,
                rev: n as Rev,
                at: T,
                run,
                stands: None,
                body,
            }
        };
        let items = (1..=talk).map(item).collect();
        desk.hear("web", Down::Items { thing: session(0), rev: talk as Rev, items, older: Some(false), anew: true });
        let mut it =
            Self { desk, rev: talk as Rev, long: 2, shown: None, last: tab::Pictures::default(), page: vec![] };
        let first = it.turn().0;
        assert_eq!(it.desk.computers()[0].reach, nova_desk::Reach::Here);
        assert_eq!(it.shown.as_ref().unwrap().rows.len(), talk, "{first}");
        it
    }

    /// One turn of the worker: what goes to the page, and how many sessions and rows were made for it.
    fn turn(&mut self) -> (Value, (usize, usize)) {
        tab::MADE.set((0, 0));
        tab::takes(&mut self.desk);
        let (view, _) = tab::with_saved(&self.desk, &mut self.last, &mut self.page);
        (tab::news(&mut self.shown, view, true), tab::MADE.get())
    }

    fn piece(&mut self, talk: usize) {
        let (item, text) = (ItemId(id(3_000_000 + talk)), " it goes".to_owned());
        let long = text.len() as u64;
        self.desk.hear("web", Down::Grow { thing: session(0), item, at: self.long, text });
        self.long += long;
    }

    fn step(&mut self, at: usize) {
        self.rev += 1;
        let rows = vec![thing(at, self.rev, &format!("Step {}", self.rev))];
        self.desk.hear("web", Down::Rows { rev: self.rev, rows, anew: false });
    }
}

#[test]
fn a_piece_of_an_answer_makes_its_own_row_and_no_session() {
    let mut phone = Phone::new(2_000, 30);
    phone.piece(30);
    phone.turn();
    phone.piece(30);
    let (news, (sessions, rows)) = phone.turn();
    assert_eq!(news["rows"]["fresh"].as_array().unwrap().len(), 1, "{news}");
    assert_eq!(rows, 1, "only the row that grew is made");
    assert!(sessions <= 3, "{sessions} sessions made for one piece of an answer: only those that work can be another");
}

/// Steps stand deeper than what is said, also while their turn goes on.
#[test]
fn a_piece_of_an_answer_makes_no_step_anew() {
    let mut phone = Phone::new(5, 3);
    let (thing, run) = (session(0), Some(RunId(id(4))));
    let step = |n: u64, tool, target: &str| {
        let (target, out) = (target.into(), "+one line".into());
        let changes = (tool == Tool::Write).then_some(Changes { files: 1, added: 1, removed: 0 });
        (n, Body::Call(Call { tool, target, out, changes, state: CallState::Done, took: Some(900), ..Call::default() }))
    };
    let service = Tool::Other("mcp__gmail__search".into());
    let words = |n, done| (n, Body::Words { text: "So".into(), done });
    let ended = (8, Body::Ended(Ended { why: Why::Done, ..Ended::default() }));
    let first = [words(1, true), step(2, Tool::Read, "a.ts"), step(3, Tool::Write, "b.ts"), step(4, service, "till")];
    let more = [step(5, Tool::Run, "npm test"), words(6, true), words(7, true), ended, step(9, Tool::Read, "c.ts")];
    let all = first.into_iter().chain(more).chain([step(10, Tool::Run, "npm test"), words(11, false)]);
    let item =
        |(n, body)| Item { id: ItemId(id(3_000_000 + n as usize)), thing, n, rev: 9, at: T, run, stands: None, body };
    let items = all.map(item).collect();
    phone.desk.hear("web", Down::Items { thing, rev: 9, items, older: Some(false), anew: true });
    // The turn before is open, and so are the lines in it.
    for _ in 0..3 {
        let shut =
            |is: &Is| matches!(is, Is::Fold { open, .. } | Is::Head { open, .. } | Is::Quiet { open, .. } if !open);
        let all: Vec<_> = phone.desk.talk(thing).filter(|it| shut(&it.is)).map(|it| it.id).collect();
        all.into_iter().for_each(|row| phone.desk.unfold(thing, row));
    }
    phone.turn();
    phone.piece(11);
    phone.turn();
    phone.piece(11);
    let (_, (_, rows)) = phone.turn();
    let deep = phone.desk.talk(thing).filter(|it| it.inside > 0).count();
    assert!(deep >= 5, "only {deep} rows stand deeper");
    assert_eq!(rows, 1, "only the row that grew is made, of {}", phone.desk.rows(thing));
}

#[test]
fn the_phone_keeps_a_pinned_nova_session_for_undo_but_no_helper_in_settled() {
    let mut phone = Phone::new(3, 2);
    for settled in [true, false] {
        phone.rev += 1;
        let rows = [(1, ThingId(id(3))), (2, session(0))].map(|(at, parent)| {
            let Row::Thing(it) = thing(at, phone.rev, "Done") else { unreachable!() };
            Row::Thing(Thing { from: Some(parent), mark: Mark::Seen, pinned: true, settled, ..it })
        });
        phone.desk.hear("web", Down::Rows { rev: phone.rev, rows: rows.into(), anew: false });
        phone.turn();
        let view = tab::view(&phone.desk);
        assert_eq!(view["settled"], if settled { json!([session(1)]) } else { json!([]) });
        assert!(view["threads"].as_array().unwrap().iter().any(|line| line["id"] == json!(session(1))));
    }
}

#[test]
fn one_session_that_changed_is_the_only_one_that_goes_to_the_page() {
    let mut phone = Phone::new(2_000, 30);
    // One that rests got another line.
    phone.step(500);
    let (_, (sessions, rows)) = phone.turn();
    assert!(sessions <= 4, "{sessions} sessions made for one that changed");
    assert_eq!(rows, 1, "the last answer still comes");
    let mut settles = |settled| {
        phone.rev += 1;
        let Row::Thing(it) = thing(500, phone.rev, "Done") else { unreachable!() };
        let rows = vec![Row::Thing(Thing { settled, ..it })];
        phone.desk.hear("web", Down::Rows { rev: phone.rev, rows, anew: false });
        phone.turn()
    };
    for settled in [true, false] {
        let (news, (sessions, _)) = settles(settled);
        assert!(sessions <= 4, "{sessions} sessions made for one that changed");
        // It has another place in the list, so between the two places the page hears all of them.
        assert!(news["threads"]["fresh"].is_array(), "the whole list goes to the page");
    }
    // In its place.
    phone.rev += 1;
    let Row::Thing(it) = thing(600, phone.rev, "Done") else { unreachable!() };
    let rows = vec![Row::Thing(Thing { name: "Another name".into(), ..it })];
    phone.desk.hear("web", Down::Rows { rev: phone.rev, rows, anew: false });
    let (news, _) = phone.turn();
    let threads = &news["threads"];
    assert_eq!(threads["fresh"].as_array().map(Vec::len), Some(1), "{} bytes", threads.to_string().len());
    assert_eq!((&threads["gone"], &threads["fresh"][0]["name"]), (&json!(1), &json!("Another name")));
}

/// The kept picture, and the one that is made from nothing.
fn both(phone: &mut Phone) -> [Value; 2] {
    tab::takes(&mut phone.desk);
    let kept = tab::picture(&phone.desk, &mut phone.last).whole();
    [kept, tab::view(&phone.desk)]
}

#[test]
fn a_helper_that_was_named_before_it_was_known_gets_its_name() {
    let mut phone = Phone::new(20, 3);
    let sign = session(9).0.simple().to_string()[26..].to_owned();
    let (thing, n) = (session(0), 4);
    let body = Body::Words { text: format!("I asked {sign} to look."), done: true };
    let item = Item { id: ItemId(id(9_000)), thing, n, rev: 4, at: T, run: None, stands: None, body };
    phone.desk.hear("web", Down::Items { thing, rev: 4, items: vec![item], older: None, anew: false });
    let [kept, fresh] = both(&mut phone);
    assert_eq!(kept, fresh);
    assert!(kept.to_string().contains(&sign), "{kept}");
    let Row::Thing(it) = self::thing(9, 9, "Looks") else { unreachable!() };
    let rows = vec![Row::Thing(Thing { from: Some(thing), name: "Careful reader".into(), ..it })];
    phone.desk.hear("web", Down::Rows { rev: 9, rows, anew: false });
    let [kept, fresh] = both(&mut phone);
    assert!(fresh["rows"].to_string().contains("[Careful reader]"), "{}", fresh["rows"]);
    assert_eq!(kept, fresh);
}

#[test]
fn a_talk_that_was_let_go_of_comes_back_as_it_is_now() {
    let mut phone = Phone::new(80, 3);
    let items = |thing: ThingId, text: &str, rev| {
        let item = |n: usize| {
            let body = Body::Words { text: format!("{text} {n}."), done: true };
            let run = Some(RunId(id(4)));
            Item { id: ItemId(id(3_000_000 + n)), thing, n: n as u64, rev, at: T, run, stands: None, body }
        };
        let items = (1..=3).map(item).collect();
        Down::Items { thing, rev, items, older: Some(false), anew: true }
    };
    all_is_here(&mut phone.desk);
    both(&mut phone);
    let tab = phone.desk.tabs()[0].id;
    phone.desk.close_tab(tab);
    // So many others that it is no longer kept, and no picture between them.
    for at in 1..80 {
        phone.desk.visit(View::Thing(session(at)));
        phone.desk.take();
        phone.desk.hear("web", items(session(at), "Of another", 1));
        all_is_here(&mut phone.desk);
        phone.desk.take();
    }
    phone.desk.go(View::Thing(session(0)));
    phone.desk.take();
    assert_eq!(phone.desk.rows(session(0)), 0, "it is still here");
    phone.desk.hear("web", items(session(0), "Another part", 9));
    let [kept, fresh] = both(&mut phone);
    assert!(fresh["rows"].to_string().contains("Another part 1."), "{}", fresh["rows"]);
    assert_eq!(kept, fresh);
}

/// The head of some steps closes what was opened with it, also a step that stands outside. On the phone that one stayed open.
#[test]
fn whatever_a_press_opens_or_closes_is_so_on_the_phone_too() {
    let call = |tool, target: String, state, helper| {
        let out = "one line".into();
        Body::Call(Call { tool, target, out, state, took: Some(900), helper, ..Call::default() })
    };
    let ended = |why| Body::Ended(Ended { why, ..Ended::default() });
    let body = |kind: usize, n: usize| match kind {
        0 => Body::Words { text: format!("Now the next part {n}."), done: true },
        1 => Body::Thought { text: format!("I thought {n}"), took: Some(900) },
        2 => call(Tool::Write, format!("src/a{n}.ts"), CallState::Done, None),
        3 => call(Tool::Run, format!("cargo test {n}"), CallState::Done, None),
        4 => call(Tool::Agent, "Look at it".into(), CallState::Running, Some(ThingId(id(77 + n)))),
        5 => ended(Why::Stopped),
        _ => ended(Why::Done),
    };
    let mut phone = Phone::new(5, 3);
    let (thing, run) = (session(0), Some(RunId(id(4))));
    for talk in 0..7_usize.pow(3) {
        let kinds = [talk % 7, talk / 7 % 7, talk / 49];
        let item = |(at, kind): (usize, &usize)| {
            let n = at as u64 + 1;
            let id = ItemId(id(10_000 + talk * 10 + at));
            Item { id, thing, n, rev: talk as Rev, at: T, run, stands: None, body: body(*kind, at) }
        };
        let items = kinds.iter().enumerate().map(item).collect();
        let rev = talk as Rev;
        phone.desk.hear("web", Down::Items { thing, rev, items, older: Some(false), anew: true });
        both(&mut phone);
        let rows: Vec<_> = phone.desk.talk(thing).map(|it| it.id).collect();
        for row in rows.iter().chain(rows.iter().rev()) {
            phone.desk.unfold(thing, *row);
            let [kept, fresh] = both(&mut phone);
            assert_eq!(kept["rows"], fresh["rows"], "a talk of {kinds:?}, and a press on {row:?}");
        }
    }
}

/// The page of a talk can begin with an answer, and its question comes with the one before. Then it stood there twice.
#[test]
fn an_answer_does_not_say_its_question_again_once_that_stands_above_it() {
    let mut phone = Phone::new(5, 3);
    let (thing, run) = (session(0), Some(RunId(id(4))));
    let item =
        |n: u64, body| Item { id: ItemId(id(8_000 + n as usize)), thing, n, rev: 9, at: T, run, stands: None, body };
    let words = |text: &str| Body::Words { text: text.into(), done: true };
    let text = "You asked: Which colour?\nMy answer: Blue".into();
    let (by, sent) = (Who::Me, Sent::Taken);
    let said = Body::Said(Said {
        by,
        text,
        files: vec![],
        pick: None,
        sent,
        answers: vec![],
        left_out: false,
        chosen: vec![],
    });
    let items = vec![item(3, said), item(4, words("Blue it is."))];
    phone.desk.hear("web", Down::Items { thing, rev: 9, items, older: Some(true), anew: true });
    all_is_here(&mut phone.desk);
    // The desk asks for the beginning of a turn by itself, with the next thing that it wants.
    phone.desk.scrolled_up(thing);
    let asked = tab::takes(&mut phone.desk).into_iter().find_map(|out| match out {
        nova_desk::Out::Say { up: Up::Get { id, get: Get::Older { .. } }, .. } => Some(id),
        _ => None,
    });
    let [kept, _] = both(&mut phone);
    assert_eq!(kept["rows"][0]["to"], "Which colour?");
    let ask = Body::Ask(Ask {
        id: AskId(id(8_002)),
        kind: AskKind::Choice { options: vec![], many: false, free: true },
        text: "Which colour?".into(),
        why: String::new(),
        window: None,
        needs: None,
        would: None,
        helper: None,
        wants: Default::default(),
        state: AskState::Answered(Answer::Allow),
    });
    let got = Got::Older { items: vec![item(2, ask), item(1, words("I begin."))], older: false };
    phone.desk.hear("web", Down::Got { id: asked.unwrap(), got: Ok(got) });
    let [kept, fresh] = both(&mut phone);
    assert_eq!(kept["rows"][1]["asked"], "Which colour?");
    assert_eq!(kept["rows"][2]["to"], Value::Null);
    assert_eq!(kept["rows"], fresh["rows"]);
}

/// A computer with one workspace, and a phone that has seen it.
struct Seen {
    app: world::App,
    all: Vec<world::Engine>,
    rng: world::Rng,
}

impl Seen {
    fn new() -> Self {
        let mut one = world::Engine::new("PC", 7);
        (one.calm, one.part) = (true, 1_000);
        one.space("Shop");
        let mut seen = Self { app: world::App::new(1, 1), all: vec![one], rng: world::Rng(1) };
        seen.rest();
        seen
    }

    fn rest(&mut self) {
        self.app.settle(&mut self.all, &mut self.rng);
    }
}

/// Over a slow line only the end of what a step said comes by itself. Nobody sees that while it is shut, and who opens it has
/// all of it, asked for once.
#[test]
fn a_phone_asks_for_all_that_a_step_said_when_it_is_opened() {
    let long = |n: usize| (0..60).map(|line| format!("part {n} line {line}\n")).collect::<String>();
    let make = |less: bool| {
        let mut w = Seen::new();
        w.all[0].page = 1_000;
        if less {
            w.app.desk.asks_for_less();
        }
        let space = w.all[0].spaces()[0];
        let t = w.all[0].thread(space, "Long");
        for n in 0..700 {
            let (tool, state, result) = match n % 7 {
                0 => (Tool::Write, CallState::Done, "ok"),
                1 | 2 => (Tool::Read, CallState::Done, "60 lines"),
                3 if n % 5 == 0 => (Tool::Run, CallState::Failed, "exit 1"),
                4 if n % 5 == 0 => (Tool::Run, CallState::Done, "2 failed"),
                _ => (Tool::Run, CallState::Done, "ok"),
            };
            let changes = (tool == Tool::Write).then_some(Changes { files: 1, added: 3, removed: 1 });
            let target = format!("src/part_{}.rs", n % 90);
            let call = Call { tool, state, result: result.into(), target, out: long(n), changes, ..Call::default() };
            w.all[0].add(
                t,
                if n % 40 == 39 {
                    Body::Words { text: format!("Next is part {n}."), done: true }
                } else {
                    Body::Call(call)
                },
            );
        }
        w.rest();
        w.app.desk.go(View::Thing(t));
        w.rest();
        (w, t)
    };
    let ((mut all, t), (mut few, same)) = (make(false), make(true));
    assert_eq!(t, same);
    let asked = |w: &mut Seen| {
        let of = |up: &Up| {
            if let Up::Get { get: Get::Older { count, light, .. }, .. } = up { Some((*count, *light)) } else { None }
        };
        w.app.ups.drain(..).filter_map(|up| of(&up)).filter(|it| it.0 > 0).collect::<Vec<_>>()
    };
    assert_eq!(asked(&mut all), [(100, false); 6], "a window has all of it, as before");
    assert_eq!(asked(&mut few), [(100, true), (250, true), (250, true)]);
    // As the phone draws them.
    let rows = |w: &Seen| {
        let (view, _) = tab::with_saved(&w.app.desk, &mut tab::Pictures::default(), &mut vec![]);
        view.whole()["rows"].as_array().expect("rows").clone()
    };
    let (mut opened, mut fetched) = (std::collections::HashSet::new(), 0);
    for _ in 0..120 {
        let (is, would) = (rows(&few), rows(&all));
        let other = is.iter().zip(&would).find(|(a, b)| a != b);
        assert!(other.is_none() && is.len() == would.len(), "after {} presses: {other:#?}", opened.len());
        // The deepest first, so that steps come before the next chapter.
        let next =
            (0..few.app.desk.rows(t)).rev().filter_map(|at| few.app.desk.row(t, at)).map(|it| (it.inside, it.id));
        let Some((_, id)) = next.filter(|it| !opened.contains(&it.1)).max_by_key(|it| it.0) else { break };
        opened.insert(id);
        all.app.desk.unfold(t, id);
        all.rest();
        few.app.desk.unfold(t, id);
        // It says that its words come, and once they are here no other row is a new one.
        let numbers = |w: &Seen| {
            let all = (0..w.app.desk.rows(t)).filter_map(|at| w.app.desk.row(t, at));
            all.map(|it| (it.id, it.version)).collect::<Vec<_>>()
        };
        let (before, coming) = (numbers(&few), rows(&few).iter().filter(|it| !it["comes"].is_null()).count());
        few.rest();
        let after = numbers(&few);
        let new: Vec<_> = before.iter().zip(&after).filter(|(a, b)| a != b).map(|it| it.1.0).collect();
        let more = asked(&mut few);
        assert!(more.iter().all(|it| !it.1 && it.0 <= 8), "{more:?}");
        assert_eq!((coming > 0, new), (!more.is_empty(), if more.is_empty() { vec![] } else { vec![id] }));
        fetched += more.len();
        assert_eq!(asked(&mut all), []);
        // Shut and open again it asks for nothing.
        if fetched > 0 && opened.len() % 10 == 0 {
            for _ in 0..2 {
                few.app.desk.unfold(t, id);
                few.rest();
            }
            assert_eq!(asked(&mut few), []);
        }
    }
    assert!(opened.len() > 100 && fetched > 20, "{} presses asked {fetched} times", opened.len());
}

/// An answer ends where it is long enough, and now and then there is none. What did not come is asked for again, or its row says
/// where it is, and never that it is on its way for good.
#[test]
fn what_a_step_said_comes_in_several_answers_and_after_one_that_failed() {
    let mut w = Seen::new();
    w.app.desk.asks_for_less();
    let space = w.all[0].spaces()[0];
    let t = w.all[0].thread(space, "Long");
    let out = |n: usize| (0..60).map(|line| format!("run {n} line {line}\n")).collect::<String>();
    // Six times the same. Each has a row of its own, in the words that it had while it ran (182, #755).
    for n in 0..200 {
        let target = if n < 6 { "cargo test".into() } else { format!("part {n}") };
        let call = Call {
            tool: Tool::Run,
            state: CallState::Done,
            result: "ok".into(),
            target,
            out: out(n),
            ..Call::default()
        };
        w.all[0].add(t, Body::Call(call));
    }
    w.all[0].add(t, Body::Ended(Ended { why: Why::Done, ..Ended::default() }));
    w.rest();
    w.app.desk.go(View::Thing(t));
    w.rest();
    let row = |w: &Seen, says: &str| {
        let (view, _) = tab::with_saved(&w.app.desk, &mut tab::Pictures::default(), &mut vec![]);
        let all = view.whole()["rows"].as_array().unwrap().clone();
        all.into_iter().find(|it| it["thing"].as_str().is_some_and(|it| it.contains(says)))
    };
    // Everything that stands for others is opened until the steps are there.
    while row(&w, "Run the tests").is_none() || row(&w, "part 8").is_none() {
        let shut = |it: &nova_desk::Row| match it.is {
            Is::Fold { open, .. } | Is::Head { open, .. } | Is::Rest { open, .. } | Is::Quiet { open, .. } => !open,
            _ => false,
        };
        let id = w.app.desk.talk(t).find(shut).expect("something to open").id;
        w.app.desk.unfold(t, id);
        w.rest();
    }
    let ids = |w: &Seen, says: &str| -> Vec<_> {
        let of = |it: &nova_desk::Row| matches!(&it.is, Is::Live { it, .. } if it.words().contains(says));
        w.app.desk.talk(t).filter(of).map(|it| it.id).collect()
    };
    // One item in each answer, as when what they said is long.
    w.all[0].page = 1;
    let several = ids(&w, "Run the tests");
    assert_eq!(several.len(), 6);
    several.into_iter().for_each(|one| w.app.desk.unfold(t, one));
    w.rest();
    let (view, _) = tab::with_saved(&w.app.desk, &mut tab::Pictures::default(), &mut vec![]);
    let view = view.whole();
    let all: Vec<_> = view["rows"].as_array().unwrap().iter().filter(|it| it["thing"] == "Run the tests").collect();
    assert_eq!(all.len(), 6);
    for (n, is) in all.into_iter().enumerate() {
        let said = is["out"].as_str().unwrap();
        assert!(is["comes"].is_null() && said.contains(&format!("run {n} line 0\n")), "{is}");
    }

    w.all[0].refuses = true;
    let one = ids(&w, "part 8")[0];
    w.app.desk.unfold(t, one);
    w.app.ups.clear();
    w.rest();
    let asked = |w: &Seen| {
        w.app.ups.iter().filter(|up| matches!(up, Up::Get { get: Get::Older { count: 1.., .. }, .. })).count()
    };
    let is = row(&w, "part 8").unwrap();
    assert_eq!(
        (asked(&w), &is["comes"], &is["kept"]),
        (1, &json!(59), &json!(true)),
        "once, and it says where the rest is"
    );
    assert!(is["out"].as_str().unwrap().contains("run 8 line 59"));
    w.all[0].refuses = false;
    w.app.desk.unfold(t, one);
    w.rest();
    assert_eq!(asked(&w), 1, "nobody asks for a step that is shut");
    w.app.desk.unfold(t, one);
    w.rest();
    let is = row(&w, "part 8").unwrap();
    assert!(is["comes"].is_null() && is["out"].as_str().unwrap().contains("run 8 line 0\n"), "{is}");
}
