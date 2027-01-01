//! A day that a builder can replay, including just the presses needed to break it.
#![forbid(unsafe_code)]

mod arrival;
mod budget;
mod cases;
mod catalog {
    use nova_desk::Command;
    use nova_model::{
        Act, DoAccount, DoBatch, DoControl, DoDoor, Get, Up, Want,
        brain::{AskBrain, DoFeed, DoTalk},
        changes::{AskChanges, DoChanges},
        plans::{DoPlan, Set},
        rooms::{DoRoom, Share},
        routines::DoRoutine,
        servers::{AskServer, DoServer},
        terminal::TerminalUp,
        waiting::DoWaiting,
        wrote::DoLetter,
    };
    include!(concat!(env!("OUT_DIR"), "/verbs.rs"));
}
mod check;
mod company;
mod draft;
mod errand;
mod finger;
mod guest;
mod handoff;
mod home;
mod inbox;
mod inputs;
mod order;
mod pairs;
mod person;
mod plan;
mod planning;
mod play;
mod pocket;
mod reading;
mod round;
mod shelf;
mod storefront;
mod stream;
// The window of a phone keeps more than the presses need.
#[allow(dead_code, unused_imports)]
#[path = "../../nova-road/src/tab.rs"]
mod tab;
mod till;
mod visit;
mod weather;
mod wire;
mod world;
use weather::Weather;

// The private network, the cold reader and the in-memory device store of the tests of nova-road.
#[allow(dead_code)]
#[path = "../../nova-road/tests/simulated/net.rs"]
mod net;
#[path = "../../nova-road/tests/support/mod.rs"]
mod support;
#[allow(dead_code)]
#[path = "../../nova-road/tests/simulated/window.rs"]
mod window;

use play::{Step, steps};
use std::{
    collections::BTreeSet,
    process::ExitCode,
    sync::atomic::{AtomicBool, Ordering},
};

#[derive(Debug)]
struct Issue {
    kind: &'static str,
    detail: String,
}

type Result<T> = std::result::Result<T, Issue>;

fn issue(kind: &'static str, detail: impl Into<String>) -> Issue {
    Issue { kind, detail: detail.into() }
}

fn setup(error: impl std::fmt::Display) -> Issue {
    issue("setup", error.to_string())
}

fn clock<T>(future: impl Future<Output = Result<T>>) -> Result<T> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .max_blocking_threads(2)
        .enable_all()
        .start_paused(true)
        .build()
        .map_err(setup)?;
    rt.block_on(future)
}

/// The same beside a real program that lives on. On Windows Tokio listens to one on its threads for blocking work, two for
/// each, and while one of those is at work the paused clock stands. There real time moves it on, five times as fast.
fn clock_beside<T>(future: impl Future<Output = Result<T>>) -> Result<T> {
    if !cfg!(windows) {
        return clock(future);
    }
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().start_paused(true).build().map_err(setup)?;
    let (tell, mut real) = tokio::sync::mpsc::unbounded_channel();
    std::thread::spawn(move || {
        while tell.send(()).is_ok() {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    });
    rt.block_on(async {
        tokio::pin!(future);
        loop {
            tokio::select! {
                biased;
                done = &mut future => return done,
                _ = real.recv() => {}
            }
            // It cannot be moved while it runs by itself.
            if !RUNS.load(Ordering::Relaxed) {
                tokio::time::advance(std::time::Duration::from_millis(5)).await;
            }
        }
    })
}

static RUNS: AtomicBool = AtomicBool::new(false);

/// Real time, for a program that starts.
fn real_time(on: bool) {
    RUNS.store(on, Ordering::Relaxed);
    if on { tokio::time::resume() } else { tokio::time::pause() }
}

// Remove chunks first, then keep removing single presses until no deletion keeps this failure.
fn shrink<T: Copy>(mut all: Vec<T>, mut fails: impl FnMut(&[T]) -> Result<bool>) -> Result<Vec<T>> {
    let mut width = all.len().div_ceil(2);
    while width > 0 {
        let mut at = 0;
        while at < all.len() {
            let end = (at + width).min(all.len());
            let part: Vec<_> = all[..at].iter().chain(&all[end..]).copied().collect();
            if fails(&part)? {
                all = part;
                at = 0;
            } else {
                at += width;
            }
        }
        width /= 2;
    }
    Ok(all)
}

// One unstable observation must not trigger a long search through unrelated presses.
// Keep the command for the first inconsistent replay, including an intermediate cut.
fn repeat<T: Copy>(
    all: Vec<T>,
    why: &Issue,
    mut play: impl FnMut(&[T]) -> Result<()>,
    command: impl Fn(&[T]) -> String,
) -> Result<Vec<T>> {
    let mut matches = |trial: &[T]| match play(trial) {
        Err(r) if r.kind == why.kind && r.detail == why.detail => Ok(()),
        Err(r) => Err(format!("found {} {}", r.kind, r.detail)),
        Ok(()) => Err("passed".to_owned()),
    };
    let changed = |stage: &str, words: String, trial: &[T]| {
        issue("player", format!("{stage} replay {words}\ncheck {}", command(trial)))
    };
    for _ in 0..2 {
        matches(&all).map_err(|r| changed("original", r, &all))?;
    }
    let short = shrink(all, |trial| {
        if matches(trial).is_err() {
            return Ok(false);
        }
        matches(trial).map_err(|r| changed("candidate", r, trial))?;
        Ok(true)
    })?;
    for _ in 0..2 {
        matches(&short).map_err(|r| changed("short", r, &short))?;
    }
    Ok(short)
}

fn ids(short: &[Step]) -> String {
    if short.is_empty() {
        return "-".into();
    }
    short.iter().map(|s| s.index.to_string()).collect::<Vec<_>>().join(",")
}

fn controls() -> Result<()> {
    let paired = clock(world::Paired::new(true))?;
    let seed = 17;
    let steps = company::steps(seed);
    let play = |sample: &[Step], fault: &str| clock(company::run(&paired, seed, sample, fault, false, Weather::Cut));
    play(&steps, "clean")?;
    for fault in company::FAULTS {
        let catches = |sample: &[Step]| play(sample, fault).is_err_and(|why| why.kind == fault);
        for _ in 0..2 {
            match play(&steps, fault) {
                Err(why) if why.kind == fault => {}
                Err(why) => return Err(issue("control", format!("{fault} raised {why:?}"))),
                Ok(()) => return Err(issue("control", format!("missed {fault}"))),
            }
        }
        let short = shrink(steps.clone(), |trial| Ok(catches(trial)))?;
        if short.is_empty() || !catches(&short) {
            return Err(issue("control", format!("{fault} did not repeat")));
        }
        play(&short, "clean")?;
        println!("caught {fault} minimal={} replay nova-play company {seed} {fault} {}", short.len(), ids(&short));
    }
    println!("{} controls passed", company::FAULTS.len());
    Ok(())
}

fn run(mode: &str, seed: u64, fault: &str, keep: Option<&str>) -> ExitCode {
    let many = mode != "day";
    let mut all = if many { company::steps(seed) } else { steps(seed) };
    if mode == "voices" && keep == Some("mine") {
        all.retain(|s| s.who != world::GUEST && matches!(s.verb, catalog::Verb::Say | catalog::Verb::PhoneSend));
    } else if let Some(keep) = keep {
        let ids: Option<BTreeSet<_>> = keep.split(',').filter(|n| *n != "-").map(|n| n.parse::<usize>().ok()).collect();
        let Some(ids) = ids.filter(|ids| ids.iter().all(|&n| n < all.len())) else {
            eprintln!("Invalid press number");
            return ExitCode::from(2);
        };
        all.retain(|s| ids.contains(&s.index));
    }
    let kinds = all.iter().map(|s| s.verb).collect::<BTreeSet<_>>().len();
    let devices = if many { "hosts=3 desks=3 phone=1 guest=1" } else { "hosts=2 desks=2" };
    println!("seed={seed} {devices} kinds={kinds} presses={}", all.len());
    let paired = match clock(world::Paired::new(many)) {
        Ok(paired) => paired,
        Err(why) => {
            eprintln!("FAIL {} {}", why.kind, why.detail);
            return ExitCode::from(2);
        }
    };
    let weather = Weather::named(fault).unwrap_or(Weather::Cut);
    let plant = if mode == "weather" { "clean" } else { fault };
    let day = |sample: &[Step]| {
        if many {
            clock(company::run(&paired, seed, sample, plant, mode == "voices", weather))
        } else {
            clock(play::run(&paired, seed, sample, fault))
        }
    };
    let Err(why) = day(&all) else {
        println!("PASS");
        return ExitCode::SUCCESS;
    };
    eprintln!("FAIL {} {}", why.kind, why.detail);
    if why.kind == "setup" {
        return ExitCode::from(2);
    }
    if probe() {
        return ExitCode::FAILURE;
    }
    let fails = |sample: &[Step]| day(sample).is_err_and(|again| again.kind == why.kind);
    if !fails(&all) {
        eprintln!("Unrepeatable. Check the player first.");
        return ExitCode::from(2);
    }
    let short = shrink(all, |trial| Ok(fails(trial))).expect("infallible trial");
    if !fails(&short) {
        eprintln!("The shortened day did not repeat");
        return ExitCode::from(2);
    }
    let ids = ids(&short);
    println!("minimal={}", short.len());
    for step in short {
        println!("  {} window {} on {} {:?}", step.index, step.who, step.home, step.verb);
    }
    println!("replay nova-play {mode} {seed} {fault} {ids}");
    ExitCode::FAILURE
}

fn weather(seed: u64) -> Result<()> {
    let paired = clock(world::Paired::new(true))?;
    let steps = company::steps(seed);
    let mut failed = vec![];
    for (name, day) in Weather::ALL {
        match clock(company::run(&paired, seed, &steps, "clean", false, day)) {
            Ok(()) => println!("{name} PASS"),
            Err(why) => {
                eprintln!("{name} FAIL {} {} | nova-play weather {seed} {name}", why.kind, why.detail);
                failed.push(name);
            }
        }
    }
    if !failed.is_empty() {
        return Err(issue("weather", failed.join(", ")));
    }
    println!("{} days passed", Weather::ALL.len());
    Ok(())
}

// A bounded sweep measures one attempt. The printed command without
// "probe" runs the same check with replay and reduction.
fn probe() -> bool {
    std::env::args_os().nth(1).is_some_and(|s| s == "probe")
}
/// What each thread of the real engine has. Here all of a day runs on one, and the first one of a program has half of that
/// on Windows and four times as much on Linux.
const STACK: usize = 2 << 20;

fn main() -> ExitCode {
    match std::thread::Builder::new().stack_size(STACK).spawn(program).map(std::thread::JoinHandle::join) {
        Ok(Ok(code)) => code,
        Ok(Err(panic)) => std::panic::resume_unwind(panic),
        Err(why) => {
            eprintln!("setup {why}");
            ExitCode::from(2)
        }
    }
}

fn program() -> ExitCode {
    let args: Vec<_> = std::env::args().skip(1 + usize::from(probe())).collect();
    if args.len() == 2
        && args[0] == "cases"
        && let Ok(seed) = args[1].parse()
    {
        cases::list(seed);
        return ExitCode::SUCCESS;
    }
    if let Some(day) = cases::DAYS.iter().find(|d| args.first().is_some_and(|s| s == d.name)) {
        return person::run(&args, day.cases, day.count, day.play);
    }
    if args.first().is_some_and(|s| matches!(s.as_str(), "round" | "tour" | "trace")) {
        return round::run(&args);
    }
    if args.first().is_some_and(|s| s == "pretend-server") {
        return shelf::fixture(args);
    }
    if args.first().is_some_and(|s| s == "pretend-mcp") {
        return nova_mcp::program(args.into_iter().skip(1));
    }
    if args == ["counter"] {
        println!("till ready");
        for line in std::io::stdin().lines().take(16) {
            let Ok(line) = line else { break };
            println!("received {line}");
            if line == "close" {
                break;
            }
        }
        return ExitCode::SUCCESS;
    }
    if args == ["pairs"] || args == ["pairs", "--csv"] {
        return match pairs::report(std::io::stdin().lock(), args.len() == 2) {
            Ok(()) => ExitCode::SUCCESS,
            Err(why) => {
                eprintln!("{}", why.detail);
                ExitCode::from(2)
            }
        };
    }
    if args == ["catalog"] {
        for key in nova_desk::KEYS {
            assert!(catalog::Verb::ALL.contains(&catalog::Verb::command(&key.1)));
        }
        for verb in catalog::Verb::ALL {
            println!("{verb:?}");
        }
        return ExitCode::SUCCESS;
    }
    let days = if args.len() == 2 && args[0] == "weather" { args[1].parse::<u64>().ok() } else { None };
    let budget = match args.as_slice() {
        [name] if name == "budget" => Some([17, 18, 19]),
        [name, seed] if name == "budget" => seed.parse().ok().map(|seed| [seed; 3]),
        _ => None,
    };
    if args == ["controls"] || budget.is_some() || days.is_some() {
        let check = if let Some(seeds) = budget { budget::check(seeds) } else { days.map_or_else(controls, weather) };
        return match check {
            Ok(()) => ExitCode::SUCCESS,
            Err(why) => {
                eprintln!("FAIL {} {}", why.kind, why.detail);
                ExitCode::FAILURE
            }
        };
    }
    let fault = args.get(2).map_or("clean", String::as_str);
    if (2..=4).contains(&args.len())
        && (args[0] == "day" && matches!(fault, "clean" | "lost")
            || args[0] == "weather" && Weather::named(fault).is_some()
            || args[0] == "voices" && matches!(fault, "clean" | "author")
            || args[0] == "company" && (fault == "clean" || company::FAULTS.contains(&fault)))
        && let Ok(seed) = args[1].parse()
    {
        run(&args[0], seed, fault, args.get(3).map(String::as_str))
    } else {
        eprintln!(
            "Usage: nova-play pairs [--csv] | catalog | cases SEED | budget [SEED] | controls | (day|company|voices|weather) SEED [FAULT [PRESS,...]]"
        );
        ExitCode::from(2)
    }
}
