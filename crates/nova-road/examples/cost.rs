//! MEASURING ONLY: cargo run --release -p nova-road --example cost -- sessions|talk|answer [size..]
#![allow(dead_code, clippy::unwrap_used)]
#[path = "../src/cost.rs"]
mod cost;
#[path = "../src/tab.rs"]
mod tab;
use cost::Cost;
use std::{hint::black_box, time::Instant};

const TIMES: usize = 9;

fn mid(mut all: Vec<f64>) -> String {
    all.sort_by(f64::total_cmp);
    format!("{:.3} ({:.3}..{:.3})", all[all.len() / 2], all[0], all[all.len() - 1])
}
fn time<T>(all: &mut Vec<f64>, does: impl FnOnce() -> T) -> T {
    let t = Instant::now();
    let out = black_box(does());
    all.push(t.elapsed().as_secs_f64() * 1e3);
    out
}
fn runs(name: &str, it: &mut Cost, does: impl Fn(&mut Cost)) {
    does(it);
    println!("  {name}: the desk says {:?}", it.told());
    it.turn();
    let (mut hear, mut take, mut view, mut news, mut whole, mut bytes) = (vec![], vec![], vec![], vec![], vec![], vec![]);
    for _ in 0..TIMES {
        time(&mut whole, || {
            time(&mut hear, || does(it));
            time(&mut take, || it.takes());
            let v = time(&mut view, || it.view());
            bytes.push(time(&mut news, || it.news(v)).len());
        });
    }
    bytes.sort_unstable();
    println!("    ALL {} = hear {} + take {} + view {} + news {}; {} bytes", mid(whole), mid(hear), mid(take), mid(view), mid(news), bytes[TIMES / 2]);
}
fn parts(it: &mut Cost) {
    for (which, name) in ["sessions", "rows", "copy", "left", "settled", "rest"].into_iter().enumerate() {
        let (mut all, mut n) = (vec![], 0);
        for _ in 0..TIMES {
            n = time(&mut all, || it.part(which));
        }
        print!("    part {name} [{n}] {};", mid(all));
    }
    println!();
}
fn quick(name: &str, it: &mut Cost, which: usize, does: impl Fn(&mut Cost)) {
    it.turn();
    let (mut all, mut bytes) = (vec![], 0);
    for _ in 0..TIMES {
        time(&mut all, || {
            does(it);
            it.takes();
            bytes = it.quick(which).len();
        });
    }
    println!("    CEILING {name}: {}; {bytes} bytes", mid(all));
}
const MORE: &str = "twenty letters more ";
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args[0] == "names" {
        // The paths come by the input, a line each: git ls-files | cost names
        let paths: Vec<String> = std::io::stdin().lines().map(Result::unwrap).collect();
        let words = Cost::names(paths.clone());
        let mut all = vec![];
        for _ in 0..TIMES {
            assert!(time(&mut all, || Cost::reads(&words)));
        }
        println!("{} files: {} bytes, read by the phone's desk natively in {} ms", paths.len(), words.len(), mid(all));
        for (minutes, sends, sign) in [(1, 40, false), (10, 40, false), (10, 40, true)] {
            let asked = Cost::new(100, 40, 1_000).types(minutes * 240, sends, sign, &paths);
            println!("  {minutes} min of typing, a message each {sends} letters ({} messages), {} @: asked {asked} times", minutes * 240 / sends, if sign { "one" } else { "no" });
        }
        return;
    }
    let sizes: Vec<usize> = args[1..].iter().map(|it| it.parse().unwrap()).collect();
    println!("ms, middle (least..most) of {TIMES}");
    for size in sizes {
        let (sessions, talk, answer) = match &*args[0] {
            "sessions" => (size, 40, 1_000),
            "talk" => (100, size as u64, 1_000),
            _ => (100, 40, size),
        };
        let t = Instant::now();
        let mut it = Cost::new(sessions, talk, answer);
        let made = t.elapsed().as_millis();
        let t = Instant::now();
        let first = it.turn();
        println!("== {sessions} sessions, talk {talk}, answer {answer}: made {made} ms, first turn {} ms {} bytes, {} rows shown", t.elapsed().as_millis(), first.len(), it.desk.rows(cost::session(0)));
        let v: serde_json::Value = serde_json::from_str(&first).unwrap();
        println!("  reach {}, owner {}, last row {:.300}", v["view"]["reach"], v["view"]["owner"], v["view"]["rows"]["fresh"].as_array().unwrap().iter().map(|r| r.to_string()).collect::<Vec<_>>().join("\n    "));
        parts(&mut it);
        runs("one piece", &mut it, |it| it.grow(MORE));
        runs("one step of another session", &mut it, Cost::step);
        runs("one letter", &mut it, Cost::letter);
        quick("piece, only its row", &mut it, 0, |it| it.grow(MORE));
        quick("piece, only its last part", &mut it, 1, |it| it.grow(MORE));
        quick("step, only its line", &mut it, 2, Cost::step);
        if args[0] == "sessions" {
            let mut whole = vec![];
            for _ in 0..TIMES {
                time(&mut whole, || (0..4).for_each(|n| { it.back(n); it.turn(); }));
            }
            println!("  gone and back, four turns: {}; list of {} sessions still whole", mid(whole), it.part(0));
            it.step();
            let (mut all, mut kept) = (vec![], 0);
            time(&mut all, || { it.bye(); kept = it.takes(); });
            println!("  connection gone: {} ms, keeps {kept} bytes", mid(all));
        }
    }
}
