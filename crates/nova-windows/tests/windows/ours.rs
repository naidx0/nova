//! Every press, turn and key that a test sends to a real screen asks here right before. It goes only to a program that the
//! test itself started. On anything else the test ends, nothing is sent, and it says which program it was, never what its
//! window is called. The pages (`nova-pages/examples/show`) take this file, too.

use std::mem::size_of;
use std::time::Duration;

use windows::Win32::Foundation::{CloseHandle, FILETIME, HWND, LPARAM, MAX_PATH, POINT};
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, PWSTR};

/// So long nobody may have touched mouse or keys before a test takes them.
const ALONE: u32 = 10 * 60_000;

/// Does it where the place belongs to us.
pub fn at(place: (i32, i32), does: impl FnOnce()) {
    // SAFETY: a question about a place.
    let under = process(unsafe { WindowFromPoint(POINT { x: place.0, y: place.1 }) });
    assert!(
        started_by_us(under),
        "nothing was pressed: {} lies under the pointer, and this test did not start it",
        kind(under)
    );
    does();
}

/// The same for the mouse where it is.
pub fn at_pointer(does: impl FnOnce()) {
    let mut place = POINT::default();
    // SAFETY: writes one place.
    unsafe { GetCursorPos(&mut place) }.expect("the pointer");
    at((place.x, place.y), does);
}

/// Keys go to the window in front.
pub fn in_front(does: impl FnOnce()) {
    // While the front changes there is none for a moment.
    for _ in 0..50 {
        // SAFETY: a question.
        let front = unsafe { GetForegroundWindow() };
        if !front.is_invalid() {
            assert!(
                started_by_us(process(front)),
                "no key was sent: {} is in front, and this test did not start it",
                kind(process(front))
            );
            return does();
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("no key was sent: nothing is in front");
}

/// Before a test takes the screen: nobody was here for ten minutes, and nothing that is not ours can be seen. What a test
/// before this one pressed does not count.
pub fn alone() {
    let (last, now) = last_input();
    let ago = now.wrapping_sub(last);
    let ours = std::fs::read_to_string(stamp()).ok().and_then(|t| t.parse::<u32>().ok());
    let by_us = ours.is_some_and(|ours| last.wrapping_sub(ours) < 100 || ours.wrapping_sub(last) < 100);
    assert!(by_us || ago > ALONE, "not run: somebody used this computer {} s ago", ago / 1000);
    unsafe extern "system" fn one(it: HWND, all: LPARAM) -> BOOL {
        // SAFETY: the list lives until the call below returns.
        let all = unsafe { &mut *(all.0 as *mut Vec<String>) };
        if can_be_seen(it) && !started_by_us(process(it)) {
            all.push(kind(process(it)));
        }
        true.into()
    }
    let mut all: Vec<String> = vec![];
    // SAFETY: as above.
    unsafe { EnumWindows(Some(one), LPARAM(&raw mut all as isize)) }.expect("which windows are open");
    all.sort();
    all.dedup();
    assert!(all.is_empty(), "not run: windows that are not ours are open: {}", all.join(", "));
}

/// After each input of ours, so that the next test does not take it for a person's.
pub fn sent() {
    let _ = std::fs::write(stamp(), last_input().0.to_string());
}

fn stamp() -> std::path::PathBuf {
    std::env::temp_dir().join("nova-last-input-of-a-test")
}

fn last_input() -> (u32, u32) {
    let mut last = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    // SAFETY: two questions about time.
    unsafe {
        assert!(GetLastInputInfo(&mut last).as_bool(), "nobody says when this computer was used last");
        (last.dwTime, GetTickCount())
    }
}

/// The desktop itself and the bar of the system are always there.
fn can_be_seen(it: HWND) -> bool {
    use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
    let (mut cloaked, mut class, mut room) = (0u32, [0; 64], Default::default());
    // SAFETY: questions about a window that may be gone.
    let class = unsafe {
        let _ = DwmGetWindowAttribute(it, DWMWA_CLOAKED, (&raw mut cloaked).cast(), 4);
        let long = GetClassNameW(it, &mut class).max(0) as usize;
        if !IsWindowVisible(it).as_bool() || IsIconic(it).as_bool() || GetWindowRect(it, &mut room).is_err() {
            return false;
        }
        // Drawn over everything and never pressed, as some drivers do.
        let style = WINDOW_EX_STYLE(GetWindowLongW(it, GWL_EXSTYLE) as u32);
        if style.contains(WS_EX_TRANSPARENT | WS_EX_LAYERED) {
            return false;
        }
        String::from_utf16_lossy(&class[..long])
    };
    let system = ["Progman", "WorkerW", "Shell_TrayWnd", "Shell_SecondaryTrayWnd"].contains(&class.as_str());
    cloaked == 0 && !system && room.right - room.left > 1 && room.bottom - room.top > 1
}

fn process(it: HWND) -> u32 {
    let mut process = 0;
    // SAFETY: a question; of a window that is gone nothing is written.
    unsafe { GetWindowThreadProcessId(it, Some(&mut process)) };
    process
}

/// This test, what it started, and what that started. What cannot be told is not ours.
fn started_by_us(process: u32) -> bool {
    let me = std::process::id();
    if process == me {
        return true;
    }
    let parents = parents();
    let (mut at, mut young) = (process, began(process));
    for _ in 0..32 {
        let Some((_, parent)) = parents.iter().find(|(id, _)| *id == at) else { return false };
        // A number is given again: whoever is younger than its child is somebody else.
        let old = began(*parent);
        if old.is_none() || young.is_none() || old > young {
            return false;
        }
        if *parent == me {
            return true;
        }
        (at, young) = (*parent, old);
    }
    false
}

fn parents() -> Vec<(u32, u32)> {
    let mut all = vec![];
    // SAFETY: a list of what runs, given back at the end.
    unsafe {
        let Ok(list) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return all };
        let mut one = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(list, &mut one).is_ok();
        while more {
            all.push((one.th32ProcessID, one.th32ParentProcessID));
            more = Process32NextW(list, &mut one).is_ok();
        }
        let _ = CloseHandle(list);
    }
    all
}

fn began(process: u32) -> Option<u64> {
    let mut at = [FILETIME::default(); 4];
    // SAFETY: a question about a process that may be gone; its handle is given back.
    unsafe {
        let it = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process).ok()?;
        let [made, ended, kernel, user] = &mut at;
        let told = GetProcessTimes(it, made, ended, kernel, user);
        let _ = CloseHandle(it);
        told.ok()?;
    }
    Some(u64::from(at[0].dwHighDateTime) << 32 | u64::from(at[0].dwLowDateTime))
}

/// The name of its program file and nothing more.
pub fn kind(process: u32) -> String {
    let (mut path, mut long) = ([0; MAX_PATH as usize], MAX_PATH);
    // SAFETY: as above.
    let told = unsafe {
        OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process).is_ok_and(|it| {
            let told = QueryFullProcessImageNameW(it, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut long);
            let _ = CloseHandle(it);
            told.is_ok()
        })
    };
    let path = String::from_utf16_lossy(&path[..if told { long as usize } else { 0 }]);
    path.rsplit('\\').next().filter(|name| !name.is_empty()).unwrap_or("another program").to_owned()
}
