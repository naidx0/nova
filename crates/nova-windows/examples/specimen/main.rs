//! `specimen <old|bare|page> <log> [--title words] [--at x,y] [--size w,h] [--rows n]`: a window with one of everything, and
//! a line in the log for each thing that was really done to it, with the time.
//!
//! `old` has the controls of Windows itself. `bare` paints everything by itself and has no tree. `page` is a browser, as
//! in Electron. Sending one `WM_APP` with a number of milliseconds makes it hang for so long, and `old` goes with
//! `WM_APP + 1` to another place among the windows, and after `WM_APP + 2` it pushes to the front when it saves.

#![cfg_attr(not(windows), allow(unused))]

#[cfg(windows)]
mod bare;
#[cfg(windows)]
mod old;
#[cfg(windows)]
mod page;

#[cfg(windows)]
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let after = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned();
    let pair = |name: &str, usual: (i32, i32)| {
        let Some(words) = after(name) else { return usual };
        let mut parts = words.split(',').filter_map(|p| p.parse().ok());
        (parts.next().unwrap_or(usual.0), parts.next().unwrap_or(usual.1))
    };
    let how = common::How {
        log: args.get(1).expect("a log").into(),
        title: after("--title").unwrap_or_else(|| "Specimen".into()),
        at: pair("--at", (120, 120)),
        size: pair("--size", (620, 640)),
        rows: after("--rows").and_then(|n| n.parse().ok()).unwrap_or(40),
    };
    match args[0].as_str() {
        "old" => old::run(how),
        "bare" => bare::run(how),
        "page" => page::run(how),
        other => panic!("there is no {other}"),
    }
}

#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
mod common {
    use std::fs::File;
    use std::io::Write;
    use std::path::PathBuf;
    use std::sync::{Mutex, OnceLock};

    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::Performance::QueryPerformanceCounter;
    use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};
    use windows::Win32::UI::WindowsAndMessaging::*;
    use windows::core::HSTRING;

    pub struct How {
        pub log: PathBuf,
        pub title: String,
        pub at: (i32, i32),
        pub size: (i32, i32),
        pub rows: usize,
    }

    static LOG: OnceLock<Mutex<File>> = OnceLock::new();

    /// One line with the time, in the same ticks as every other program of this computer.
    pub fn log(words: &str) {
        let mut now = 0;
        // SAFETY: only writes the number.
        let _ = unsafe { QueryPerformanceCounter(&mut now) };
        let mut file = LOG.get().expect("a log").lock().expect("the log");
        writeln!(file, "{now} {words}").expect("a line");
    }

    pub fn window(how: &How, class: &HSTRING, style: WINDOW_STYLE, menu: Option<HMENU>) -> HWND {
        LOG.get_or_init(|| Mutex::new(File::create(&how.log).expect("the log")));
        // SAFETY: a plain window of this thread. It never comes to the front by itself.
        unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let title = HSTRING::from(&how.title);
            let (x, y) = how.at;
            let (w, h) = how.size;
            CreateWindowExW(WINDOW_EX_STYLE(0), class, &title, style, x, y, w, h, None, menu, None, None)
                .expect("a window")
        }
    }

    pub fn live(window: HWND) {
        // SAFETY: this thread's own window.
        let _ = unsafe { ShowWindow(window, SW_SHOWNOACTIVATE) };
        log("ready");
        turn(window);
    }

    pub fn turn(window: HWND) {
        let mut message = MSG::default();
        // SAFETY: the loop of this thread's own window.
        unsafe {
            while GetMessageW(&mut message, None, 0, 0).as_bool() {
                // A dialog of its own hears its keys itself.
                let top = Some(GetAncestor(message.hwnd, GA_ROOT)).filter(|top| !top.is_invalid()).unwrap_or(window);
                if !IsDialogMessageW(top, &message).as_bool() {
                    let _ = TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
            }
        }
    }

    /// `works`: it hears nothing because it has so much to do.
    pub fn hang(ms: usize, works: bool) {
        log("hangs");
        let until = std::time::Instant::now() + std::time::Duration::from_millis(ms as u64);
        while std::time::Instant::now() < until {
            if works {
                std::hint::spin_loop()
            } else {
                std::thread::sleep(until.saturating_duration_since(std::time::Instant::now()))
            }
        }
        log("lives again");
    }
}
