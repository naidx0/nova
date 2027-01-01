//! What it takes to read what a command printed. This file has the program to itself, so it can count how often memory is asked for.
#![allow(clippy::unwrap_used)]

use nova_agents::{proven, ran};
use nova_model::Proven;
use std::{
    alloc::{GlobalAlloc, Layout, System},
    sync::atomic::{AtomicUsize, Ordering::Relaxed},
};

struct Counts;
static ASKED: AtomicUsize = AtomicUsize::new(0);

// SAFETY: all is done by the one of the system.
unsafe impl GlobalAlloc for Counts {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ASKED.fetch_add(1, Relaxed);
        // SAFETY: as it was asked for.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, at: *mut u8, layout: Layout) {
        // SAFETY: as it was asked for.
        unsafe { System.dealloc(at, layout) }
    }
}

#[global_allocator]
static COUNTS: Counts = Counts;

/// Agents run one command after the other, and what each printed is looked through for a count of tests. Each of its lines was taken
/// apart for that, three times over: 42 of 100 parts of what the engine worked in many quick steps, and three times what all of
/// it took before.
#[test]
fn what_a_command_printed_is_read_without_taking_each_line_apart() {
    let asks = |text: &str| {
        let before = ASKED.load(Relaxed);
        let came = (ran("npm run it", text, Some(0)), proven(text, true));
        (ASKED.load(Relaxed) - before, came)
    };
    let of = |line: &str, end: &str| (0..1_000).map(|n| line.replace('#', &n.to_string())).collect::<String>() + end;
    let code = of("    let next = self.parts.get(#).copied().ok_or(Error::Passed)?; // exit, or an error\n", "");
    let tests =
        of("test parts::index::part_# ... ok\n", "\ntest result: ok. 1000 passed; 0 failed; finished in 1.20s\n");
    for (name, text, says, is) in [
        ("code", &code, "1000 lines", Proven::Exit),
        // Windows ends a line with two letters, and then there is one copy of all of it.
        ("code on Windows", &code.replace('\n', "\r\n"), "1000 lines", Proven::Exit),
        ("tests", &tests, "1000 passed", Proven::Count),
        ("tests in colours", &tests.replace("ok", "\u{1b}[32mok\u{1b}[0m"), "1000 passed", Proven::Count),
    ] {
        let (asked, came) = asks(text);
        assert_eq!(came, (says.to_owned(), is), "{name}");
        assert!(asked < 60, "{name}: memory was asked for {asked} times");
    }
}
