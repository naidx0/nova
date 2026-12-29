//! What pages cost: the steps of an agent, one page just loaded, twenty asleep. Counts the private memory of the engine's own
//! processes, and the processor time they use in ten seconds.

use std::collections::HashMap;
use std::time::Duration;

use crate::world::World;
use nova_pages::*;
use windows::Win32::Foundation::{CloseHandle, FILETIME};
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::ProcessStatus::*;
use windows::Win32::System::Threading::*;

const PAGES: usize = 20;

/// How many processes the engine has, their private and their resident memory in MB, their processor time in ms.
fn cost() -> (usize, f64, f64, f64) {
    // SAFETY: a snapshot and plain questions about our own children.
    unsafe {
        let all = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).expect("a list");
        let mut one = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut above = HashMap::new();
        let mut more = Process32FirstW(all, &mut one).is_ok();
        while more {
            above.insert(one.th32ProcessID, one.th32ParentProcessID);
            more = Process32NextW(all, &mut one).is_ok();
        }
        let _ = CloseHandle(all);
        let me = std::process::id();
        let mine = |mut id: u32| {
            for _ in 0..5 {
                match above.get(&id) {
                    Some(up) if *up == me => return true,
                    Some(up) => id = *up,
                    None => return false,
                }
            }
            false
        };
        let (mut count, mut private, mut resident, mut busy) = (0, 0.0, 0.0, 0.0);
        for id in above.keys().copied().filter(|id| mine(*id)) {
            let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id) else { continue };
            let mut memory = PROCESS_MEMORY_COUNTERS_EX::default();
            let size = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
            let _ = GetProcessMemoryInfo(process, (&raw mut memory).cast(), size);
            let mut times = [FILETIME::default(); 4];
            let [a, b, c, d] = &mut times;
            let _ = GetProcessTimes(process, a, b, c, d);
            let _ = CloseHandle(process);
            let ticks = |t: &FILETIME| (u64::from(t.dwHighDateTime) << 32 | u64::from(t.dwLowDateTime)) as f64 / 1e4;
            count += 1;
            private += memory.PrivateUsage as f64 / 1048576.0;
            resident += memory.WorkingSetSize as f64 / 1048576.0;
            busy += ticks(&times[2]) + ticks(&times[3]);
        }
        (count, private, resident, busy)
    }
}

pub fn main() {
    let data = tempfile::tempdir().expect("a folder");
    let w = World::new(data.path());
    let print = |what: &str| {
        let before = cost();
        w.wait(Duration::from_secs(10));
        let after = cost();
        println!(
            "{what:<28} {:>3} processes  {:>6.0} MB private  {:>6.0} MB resident  {:>5.2}% of a core",
            after.0,
            after.1,
            after.2,
            (after.3 - before.3) / 100.0
        );
    };
    let quick = w.open_as(Profile::Mine, "/count");
    let time = |what: &str, program: &str| {
        let started = std::time::Instant::now();
        w.does(quick, program);
        println!("{what:<28} {:?} each", started.elapsed() / 20);
    };
    time("a look", "for (let n = 0; n < 20; n++) look()");
    time("a press", "for (let n = 0; n < 20; n++) press('Add')");
    time("ten letters typed", "for (let n = 0; n < 20; n++) type('Note', 'ten lettrs')");
    w.pages.close(quick);
    let first = w.open_as(Profile::Mine, "/heavy?0");
    print("one page, just loaded");
    let pages: Vec<_> = (1..PAGES).map(|n| w.open_as(Profile::Mine, &format!("/heavy?{n}"))).collect();
    println!("{PAGES} pages opened");
    w.until("their sleep", || {
        let heard = |id| w.heard(id, |n| *n == News::Asleep(true));
        heard(first) && pages.iter().all(|id| heard(*id))
    });
    w.wait(Duration::from_secs(5));
    w.news.borrow_mut().clear();
    print("all asleep");
    let ticks = w.news.borrow().iter().filter(|(_, n)| matches!(n, News::Title(_))).count();
    println!("their clocks ticked {ticks} times in these ten seconds");
    print("the same a little later");
    let started = std::time::Instant::now();
    assert_eq!(w.does(pages[3], r#"return readAll("tr").length"#), "2000");
    println!("one woken and read after {:?}", started.elapsed());
}
