//! What Windows does after a new size, byte for byte as it was written down on Windows 11: it holds a line break back,
//! goes to its new last row, and draws everything again from a row of its own choice.
#![allow(clippy::unwrap_used)]

use nova_model::{RunId, terminal::Size};
use nova_terminal::Screen;
use std::ops::RangeInclusive;

const WORDS: &str = "of rows that are long enough for two at forty columns";

fn number(n: u32) -> String {
    format!("number {n} {WORDS}")
}

fn rows(of: RangeInclusive<u32>, end: &str) -> String {
    of.map(|n| number(n) + end).collect()
}

/// All that is in there, as a person would copy it.
fn lines(screen: &Screen) -> Vec<String> {
    let rows = screen.keep().into_iter().flatten();
    let text = rows.fold(String::new(), |text, r| text + &r.text + if r.wraps { "" } else { "\n" });
    text.trim_end().split('\n').map(str::to_owned).collect()
}

fn screen(cols: u16, rows: u16, before: &str) -> Screen {
    let mut screen = Screen::new(Size { cols, rows }, RunId::new(), 0);
    screen.take(before.as_bytes());
    screen
}

fn numbers(of: RangeInclusive<u32>) -> Vec<String> {
    of.map(number).collect()
}

#[test]
fn a_row_that_left_the_screen_with_the_new_size_is_kept() {
    let mut screen = screen(80, 24, &(rows(1..=59, "\r\n") + &number(60) + "\r"));
    screen.resize_redrawn(Size { cols: 40, rows: 24 });
    let drawn = rows(50..=60, "\x1b[K\r\n");
    screen.take(
        format!("\x1b[?25l\x1b[8;24;40t\n\x1b[Hor two at forty columns\x1b[K\r\n{drawn}\x1b[K\x1b[?25hC:\\>")
            .as_bytes(),
    );
    let mut all = numbers(1..=60);
    all.push("C:\\>".into());
    assert_eq!(lines(&screen), all);
}

/// Its last row is further up than ours, and what was meant for the old width still comes in between.
#[test]
fn a_smaller_window_keeps_what_was_below_its_last_row() {
    let mut screen = screen(77, 33, &rows(1..=40, "\r\n"));
    screen.resize_redrawn(Size { cols: 48, rows: 11 });
    let drawn = rows(46..=50, "\x1b[K\r\n");
    screen.take(rows(41..=50, "\r\n").as_bytes());
    screen.take(format!("\x1b[?25l\x1b[11;1H\n\x1b[H{drawn}\x1b[K").as_bytes());
    // The program hides the cursor, so only the time says that it was all.
    std::thread::sleep(screen.sync_until().unwrap().saturating_duration_since(std::time::Instant::now()));
    screen.sync_over();
    assert_eq!((screen.sync_until(), lines(&screen)), (None, numbers(1..=50)));
}

/// Of a line whose first row has left the screen, Windows has only the second, also when there is room for both again.
#[test]
fn a_wider_window_neither_loses_nor_doubles_the_line_at_its_top() {
    let mut screen = screen(40, 6, &rows(1..=20, "\r\n"));
    screen.resize_redrawn(Size { cols: 100, rows: 8 });
    let drawn = rows(19..=20, "\x1b[K\r\n");
    screen.take(format!("\x1b[?25l\x1b[Hor two at forty columns\x1b[K\r\n{drawn}\x1b[K\r\n\x1b[K\x1b[?25h").as_bytes());
    assert_eq!(lines(&screen), numbers(1..=20));
    // It draws a row again that was history already.
    screen.resize_redrawn(Size { cols: 90, rows: 8 });
    screen.take(format!("\x1b[?25l\x1b[H{}\x1b[K\x1b[?25h", rows(17..=20, "\x1b[K\r\n")).as_bytes());
    assert_eq!(lines(&screen), numbers(1..=20));
}

/// The same, when both rows of it are history here already.
#[test]
fn the_beginning_of_a_line_is_kept_when_windows_draws_its_rest_again() {
    let mut screen = screen(40, 6, &rows(1..=20, "\r\n"));
    screen.resize_redrawn(Size { cols: 100, rows: 6 });
    let drawn = rows(18..=20, "\x1b[K\r\n");
    screen.take(format!("\x1b[?25l\x1b[Hor two at forty columns\x1b[K\r\n{drawn}\x1b[K\x1b[?25h").as_bytes());
    assert_eq!(lines(&screen), numbers(1..=20));
}

/// On a busy computer Windows is ahead: what it draws begins below all that it had said. Rows 11 and 12 it never said.
#[test]
fn what_was_there_is_kept_when_windows_draws_only_what_came_after_it() {
    let mut screen = screen(80, 24, &rows(1..=10, "\r\n"));
    screen.resize_redrawn(Size { cols: 30, rows: 10 });
    screen.take(format!("\x1b[?25l\x1b[8;10;30t\x1b[H{}\x1b[K\x1b[?25h", rows(13..=15, "\x1b[K\r\n")).as_bytes());
    assert_eq!(lines(&screen), [numbers(1..=10), numbers(13..=15)].concat());
    // A program that draws from the first place again and again leaves no copies above.
    for n in 20..=25 {
        screen.take(format!("\x1b[H\x1b[J{}", number(n)).as_bytes());
    }
    assert_eq!(lines(&screen).iter().filter(|line| line.starts_with("number 2") && line.len() > 60).count(), 2);
}

/// It draws all that the old screen had, though the new one is half as high.
#[test]
fn a_window_half_as_high_has_no_line_twice() {
    let mut screen = screen(76, 18, &rows(1..=40, "\r\n"));
    screen.resize_redrawn(Size { cols: 60, rows: 6 });
    screen.take(format!("\x1b[?25l\x1b[H{}\x1b[K\x1b[?25h", rows(24..=40, "\x1b[K\r\n")).as_bytes());
    assert_eq!(lines(&screen), numbers(1..=40));
}

/// Dragged on while it draws, Windows draws the old screen first, which ends further up, and the new one after it.
#[test]
fn nothing_is_left_below_a_drawing_of_the_old_size() {
    let mut screen = screen(82, 36, &rows(1..=60, "\r\n"));
    screen.resize_redrawn(Size { cols: 119, rows: 17 });
    screen.take(rows(61..=80, "\r\n").as_bytes());
    screen.resize_redrawn(Size { cols: 66, rows: 28 });
    screen.take((rows(81..=90, "\r\n") + &number(91) + "\r").as_bytes());
    let old = rows(76..=91, "\x1b[K\r\n");
    screen.take(format!("\x1b[?25l\x1b[17;1H\n\x1b[H{old}{}\x1b[K\r\x1b[?25h", number(92)).as_bytes());
    screen.take(format!("\n{}\r\n", number(93)).as_bytes());
    let new = rows(78..=94, "\r\n") + &"\x1b[K\r\n".repeat(10);
    screen.take(format!("\x1b[?25l\x1b[H{new}\x1b[K\x1b[17;65H\x1b[?25h").as_bytes());
    assert_eq!(lines(&screen), numbers(1..=94));
}

/// Without a drawing the new size comes all the same, and a program that clears the screen has it cleared.
#[test]
fn it_waits_for_a_drawing_only_a_moment() {
    let mut screen = screen(80, 24, &rows(1..=3, "\r\n"));
    screen.resize_redrawn(Size { cols: 40, rows: 10 });
    assert_eq!(screen.size(), Size { cols: 40, rows: 10 });
    std::thread::sleep(screen.sync_until().unwrap().saturating_duration_since(std::time::Instant::now()));
    screen.sync_over();
    assert_eq!(screen.sync_until(), None);
    assert_eq!(screen.keep().iter().flatten().map(|r| &*r.text).nth(1), Some("r two at forty columns"));
    screen.take(b"\x1b[2J\x1b[Hnew\x1b[?25h");
    let mut all = numbers(1..=3);
    all.push("new".into());
    assert_eq!(lines(&screen), all, "what was cleared is history, and there once");
}
