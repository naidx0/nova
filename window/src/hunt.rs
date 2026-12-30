//! What a picture costs by the size of what is there. `HUNT=<which>`, `HUNT_SIZES=100,2000`.
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::{Cell, RefCell};
use std::time::Instant;

use nova_model::{
    Body, Down, Item, ItemId, Kind, Mark, Said, Sent, Row, Thing, ThingId, Who, Workspace, WorkspaceId,
};
use stencil_ui::{InputEvent, Modifiers, Pointer, ScrollPhase};

use crate::tests::Screen;

struct Counts;
thread_local! {
    static MADE: Cell<(u64, u64)> = const { Cell::new((0, 0)) };
    static PARTS: RefCell<[f64; 12]> = const { RefCell::new([0.0; 12]) };
}
fn tally(n: usize) {
    _ = MADE.try_with(|it| it.set((it.get().0 + 1, it.get().1 + n as u64)));
}
// SAFETY: hands all on to the system.
unsafe impl GlobalAlloc for Counts {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        tally(l.size());
        unsafe { System.alloc(l) }
    }
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
        tally(l.size());
        unsafe { System.alloc_zeroed(l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        tally(n);
        unsafe { System.realloc(p, l, n) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        unsafe { System.dealloc(p, l) }
    }
}
#[global_allocator]
static ALL: Counts = Counts;

pub fn adds(n: usize, from: Instant) {
    PARTS.with_borrow_mut(|it| it[n] += from.elapsed().as_secs_f64() * 1e3);
}

#[derive(Clone, Default, Debug)]
struct Took {
    all: f64,
    input: f64,
    style: f64,
    layout: f64,
    scene: f64,
    restyled: u64,
    laid: u64,
    allocs: u64,
    bytes: u64,
    parts: [f64; 12],
}

fn ms(from: Instant) -> f64 {
    from.elapsed().as_secs_f64() * 1e3
}

/// One picture after `does`, as a window makes it, and all that it cost this thread but the card.
fn step(s: &mut Screen, does: impl FnOnce(&mut Screen)) -> Took {
    s.window.ui.take_flush_times();
    PARTS.set([0.0; 12]);
    MADE.set((0, 0));
    let from = Instant::now();
    does(s);
    let input = ms(from);
    s.hunt_frame(1000.0 / 120.0);
    let worked = ms(from);
    let scene = Instant::now();
    if s.window.ui.needs_paint() {
        s.hunt_scene();
    }
    let scene = ms(scene);
    let (allocs, bytes) = MADE.get();
    let f = s.window.ui.take_flush_times();
    Took {
        all: worked + scene,
        input,
        scene,
        style: f.style_ms,
        layout: f.layout_ms,
        restyled: f.restyled,
        laid: f.laid_out,
        allocs,
        bytes,
        parts: PARTS.take(),
    }
}

const NAMES: [&str; 12] =
    ["top", "left", "control", "panes", "foot", "float", "calls", "moving", "devices", "area9", "turn", "fit"];

fn says(what: &str, mut all: Vec<Took>) {
    let mid = |f: &dyn Fn(&Took) -> f64| {
        let mut it: Vec<_> = all.iter().map(f).collect();
        it.sort_by(f64::total_cmp);
        [it[it.len() / 2], it[0], it[it.len() * 9 / 10]]
    };
    let [a, lo, hi] = mid(&|t| t.all);
    let one = |f: &dyn Fn(&Took) -> f64| mid(f)[0];
    let parts: Vec<_> = (0..12)
        .map(|n| (NAMES[n], one(&|t| t.parts[n])))
        .filter(|it| it.1 > 0.02)
        .map(|it| format!("{} {:.2}", it.0, it.1))
        .collect();
    println!(
        "{what:46} all {a:8.2} ms ({lo:.2}..{hi:.2}) in {:.2} style {:.2} layout {:.2} scene {:.2} | restyled {} laid {} | allocs {} {:.0} KB | {}",
        one(&|t| t.input),
        one(&|t| t.style),
        one(&|t| t.layout),
        one(&|t| t.scene),
        one(&|t| t.restyled as f64),
        one(&|t| t.laid as f64),
        one(&|t| t.allocs as f64),
        one(&|t| t.bytes as f64) / 1024.0,
        parts.join(", ")
    );
    all.clear();
}

fn sizes(or: &str) -> Vec<usize> {
    let all = std::env::var("HUNT_SIZES").unwrap_or(or.into());
    all.split(',').map(|it| it.parse().unwrap()).collect()
}

fn hears(s: &mut Screen, thing: ThingId, bodies: impl IntoIterator<Item = Body>) -> Vec<ItemId> {
    let items: Vec<_> = bodies
        .into_iter()
        .zip(1..)
        .map(|(body, n)| Item { id: ItemId::new(), thing, n, rev: 50, at: n as i64, run: None, stands: None, body })
        .collect();
    let ids = items.iter().map(|it| it.id).collect();
    let down = Down::Items { thing, rev: 50, items, older: Some(false), anew: true };
    s.window.nova.act(|d| d.hear(nova_desk::HERE, down));
    ids
}

fn mine(text: String) -> Body {
    Body::Said(Said {
        by: Who::Me,
        text,
        files: vec![],
        pick: None,
        sent: Sent::Taken,
        answers: vec![],
        left_out: false,
    })
}

fn begun() -> Screen {
    let mut s = Screen::new();
    s.say("say Good");
    s.until("it rests", |s| s.says(".answer").contains("Good") && s.window.nova.desk.running().is_empty());
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    s.over_nothing();
    s.run(1500.0);
    step(&mut s, |_| ());
    s
}

fn wheel(s: &mut Screen, what: &str, dy: f32) {
    let node = s.all(what)[0];
    let (x, y) = s.middle(node);
    let (phase, pointer) = (ScrollPhase::default(), Pointer::default());
    _ = pointer;
    s.does(InputEvent::Wheel {
        x,
        y,
        dx: 0.0,
        dy,
        precise: true,
        phase,
        momentum: phase,
        mods: Modifiers::default(),
    });
}

fn grows(s: &mut Screen, thing: ThingId, item: ItemId, at: &mut u64, word: &str) {
    let down = Down::Grow { thing, item, at: *at, text: word.into() };
    *at += word.len() as u64;
    s.window.nova.act(|d| d.hear(nova_desk::HERE, down));
}

const WORDS: [&str; 8] = ["The ", "till ", "was ", "read ", "once, ", "and ", "paid ", "back. "];

/// A talk of so many items: a word more, a key, the wheel, nothing.
#[test]
#[ignore = "a measurement"]
fn hunt_talk() {
    for many in sizes("100,2000,10000") {
        let mut s = begun();
        let thing = s.window.nova.here().unwrap();
        let text = |n: usize| {
            format!("Part {n} takes a piece as soon as it is there.\n\n- **One** more `line` of it\n- The second\n\nTwo things had to change for that.")
        };
        let last = "And now it goes on. ".to_owned();
        let bodies = (0..many)
            .map(|n| {
                if n % 2 == 0 { mine(format!("And number {n}?")) } else { Body::Words { text: text(n), done: true } }
            })
            .chain([Body::Words { text: last.clone(), done: false }]);
        let bodies: Vec<_> = bodies.collect();
        let opens = step(&mut s, |s| _ = hears(s, thing, bodies));
        says(&format!("talk {many}: all of it comes"), vec![opens]);
        s.run(1500.0);
        let item = s.window.nova.desk.row(thing, s.window.nova.desk.rows(thing) - 1).unwrap().id.item;
        let mut at = last.len() as u64;
        let all = (0..60).map(|n| step(&mut s, |s| grows(s, thing, item, &mut at, WORDS[n % 8]))).collect();
        says(&format!("talk {many}: a word more"), all);
        s.run(1000.0);
        let all = (0..40).map(|_| step(&mut s, |s| { s.window.ui.wake_at(s.window.ui.now); })).collect();
        says(&format!("talk {many}: a picture for nothing"), all);
        let all = (0..40).map(|_| step(&mut s, |s| s.types("a"))).collect();
        says(&format!("talk {many}: a key in the box"), all);
        let all = (0..60).map(|_| step(&mut s, |s| wheel(s, ".talk-scroll", -120.0))).collect();
        says(&format!("talk {many}: the wheel up"), all);
        let all = (0..60).map(|n| step(&mut s, |s| wheel(s, ".talk-scroll", if n % 2 == 0 { -3000.0 } else { 3500.0 }))).collect();
        says(&format!("talk {many}: long pushes"), all);
        let all = (0..20)
            .map(|n| {
                step(&mut s, |s| {
                    let item = Item {
                        id: ItemId::new(), thing, n: many as u64 + 10 + n, rev: 60 + n, at: many as i64 + n as i64,
                        run: None, stands: None, body: mine(format!("One more {n}")),
                    };
                    let down = Down::Items { thing, rev: 60 + n, items: vec![item], older: None, anew: false };
                    s.window.nova.act(|d| d.hear(nova_desk::HERE, down));
                })
            })
            .collect();
        says(&format!("talk {many}: a row more"), all);
        s.run(500.0);
        let all = (0..10)
            .map(|n| {
                let wide = 1440.0 - n as f32 * 8.0;
                step(&mut s, |s| s.window.ui.set_viewport(wide, 900.0, 2.0))
            })
            .collect();
        says(&format!("talk {many}: the window gets narrower"), all);
        s.press("#new-tab");
        s.run(600.0);
        let mut all = vec![];
        for _ in 0..10 {
            all.push(step(&mut s, |s| s.press_quick(".tab:not(.on)")));
            s.run(400.0);
            s.press(".tab:not(.on)");
            s.run(400.0);
        }
        says(&format!("talk {many}: its tab is pressed"), all);
    }
}

/// One answer that is so long, in KB, and grows.
#[test]
#[ignore = "a measurement"]
fn hunt_answer() {
    type Makes = fn(usize) -> String;
    let kinds: [(&str, Makes, &str); 7] = [
        ("paragraphs", |n| format!("{n}. The till was read once, and 20 of 24 were paid back, as it was said before.\n\n"), ""),
        ("one paragraph", |_| "The till was read once, and 20 of 24 were paid back, as it was said before. ".into(), ""),
        ("lines", |_| "The till was read once, and 20 of 24 were paid back, as it was said before.\n".into(), ""),
        ("one list", |n| format!("- **Part {n}** of the `till` was read once, and 20 of 24 were paid back\n"), "- "),
        ("one table", |n| format!("| {n} | The till | was read `once` | 20 of 24 |\n"), "| "),
        ("one code", |n| format!("    let price{n} = total({n}, \"till\"); // read once and paid back again\n"), "    "),
        ("steps with code", |n| format!("{n}. Do this:\n   ```sh\n   cargo run {n}\n   ```\n"), ""),
    ];
    let only = std::env::var("HUNT_KIND").ok();
    for (name, makes, begins) in kinds {
        if only.as_ref().is_some_and(|it| it != name) {
            continue;
        }
        for kb in sizes("2,20,100") {
            let mut s = begun();
            let thing = s.window.nova.here().unwrap();
            let mut text = match name {
                "one table" => "| No | What | How | Much |\n|---|---|---|---|\n".to_owned(),
                "one code" => "```rust\n".to_owned(),
                _ => String::new(),
            };
            let mut n = 1;
            while text.len() < kb * 1024 {
                text += &makes(n);
                n += 1;
            }
            text += begins;
            let mut at = text.len() as u64;
            let all = step(&mut s, |s| _ = hears(s, thing, [Body::Words { text, done: false }]));
            says(&format!("{name} {kb} KB: it is there"), vec![all]);
            s.run(1500.0);
            let item = s.window.nova.desk.row(thing, s.window.nova.desk.rows(thing) - 1).unwrap().id.item;
            let mut all = vec![];
            let mut other = vec![];
            for n in 0..64 {
                let word = if name.contains("code") || name == "one table" || name == "one list" || name == "lines" {
                    if n % 8 == 7 { format!("\n{begins}") } else { WORDS[n % 8].to_owned() }
                } else { WORDS[n % 8].to_owned() };
                all.push(step(&mut s, |s| grows(s, thing, item, &mut at, &word)));
                // 24 ms from one to the next, as an agent writes.
                other.push(step(&mut s, |_| ()));
                other.push(step(&mut s, |_| ()));
            }
            says(&format!("{name} {kb} KB: a word more"), all);
            says(&format!("{name} {kb} KB: the pictures between"), other);
            let down = Down::Items { thing, rev: 70, older: None, anew: false, items: vec![] };
            _ = down;
            let all = (0..40).map(|_| step(&mut s, |s| wheel(s, ".talk-scroll", -120.0))).collect();
            says(&format!("{name} {kb} KB: the wheel up"), all);
            let all = (0..20).map(|_| step(&mut s, |s| s.types("a"))).collect();
            says(&format!("{name} {kb} KB: a key in the box"), all);
            // It is over: all of it stands, and its tab is pressed.
            let whole = match s.window.nova.desk.row(thing, s.window.nova.desk.rows(thing) - 1).unwrap().is {
                nova_desk::Is::Words { text, .. } => text.to_owned(),
                _ => panic!("no words"),
            };
            let ends = step(&mut s, |s| _ = hears(s, thing, [Body::Words { text: whole, done: true }]));
            says(&format!("{name} {kb} KB: it is over"), vec![ends]);
            s.run(1000.0);
            let all = (0..30).map(|_| step(&mut s, |s| s.window.ui.wake_at(s.window.ui.now))).collect();
            says(&format!("{name} {kb} KB: over, a picture for nothing"), all);
            s.press("#new-tab");
            s.run(600.0);
            let (mut all, mut next) = (vec![], vec![]);
            for _ in 0..7 {
                all.push(step(&mut s, |s| s.press_quick(".tab:not(.on)")));
                (0..6).for_each(|_| next.push(step(&mut s, |_| ())));
                s.run(300.0);
                s.press(".tab:not(.on)");
                s.run(300.0);
            }
            says(&format!("{name} {kb} KB: over, its tab is pressed"), all);
            says(&format!("{name} {kb} KB: over, the six pictures after"), next);
        }
    }
}

/// So many sessions in the list.
#[test]
#[ignore = "a measurement"]
fn hunt_list() {
    for many in sizes("100,2000,20000") {
        let mut s = begun();
        let now = s.window.nova.desk.now();
        let spaces: Vec<_> = (0..(many / 20).clamp(1, 200))
            .map(|n| {
                let mut it = Workspace::new(WorkspaceId::new(), format!("Shop {n}"), Some(format!("/work/{n}")), now);
                it.rev = 1;
                it
            })
            .collect();
        let things: Vec<_> = (0..many)
            .map(|n| {
                let mut it = Thing::new(
                    ThingId::new(), spaces[n % spaces.len()].id, Kind::Thread { pick: None },
                    format!("Look at the till number {n}"), now - n as i64 * 60_000,
                );
                it.rev = 1;
                it.line = format!("The till {n} is done, and the tests pass");
                it.mark = Mark::Seen;
                it.settled = std::env::var_os("HUNT_SETTLED").is_some() && n > 50;
                it
            })
            .collect();
        let rows: Vec<_> = spaces.iter().cloned().map(Row::Workspace).chain(things.iter().cloned().map(Row::Thing)).collect();
        let all = step(&mut s, |s| s.window.nova.act(|d| d.hear(nova_desk::HERE, Down::Rows { rev: 100, rows, anew: false })));
        says(&format!("list {many}: all of it comes"), vec![all]);
        s.run(1500.0);
        println!("  lines {}, drawn {}", s.window.nova.desk.left().len(), s.all(".left .line").len());
        let mut rev = 200;
        for (what, which) in [("one in sight", 1), ("one far away", many - 1)] {
            let all = (0..30)
                .map(|n| {
                    rev += 1;
                    let mut it = things[which].clone();
                    (it.rev, it.line) = (rev, format!("Step {n}"));
                    step(&mut s, |s| {
                        let down = Down::Rows { rev, rows: vec![Row::Thing(it)], anew: false };
                        s.window.nova.act(|d| d.hear(nova_desk::HERE, down));
                    })
                })
                .collect();
            says(&format!("list {many}: {what} says something"), all);
            let all = (0..30)
                .map(|n| {
                    rev += 1;
                    let mut it = things[which].clone();
                    (it.rev, it.touched, it.mark) = (rev, now + n, if n % 2 == 0 { Mark::Fresh } else { Mark::Seen });
                    step(&mut s, |s| {
                        let down = Down::Rows { rev, rows: vec![Row::Thing(it)], anew: false };
                        s.window.nova.act(|d| d.hear(nova_desk::HERE, down));
                    })
                })
                .collect();
            says(&format!("list {many}: {what} is done"), all);
        }
        s.run(1000.0);
        let all = (0..30).map(|_| step(&mut s, |s| s.window.ui.wake_at(s.window.ui.now))).collect();
        says(&format!("list {many}: a picture for nothing"), all);
        let all = (0..30).map(|_| step(&mut s, |s| s.types("a"))).collect();
        says(&format!("list {many}: a key in the box"), all);
        let all = (0..60).map(|_| step(&mut s, |s| wheel(s, ".left .list", -120.0))).collect();
        says(&format!("list {many}: the wheel over the list"), all);
        let all = (0..30)
            .map(|n| {
                step(&mut s, |s| {
                    s.does(InputEvent::PointerMove {
                        x: 100.0, y: 200.0 + (n % 10) as f32 * 40.0,
                        pointer: Pointer::default(), mods: Modifiers::default(),
                    })
                })
            })
            .collect();
        says(&format!("list {many}: the pointer goes over it"), all);
        s.over_nothing();
        s.run(500.0);
        let mut all = vec![];
        for n in 0..10 {
            let it = things[n % things.len()].id;
            all.push(step(&mut s, |s| s.window.nova.act(|d| d.go(nova_desk::View::Thing(it)))));
            s.run(300.0);
        }
        says(&format!("list {many}: another session in front"), all);
        let mut all = vec![];
        for _ in 0..10 {
            all.push(step(&mut s, |s| s.press_quick("#new-tab")));
            s.run(300.0);
        }
        says(&format!("list {many}: a new tab"), all);
        let open = step(&mut s, |s| s.window.nova.act(|d| d.run(nova_desk::Command::Find)));
        says(&format!("list {many}: Find opens"), vec![open]);
        s.run(800.0);
        let all = (0..12)
            .map(|n| {
                let it = step(&mut s, |s| s.key(stencil_ui::Key::Down, Modifiers::default()));
                _ = n;
                it
            })
            .collect();
        says(&format!("list {many}: Find, an arrow, nothing typed"), all);
        let mut all = vec![];
        for letter in ["t", "i", "l", "l", " ", "n", "u", "m"] {
            all.push(step(&mut s, |s| s.types(letter)));
            s.run(200.0);
        }
        println!("  found {}", s.window.nova.desk.hits().count());
        says(&format!("list {many}: Find, a letter"), all);
        let all = (0..12).map(|_| step(&mut s, |s| s.key(stencil_ui::Key::Down, Modifiers::default()))).collect();
        says(&format!("list {many}: Find, an arrow"), all);
    }
}

/// A file that is so long, beside the talk.
#[test]
#[ignore = "a measurement"]
fn hunt_file() {
    type Makes = fn(usize) -> String;
    let kinds: [(&str, Makes); 4] = [
        ("report.md", |n| {
            if n % 8 == 0 {
                format!("## Part {n}\n\n")
            } else {
                format!("{n}. The **till** was read `once`, and 20 of 24 were paid back, as it was said before.\n\n")
            }
        }),
        ("till.rs", |n| format!("    let price{n} = total({n}, \"till\"); // read once and paid back again\n")),
        ("till.csv", |n| format!("{n},The till,was read once,20 of 24\n")),
        ("till.json", |n| format!("  {{\"n\": {n}, \"till\": \"was read once\", \"of\": 24}},\n")),
    ];
    let only = std::env::var("HUNT_KIND").ok();
    for (name, makes) in kinds {
        if only.as_ref().is_some_and(|it| it != name) {
            continue;
        }
        for kb in sizes("10,100,1000") {
            let mut s = Screen::new();
            let work = s.folder().join("shop");
            std::fs::create_dir_all(&work).unwrap();
            let work = nova_model::files::real(work).unwrap();
            let (mut text, mut n) = (String::new(), 0);
            while text.len() < kb * 1024 {
                text += &makes(n);
                n += 1;
            }
            std::fs::write(work.join(name), &text).unwrap();
            let folder = work.to_string_lossy().into_owned();
            let thing = s.window.nova.here().unwrap();
            s.window.nova.act(|d| {
                let project = d.make_project(0, "Shop", Some(folder));
                d.choose_project(thing, project);
            });
            s.run(48.0);
            s.window.ui.set_viewport(1440.0, 900.0, 2.0);
            s.say(&format!("say I made [{name}]({name})."));
            s.until("its answer", |s| !s.all(".answer a").is_empty() && s.window.nova.desk.running().is_empty());
            s.run(1500.0);
            s.press_quick(".row-answer a");
            // All pictures until nothing more comes, in real time.
            let (from, mut all, mut still) = (Instant::now(), vec![], 0);
            while still < 60 && ms(from) < 30_000.0 {
                let it = step(&mut s, |_| ());
                still = if it.laid == 0 && !s.all(".file-words, .file-scroll, .file-text").is_empty() { still + 1 } else { 0 };
                all.push(it);
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            let sum = all.iter().map(|t| t.all).sum::<f64>();
            let long = all.iter().map(|t| t.all).fold(0.0, f64::max);
            println!("{name} {kb} KB: until it stands {} pictures, {sum:.0} ms of work, the longest {long:.1} ms, {} boxes laid out", all.len(), all.iter().map(|t| t.laid).sum::<u64>());
            all.sort_by(|a, b| b.all.total_cmp(&a.all));
            says(&format!("{name} {kb} KB: its ten longest"), all.into_iter().take(10).collect());
            let all = (0..30).map(|_| step(&mut s, |s| s.window.ui.wake_at(s.window.ui.now))).collect();
            says(&format!("{name} {kb} KB: a picture for nothing"), all);
            let Some(&body) = s.all(".file-words .file-scroll, .file-scroll, .file .scrolls").first() else {
                println!("  no body: {:?}", s.text());
                continue;
            };
            let (x, y) = s.middle(body);
            let all = (0..60)
                .map(|_| {
                    step(&mut s, |s| {
                        let phase = ScrollPhase::default();
                        s.does(InputEvent::Wheel {
                            x, y, dx: 0.0, dy: 120.0, precise: true, phase, momentum: phase, mods: Modifiers::default(),
                        })
                    })
                })
                .collect();
            says(&format!("{name} {kb} KB: the wheel"), all);
            let all = (0..20).map(|_| step(&mut s, |s| s.key(stencil_ui::Key::Char('a'), Modifiers::default()))).collect();
            says(&format!("{name} {kb} KB: a key"), all);
        }
    }
}
