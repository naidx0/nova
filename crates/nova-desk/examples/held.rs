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
    if std::env::args().nth(1).as_deref() == Some("again") { return again(); }
    macro_rules! sizes { ($($t:ty),*) => { $(print!("{} {}  ", stringify!($t), size_of::<$t>());)* println!(); } }
    print!("sizes: ");
    sizes!(Row, Thing, Decision, Item, Body, Call, Said, Ended, Desk);
    // warm up what is made once
    let warm = App::new(20);
    drop(warm);

    let part = std::env::args().nth(1).unwrap_or_else(|| "abcde".into());
    if part.contains('n') { NEVER.store(true, Relaxed); }
    if part.contains('e') { parse(); }
    if part.contains('s') { steps(); }
    if part.contains('l') { letters(); }
    if !part.contains('a') { return; }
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

    if !part.contains('b') { return; }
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

/// The steps of agents as the engine tells them, in an account where nobody puts sessions away. Every second time with the
/// shortcut in `put`, and both desks have to show the same after it.
fn steps() {
    println!("\nS. Steps of agents: the list is made anew for them (as it is), or only when something in it can move (shortcut)");
    NEVER.store(true, Relaxed);
    for n in [200usize, 2_000, 20_000] {
        println!(" {n} sessions, none put away");
        let mut shows = vec![];
        for short in [false, true] {
            nova_desk::HACK.store(short, Relaxed);
            let mut app = App::new(n);
            app.go(0, 100);
            // Number 3 works by itself, number 4 helps number 0.
            let step = |at: usize, rev: u64, k: u64, what: u8| {
                let mut it = thing(at, rev, 0);
                it.line = format!("Does step {k}");
                it.mark = match what { 1 | 2 if k.is_multiple_of(2) => Mark::Working { work: Work::Read }, 3 if k.is_multiple_of(2) => Mark::Fresh, _ => Mark::Working { work: Work::Write } };
                if at == 4 { (it.from, it.inside) = (Some(thing_id(0)), true); }
                if what == 2 { it.touched = T + rev as i64; }
                it
            };
            for (what, name) in ["only its line", "another kind of work", "a helper's step", "a turn ends or begins"].iter().enumerate() {
                let at = if what == 2 { 4 } else { 3 };
                let mut m = Many(vec![]);
                for k in 0..42u64 {
                    app.rev += 1;
                    let row = step(at, app.rev, k, what as u8);
                    let (a, b, c, ()) = cost(|| {
                        app.desk.hear(ROAD, Down::Rows { rev: app.rev, rows: vec![Row::Thing(row)], anew: false });
                        app.act()
                    });
                    if k > 1 { m.0.push((a, b, c)); }
                }
                m.says(&format!("{}: {name}", if short { "shortcut" } else { "as it is" }));
                shows.push((short, what, app.desk.threads().to_vec(), app.desk.running().to_vec(), app.desk.needs().to_vec(), format!("{:?}", app.desk.left())));
            }
        }
        let (a, b) = shows.split_at(shows.len() / 2);
        assert!(a.iter().zip(b).all(|(a, b)| (a.1, &a.2, &a.3, &a.4, &a.5) == (b.1, &b.2, &b.3, &b.4, &b.5)), "the shortcut shows something else");
    }
    nova_desk::HACK.store(false, Relaxed);
    NEVER.store(false, Relaxed);
}

/// A finished letter with so many letters of words and of an answer, or the same card without them.
fn letter(at: usize, whole: usize, draft: usize, words: bool) -> Decision {
    let text = |n: usize| if words { WORDS.chars().cycle().take(n).collect::<String>() } else { String::new() };
    let made = T - at as i64 * 600_000;
    let mut it = Decision::new(DecisionId(id(50_000_000 + at as u128)), MAIL, format!("Your order {at} is on its way"), text(240), made);
    it.rev = 1;
    it.from = "A pretend shop".into();
    it.url = Some(format!("https://mail.example.com/letters/{at:016}"));
    it.same = format!("<{at:024}@mail.example.com>");
    it.choices = vec![Way::new("Done", Does::Back)];
    it.replies = true;
    (it.whole, it.draft) = (text(whole), text(draft));
    it.state = Decided::Chosen { choice: 0, at: made + 60_000 };
    it
}

/// Finished letters, with their words and without. Every reading makes a desk of its own.
fn letters() {
    println!("\nL. Finished letters: with their words (as it is), or the card alone");
    let middle = |mut all: Vec<f64>| {
        all.sort_by(f64::total_cmp);
        format!("{:.2} ({:.2} to {:.2})", all[all.len() / 2], all[0], all[all.len() - 1])
    };
    for (whole, draft) in [(2_000, 0), (WHOLE, 600)] {
        for n in [300usize, 3_000, 20_000] {
            println!(" {n} letters of {whole}, answer {draft}");
            for words in [true, false] {
                let [mut held, mut file, mut leaves, mut opens, mut came, mut again] = [const { Vec::<f64>::new() }; 6];
                for _ in 0..7 {
                    let mut app = App::new(0);
                    let from = live();
                    let rows = (0..n).map(|at| Row::Decision(letter(at, whole, draft, words))).collect();
                    app.desk.hear(ROAD, Down::Rows { rev: 2, rows, anew: false });
                    app.act();
                    held.push((live() - from) as f64 / 1048576.0);
                    let (_, _, us, all) = cost(|| app.desk.came_in().len());
                    assert_eq!(all, 0, "all are finished");
                    came.push(us / 1e3);
                    let (_, _, us, kept) = cost(|| app.desk.lists().collect::<Vec<_>>());
                    leaves.push(us / 1e3);
                    file.push(kept.iter().map(|it| it.1.len()).sum::<usize>() as f64 / 1048576.0);
                    drop(app);
                    let from = live() - kept.iter().map(|it| it.0.capacity() + it.1.capacity()).sum::<usize>();
                    let (_, _, us, desk) = cost(|| Desk::open(kept, T, [7; 16]));
                    opens.push(us / 1e3);
                    assert_eq!(desk.decisions().count(), n, "every card is read again");
                    again.push((live() - from) as f64 / 1048576.0);
                }
                let what = if words { "as it is " } else { "card only" };
                println!("  {what}: holds {} MB, read again {} MB, list {} MB", middle(held), middle(again), middle(file));
                println!("             writes {} ms, opens {} ms, came_in {} ms", middle(leaves), middle(opens), middle(came));
            }
        }
    }
}

/// `again <letters> <their words> <r: room by lines> <c: card only>`: what a window holds that begins from its kept list,
/// in a process of its own because of what the system counts.
fn again() {
    let args: Vec<String> = std::env::args().collect();
    let (n, whole): (usize, usize) = (args[2].parse().unwrap(), args[3].parse().unwrap());
    let how = args.get(4).map_or("", |it| it);
    nova_desk::ROOM.store(how.contains('r'), Relaxed);
    let resident = || {
        let all = std::fs::read_to_string("/proc/self/statm").unwrap();
        all.split(' ').nth(1).unwrap().parse::<f64>().unwrap() * 4.0 / 1024.0
    };
    let file = std::env::temp_dir().join(format!("held-{}", std::process::id()));
    if args.last().unwrap() != "read" {
        let mut app = App::new(200);
        let rows = (0..n).map(|at| Row::Decision(letter(at, whole, 0, !how.contains('c')))).collect();
        app.desk.hear(ROAD, Down::Rows { rev: 2, rows, anew: false });
        app.act();
        let (name, bytes) = app.desk.lists().next().unwrap();
        std::fs::write(&file, bytes).unwrap();
        // The desk is made in a new process, so nothing that was freed here stands ready there.
        let mut to = std::process::Command::new(std::env::current_exe().unwrap());
        to.args(["again", &args[2], &args[3], if how.is_empty() { "-" } else { how }, &name, file.to_str().unwrap(), "read"]);
        assert!(to.status().unwrap().success());
        return std::fs::remove_file(&file).unwrap();
    }
    let (name, bytes) = (args[5].clone(), std::fs::read(&args[6]).unwrap());
    let (size, was, held) = (bytes.capacity(), resident(), live() - bytes.capacity());
    let (_, _, us, desk) = cost(|| Desk::open([(name, bytes)], T, [7; 16]));
    // The file's own room was resident before, and is given back.
    let mb = |it: usize| it as f64 / 1048576.0;
    let (asked, resides) = (mb(live() - held), resident() - was + mb(size));
    let (_, _, scan, _) = cost(|| desk.came_in().len());
    println!("{asked:.1} {resides:.1} {:.1} {:.2}", us / 1e3, scan / 1e3);
}

/// What reading one row or item from its words costs, and what it would without the way for later versions, for which serde
/// keeps a copy of everything first.
fn parse() {
    #[derive(serde::Deserialize)]
    #[serde(rename_all = "snake_case")]
    enum OnlyRow { Thing(Box<Thing>) }
    #[derive(serde::Deserialize)]
    #[serde(rename_all = "snake_case")]
    enum OnlyBody { Call(Box<Call>), Words { text: String, done: bool } }
    #[derive(serde::Deserialize)]
    struct OnlyItem { body: OnlyBody }
    println!("\nE. Reading from words, bytes asked for, times and time");
    let row = serde_json::to_string(&Row::Thing(thing(7, 1, 0))).unwrap();
    let call = serde_json::to_string(&item(1, 8, 0)).unwrap();
    let words = serde_json::to_string(&item(1, 9, 0)).unwrap();
    macro_rules! read { ($what:expr, $t:ty, $from:expr) => {{
        let mut m = Many(vec![]);
        for _ in 0..200 { let (a, b, c, _) = cost(|| serde_json::from_str::<$t>($from).ok().unwrap()); m.0.push((a, b, c)); }
        m.says(&format!("{} ({} bytes)", $what, $from.len()));
    }}; }
    read!("a session, as it is", Row, &row);
    read!("a session, known kinds alone", OnlyRow, &row);
    read!("a command, as it is", Item, &call);
    read!("a command, known kinds alone", OnlyItem, &call);
    read!("an answer, as it is", Item, &words);
    read!("an answer, known kinds alone", OnlyItem, &words);
    if let OnlyBody::Words { text, done } = serde_json::from_str::<OnlyItem>(&words).ok().unwrap().body { assert!(done && !text.is_empty()); }
    if let OnlyBody::Call(it) = serde_json::from_str::<OnlyItem>(&call).ok().unwrap().body { assert!(!it.out.is_empty()); }
    let OnlyRow::Thing(it) = serde_json::from_str(&row).ok().unwrap(); assert!(it.rev == 1);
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
