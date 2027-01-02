//! What became of the doors of this engine and of its lines to other computers, for the person who looks why one was away. It
//! goes where this program says its errors, and that is `engine.log`. No word of a session, no name, address or key stands in it.
use std::{
    io::Write,
    sync::Mutex,
    time::{Duration, Instant},
};

/// An engine runs for weeks, and a bad line can break every few seconds.
const HOURLY: u32 = 100;

/// The how manieth this is since its hour began.
fn counts(hour: &mut Option<(Instant, u32)>, now: Instant) -> u32 {
    let (since, n) = hour.get_or_insert((now, 0));
    if now.saturating_duration_since(*since) >= Duration::from_secs(3600) {
        (*since, *n) = (now, 0);
    }
    *n = n.saturating_add(1);
    *n
}

pub fn says(words: &str) {
    static HOUR: Mutex<Option<(Instant, u32)>> = Mutex::new(None);
    let n = counts(&mut crate::lock(&HOUR), Instant::now());
    if n > HOURLY {
        return;
    }
    let rest = if n == HOURLY { " Nothing more is written down until an hour is over." } else { "" };
    let line = format!("{} {words}{rest}\n", chrono::Local::now().format("%Y-%m-%d %H:%M:%S"));
    // Not `eprintln`: that breaks when nobody can read it.
    _ = std::io::stderr().write_all(line.as_bytes());
}

#[test]
fn a_line_that_breaks_all_day_writes_a_hundred_lines_an_hour() {
    let (mut hour, began) = (None, Instant::now());
    let day = (0..24 * 720).map(|n| counts(&mut hour, began + Duration::from_secs(5 * n)));
    assert_eq!(day.filter(|n| *n <= HOURLY).count(), 24 * HOURLY as usize);
}
