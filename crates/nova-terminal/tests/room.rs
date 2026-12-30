//! How much memory a terminal takes. This file has the program to itself, so it can count every byte.
#![allow(clippy::unwrap_used)]

use nova_model::{RunId, terminal::Size};
use nova_terminal::Screen;
use std::{
    alloc::{GlobalAlloc, Layout, System},
    sync::atomic::{AtomicUsize, Ordering::Relaxed},
};

struct Counts;
static BYTES: AtomicUsize = AtomicUsize::new(0);

// SAFETY: all is done by the one of the system.
unsafe impl GlobalAlloc for Counts {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        BYTES.fetch_add(layout.size(), Relaxed);
        // SAFETY: as it was asked for.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, at: *mut u8, layout: Layout) {
        BYTES.fetch_sub(layout.size(), Relaxed);
        // SAFETY: as it was asked for.
        unsafe { System.dealloc(at, layout) }
    }
}

#[global_allocator]
static COUNTS: Counts = Counts;

/// A row took 230 bytes, and the emulator held a thousand empty ones for as long as the terminal was open: it makes so many at
/// once.
#[test]
fn a_long_history_takes_little_room_and_an_empty_reserve_none() {
    const COLS: usize = 120;
    let mut screen = Screen::new(Size { cols: COLS as u16, rows: 40 }, RunId::new(), 0);
    screen.take(b"$ ");
    let kb = || BYTES.load(Relaxed) >> 10;
    let empty = kb();
    screen.take("one more line than there is room for\r\n".repeat(41).as_bytes());
    // 24 bytes for each cell.
    let reserve = (1_000 * COLS * 24) >> 10;
    assert!(kb() > empty + reserve, "the emulator has none any more: {} KB", kb() - empty);
    screen.rests();
    assert!(kb() < empty + 40, "{} KB for some lines", kb() - empty);
    screen.take(b"and it goes on\r\n");
    assert_eq!(screen.keep().iter().flatten().filter(|row| row.text.contains("one more")).count(), 41);

    let rows: String = (0..20_000)
        .map(|i| format!("\x1b[32m   Compiling\x1b[0m part-{i} v0.{}.0 (/somewhere/crates/part-{i})\r\n", i % 90))
        .collect();
    screen.take(rows.as_bytes());
    drop(rows);
    screen.rests();
    let full = kb() - empty;
    assert!(full < 2_300, "{full} KB for 20,000 rows of a build");
    while screen.is_loose() {
        screen.presses();
    }
    let pressed = kb() - empty;
    assert!(pressed < 800, "{pressed} KB for them when nothing goes on");
    println!("20,000 rows: {full} KB, {pressed} KB when nothing goes on");

    // A row now and then: the newest are left as they are, or each would be a piece by itself.
    let often = (0..500).filter(|i| {
        screen.take(format!("row {i}\r\n").as_bytes());
        let loose = screen.is_loose();
        screen.presses();
        loose
    });
    assert!(often.count() <= 1);
}
