//! What a desk holds and what each event asks of the allocator, exactly: `cargo run --release -p nova-desk --example held`.
#![allow(clippy::unwrap_used)]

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
        settled: at > 40 && !at.is_multiple_of(10),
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
    macro_rules! sizes { ($($t:ty),*) => { $(print!("{} {}  ", stringify!($t), size_of::<$t>());)* println!(); } }
    print!("sizes: ");
    sizes!(Row, Thing, Decision, Item, Body, Call, Said, Ended, Desk);
    // warm up what is made once
    let warm = App::new(20);
    drop(warm);

    println!("\nA. A desk with so many sessions, nothing open");
    for n in [0, 200, 2_000, 20_000] {
        let json: usize = (0..n).map(|at| serde_json::to_vec(&Row::Thing(thing(at, 1, 0))).unwrap().len()).sum();
        let from = live();
        PEAK.store(from, Relaxed);
        let mut app = App::new(n);
        let held = live() - from;
        println!(
            " {n} sessions: holds {:.0} KB (peak {:.0}), {} bytes a session, as words {}",
            kb(held), kb(PEAK.load(Relaxed) - from), held.checked_div(n).unwrap_or(0), json.checked_div(n).unwrap_or(0)
        );
        if n == 0 { continue; }
        app.go(0, 100);
        let mut line = Many(vec![]);
        let mut mark = Many(vec![]);
        let mut only_hear = Many(vec![]);
        for step in 0..40u64 {
            app.rev += 1;
            app.desk.time(T + step as i64 * 250);
            // what an agent does: its line changes
            let row = thing(3, app.rev, step);
            let (a, b, c, ()) = cost(|| {
                app.desk.hear(ROAD, Down::Rows { rev: app.rev, rows: vec![Row::Thing(row)], anew: false });
                app.act();
            });
            line.0.push((a, b, c));
            app.rev += 1;
            let mut row = thing(4, app.rev, step);
            if step % 2 == 0 { row.mark = Mark::Fresh }
            let mut heard = (0, 0, 0.0);
            let (a, b, c, ()) = cost(|| {
                let (a, b, c, ()) = cost(|| {
                    app.desk.hear(ROAD, Down::Rows { rev: app.rev, rows: vec![Row::Thing(row)], anew: false })
                });
                heard = (a, b, c);
                app.act();
            });
            only_hear.0.push(heard);
            mark.0.push((a, b, c));
        }
        line.says("the line of one that works changes");
        mark.says("one ends or begins (of that the row alone below)");
        only_hear.says("  the row");
        let mut m = Many(vec![]);
        for _ in 0..20 { let (a, b, c, _) = cost(|| app.desk.take()); m.0.push((a, b, c)); }
        m.says("take() with nothing new");
        let before = app.keeps;
        let mut m = Many(vec![]);
        for _ in 0..3 { app.desk.time(T); let (a, b, c, _) = cost(|| { app.desk.hear(ROAD, Down::Rows { rev: app.rev, rows: vec![Row::Thing(thing(3, app.rev + 1, 1))], anew: false }); app.desk.leave(); app.act(); }); app.rev += 1; m.0.push((a, b, c)); }
        m.says("the window closes: all is written down");
        println!("  written: {:.0} KB each time", kb((app.keeps - before) / 3));
        let end = live();
        drop(app);
        println!("  given back when it goes: {:.0} KB of {:.0}", kb(end - live()), kb(end - from));
    }

    println!("\nB. One talk, and a word that streams into it");
    for n in [100u64, 1_000, 10_000, 100_000] {
        let mut app = App::new(200);
        let from = live();
        app.go(1, n);
        let opened = live() - from;
        app.all_of(1);
        let held = live() - from;
        let json: usize = page(1, 1, n, n).iter().map(|i| serde_json::to_vec(i).unwrap().len()).sum();
        let text: usize = page(1, 1, n, n).iter().map(|i| i.body_text()).sum();
        println!(
            " {n} items: opened at its end {:.0} KB; all of it {:.0} KB, {} bytes an item; as words {}, only text {}; {} rows",
            kb(opened), kb(held), held / n as usize, json / n as usize, text / n as usize, app.desk.rows(thing_id(1))
        );
        let words = item(1, n, n).id;
        let mut at = 0u64;
        for long in [1_000usize, 20_000, 200_000] {
            // It is that long already.
            if long > at as usize + 1 {
                let text = "word word ".repeat((long - at as usize) / 10);
                let add = text.len() as u64;
                app.desk.hear(ROAD, Down::Grow { thing: thing_id(1), item: words, at, text });
                app.act();
                black_box(app.desk.row(thing_id(1), app.desk.rows(thing_id(1)) - 1));
                at += add;
            }
            let (mut m, mut d) = (Many(vec![]), Many(vec![]));
            for _ in 0..50 {
                let down = Down::Grow { thing: thing_id(1), item: words, at, text: " word".into() };
                at += 5;
                let (a, b, c, ()) = cost(|| { app.desk.hear(ROAD, down); app.act() });
                m.0.push((a, b, c));
                let (a, b, c, _) = cost(|| black_box(app.desk.row(thing_id(1), app.desk.rows(thing_id(1)) - 1)));
                d.0.push((a, b, c));
            }
            m.says(&format!("a word into an answer of {long} letters"));
            d.says("  its row to draw");
        }
        // A step of a tool, replaced as it goes.
        let mut m = Many(vec![]);
        for k in 0..20u64 {
            app.rev += 1;
            let mut it = item(1, n + 1, 0);
            it.rev = app.rev;
            it.run = item(1, n, n).run;
            it.body = Body::Call(Call { tool: Tool::Run, target: "npm test".into(), out: "x".repeat(4_000), said: Some(T + k as i64), ..Call::default() });
            let (a, b, c, ()) = cost(|| {
                app.desk.hear(ROAD, Down::Items { thing: thing_id(1), rev: app.rev, items: vec![it], older: None, anew: false });
                app.act()
            });
            m.0.push((a, b, c));
        }
        m.says("a command of 4 KB prints more");
        // Nobody looks at it any more.
        app.go(2, 100);
        let left = live() - from;
        app.desk.time(T + 61_000);
        app.act();
        let after = live() - from;
        app.desk.time(T + 3_600_000);
        app.act();
        println!("  left: {:.0} KB, after a minute {:.0} KB, after an hour {:.0} KB", kb(left), kb(after), kb(live() - from));
    }

    println!("\nC. Many talks opened one after the other and left, 1,000 items each, all of it read");
    for (tabs, count) in [(false, 60), (true, 60)] {
        let mut app = App::new(2_000);
        let from = live();
        let mut lines = vec![];
        for k in 0..count {
            app.desk.time(T + k as i64 * 90_000);
            app.go(k, 1_000);
            app.all_of(k);
            app.act();
            if !tabs && let Some(id) = app.desk.tab().map(|it| it.id) { app.desk.close_tab(id); app.act(); }
            if [1, 5, 10, 20, 40, 60].contains(&(k + 1)) { lines.push(format!("{}: {:.0} KB", k + 1, kb(live() - from))); }
        }
        app.desk.time(T + 100 * 3_600_000);
        app.act();
        println!(" own tabs {tabs} ({} tabs): {}; days later {:.0} KB", app.desk.tabs().len(), lines.join(", "), kb(live() - from));
    }

    println!("\nD. Days of work: 50 sessions, 20 rounds in which each works (40 rows and items each)");
    let mut app = App::new(2_000);
    app.go(1, 200);
    let from = live();
    for round in 0..20u64 {
        for at in 0..50 {
            for step in 0..40 {
                app.rev += 1;
                app.desk.time(T + app.rev as i64 * 200);
                let mut row = thing(at, app.rev, step);
                row.settled = false;
                row.mark = if step == 39 { Mark::Fresh } else { Mark::Working { work: Work::Read } };
                app.desk.hear(ROAD, Down::Rows { rev: app.rev, rows: vec![Row::Thing(row)], anew: false });
                app.act();
            }
        }
        if [0, 4, 9, 19].contains(&round) { println!("  after round {}: {:+.0} KB, live", round + 1, kb(live()) - kb(from)); }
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
