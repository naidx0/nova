//! Idle cost (handoff-speed.md): a file watcher at rest wakes nothing. notify's Windows loop waited in 100 ms slices,
//! ten wakeups a second on its own thread for the life of the app (the usage tail always has one); it now waits on its
//! semaphore until a command or a change arrives (vendor/notify, vendor/README.md). Nov 25 2026, release app at rest on
//! a throwaway profile: `notify-rs windows loop` 9.97 context switches a second before.
#![cfg(windows)]

use notify::{RecursiveMode, Watcher};
use std::time::Duration;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, Thread32First, Thread32Next, TH32CS_SNAPTHREAD, THREADENTRY32};
use windows::Win32::System::Threading::{GetCurrentProcessId, GetThreadDescription, OpenThread, THREAD_QUERY_LIMITED_INFORMATION};
use windows::Win32::System::WindowsProgramming::QueryThreadCycleTime;

/// This process's threads named `name`, opened for reading their cycle time.
fn threads_named(name: &str) -> Vec<HANDLE> {
    let mut out = vec![];
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0).unwrap();
        let mut e = THREADENTRY32 { dwSize: std::mem::size_of::<THREADENTRY32>() as u32, ..Default::default() };
        let mut more = Thread32First(snap, &mut e).is_ok();
        while more {
            if e.th32OwnerProcessID == GetCurrentProcessId() {
                if let Ok(h) = OpenThread(THREAD_QUERY_LIMITED_INFORMATION, false, e.th32ThreadID) {
                    match GetThreadDescription(h) {
                        Ok(d) if d.to_string().unwrap_or_default() == name => out.push(h),
                        _ => CloseHandle(h).unwrap(),
                    }
                }
            }
            more = Thread32Next(snap, &mut e).is_ok();
        }
        CloseHandle(snap).unwrap();
    }
    out
}

fn cycles(h: HANDLE) -> u64 {
    let mut c = 0;
    unsafe { QueryThreadCycleTime(h, &mut c).unwrap() };
    c
}

#[test]
fn a_watcher_at_rest_never_runs_its_loop() {
    let dir = std::env::temp_dir().join(format!("nova-idle-watcher-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    let mut w = notify::recommended_watcher(move |e| {
        let _ = tx.send(e);
    })
    .unwrap();
    w.watch(&dir, RecursiveMode::Recursive).unwrap();
    let looped = threads_named("notify-rs windows loop");
    assert_eq!(looped.len(), 1, "the watcher's one loop thread");
    // Settled after the watch was added, then half a second of nothing: a loop that wakes on a timer runs five times.
    std::thread::sleep(Duration::from_millis(200));
    let before = cycles(looped[0]);
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(cycles(looped[0]), before, "the loop ran with nothing to do");
    // Control: a change still arrives, so the loop is waiting, not gone.
    std::fs::write(dir.join("a.txt"), "x").unwrap();
    assert!(rx.recv_timeout(Duration::from_secs(5)).is_ok(), "a change is heard at rest");
    assert!(cycles(looped[0]) > before, "and the loop ran for it");
    // A command still reaches it: unwatch answers, and drop stops the thread.
    w.unwatch(&dir).unwrap();
    drop(w);
    unsafe { CloseHandle(looped[0]).unwrap() };
    let _ = std::fs::remove_dir_all(&dir);
}
