//! A program that is told to end says goodbye first, and then it ends as it would have.
#![allow(clippy::unwrap_used)]

use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// This very program again, as the one that is told.
fn other(at: &std::path::Path) -> Child {
    let mut it = Command::new(std::env::current_exe().unwrap());
    let it = it.args(["the_one_that_is_told", "--exact", "--ignored"]).env("NOVA_TURNS", at);
    let child = it.stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
    let begun = Instant::now();
    while std::fs::read_to_string(at).unwrap_or_default() != "ready" {
        assert!(begun.elapsed() < Duration::from_secs(30), "it does not begin");
        std::thread::sleep(Duration::from_millis(10));
    }
    child
}

#[test]
#[ignore = "only as a program of its own"]
fn the_one_that_is_told() {
    let Some(at) = std::env::var_os("NOVA_TURNS") else { return };
    let says = at.clone();
    nova_first::turns(move |turn| std::fs::write(&says, format!("{turn:?}")).unwrap());
    // On Windows the window for it needs a moment.
    std::thread::sleep(Duration::from_millis(300));
    std::fs::write(at, "ready").unwrap();
    std::thread::sleep(Duration::from_secs(30));
}

#[cfg(unix)]
#[test]
fn a_program_that_is_told_to_end_says_goodbye_and_ends() {
    use std::os::unix::process::ExitStatusExt;
    let folder = std::env::temp_dir().join(format!("nova-turns-{}", std::process::id()));
    let mut it = other(&folder);
    let begun = Instant::now();
    // SAFETY: takes numbers only.
    unsafe { libc::kill(it.id() as i32, libc::SIGTERM) };
    let end = it.wait().unwrap();
    assert_eq!(std::fs::read_to_string(&folder).unwrap(), "Goes");
    assert_eq!(end.signal(), Some(libc::SIGTERM), "whoever told it sees the usual end");
    assert!(begun.elapsed() < Duration::from_secs(5));
    std::fs::remove_file(folder).unwrap();
}

/// What Windows sends to every window when the computer sleeps, wakes and ends, sent to the one of that program.
#[cfg(windows)]
#[test]
fn the_window_that_nobody_sees_hears_of_sleep_and_of_the_end() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        FindWindowW, PBT_APMRESUMEAUTOMATIC, PBT_APMSUSPEND, SendMessageW, WM_ENDSESSION, WM_POWERBROADCAST,
    };
    let folder = std::env::temp_dir().join(format!("nova-turns-{}", std::process::id()));
    let mut it = other(&folder);
    let name: Vec<u16> = "NovaTurns\0".encode_utf16().collect();
    // SAFETY: the name ends with a zero.
    let window = unsafe { FindWindowW(name.as_ptr(), std::ptr::null()) };
    assert!(!window.is_null());
    let said = |what, how: u32| {
        std::fs::write(&folder, "").unwrap();
        // SAFETY: these take numbers only, and it returns when that window has heard them.
        unsafe { SendMessageW(window, what, how as usize, 0) };
        std::fs::read_to_string(&folder).unwrap()
    };
    assert_eq!(said(WM_POWERBROADCAST, PBT_APMSUSPEND), "Goes");
    assert_eq!(said(WM_POWERBROADCAST, PBT_APMRESUMEAUTOMATIC), "Back");
    assert_eq!(said(WM_ENDSESSION, 0), "", "it does not end after all");
    assert_eq!(said(WM_ENDSESSION, 1), "Goes");
    it.kill().unwrap();
    it.wait().unwrap();
    std::fs::remove_file(folder).unwrap();
}
