//! Numbers of a terminal, on a real shell in the real host as its own program.
//!
//!     cargo build --release -p nova-host && cargo run --release -p nova-host --example terminal [runs]
#![allow(clippy::unwrap_used)]

#[path = "../tests/desk/mod.rs"]
mod desk;
#[path = "../tests/desk/pane.rs"]
mod pane;

use desk::*;
use nova_link::Local;
use nova_model::{terminal::*, *};
use pane::{Pane, used};
use std::time::{Duration, Instant};

fn main() {
    let runs = std::env::args().nth(1).and_then(|n| n.parse().ok()).unwrap_or(3);
    let work = async {
        for run in 1..=runs {
            println!("run {run}");
            walk().await;
        }
    };
    tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap().block_on(work);
}

/// The middle one, the 95th of 100 and the slowest, in milliseconds.
fn spread(mut all: Vec<Duration>) -> String {
    all.sort();
    let at = |share: f64| all[((all.len() - 1) as f64 * share) as usize].as_secs_f64() * 1000.0;
    format!("middle {:.2} ms, 95th {:.2} ms, slowest {:.2} ms, of {}", at(0.5), at(0.95), at(1.0), all.len())
}

async fn walk() {
    let place = tempfile::tempdir().unwrap();
    let host = Engine::start(place.path());
    let mut window = Window::open(place.path());
    let shell = if cfg!(windows) { "C:/Program Files/Git/bin/bash.exe" } else { "/bin/sh" };
    let thing = window.make(Kind::Terminal { shell: Some(shell.into()) }).await;
    let size = Size { cols: 120, rows: 40 };
    let mut pane = Pane::by(Local::of(place.path()).unwrap(), thing, size);
    pane.write("PS1='> '; clear\r");
    pane.until("a clean prompt", |p| p.screen() == ">").await;

    let file = place.path().join("rows");
    let row =
        |i: usize| format!("{i:>7} {}\n", "words of a row that is one hundred letters long ".repeat(2).trim_end());
    std::fs::write(&file, (0..100_000).map(row).collect::<String>()).unwrap();
    let path = file.display().to_string().replace('\\', "/");
    let (before, _) = used(host.pid());
    pane.write(&format!("cat '{path}'; echo all of it\r"));
    pane.sees("\nall of it\n").await;
    pane.wait(500).await;
    let (after, _) = used(host.pid());
    let had = pane.copy.now.as_ref().map(|now| now.top - now.first);
    println!("  memory for {had:?} rows of 102 letters: {} MB ({before} before, {after} after)", after - before);

    std::fs::write(&file, (0..).map(row).take(50 * 1024 * 1024 / 103 + 1).collect::<String>()).unwrap();
    let frames = pane.frames;
    let began = Instant::now();
    pane.write(&format!("clear; cat '{path}'; echo the whole file\r"));
    pane.sees("\nthe whole file\n").await;
    let took = began.elapsed().as_secs_f64();
    let (most, _) = used(host.pid());
    let frames = pane.frames - frames;
    println!("  `cat` of 50 MB: {took:.2} s, {:.0} MB/s, {frames} frames, then {most} MB of memory", 50.0 / took);

    let mut letters = vec![];
    pane.write("cat\r");
    pane.wait(200).await;
    for i in 0..300 {
        if i % 100 == 99 {
            pane.write("\r");
            pane.wait(50).await;
        }
        let before = pane.copy.cursor().map(|c| c.col);
        let began = Instant::now();
        pane.write("x");
        pane.until("the letter", |p| p.copy.cursor().map(|c| c.col) > before).await;
        letters.push(began.elapsed());
        pane.wait(12).await;
    }
    println!("  key to frame with its letter: {}", spread(letters));
    pane.write("\u{3}");
    pane.wait(100).await;

    let (mut stops, mut most) = (vec![], vec![]);
    for _ in 0..20 {
        pane.write("clear; yes 'a line of a program that never stops'\r");
        pane.sees("stops\na line of").await;
        pane.wait(200).await;
        let began = Instant::now();
        pane.write("\u{3}");
        pane.until("the prompt", |p| p.screen().lines().last() == Some(">")).await;
        stops.push(began.elapsed());
        most.push(used(host.pid()).0);
    }
    println!("  Ctrl+C in a flood of `yes`, until the prompt is there: {}", spread(stops));
    println!("  memory after each of these floods: {most:?} MB");
    println!("  memory after all of that: {} MB", used(host.pid()).0);

    pane.wait(6_000).await;
    let ((_, before), frames) = (used(host.pid()), pane.frames);
    pane.wait(10_000).await;
    let (_, after) = used(host.pid());
    println!("  at rest for 10 s: {:.2} s of the processor, {} frames", after - before, pane.frames - frames);
}
