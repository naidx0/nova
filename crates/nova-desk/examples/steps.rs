#![allow(warnings)]
// What a desk holds and what each event asks of the allocator, exactly: `cargo run --release -p nova-desk --example held`.


use nova_desk::{Desk, Out, Show, View};
use nova_model::*;
use std::{
    alloc::{GlobalAlloc, Layout, System},
    collections::HashMap,
    hint::black_box,
    sync::atomic::{AtomicUsize, Ordering::Relaxed},
    time::Instant,
};
use uuid::Uuid;

struct Counts;
static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);
static ALL: AtomicUsize = AtomicUsize::new(0);
static TIMES: AtomicUsize = AtomicUsize::new(0);

fn more(n: usize) {
    TIMES.fetch_add(1, Relaxed);
    ALL.fetch_add(n, Relaxed);
    PEAK.fetch_max(LIVE.fetch_add(n, Relaxed) + n, Relaxed);
}

// SAFETY: it only counts and hands everything on.
unsafe impl GlobalAlloc for Counts {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        more(l.size());
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        LIVE.fetch_sub(l.size(), Relaxed);
        unsafe { System.dealloc(p, l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        LIVE.fetch_sub(l.size(), Relaxed);
        more(n);
        unsafe { System.realloc(p, l, n) }
    }
}
#[global_allocator]
static A: Counts = Counts;

/// Nobody ever put a session away.
static NEVER: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// The longest letter that the engine keeps.
const WHOLE: usize = 8_000;
const ROAD: &str = "here";
const T: Ms = 1_790_000_000_000;

fn live() -> usize {
    LIVE.load(Relaxed)
}
fn kb(n: usize) -> f64 {
    n as f64 / 1024.0
}

/// Bytes asked for, how often, and microseconds.
fn cost<R>(f: impl FnOnce() -> R) -> (usize, usize, f64, R) {
    let (a, t, s) = (ALL.load(Relaxed), TIMES.load(Relaxed), Instant::now());
    let r = black_box(f());
    let us = s.elapsed().as_secs_f64() * 1e6;
    (ALL.load(Relaxed) - a, TIMES.load(Relaxed) - t, us, r)
}

/// Middle, least and most of each.
struct Many(Vec<(usize, usize, f64)>);
impl Many {
    fn says(mut self, what: &str) {
        let n = self.0.len();
        self.0.sort_by_key(|it| it.0);
        let (lo, mid, hi) = (self.0[0], self.0[n / 2], self.0[n - 1]);
        self.0.sort_by(|a, b| a.2.total_cmp(&b.2));
        println!(
            "  {what}: {:.1} KB in {} allocations ({:.1} to {:.1} KB), {:.0} us ({:.0} to {:.0}), n={n}",
            kb(mid.0), mid.1, kb(lo.0), kb(hi.0), self.0[n / 2].2, self.0[0].2, self.0[n - 1].2
        );
    }
}

fn id(n: u128) -> Uuid {
    Uuid::from_u128((T as u128) << 80 | 7 << 76 | 2 << 62 | n.wrapping_mul(0x9e37_79b9_7f4a_7c15) & ((1 << 62) - 1))
}
fn thing_id(at: usize) -> ThingId {
    ThingId(id(1_000_000 + at as u128))
}

fn thing(at: usize, rev: Rev, step: u64) -> Thing {
    let kind = Kind::Thread {
        pick: Some(Pick { agent: "claude".into(), model: Some("opus".into()), effort: Some("high".into()) }),
    };
    let space = WorkspaceId(id(2_000_000 + at as u128 % 50));
    Thing {
        rev,
        line: format!("Changed the upload page and ran its tests, step {step}"),
        mark: if at < 5 { Mark::Working { work: Work::Write } } else { Mark::Seen },
        settled: at > 40 && !at.is_multiple_of(10) && !NEVER.load(Relaxed),
        touched: T - at as i64 * 60_000 + step as i64 * 1_000,
        ..Thing::new(thing_id(at), space, kind, format!("Make the upload page work on phone {at}"), T - at as i64 * 60_000)
    }
}

const WORDS: &str = "The upload stops because the page reloads while the file is on its way. ";

fn item(of: usize, n: u64, last: u64) -> Item {
    let call = |tool: Tool, changes: Option<Changes>, out: usize| {
        Body::Call(Call {
            out: "a line of what it said, as it is\n".repeat(out / 33),
            tool,
            target: format!("src/pages/upload/part-{}.tsx", n % 97),
            result: "220 lines".into(),
            state: CallState::Done,
            took: Some(120),
            changes,
            ..Call::default()
        })
    };
    let body = match n % 10 {
        _ if n == last => Body::Words { text: String::new(), done: false },
        1 => Body::Said(Said {
            by: Who::Me,
            text: WORDS.repeat(2),
            files: vec![],
            pick: None,
            sent: Sent::Taken,
            answers: vec![],
            left_out: false,
        }),
        2 => Body::Thought { text: WORDS.repeat(4), took: Some(2_000) },
        3 | 4 => call(Tool::Read, None, 0),
        5..=7 => call(Tool::Write, Some(Changes { files: 1, added: 9, removed: 3 }), 900),
        8 => call(Tool::Run, None, 3_000),
        9 => Body::Words { text: WORDS.repeat(10), done: true },
        _ => Body::Ended(Ended { why: Why::Done, took: 60_000, ..Ended::default() }),
    };
    let base = 10_000_000 + of as u128 * 1_000_000;
    let run = Some(RunId(id(base + 500_000 + (n / 10) as u128)));
    Item { id: ItemId(id(base + n as u128)), thing: thing_id(of), n, rev: n, at: T, run, stands: None, body }
}

fn page(of: usize, from: u64, to: u64, last: u64) -> Vec<Item> {
    (from..=to).map(|n| item(of, n, last)).collect()
}

struct App {
    desk: Desk,
    long: HashMap<ThingId, (usize, u64)>,
    kept: HashMap<String, usize>,
    keeps: usize,
    rev: u64,
}

impl App {
    fn new(sessions: usize) -> Self {
        let mut desk = Desk::open([], T, [7; 16]);
        let host = Host {
            id: HostId(id(1)), name: "PC".into(), system: "macos".into(), laptop: false, made: None, version: "1".into(),
        };
        desk.link(ROAD);
        desk.hear(ROAD, Down::Welcome { protocol: PROTOCOL, host, start: StartId(id(2)), nova: ThingId(id(3)) });
        let spaces = (0..50).map(|at| {
            let (name, folder) = (format!("Project {at}"), Some(format!("/work/project-{at}")));
            let id = WorkspaceId(id(2_000_000 + at));
            Row::Workspace(Workspace { id, rev: 1, name, folder, closed: false, made: T, skills_off: vec![] })
        });
        let all = spaces.chain((0..sessions).map(|at| Row::Thing(thing(at, 1, 0)))).collect();
        desk.hear(ROAD, Down::Rows { rev: 1, rows: all, anew: true });
        let mut it = Self { desk, long: HashMap::new(), kept: HashMap::new(), keeps: 0, rev: 1_000_000 };
        it.act();
        it
    }

    /// Does what an app would until there is nothing more.
    fn act(&mut self) {
        loop {
            let outs = self.desk.take();
            let mut said = vec![];
            for out in outs {
                match out {
                    Out::Keep { name, bytes, .. } => {
                        let n = bytes.map_or(0, |b| b.len());
                        self.keeps += n;
                        self.kept.insert(name, n);
                    }
                    Out::Say { up, .. } => said.push(up),
                    Out::Show(Show::Rows { .. }) => {}
                    _ => {}
                }
            }
            let mut any = false;
            for up in said {
                match up {
                    Up::Open { thing, last, .. } => {
                        let (of, n) = self.long.get(&thing).copied().unwrap_or((0, 0));
                        let from = n.saturating_sub(last as u64) + 1;
                        let items = if n == 0 { vec![] } else { page(of, from, n, n) };
                        self.desk.hear(ROAD, Down::Items { thing, rev: 1, items, older: Some(from > 1), anew: true });
                        any = true;
                    }
                    Up::Get { id, get: Get::Older { thing, before, count } } => {
                        let (of, n) = self.long.get(&thing).copied().unwrap_or((0, 0));
                        let from = before.saturating_sub(count as u64).max(1);
                        let mut items = if n == 0 { vec![] } else { page(of, from, before - 1, n) };
                        items.reverse();
                        self.desk.hear(ROAD, Down::Got { id, got: Ok(Got::Older { older: from > 1, items }) });
                        any = true;
                    }
                    _ => {}
                }
            }
            if !any {
                return;
            }
        }
    }

    fn go(&mut self, at: usize, n: u64) {
        self.long.insert(thing_id(at), (at, n));
        self.desk.go(View::Thing(thing_id(at)));
        self.act();
    }

    fn all_of(&mut self, at: usize) {
        while self.desk.around(thing_id(at)).older {
            self.desk.scrolled_up(thing_id(at));
            self.act();
        }
    }
}


fn main() {
    let args: Vec<String> = std::env::args().collect();
    let (n, away): (usize, bool) = (args[1].parse().unwrap(), args[2] == "away");
    NEVER.store(!away, Relaxed);
    let mut app = App::new(n);
    app.go(0, 100);
    let reps = 9;
    let own = |at: usize, rev: u64, work: Work, touched: Ms| {
        let mut it = thing(at, rev, 0);
        (it.settled, it.line, it.mark, it.touched) = (false, format!("Step {rev}"), Mark::Working { work }, touched);
        it
    };
    let mut tell = |app: &mut App, rows: Vec<Thing>| {
        app.rev += 1;
        let rows = rows.into_iter().map(|it| Row::Thing(Thing { rev: app.rev, ..it })).collect();
        let (a, _, c, ()) = cost(|| { app.desk.hear(ROAD, Down::Rows { rev: app.rev, rows, anew: false }); app.act() });
        (a as f64 / 1024.0, c)
    };
    let says = |what: &str, all: Vec<(f64, f64)>| {
        let mid = |mut v: Vec<f64>| { v.sort_by(f64::total_cmp); (v[v.len() / 2], v[0], v[v.len() - 1]) };
        let (kb, us) = (mid(all.iter().map(|it| it.0).collect()), mid(all.iter().map(|it| it.1).collect()));
        println!("{n}|{}|{what}|{:.1}|{:.1}|{:.1}|{:.1}", args[2], kb.0, us.0, us.1, us.2);
    };
    tell(&mut app, vec![own(3, 0, Work::Think, T)]);
    let kinds = [Work::Run, Work::Think];
    let step = (0..41).map(|k| tell(&mut app, vec![own(3, k, kinds[k as usize % 2], T)])).skip(1).collect();
    says("one step", step);
    let mut turns = vec![];
    for r in 0..reps {
        let (mut kb, mut us) = (0.0, 0.0);
        let begun = T + r * 100_000;
        let mut row = |app: &mut App, it: Thing| { let (a, b) = tell(app, vec![it]); kb += a; us += b; };
        // think x3, 10 x (run, think x3), think, done
        for k in 0..44u64 {
            let work = if k >= 3 && k < 43 && (k - 3) % 4 == 0 { Work::Run } else { Work::Think };
            row(&mut app, own(3, k, work, begun));
        }
        let mut done = own(3, 45, Work::Think, begun + 40_000);
        done.mark = Mark::Fresh;
        row(&mut app, done);
        turns.push((kb, us));
    }
    says("a turn of 45 rows", turns);
    for inside in [false, true] {
        // Number 0 is in front, and 20 help it.
        let crew = |k: u64, new: bool| (10..30).map(|at| {
            let mut it = own(at, k, kinds[(k as usize + at) % 2], T + if new { k as i64 * 500 } else { 0 });
            (it.from, it.inside) = (Some(thing_id(0)), inside);
            it
        }).collect::<Vec<_>>();
        tell(&mut app, crew(0, false));
        let who = if inside { "20 helpers within a program" } else { "20 helpers with sessions" };
        let all = (1..32).map(|k| tell(&mut app, crew(k, false))).skip(1).collect();
        says(&format!("{who}, a step each"), all);
        let all = (32..63).map(|k| tell(&mut app, crew(k, true))).skip(1).collect();
        says(&format!("{who}, a step each with a new time"), all);
    }
}
trait Text { fn body_text(&self) -> usize; }
impl Text for Item {
    fn body_text(&self) -> usize {
        match &self.body {
            Body::Said(it) => it.text.len(),
            Body::Words { text, .. } | Body::Thought { text, .. } => text.len(),
            Body::Call(it) => it.out.len() + it.target.len() + it.result.len(),
            _ => 0,
        }
    }
}
