//! What pages cost on Windows while nobody does anything with them. It measures and claims nothing:
//! `cargo nextest run -p nova-pages --test pages --run-ignored only --no-capture what_pages_cost_at_rest`
//!
//! 1, 5 and 20 pages of the shop of `heavy.rs`, first in front, then out of sight, asleep, and closed again, and how long one
//! takes until it shows again. As it is, and with each of the other ways by itself. The ways take turns, each in a program of
//! its own, so that whatever else runs on the computer hits all of them. Less of it with `NOVA_REST_ROUNDS=1`,
//! `NOVA_REST_PAGES=1,5` and `NOVA_REST_WAYS=0,1`.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use nova_pages::*;
use windows::Win32::Foundation::FILETIME;
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::ProcessStatus::*;
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::*;
use windows::core::Owned;

use crate::world;
use crate::world::{Room, World};

const NAME: &str = "rest::what_pages_cost_at_rest";
/// The name, and the words for the engine.
const WAYS: [(&str, &str); 3] = [
    ("as it is", ""),
    ("no spare renderer", "--disable-features=SpareRendererForSitePerProcess"),
    ("no background networking", "--disable-background-networking"),
];
const STANDS: [&str; 6] =
    ["in front", "out of sight", "out of sight, 20 s later", "asleep", "asleep, 20 s later", "closed"];
/// So often only the first page is opened, for each way.
const STARTS: usize = 10;
/// So long the processor is watched.
const WATCHES: Duration = Duration::from_secs(5);

/// The programs of the engine that belong to this test, with all that they started.
fn programs() -> Vec<u32> {
    let mut all = vec![];
    // SAFETY: a snapshot of what runs, closed at the end.
    unsafe {
        let list = Owned::new(CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).expect("a list"));
        let mut one = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(*list, &mut one).is_ok();
        while more {
            let name = String::from_utf16_lossy(&one.szExeFile);
            all.push((one.th32ProcessID, one.th32ParentProcessID, name.starts_with("msedgewebview2")));
            more = Process32NextW(*list, &mut one).is_ok();
        }
    }
    let mut ours = vec![std::process::id()];
    let mut at = 0;
    while at < ours.len() {
        let by = ours[at];
        ours.extend(all.iter().filter(|it| it.1 == by && it.2).map(|it| it.0));
        at += 1;
    }
    ours.split_off(1)
}

/// Memory that no other program shares, as the Task Manager counts it, all that they asked for, both in MB, and seconds of
/// the processor so far.
fn takes(all: &[u32]) -> (f64, f64, f64) {
    let mut sum = (0.0, 0.0, 0.0);
    for id in all {
        // SAFETY: a program that may be gone by now, and numbers that live until each call returns.
        unsafe {
            let Ok(it) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, *id) else { continue };
            let it = Owned::new(it);
            let mut memory = PROCESS_MEMORY_COUNTERS_EX2::default();
            GetProcessMemoryInfo(*it, (&raw mut memory).cast(), size_of_val(&memory) as u32).expect("its memory");
            sum.0 += memory.PrivateWorkingSetSize as f64 / 1048576.0;
            sum.1 += memory.PrivateUsage as f64 / 1048576.0;
            let [mut from, mut to, mut system, mut own] = [FILETIME::default(); 4];
            GetProcessTimes(*it, &mut from, &mut to, &mut system, &mut own).expect("its time");
            for time in [system, own] {
                sum.2 += (u64::from(time.dwHighDateTime) << 32 | u64::from(time.dwLowDateTime)) as f64 / 1e7;
            }
        }
    }
    sum
}

/// MB that the whole computer has free.
fn free() -> f64 {
    let mut is = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    // SAFETY: it lives until the call returns, and says how large it is.
    unsafe { GlobalMemoryStatusEx(&mut is) }.expect("the memory");
    is.ullAvailPhys as f64 / 1048576.0
}

fn list(name: &str, all: &[usize]) -> Vec<usize> {
    let said = std::env::var(name).ok();
    said.map_or(all.to_vec(), |it| it.split(',').map(|it| it.parse().expect("a number")).collect())
}

/// One way, from an engine that does not run to its end.
fn one(way: usize) {
    let (_data, w) = world();
    let room = Room::new(w.window);
    let place = || room.place([0, 0, 1000, 800], 1.0, false);
    let says = |many: usize, stands: &str, away: usize| {
        let all = programs();
        let before = takes(&all);
        let began = Instant::now();
        w.wait(WATCHES);
        let after = takes(&all);
        let percent = (after.2 - before.2) / began.elapsed().as_secs_f64() * 100.0;
        println!(
            "REST|{way}|{many}|{stands}|{:.1}|{:.1}|{percent:.2}|{}|{away}|{:.0}",
            after.0,
            after.1,
            programs().len(),
            free()
        );
    };
    // Small, so that it is the engine that one waits for and not the page.
    let began = Instant::now();
    let first = w.open_as(Profile::Mine, "/count");
    println!("FIRST|{way}|{:.1}", began.elapsed().as_secs_f64() * 1000.0);
    if std::env::var_os("NOVA_REST_FIRST").is_some() {
        return;
    }
    assert!(WAYS[way].1.is_empty() || w.engine_says(WAYS[way].1), "the engine was told");
    w.pages.close(first);
    let back = |many: usize, stands: &str, page: PageId| {
        w.clear();
        let began = Instant::now();
        w.pages.place(page, place());
        w.pages.watch(page, Some(Watch { wide: 400, high: 300, every: Duration::from_millis(100) }));
        w.until("the page to show", || w.heard(page, |n| matches!(n, News::Seen { .. })));
        println!("BACK|{way}|{many}|{stands}|{:.1}", began.elapsed().as_secs_f64() * 1000.0);
        w.pages.watch(page, None);
    };
    for many in list("NOVA_REST_PAGES", &[1, 5, 20]) {
        let pages: Vec<_> = (0..many)
            .map(|n| {
                let page = w.pages.open(Profile::Mine, &w.site.at(&format!("/heavy/c{n}")));
                w.pages.place(page, place());
                // One frame of it never comes, so it never says that all is there.
                w.wait(Duration::from_millis(1000));
                page
            })
            .collect();
        let asleep = || pages.iter().filter(|page| w.heard(**page, |n| *n == News::Asleep(true))).count();
        w.wait(Duration::from_secs(3));
        says(many, STANDS[0], 0);
        pages.iter().for_each(|page| w.pages.place(*page, None));
        w.wait(Duration::from_secs(2));
        says(many, STANDS[1], 0);
        // Somebody who only looked at another tab.
        back(many, STANDS[1], pages[many - 1]);
        w.wait(Duration::from_secs(1));
        w.pages.place(pages[many - 1], None);
        w.wait(Duration::from_secs(15));
        says(many, STANDS[2], asleep());
        // One that still loads is not let sleep.
        let end = Instant::now() + Duration::from_secs(90);
        while asleep() < many && Instant::now() < end {
            w.wait(Duration::from_secs(1));
        }
        w.wait(Duration::from_secs(3));
        says(many, STANDS[3], asleep());
        w.wait(Duration::from_secs(15));
        says(many, STANDS[4], asleep());
        back(many, STANDS[4], pages[many - 1]);
        pages.iter().for_each(|page| w.pages.close(*page));
        w.wait(Duration::from_secs(5));
        says(many, STANDS[5], 0);
    }
}

fn middle(mut all: Vec<f64>) -> f64 {
    all.sort_by(f64::total_cmp);
    let half = all.len() / 2;
    if all.len() % 2 == 1 { all[half] } else { (all[half - 1] + all[half]) / 2.0 }
}

#[test]
#[ignore = "it only measures"]
fn what_pages_cost_at_rest() {
    if let Some(way) = std::env::var("NOVA_REST_WAY").ok().and_then(|it| it.parse().ok()) {
        return one(way);
    }
    let rounds = list("NOVA_REST_ROUNDS", &[3])[0];
    let ways = list("NOVA_REST_WAYS", &[0, 1, 2]);
    let run = |way: usize, only_first: bool| {
        let (name, words) = WAYS[way];
        let mut run = std::process::Command::new(std::env::current_exe().expect("this program"));
        run.args(["--exact", NAME, "--ignored", "--nocapture"]).env("NOVA_REST_WAY", way.to_string());
        run.env("NOVA_PAGES_SWITCHES", words);
        if only_first {
            run.env("NOVA_REST_FIRST", "1");
        }
        let done = run.output().expect("it runs");
        let said = String::from_utf8_lossy(&done.stdout).into_owned();
        assert!(done.status.success(), "{name}: {said}\n{}", String::from_utf8_lossy(&done.stderr));
        said
    };
    let mut first = BTreeMap::<usize, Vec<f64>>::new();
    let mut back = BTreeMap::<(usize, String, usize), Vec<f64>>::new();
    let mut found = BTreeMap::<(usize, usize, usize), [Vec<f64>; 6]>::new();
    let mut hears = |said: String| {
        for line in said.lines() {
            // The harness writes the name of the test before the first one.
            let line = ["REST|", "FIRST|", "BACK|"].iter().find_map(|it| line.find(it)).map_or("", |at| &line[at..]);
            let parts: Vec<_> = line.split('|').collect();
            let number = |at: usize| parts[at].parse::<f64>().expect("a number");
            match parts[0] {
                "FIRST" => first.entry(number(1) as usize).or_default().push(number(2)),
                "BACK" => {
                    back.entry((number(2) as usize, parts[3].into(), number(1) as usize)).or_default().push(number(4))
                }
                "REST" => {
                    let stand = STANDS.iter().position(|it| *it == parts[3]).expect("a stand");
                    let into = found.entry((number(2) as usize, stand, number(1) as usize)).or_default();
                    (0..6).for_each(|at| into[at].push(number(at + 4)));
                }
                _ => {}
            }
        }
    };
    // The very first start reads the engine from the disk and counts for nobody.
    run(0, true);
    for turn in 0..STARTS {
        (0..ways.len()).for_each(|at| hears(run(ways[(at + turn) % ways.len()], true)));
    }
    for turn in 0..rounds {
        for at in 0..ways.len() {
            let way = ways[(at + turn) % ways.len()];
            hears(run(way, false));
            eprintln!("round {} of {rounds}: {}", turn + 1, WAYS[way].0);
        }
    }
    println!(
        "Middle of {rounds} rounds. MB is what no other program shares, of all programs of the engine together.\n"
    );
    println!("| way | starts | first page, ms | quickest | slowest |\n|---|---:|---:|---:|---:|");
    for (way, all) in first {
        let ends = (all.iter().copied().fold(f64::MAX, f64::min), all.iter().copied().fold(0.0, f64::max));
        println!("| {} | {} | {:.0} | {:.0} | {:.0} |", WAYS[way].0, all.len(), middle(all), ends.0, ends.1);
    }
    println!("\n| pages | how | way | one shows again after, ms | slowest |\n|---:|---|---|---:|---:|");
    for ((many, stand, way), all) in back {
        let slowest = all.iter().copied().fold(0.0, f64::max);
        println!("| {many} | {stand} | {} | {:.0} | {slowest:.0} |", WAYS[way].0, middle(all));
    }
    println!(
        "\nMB less free: what the whole computer has free once the same pages are closed, less what it had free here.\n"
    );
    println!("| pages | how | way | MB | MB less free | MB asked for | processor, % of a core | programs | asleep |");
    println!("|---:|---|---|---:|---:|---:|---:|---:|---:|");
    for ((many, stand, way), all) in &found {
        let closed = &found[&(*many, STANDS.len() - 1, *way)][5];
        let gone = middle(closed.iter().zip(&all[5]).map(|(closed, here)| closed - here).collect());
        let [mb, asked, percent, programs, asleep, _] = all.clone().map(middle);
        println!(
            "| {many} | {} | {} | {mb:.0} | {gone:.0} | {asked:.0} | {percent:.1} | {programs:.0} | {asleep:.0} |",
            STANDS[*stand], WAYS[*way].0
        );
    }
    println!("\nTaken is what saves 20 MB or more and makes the first page come no more than 50 ms later.");
}

/// What 20 tabs hold that nobody used for a night, and after they went by themselves.
#[test]
#[ignore = "it only measures"]
fn what_twenty_pages_hold_before_and_after_their_tabs_went() {
    let (_data, w) = world();
    w.pages.has_memory(world::roomy);
    let says = |what: &str| {
        w.wait(Duration::from_secs(3));
        let all = programs();
        let (mb, asked, _) = takes(&all);
        println!("20 pages {what}: {mb:.0} MB, {asked:.0} MB asked for, {} programs", all.len());
    };
    let pages: Vec<_> = (0..20).map(|n| w.pages.open(Profile::Mine, &w.site.at(&format!("/heavy/c{n}")))).collect();
    let end = Instant::now() + Duration::from_secs(120);
    let sleeps = |page: &&PageId| w.pages.loses_nothing(**page);
    while pages.iter().filter(sleeps).count() < pages.len() && Instant::now() < end {
        w.wait(Duration::from_secs(1));
    }
    println!("{} of 20 sleep with nothing in them", pages.iter().filter(sleeps).count());
    says("asleep");
    pages.iter().for_each(|page| w.pages.put_away(*page));
    says("put away");
    pages.iter().for_each(|page| w.pages.close(*page));
    says("closed");
}

/// The first page after a start of Nova, as everybody has it each day: each time a new Nova on the same folder. How often does
/// the engine wait for five seconds, and does it with one of these words less?
#[test]
#[ignore = "it only measures"]
fn how_often_the_first_page_of_a_start_waits() {
    const WAYS: [&str; 5] = [
        "",
        "--no-proxy-server",
        "--disable-gpu",
        "--disable-background-networking",
        "--disable-features=SpareRendererForSitePerProcess",
    ];
    let data = tempfile::tempdir().expect("a folder");
    let mut took: [Vec<u128>; 5] = Default::default();
    for turn in 0..=30 {
        for way in (0..WAYS.len()).map(|at| (at + turn) % WAYS.len()) {
            // SAFETY: this test has its process for itself, and no engine runs now.
            unsafe { std::env::set_var("NOVA_PAGES_SWITCHES", WAYS[way]) };
            let w = World::new(data.path());
            let began = Instant::now();
            let page = w.pages.open(Profile::Mine, &w.site.at("/count"));
            w.until("the page", || w.heard(page, |n| matches!(n, News::Loaded { .. })));
            if turn > 0 {
                took[way].push(began.elapsed().as_millis());
            }
            drop(w);
            std::thread::sleep(Duration::from_secs(1));
        }
    }
    for (way, all) in WAYS.iter().zip(&took) {
        let slow = all.iter().filter(|it| **it > 2_000).count();
        println!("EACH '{way}': {slow} of {} took more than two seconds: {all:?}", all.len());
    }
}
