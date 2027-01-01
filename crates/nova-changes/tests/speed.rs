//! How long it takes on a large repository and on a large change. Run by hand:
//! `cargo test --release -p nova-changes --test speed -- --ignored --nocapture`
#![allow(clippy::unwrap_used)]

use crate::world;

use nova_model::{RunId, changes::*};
use std::{fmt::Write, fs, time::Instant};
use world::*;

/// The middle and the ends of some runs, in milliseconds.
fn time(what: &str, runs: usize, mut f: impl FnMut(usize)) {
    let mut all: Vec<f64> = (0..runs)
        .map(|n| {
            let start = Instant::now();
            f(n);
            start.elapsed().as_secs_f64() * 1e3
        })
        .collect();
    all.sort_by(f64::total_cmp);
    println!("{what}: {:.0} ms ({:.0} to {:.0}, {runs} runs)", all[runs / 2], all[0], all[runs - 1]);
}

#[test]
#[ignore = "numbers, by hand"]
fn a_hundred_thousand_files() {
    let w = World::empty(&[]);
    for folder in 0..1_000 {
        let place = w.root.join(format!("src/{}/{folder}", folder % 20));
        fs::create_dir_all(&place).unwrap();
        for file in 0..100 {
            fs::write(place.join(format!("{file}.ts")), format!("export const n = {folder}{file}\n")).unwrap();
        }
    }
    w.git(&["add", "-A"]);
    w.git(&["commit", "-qm", "All"]);
    time("git status, for comparison", 5, |_| drop(w.git(&["status", "--porcelain"])));
    time("the first look at the folder", 1, |_| drop(w.look(Span::Folder)));
    time("a job begins, nothing changed", 5, |_| w.book.begins(w.thing, RunId::new()).unwrap());
    let run = RunId::new();
    w.book.begins(w.thing, run).unwrap();
    time("a step is noted", 5, |n| {
        w.write(&format!("src/0/0/{n}.ts"), "export const n = 1\n");
        w.book.step(run, None, Some(&w.root.join(format!("src/0/0/{n}.ts"))), "Because.").unwrap();
    });
    time("a job ends", 1, |_| drop(w.book.ends(run).unwrap()));
    time("a look at the last job", 5, |n| {
        w.write("mine.txt", format!("{n}\n"));
        assert!(w.look(Span::Last).count >= 5);
    });
    let look = w.look(Span::Last);
    w.book.keep(w.thing, Span::Last, &all(&look.files[0]), true).unwrap();
    time("a commit of one file", 1, |_| w.book.commit(w.thing, Span::Last, "One", 1).unwrap());
}

#[test]
#[ignore = "numbers, by hand"]
fn fifty_thousand_lines() {
    let w = World::empty(&[]);
    let text = |f: usize, new: bool| {
        let mut out = String::new();
        for n in 0..5_000 {
            // Half of the lines are others, in runs of five.
            let word = if new && n / 5 % 2 == 0 { "changed" } else { "same" };
            writeln!(out, "  const value_{f}_{n} = compute({n}, \"{word}\") // line {n}").unwrap();
        }
        out
    };
    (0..10).for_each(|f| w.write(&format!("src/{f}.ts"), text(f, false)));
    w.git(&["add", "-A"]);
    w.git(&["commit", "-qm", "All"]);
    let edits: Vec<(String, String)> = (0..10).map(|f| (format!("src/{f}.ts"), text(f, true))).collect();
    let edits: Vec<_> = edits.iter().map(|(p, t)| (p.as_str(), t.as_str(), "Because.")).collect();
    w.job(w.thing, &edits);
    time("a look at it", 5, |n| {
        w.write("mine.txt", format!("{n}\n"));
        assert!(w.look(Span::Last).added >= 25_000);
    });
    let look = w.look(Span::Last);
    println!("{} files, {} parts, +{} -{}", look.count, look.parts, look.added, look.removed);
    println!("the first answer: {} KB", serde_json::to_vec(&look).unwrap().len() >> 10);
    let mut size = 0;
    time("300 lines", 50, |n| {
        let lines = w.book.lines(&look.id, (n % 10) as u32, n as u32 * 60, 300).unwrap();
        size = size.max(serde_json::to_vec(&lines).unwrap().len());
    });
    println!("the largest answer with 300 lines: {} KB", size >> 10);
    time("a part is dropped", 5, |n| {
        let file = w.file(Span::Last, &format!("src/{n}.ts"));
        w.book.put_back(w.thing, Span::Last, &part(&file, 0)).unwrap();
    });
}

#[test]
#[ignore = "numbers, by hand"]
fn ten_thousand_functions() {
    let w = World::empty(&[]);
    let text = |f: usize, word: &str| {
        let one = |n| format!("fn {word}_{f}_{n}(a: u32, b: u32) -> u32 {{\n    a * {n} + b // {word} {f}\n}}\n\n");
        (0..1_000).map(one).collect::<String>()
    };
    (0..10).for_each(|f| w.write(&format!("src/{f}.rs"), text(f, "old")));
    w.git(&["add", "-A"]);
    w.git(&["commit", "-qm", "All"]);
    let edits: Vec<(String, String)> = (0..10).map(|f| (format!("src/{f}.rs"), text(f, "new"))).collect();
    let edits: Vec<_> = edits.iter().map(|(p, t)| (p.as_str(), t.as_str(), "Because.")).collect();
    w.job(w.thing, &edits);
    time("ten thousand functions gone and as many new", 5, |n| {
        w.write("mine.txt", format!("{n}\n"));
        assert!(!w.look(Span::Last).steps.is_empty());
    });
}

/// A project as large as this one, and a helper that changes many files in its own copy.
#[test]
#[ignore = "numbers, by hand"]
fn a_copy_and_what_comes_back() {
    let w = World::empty(&[]);
    let text = |f: usize, word: &str| (0..200).map(|n| format!("const {word}_{f}_{n} = {n}\n")).collect::<String>();
    (0..2_400).for_each(|f| w.write(&format!("src/{}/{f}.ts", f % 60), text(f, "old")));
    w.git(&["add", "-A"]);
    w.git(&["commit", "-qm", "All"]);
    let shelf = shelf(w.room.path(), None);
    for many in [1, 10, 100, 500] {
        let at = |n: usize| w.room.path().join(format!("copies/{many}-{n}"));
        time("a copy is made", 5, |n| shelf.copy(&w.root, &at(n)).unwrap());
        let file = |n: usize, f: usize| at(n).join(format!("src/{}/{f}.ts", f % 60));
        for n in 0..5 {
            (0..many).for_each(|f| fs::write(file(n, f), text(f, &format!("new{many}x{n}"))).unwrap());
            // Whoever comes later stands on what is in the project by now.
            time(&format!("{many} files are counted"), 1, |_| assert_eq!(shelf.changed(&at(n)).unwrap().0, many));
            if n == 0 {
                time(&format!("{many} files are taken over"), 1, |_| {
                    assert!(shelf.take(&at(n), w.thing, "One").unwrap().is_empty())
                });
            }
        }
        time("a copy is cleared away", 5, |n| shelf.throw(&at(n)).unwrap());
    }
}

#[test]
#[ignore = "release measurements"]
fn scale_changes() {
    for count in [500, 50_000] {
        let w = World::empty(&[]);
        for folder in 0..count / 100 {
            let place = w.root.join(format!("src/{folder}"));
            fs::create_dir_all(&place).unwrap();
            for file in 0..100 {
                fs::write(place.join(format!("{file}.ts")), format!("export const n = {file}\n")).unwrap();
            }
        }
        w.git(&["add", "-A"]);
        w.git(&["commit", "-qm", "All"]);
        let run = RunId::new();
        time(&format!("{count} tracked, begin"), 1, |_| w.book.begins(w.thing, run).unwrap());
        time(&format!("{count} tracked, step"), 5, |n| {
            let path = w.root.join(format!("src/0/{n}.ts"));
            fs::write(&path, "changed\n").unwrap();
            w.book.step(run, None, Some(&path), "Edit").unwrap();
        });
        assert!(w.book.ends(run).is_ok());
        assert_eq!(w.look(Span::Last).count, 5);
    }
    for count in [1, 16, 32] {
        let w = World::new();
        for n in 0..count {
            let mut file = fs::File::create(w.root.join(format!("{n}.bin"))).unwrap();
            std::io::Write::write_all(&mut file, &[n]).unwrap();
            file.set_len(nova_changes::LARGE - 1).unwrap();
        }
        time(&format!("{count} untracked, first snapshot"), 1, |_| w.book.begins(w.thing, RunId::new()).unwrap());
        time(&format!("{count} untracked, next snapshot"), 3, |_| w.book.begins(w.thing, RunId::new()).unwrap());
    }
}

/// What a turn waits for in a folder of the person's own. It is only read: Nova's index and objects lie in a temp folder.
/// `NOVA_PROJECT=<folder>`.
#[test]
#[ignore = "numbers, by hand"]
fn a_turn_in_a_real_folder() {
    let project = std::path::PathBuf::from(std::env::var_os("NOVA_PROJECT").expect("NOVA_PROJECT"));
    let room = tempfile::tempdir().unwrap();
    let thing = nova_model::ThingId::new();
    let ms = |f: &mut dyn FnMut()| {
        let start = Instant::now();
        f();
        start.elapsed().as_secs_f64() * 1e3
    };
    let said = |what: &str, mut all: Vec<f64>| {
        all.sort_by(f64::total_cmp);
        let at = |part: usize| all[(all.len() * part / 100).min(all.len() - 1)];
        println!("{what}: p50 {:.0} ms, p95 {:.0} ms, most {:.0} ms, {} runs", at(50), at(95), at(100), all.len());
    };
    let (mut first, mut later, mut ends) = (vec![], vec![], vec![]);
    for home in 0..20 {
        let shelf = shelf(&room.path().join(home.to_string()), None);
        let mut book = None;
        first.push(ms(&mut || {
            let it = shelf.book(&project).unwrap();
            it.begins(thing, RunId::new()).unwrap();
            book = Some(it);
        }));
        for _ in 0..10 {
            let (book, run) = (book.as_ref().unwrap(), RunId::new());
            later.push(ms(&mut || book.begins(thing, run).unwrap()));
            ends.push(ms(&mut || drop(book.ends(run).unwrap())));
        }
    }
    said("the first turn after Nova started", first);
    said("each turn after it", later);
    said("the end of a turn", ends);
}

/// Files of 60 lines each, 5,000 in all.
fn sixty(n: usize) -> String {
    (0..60).map(|line| format!("let value_{n}_{line} = begin({});\n", n * 61 + line)).collect()
}

#[test]
#[ignore = "numbers, by hand"]
fn five_thousand_files_of_which_three_thousand_move() {
    let w = World::empty(&[]);
    (0..5_000).for_each(|n| w.write(&format!("src/{}/part{n}.rs", if n < 3_000 { "old" } else { "stays" }), sixty(n)));
    w.git(&["add", "-A"]);
    w.git(&["commit", "-qm", "All"]);
    time("the first look at the folder", 1, |_| drop(w.look(Span::Folder)));
    fs::rename(w.root.join("src/old"), w.root.join("src/new")).unwrap();
    (0..3_000).for_each(|n| w.write(&format!("src/new/part{n}.rs"), sixty(n).replacen("begin", "edited", 1)));
    time("git status, for comparison", 5, |_| drop(w.git(&["status", "--porcelain", "--no-renames"])));
    time("3,000 moved, the first look", 1, |_| {
        let look = w.look(Span::Folder);
        assert_eq!((look.count, look.added, look.removed), (3_000, 3_000, 3_000));
    });
    time("3,000 moved, the same look again", 5, |_| drop(w.look(Span::Folder)));
    time("3,000 moved, one line more", 5, |n| {
        w.write("mine.txt", format!("{n}\n"));
        assert_eq!(w.look(Span::Folder).count, 3_001);
    });
}

#[test]
#[ignore = "numbers, by hand"]
fn a_folder_is_deleted_and_a_large_file_comes() {
    let w = World::empty(&[]);
    (0..5_000).for_each(|n| w.write(&format!("src/{}/part{n}.rs", n / 1_000), sixty(n)));
    w.git(&["add", "-A"]);
    w.git(&["commit", "-qm", "All"]);
    w.look(Span::Folder);
    fs::remove_dir_all(w.root.join("src/2")).unwrap();
    time("1,000 deleted, the first look", 1, |_| assert_eq!(w.look(Span::Folder).count, 1_000));
    fs::write(w.root.join("film.mov"), vec![7u8; 40 << 20]).unwrap();
    time("and a file of 40 MB", 1, |_| assert_eq!(w.look(Span::Folder).count, 1_001));
}
