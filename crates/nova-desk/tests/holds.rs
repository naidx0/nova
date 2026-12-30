//! What the window knows and how much memory that is, in bytes that are alive. Counted and not timed, on every system the same.
//! A program of its own, for it counts everything that is asked for in it.
#![allow(clippy::unwrap_used)]

mod world;

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use nova_desk::*;
use nova_model::*;
use world::*;

struct Counts;

thread_local!(static ALIVE: Cell<isize> = const { Cell::new(0) });

// SAFETY: the system's own, and beside it a number.
unsafe impl GlobalAlloc for Counts {
    unsafe fn alloc(&self, it: Layout) -> *mut u8 {
        let _ = ALIVE.try_with(|all| all.set(all.get() + it.size() as isize));
        unsafe { System.alloc(it) }
    }
    unsafe fn dealloc(&self, at: *mut u8, it: Layout) {
        let _ = ALIVE.try_with(|all| all.set(all.get() - it.size() as isize));
        unsafe { System.dealloc(at, it) }
    }
}

#[global_allocator]
static HEAP: Counts = Counts;

/// How much more is alive after it.
fn more<T>(does: impl FnOnce() -> T) -> (isize, T) {
    let was = ALIVE.get();
    let it = does();
    (ALIVE.get() - was, it)
}

/// A turn as agents have them: words, a file that was read, a change to one, and its end.
fn turn(pc: &mut Engine, thing: ThingId, n: usize) {
    let words = format!("Turn {n}: the till was read once, and 20 of 24 were paid back. ").repeat(6);
    pc.add(
        thing,
        Body::Said(Said {
            by: Who::Me,
            text: format!("Do {n}"),
            files: vec![],
            pick: None,
            sent: Sent::Taken,
            answers: vec![],
            left_out: false,
            chosen: vec![],
        }),
    );
    pc.add(thing, Body::Words { text: words, done: true });
    pc.add(thing, Body::Ended(Ended { why: Why::Done, took: 1000, ..Ended::default() }));
}

#[test]
fn trial() {
    let run = |name: &str, many: usize, steps: &dyn Fn(&mut App, &mut Vec<Engine>, &[ThingId])| {
        let mut pc = vec![Engine::new("PC", 7)];
        (pc[0].calm, pc[0].part) = (true, 1000);
        let space = pc[0].space("Work");
        let all: Vec<_> = (0..many).map(|n| pc[0].thread(space, &format!("Session about the till {n}"))).collect();
        for (n, id) in all.iter().enumerate() {
            pc[0].change(*id, |t| t.settled = n >= 100);
        }
        for id in all.iter().take(300) {
            (0..100).for_each(|n| turn(&mut pc[0], *id, n));
        }
        let mut app = App::here(1, 7);
        app.look = false;
        app.settle(&mut pc, &mut Rng(1));
        steps(&mut app, &mut pc, &all);
        let (tabs, rows) = (app.desk.tabs().len(), app.desk.front().thing().map_or(0, |it| app.desk.rows(it)));
        let desk = std::mem::replace(&mut app.desk, Desk::open([], 0, [0; 16]));
        let (gone, ()) = more(|| drop(desk));
        println!("{name:60} {:8} KB, {tabs} tabs, {rows} rows", -gone / 1024);
    };
    let visit = |app: &mut App, pc: &mut Vec<Engine>, id| {
        app.desk.go(View::Thing(id));
        app.settle(pc, &mut Rng(1));
    };
    let waits = |app: &mut App, pc: &mut Vec<Engine>| {
        app.now += 120_000;
        pc[0].now += 120_000;
        app.settle(pc, &mut Rng(1));
    };
    run("nothing", 0, &|_, _, _| ());
    run("2000 sessions listed", 2000, &|_, _, _| ());
    run("one opened", 2000, &|app, pc, all| visit(app, pc, all[0]));
    run("40 opened", 2000, &|app, pc, all| (0..40).for_each(|n| visit(app, pc, all[n])));
    run("40 opened, two minutes later", 2000, &|app, pc, all| {
        (0..40).for_each(|n| visit(app, pc, all[n]));
        waits(app, pc)
    });
    for rounds in [1, 2, 4] {
        run(&format!("300 opened {rounds} times"), 2000, &|app, pc, all| {
            for _ in 0..rounds {
                (0..300).for_each(|n| visit(app, pc, all[n]))
            }
            waits(app, pc)
        });
    }
    let grows = |app: &mut App, pc: &mut Vec<Engine>, all: &[ThingId], many: usize| {
        visit(app, pc, all[0]);
        for n in 0..many {
            turn(&mut pc[0], all[0], n);
            if n % 50 == 0 {
                app.settle(pc, &mut Rng(1));
            }
        }
        app.settle(pc, &mut Rng(1));
    };
    run("6000 items came to the one in front", 2000, &|app, pc, all| grows(app, pc, all, 2000));
    run("30000 items came to the one in front", 2000, &|app, pc, all| grows(app, pc, all, 10000));
    run("6000 came, and left for two minutes", 2000, &|app, pc, all| {
        grows(app, pc, all, 2000);
        visit(app, pc, all[1]);
        waits(app, pc)
    });
}
