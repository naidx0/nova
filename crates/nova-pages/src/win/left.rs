//! What Windows says when the person goes.
#![cfg_attr(not(test), allow(dead_code, unused_imports, reason = "nothing stands behind it yet"))]

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Power::POWERBROADCAST_SETTING;
use windows::Win32::System::SystemServices::GUID_SESSION_DISPLAY_STATUS;
use windows::Win32::UI::WindowsAndMessaging::{
    PBT_APMSUSPEND, PBT_POWERSETTINGCHANGE, WM_POWERBROADCAST, WM_WTSSESSION_CHANGE, WTS_CONSOLE_DISCONNECT,
    WTS_REMOTE_DISCONNECT, WTS_SESSION_LOCK, WTS_SESSION_LOGOFF,
};
use windows::core::{PCWSTR, w};

const NAME: PCWSTR = w!("nova-left");

/// From now on what was opened closes when the person goes.
pub fn hears() {}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use std::time::{Duration, Instant};

    use windows::Win32::System::Shutdown::LockWorkStation;
    use windows::Win32::UI::WindowsAndMessaging::{
        FindWindowW, PBT_APMRESUMEAUTOMATIC, SendMessageW, WTS_REMOTE_CONNECT, WTS_SESSION_UNLOCK,
    };

    use super::*;
    use crate::closings;

    fn window() -> HWND {
        hears();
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
        let said = |what: u32, how: u32, more: isize| {
            let before = closings();
            // SAFETY: it lives in this program, and what is handed over until it returns.
            unsafe { SendMessageW(window, what, Some(WPARAM(how as usize)), Some(LPARAM(more))) };
            closings() != before
        };
        let shows = |on: u8| {
            let (long, its) = (4, GUID_SESSION_DISPLAY_STATUS);
            let it = [POWERBROADCAST_SETTING { PowerSetting: its, DataLength: long, Data: [on] }; 2];
            said(WM_POWERBROADCAST, PBT_POWERSETTINGCHANGE, it.as_ptr() as isize)
        };
        for how in [WTS_SESSION_LOCK, WTS_CONSOLE_DISCONNECT, WTS_REMOTE_DISCONNECT, WTS_SESSION_LOGOFF] {
            assert!(said(WM_WTSSESSION_CHANGE, how, 0), "{how}");
        }
        assert!(said(WM_POWERBROADCAST, PBT_APMSUSPEND, 0) && shows(0));
        for how in [WTS_SESSION_UNLOCK, WTS_REMOTE_CONNECT] {
            assert!(!said(WM_WTSSESSION_CHANGE, how, 0), "{how}");
        }
        assert!(!said(WM_POWERBROADCAST, PBT_APMRESUMEAUTOMATIC, 0) && !shows(1) && !shows(2));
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
