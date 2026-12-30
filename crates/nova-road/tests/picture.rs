//! The picture that the worker keeps for the page: how much of it is made anew, counted and never timed.
#![allow(clippy::unwrap_used, dead_code, unused_imports)]
#[path = "picture/storm.rs"]
mod storm;
#[path = "../src/tab.rs"]
mod tab;
#[path = "../../nova-desk/tests/world/mod.rs"]
mod world;

use nova_desk::{Desk, View};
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
        // The list is whole.
        for n in 1..40 {
            let no = No { code: NoCode::Missing, words: "none".into() };
            desk.hear("web", Down::Got { id: n, got: Err(no) });
        }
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
