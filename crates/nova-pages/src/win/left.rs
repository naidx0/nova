//! Windows says when the person goes: to windows only, so this is one that nobody sees, on a thread of its own. It hears also
//! while the window of Nova has something else to do.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::channel;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::RemoteDesktop::{NOTIFY_FOR_THIS_SESSION, WTSRegisterSessionNotification};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, MSG, PBT_APMSUSPEND, RegisterClassW,
    WM_POWERBROADCAST, WM_WTSSESSION_CHANGE, WNDCLASSW, WS_POPUP, WTS_CONSOLE_DISCONNECT, WTS_REMOTE_DISCONNECT,
    WTS_SESSION_LOCK, WTS_SESSION_LOGOFF,
};
use windows::core::{PCWSTR, w};

const NAME: PCWSTR = w!("nova-left");

/// So long it takes at most to begin with that.
const BEGINS: Duration = Duration::from_secs(5);

/// From now on what was opened closes when the person goes. `false`: nobody would say it, and the next one tries again.
pub fn hears() -> bool {
    static LISTENS: AtomicBool = AtomicBool::new(false);
    begins(&LISTENS, listens)
}

/// `listens` says that it does, and goes on with it for as long as the program runs.
fn begins(on: &'static AtomicBool, listens: fn(&dyn Fn())) -> bool {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    if on.load(Ordering::SeqCst) {
        return true;
    }
    let (says, hears) = channel();
    let thread = std::thread::Builder::new().name("left".into()).spawn(move || {
        listens(&|| {
            on.store(true, Ordering::SeqCst);
            _ = says.send(());
        });
        // Nobody says it any more. What is open would stay so.
        if on.swap(false, Ordering::SeqCst) {
            crate::closes();
        }
    });
    // Where it does not begin it also lets go of `says`, and nobody waits.
    thread.is_ok() && hears.recv_timeout(BEGINS).is_ok()
}

fn listens(says: &dyn Fn()) {
    // SAFETY: a class and a window of this thread, and the name lives as long as the program.
    unsafe {
        let class = WNDCLASSW { lpfnWndProc: Some(heard), lpszClassName: NAME, ..Default::default() };
        RegisterClassW(&class);
        let made = CreateWindowExW(Default::default(), NAME, None, WS_POPUP, 0, 0, 0, 0, None, None, None, None);
        let Ok(window) = made else { return };
        if WTSRegisterSessionNotification(window, NOTIFY_FOR_THIS_SESSION).is_err() {
            _ = DestroyWindow(window);
            return;
        }
        says();
        let mut said = MSG::default();
        while GetMessageW(&mut said, None, 0, 0).0 > 0 {
            DispatchMessageW(&said);
        }
    }
}

/// The computer is locked or sleeps, or another person or another computer has the session. A dark screen alone is no lock.
fn goes(what: u32, how: u32) -> bool {
    match (what, how) {
        (WM_WTSSESSION_CHANGE, WTS_SESSION_LOCK | WTS_SESSION_LOGOFF) => true,
        (WM_WTSSESSION_CHANGE, WTS_CONSOLE_DISCONNECT | WTS_REMOTE_DISCONNECT) => true,
        (WM_POWERBROADCAST, PBT_APMSUSPEND) => true,
        _ => false,
    }
}

unsafe extern "system" fn heard(window: HWND, what: u32, how: WPARAM, more: LPARAM) -> LRESULT {
    if goes(what, how.0 as u32) {
        crate::closes();
    }
    // SAFETY: what the system called this with.
    unsafe { DefWindowProcW(window, what, how, more) }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use std::time::{Duration, Instant};

    use windows::Win32::System::Shutdown::LockWorkStation;
    use windows::Win32::UI::WindowsAndMessaging::{
        FindWindowW, PBT_APMRESUMEAUTOMATIC, PBT_POWERSETTINGCHANGE, SendMessageW, WTS_REMOTE_CONNECT,
        WTS_SESSION_UNLOCK,
    };

    use super::*;
    use crate::closings;

    #[test]
    fn who_could_not_listen_tries_again_and_says_so() {
        static LISTENS: AtomicBool = AtomicBool::new(false);
        static TRIES: AtomicBool = AtomicBool::new(false);
        let second = |says: &dyn Fn()| {
            if TRIES.swap(true, Ordering::SeqCst) {
                says();
                std::thread::sleep(Duration::from_secs(1));
            }
        };
        assert!(!begins(&LISTENS, second), "nobody would say it");
        assert!(begins(&LISTENS, second) && begins(&LISTENS, |_| panic!("it does already")));
        let (before, ends) = (closings(), Instant::now() + Duration::from_secs(20));
        while closings() == before {
            assert!(Instant::now() < ends, "it ended, and what was open stays so");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn window() -> HWND {
        assert!(hears());
        let ends = Instant::now() + Duration::from_secs(20);
        loop {
            // SAFETY: the name ends with a zero.
            match unsafe { FindWindowW(NAME, None) } {
                Ok(it) => return it,
                Err(_) if Instant::now() < ends => std::thread::sleep(Duration::from_millis(20)),
                Err(why) => panic!("nobody listens: {why}"),
            }
        }
    }

    /// What Windows sends, sent to the window that listens.
    #[test]
    fn what_was_opened_closes_when_windows_says_that_the_person_goes() {
        let window = window();
        let said = |what: u32, how: u32| {
            let before = closings();
            // SAFETY: it lives in this program.
            unsafe { SendMessageW(window, what, Some(WPARAM(how as usize)), Some(LPARAM(0))) };
            closings() != before
        };
        for how in [WTS_SESSION_LOCK, WTS_CONSOLE_DISCONNECT, WTS_REMOTE_DISCONNECT, WTS_SESSION_LOGOFF] {
            assert!(said(WM_WTSSESSION_CHANGE, how), "{how}");
        }
        assert!(said(WM_POWERBROADCAST, PBT_APMSUSPEND));
        for how in [WTS_SESSION_UNLOCK, WTS_REMOTE_CONNECT] {
            assert!(!said(WM_WTSSESSION_CHANGE, how), "{how}");
        }
        // A dark screen is no lock.
        for how in [PBT_APMRESUMEAUTOMATIC, PBT_POWERSETTINGCHANGE] {
            assert!(!said(WM_POWERBROADCAST, how), "{how}");
        }
    }

    /// Windows itself says it. For a computer where nobody works: it is locked afterwards.
    #[test]
    #[ignore = "it locks this computer"]
    fn what_was_opened_closes_when_this_computer_is_really_locked() {
        window();
        std::thread::sleep(Duration::from_secs(1));
        let before = closings();
        // SAFETY: it takes nothing.
        unsafe { LockWorkStation() }.unwrap();
        let ends = Instant::now() + Duration::from_secs(20);
        while closings() == before {
            assert!(Instant::now() < ends, "nobody heard it");
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}
