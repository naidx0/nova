//! Numbers for the hunt: git's processes and time per act, by size.
#![allow(clippy::unwrap_used, dead_code)]
mod world;
use nova_model::{RunId, ThingId, changes::*};
use std::{fs, path::Path, sync::OnceLock, time::Instant};
use world::*;

static CALLS: OnceLock<tempfile::TempDir> = OnceLock::new();
/// Time without counting, then once more with git's own trace to count the processes.
fn see(what: &str, runs: usize, mut f: impl FnMut(usize)) {
    let mut all: Vec<f64> = (0..runs)
        .map(|n| {
            let s = Instant::now();
            f(n);
            s.elapsed().as_secs_f64() * 1e3
        })
        .collect();
    all.sort_by(f64::total_cmp);
    let dir = CALLS.get_or_init(|| tempfile::tempdir().unwrap()).path();
    let before = fs::read_dir(dir).unwrap().count();
    unsafe { std::env::set_var("GIT_TRACE2_EVENT", dir) };
    f(runs);
    unsafe { std::env::remove_var("GIT_TRACE2_EVENT") };
    let n = fs::read_dir(dir).unwrap().count() - before;
    let how = if std::env::var_os("HUNT_ONE").is_some() { "[hack] " } else { "" };
    println!("{how}{what}: {:.0} ms ({:.0} to {:.0}, {runs} runs), {n} git", all[runs / 2], all[0], all[runs - 1]);
}
fn many(root: &Path, below: &str, count: usize) {
    for folder in 0..count.div_ceil(100) {
        let place = root.join(format!("{below}/{}/{folder}", folder % 20));
        fs::create_dir_all(&place).unwrap();
        for file in 0..100.min(count - folder * 100) {
            fs::write(place.join(format!("{file}.ts")), format!("export const n = {folder}{file}\n")).unwrap();
        }
    }
}
fn repo(count: usize, settings: &[(&str, &str)]) -> World {
    let w = World::empty(settings);
    many(&w.root, "src", count);
    w.git(&["add", "-A"]);
    w.git(&["commit", "-qm", "All"]);
    w
}
fn turn(w: &World, what: &str) {
    see(&format!("{what} begin"), 5, |_| w.book.begins(w.thing, RunId::new()).unwrap());
    let run = RunId::new();
    w.book.begins(w.thing, run).unwrap();
    see(&format!("{what} step"), 5, |n| {
        w.write(&format!("src/0/0/{n}.ts"), format!("export const x = {n}\n"));
        w.book.step(run, None, Some(&w.root.join(format!("src/0/0/{n}.ts"))), "Because.").unwrap();
    });
    let s = Instant::now();
    w.book.ends(run).unwrap();
    println!("{what} end: {:.0} ms", s.elapsed().as_secs_f64() * 1e3);
    see(&format!("{what} look, 1 new line"), 5, |n| {
        w.write("src/0/0/0.ts", format!("export const y = {n}\n"));
        w.look(Span::Last);
    });
    see(&format!("{what} look, same"), 5, |_| drop(w.look(Span::Last)));
    println!("{what} state.json {} KB", state(w) >> 10);
}
fn state(w: &World) -> u64 {
    let mut left = vec![w.room.path().join("nova")];
    while let Some(d) = left.pop() {
        for e in fs::read_dir(d).unwrap().flatten() {
            if e.file_name() == "state.json" {
                return e.metadata().unwrap().len();
            }
            if e.file_type().unwrap().is_dir() && !["objects", "git"].iter().any(|n| e.file_name() == *n) {
                left.push(e.path());
            }
        }
    }
    0
}
#[test]
#[ignore = "numbers"]
fn a_sizes() {
    for n in [1_000, 20_000, 100_000] {
        let w = repo(n, &[]);
        turn(&w, &format!("{n} files:"));
        // 20 sessions of one repository begin at once.
        let s = Instant::now();
        std::thread::scope(|t| {
            for _ in 0..20 {
                t.spawn(|| w.book.begins(ThingId::new(), RunId::new()).unwrap());
            }
        });
        println!("{n} files: 20 begin at once {:.0} ms", s.elapsed().as_secs_f64() * 1e3);
        let s = Instant::now();
        w.git(&["status", "--porcelain"]);
        println!("{n} files: bare git status {:.0} ms", s.elapsed().as_secs_f64() * 1e3);
    }
}
#[test]
#[ignore = "numbers"]
fn b_left_over() {
    for (size, n) in [(1_000, 0), (1_000, 1_000), (1_000, 5_000), (1_000, 20_000), (1_000, 50_000), (20_000, 20_000)] {
        let w = repo(size, &[]);
        many(&w.root, "node_modules", n);
        let runs = if n > 10_000 { 1 } else { 5 };
        w.book.begins(w.thing, RunId::new()).unwrap();
        see(&format!("{size} files + node_modules {n} not ignored: begin"), runs, |_| {
            w.book.begins(w.thing, RunId::new()).unwrap()
        });
    }
}
#[test]
#[ignore = "numbers"]
fn c_untracked() {
    for n in [100, 1_000, 5_000] {
        let w = repo(1_000, &[]);
        many(&w.root, "new", n);
        let s = Instant::now();
        see(&format!("{n} untracked: first begin"), 1, |k| {
            // Any change of the person's index makes all of it anew.
            if k > 0 {
                w.git(&["add", "src"]);
                w.write("src/0/0/1.ts", "x\n");
                w.git(&["add", "src"]);
            }
            w.book.begins(w.thing, RunId::new()).unwrap()
        });
        println!("both {:.0}", s.elapsed().as_secs_f64() * 1e3);
        turn(&w, &format!("{n} untracked:"));
        see(&format!("{n} untracked: look at the folder"), 3, |k| {
            w.write("mine.txt", format!("{k}\n"));
            w.look(Span::Folder);
        });
    }
}
#[test]
#[ignore = "numbers"]
fn d_crlf_state() {
    for n in [10, 100, 1_000, 5_000] {
        let w = repo(1_000, &[("core.autocrlf", "true")]);
        many(&w.root, "new", n);
        for _ in 0..50 {
            w.job(w.thing, &[("src/0/0/7.ts", &format!("{}\n", uuid()), "Because.")]);
        }
        println!("autocrlf, {n} untracked, 50 turns: state.json {} KB", state(&w) >> 10);
        let run = RunId::new();
        see("   begin", 5, |_| w.book.begins(w.thing, RunId::new()).unwrap());
        w.book.begins(w.thing, run).unwrap();
        see("   step", 5, |k| {
            w.write("src/0/0/8.ts", format!("a{k}\n"));
            w.book.step(run, None, Some(&w.root.join("src/0/0/8.ts")), "Because.").unwrap();
        });
    }
}
fn uuid() -> String {
    RunId::new().to_string()
}
#[test]
#[ignore = "numbers"]
fn e_looks() {
    for n in [10, 100, 1_000] {
        let w = repo(1_000, &[]);
        for k in 0..n {
            w.write(&format!("art/{k}.png"), [&b"\x89PNG\0\0"[..], &[k as u8, (k >> 8) as u8]].concat());
        }
        see(&format!("{n} new pictures: look"), if n > 500 { 1 } else { 5 }, |k| {
            w.write("mine.txt", format!("{k}\n"));
            w.look(Span::Folder);
        });
    }
    for n in [500, 5_000, 50_000] {
        let w = World::empty(&[]);
        let text = |word: &str| (0..n).map(|k| format!("const v_{k} = f({k}, \"{word}\")\n")).collect::<String>();
        w.write("big.ts", text("old"));
        w.git(&["add", "-A"]);
        w.git(&["commit", "-qm", "All"]);
        w.job(w.thing, &[("big.ts", &text("new"), "Because.")]);
        see(&format!("one file, {n} changed lines: look"), 5, |k| {
            w.write("mine.txt", format!("{k}\n"));
            w.look(Span::Last);
        });
        let look = w.look(Span::Last);
        see(&format!("one file, {n} changed lines: 300 lines"), 5, |k| {
            w.book.lines(&look.id, 0, k as u32 * 60, 300).unwrap();
        });
    }
    for n in [10, 100, 500] {
        let w = repo(1_000, &[]);
        let run = RunId::new();
        w.book.begins(w.thing, run).unwrap();
        see(&format!("a step that names no file, {n} written"), 1, |k| {
            for f in 0..n {
                w.write(&format!("made/{f}.ts"), format!("{k}\n"));
            }
            w.book.step(run, None, None, "Because.").unwrap();
        });
    }
}
#[test]
#[ignore = "numbers"]
fn f_copies() {
    for n in [1_000, 20_000] {
        let w = repo(n, &[]);
        let shelf = shelf(w.room.path(), None);
        let at = |k: usize| w.room.path().join(format!("copies/{k}"));
        see(&format!("{n} files: a copy is made"), 3, |k| shelf.copy(&w.root, &at(k)).unwrap());
        see(&format!("{n} files: counted"), 3, |k| assert_eq!(shelf.changed(&at(k)).unwrap().0, 0));
        see(&format!("{n} files: thrown"), 3, |k| shelf.throw(&at(k)).unwrap());
    }
}
#[test]
#[ignore = "numbers"]
fn g_many_steps() {
    // One long turn: step n. And a look with so many steps.
    let w = repo(1_000, &[]);
    let run = RunId::new();
    w.book.begins(w.thing, run).unwrap();
    let mut s = Instant::now();
    for n in 1..=1_000 {
        w.write("src/0/0/0.ts", format!("export const x = {n}\n"));
        w.book.step(run, None, Some(&w.root.join("src/0/0/0.ts")), &format!("Because of {n}. {}", "word ".repeat(60))).unwrap();
        if n % 250 == 0 {
            println!("steps {}..{n}: {:.1} ms each, state {} KB", n - 249, s.elapsed().as_secs_f64() * 4.0, state(&w) >> 10);
            see("   look", 3, |k| {
                w.write("mine.txt", format!("{k}\n"));
                w.look(Span::Last);
            });
            s = Instant::now();
        }
    }
}
/// What `nova_host::tools::names` does, and what the desk makes of it.
#[test]
#[ignore = "numbers"]
fn h_names() {
    use nova_model::files::Files;
    for n in [1_000, 20_000, 100_000] {
        let w = repo(n, &[]);
        let mut parts = [vec![], vec![], vec![], vec![], vec![]];
        let mut size = 0;
        for _ in 0..5 {
            let ms = |s: Instant| s.elapsed().as_secs_f64() * 1e3;
            let s = Instant::now();
            let git = nova_changes::Program::new(nova_changes::find("git").unwrap(), &w.root);
            let it = git.say(&["ls-files", "-co", "--exclude-standard", "-z"], b"", std::time::Duration::from_secs(60)).unwrap();
            let mut all: Vec<String> = it.out.split(|b| *b == 0).filter(|p| !p.is_empty()).map(|p| String::from_utf8_lossy(p).into_owned()).collect();
            all.sort_unstable_by(|a, b| a.len().cmp(&b.len()).then_with(|| a.cmp(b)));
            all.dedup();
            parts[0].push(ms(s));
            let s = Instant::now();
            all.truncate(20_000);
            all.sort_by_cached_key(|it| std::cmp::Reverse(w.root.join(it).metadata().and_then(|it| it.modified()).ok()));
            parts[1].push(ms(s));
            let s = Instant::now();
            size = serde_json::to_vec(&all).unwrap().len();
            parts[2].push(ms(s));
            let s = Instant::now();
            let files = Files::of(w.root.display().to_string(), all);
            parts[3].push(ms(s));
            let s = Instant::now();
            for word in ["s", "sr", "9", "99", "ts"] {
                assert!(files.find(word, 8).len() <= 8);
            }
            parts[4].push(ms(s) / 5.0);
        }
        let mid = parts.map(|mut all| { all.sort_by(f64::total_cmp); all[2] });
        println!("@ with {n} files: git and sort {:.0} ms, times of files {:.0} ms, json {:.1} ms and {} KB, Files::new in the desk {:.0} ms, a letter {:.2} ms", mid[0], mid[1], mid[2], size >> 10, mid[3], mid[4]);
    }
}
/// A new project that nobody has made a repository of yet, after `npm install`.
#[test]
#[ignore = "numbers"]
fn b_plain() {
    for n in [0, 1_000, 5_000, 15_000] {
        let w = World::plain();
        many(&w.root, "src", 50);
        many(&w.root, "node_modules", n);
        w.book.begins(w.thing, RunId::new()).unwrap();
        see(&format!("no repository, node_modules {n}: begin"), if n > 10_000 { 1 } else { 5 }, |_| {
            w.book.begins(w.thing, RunId::new()).unwrap()
        });
        see(&format!("no repository, node_modules {n}: look"), 3, |k| {
            w.write("src/0/0/0.ts", format!("{k}\n"));
            w.look(Span::Last);
        });
    }
}
/// Run with a `git` first in PATH that sleeps 30 ms before it starts, as Windows does.
#[test]
#[ignore = "numbers"]
fn i_slow_start() {
    let w = repo(1_000, &[]);
    many(&w.root, "node_modules", 5_000);
    w.book.begins(w.thing, RunId::new()).unwrap();
    see("30 ms a start, node_modules 5000 not ignored: begin", 5, |_| w.book.begins(w.thing, RunId::new()).unwrap());
    let run = RunId::new();
    w.book.begins(w.thing, run).unwrap();
    w.write("src/0/0/0.ts", "x\n");
    see("30 ms a start, node_modules 5000 not ignored: look", 3, |k| {
        w.write("src/0/0/0.ts", format!("{k}\n"));
        w.look(Span::Last);
    });
}
/// Which git calls each act makes, by name. With a remote, as nearly every project has one.
#[test]
#[ignore = "numbers"]
fn j_calls() {
    let w = repo(1_000, &[]);
    let far = w.room.path().join("far.git");
    run(w.room.path(), &["init", "-q", "--bare", "-b", "main", far.to_str().unwrap()]);
    w.git(&["remote", "add", "origin", far.to_str().unwrap()]);
    w.git(&["push", "-q", "-u", "origin", "main"]);
    w.git(&["remote", "set-head", "origin", "main"]);
    w.git(&["switch", "-q", "-c", "work"]);
    let gh = Some(env!("CARGO_BIN_EXE_pretend-gh").into());
    let books = shelf(&w.room.path().join("other"), gh);
    let dir = tempfile::tempdir().unwrap();
    let say = |what: &str, f: &mut dyn FnMut()| {
        let old = std::collections::HashSet::<_>::from_iter(fs::read_dir(dir.path()).unwrap().flatten().map(|e| e.path()));
        unsafe { std::env::set_var("GIT_TRACE2_EVENT", dir.path()) };
        let s = Instant::now();
        f();
        let ms = s.elapsed().as_secs_f64() * 1e3;
        unsafe { std::env::remove_var("GIT_TRACE2_EVENT") };
        let mut new: Vec<_> = fs::read_dir(dir.path()).unwrap().flatten().map(|e| e.path()).filter(|p| !old.contains(p)).collect();
        new.sort();
        println!("## {what}: {} git, {ms:.0} ms", new.len());
        for p in new {
            let text = fs::read_to_string(p).unwrap();
            let start = text.lines().find_map(|l| serde_json::from_str::<serde_json::Value>(l).ok().filter(|v| v["event"] == "start"));
            let argv = start.map(|v| v["argv"].as_array().unwrap().iter().map(|a| a.as_str().unwrap().chars().take(40).collect::<String>()).collect::<Vec<_>>());
            let argv = argv.unwrap_or_default();
            let mut args = argv.iter().skip(1);
            let mut shown = vec![];
            while let Some(a) = args.next() {
                if a == "-c" { args.next(); } else { shown.push(a.clone()); }
            }
            println!("     {}", shown.join(" "));
        }
    };
    let mut book = None;
    say("the folder is opened for the first time", &mut || book = Some(books.book(&w.root).unwrap()));
    let book = book.unwrap();
    say("look ahead, when a program starts", &mut || book.look_ahead());
    let r = RunId::new();
    say("a turn begins", &mut || book.begins(w.thing, r).unwrap());
    let file = w.root.join("src/0/0/0.ts");
    for what in ["first step on a file", "next step on it"] {
        fs::write(&file, what).unwrap();
        say(what, &mut || book.step(r, None, Some(&file), "x").unwrap());
    }
    for k in 0..3 { fs::write(w.root.join(format!("src/0/0/{}.ts", 10 + k)), "z").unwrap(); }
    say("a step on three files that names none", &mut || book.step(r, None, None, "x").unwrap());
    say("a turn ends", &mut || drop(book.ends(r).unwrap()));
    say("the first look", &mut || drop(book.look(w.thing, Span::Last, "").unwrap()));
    fs::write(&file, "again").unwrap();
    say("a look after one more line", &mut || drop(book.look(w.thing, Span::Last, "").unwrap()));
    say("a look, nothing new", &mut || drop(book.look(w.thing, Span::Last, "").unwrap()));
    w.git(&["commit", "-qam", "Ahead"]);
    fs::write(&file, "ahead").unwrap();
    say("a look with a commit that is not sent", &mut || drop(book.look(w.thing, Span::Last, "").unwrap()));
    for skip in [false, true] {
        if skip { unsafe { std::env::set_var("HUNT_OUT", "1") } }
        see(if skip { "  without what a push would send" } else { "  such a look" }, 9, |k| {
            fs::write(&file, format!("more {k} {skip}")).unwrap();
            book.look(w.thing, Span::Last, "").unwrap();
        });
        unsafe { std::env::remove_var("HUNT_OUT") }
    }
    say("the pull request, asked with the tab", &mut || drop(book.pull(true)));
    say("the open pull requests", &mut || drop(book.pulls()));
    say("the branches at the foot", &mut || drop(book.names()));
}

/// Which new files have an old name in other letters: 64 at a time as today, or the whole list once.
#[test]
#[ignore = "numbers"]
fn k_crossover() {
    for n in [1_000, 20_000, 100_000] {
        let w = repo(n, &[]);
        let git = nova_changes::Program::new(nova_changes::find("git").unwrap(), &w.root);
        let mid = |f: &mut dyn FnMut()| {
            let mut all: Vec<f64> = (0..9).map(|_| { let s = Instant::now(); f(); s.elapsed().as_secs_f64() * 1e3 }).collect();
            all.sort_by(f64::total_cmp);
            format!("{:.1} ({:.1} to {:.1})", all[4], all[0], all[8])
        };
        for m in [1, 16, 64, 128, 256] {
            let fresh: Vec<String> = (0..m).map(|k| format!("new/{k}/Some{k}.ts")).collect();
            let chunks = mid(&mut || {
                for some in fresh.chunks(64) {
                    let mut ask = ["--no-literal-pathspecs", "ls-files", "-z", "--"].map(String::from).to_vec();
                    ask.extend(some.iter().map(|p| format!(":(icase,literal){p}")));
                    git.run(&ask, b"").unwrap();
                }
            });
            let whole = mid(&mut || {
                let out = git.run(&["ls-files", "-z"], b"").unwrap();
                let low: std::collections::HashSet<_> = fresh.iter().map(|p| p.to_lowercase()).collect();
                let found = out.split(|b| *b == 0).filter_map(|p| std::str::from_utf8(p).ok()).filter(|p| low.contains(&p.to_lowercase())).count();
                assert_eq!(found, 0);
            });
            println!("crossover: {n} tracked, {m} new: {} git {chunks} ms, whole list 1 git {whole} ms", fresh.chunks(64).count());
        }
    }
}
