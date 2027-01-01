//! How soon Nova answers a hand: a letter in the box, and Enter until it says that it works, until the first step and until the
//! first word. `window/tests/begins.py` runs this by turns with an older Nova, into which it copies this file, so it uses only
//! what both have. One line for each number: the folder, what, milliseconds.
#![allow(clippy::unwrap_used, clippy::print_stdout)]

use std::path::Path;
use std::time::{Duration, Instant};

use stencil_ui::{InputEvent, Key, Modifiers, Physical};

use crate::tests::Screen;

/// Each names another file, so that its step is seen by itself.
const ASKS: [&str; 3] = [
    "Are we open on Sundays, until when?",
    "Are we open on Mondays, until when?",
    "Are we open on Fridays, until when?",
];
/// The agent begins at once and waits this long between its step and its words, so that each is seen by itself.
const RESTS: f64 = 300.0;
const FILES: usize = 20_000;

fn ms(from: Instant) -> f64 {
    from.elapsed().as_secs_f64() * 1000.0
}

fn git(folder: &Path, args: &[&str]) {
    let own =
        ["-c", "user.name=Kim", "-c", "user.email=kim@example.com", "-c", "core.autocrlf=false", "-c", "gc.auto=0"];
    let done = std::process::Command::new("git").args(own).args(args).current_dir(folder).output().unwrap();
    assert!(done.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&done.stderr));
}

fn folder(at: &Path, files: usize, with_git: bool) {
    for n in 0..files {
        let part = at.join(format!("src/{}", n / 200));
        if n % 200 == 0 {
            std::fs::create_dir_all(&part).unwrap();
        }
        std::fs::write(part.join(format!("{n}.ts")), format!("export const it = {n}\n")).unwrap();
    }
    if with_git {
        git(at, &["init", "-q", "-b", "main"]);
        git(at, &["add", "."]);
        git(at, &["commit", "-qm", "First"]);
    }
}

/// A letter and the picture that shows it, the middle of all of them.
fn types(s: &mut Screen, words: &str) -> f64 {
    let mut all: Vec<f64> = words
        .chars()
        .map(|letter| {
            let from = Instant::now();
            s.does(InputEvent::Text(letter.to_string()));
            s.frame();
            ms(from)
        })
        .collect();
    all.sort_by(f64::total_cmp);
    all[all.len() / 2]
}

/// Enter, and when each thing is seen first.
fn sends(s: &mut Screen, nth: usize) -> [f64; 3] {
    let (from, start) = (Instant::now(), 1.0 + clock(s));
    let mut seen = [None; 3];
    // Only the press: a whole stroke in these tests has four pictures in it.
    let (key, mods, physical) = (Key::Enter, Modifiers::default(), Physical::default());
    s.does(InputEvent::KeyDown { key, mods, repeat: false, physical });
    while seen.iter().any(Option::is_none) {
        s.keeps_time(from, start);
        // What this test reads in the picture is not in it.
        let at = ms(from);
        assert!(at < 20_000.0, "{seen:?}\n{}", s.text());
        let text = s.text();
        let now = [
            !s.all(".talk-does").is_empty(),
            text.contains(&format!("{nth}.ts")),
            text.matches("Until").count() == nth,
        ];
        for (seen, now) in seen.iter_mut().zip(now) {
            if now && seen.is_none() {
                *seen = Some(at);
            }
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    s.lets_go(key, mods);
    let home = s.window.nova.here().unwrap();
    s.until("it rests", |s| !s.window.nova.desk.paper(home).works);
    s.run(400.0);
    seen.map(Option::unwrap)
}

fn clock(s: &Screen) -> f64 {
    s.window.ui.now
}

#[test]
#[ignore = "a measure: window/tests/begins.py asks for it"]
fn how_soon_a_turn_begins() {
    for (called, files, with_git) in [("no git", 40, false), ("small", 40, true), ("20,000 files", FILES, true)] {
        let mut s = Screen::with(|at| {
            let plays = |nth: usize| format!("read src/0/{nth}.ts\nsleep {RESTS}\nsay Until six.");
            let plays = serde_json::json!({ASKS[0]: plays(1), ASKS[1]: plays(2), ASKS[2]: plays(3)});
            std::fs::write(at.join("plays.json"), plays.to_string()).unwrap();
        });
        let work = s.folder().join("shop");
        std::fs::create_dir(&work).unwrap();
        folder(&work, files, with_git);
        let thing = s.window.nova.here().unwrap();
        s.window.nova.act(|d| {
            let project = d.make_project(0, "Shop", Some(work.display().to_string()));
            d.choose_project(thing, project);
        });
        s.run(1_000.0);
        std::thread::sleep(Duration::from_millis(500));
        s.run(100.0);
        for nth in 1..=3 {
            let letter = types(&mut s, ASKS[nth - 1]);
            s.run(300.0);
            let [works, step, word] = sends(&mut s, nth);
            let which = match nth {
                1 => "first message",
                3 => "third message",
                _ => continue,
            };
            for (what, ms) in
                [("a letter", letter), ("it works", works), ("first step", step), ("first word", word - RESTS)]
            {
                println!("begins\t{called}\t{which}\t{what}\t{ms:.1}");
            }
        }
    }
}
