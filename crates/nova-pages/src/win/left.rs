//! Windows says when the person goes: to windows only, so this is one that nobody sees, on a thread of its own. It hears also
//! while the window of Nova has something else to do.

use std::sync::Once;

use windows::Win32::Foundation::{HANDLE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Power::{POWERBROADCAST_SETTING, RegisterPowerSettingNotification};
use windows::Win32::System::RemoteDesktop::{NOTIFY_FOR_THIS_SESSION, WTSRegisterSessionNotification};
use windows::Win32::System::SystemServices::GUID_SESSION_DISPLAY_STATUS;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DEVICE_NOTIFY_WINDOW_HANDLE, DefWindowProcW, DispatchMessageW, GetMessageW, MSG, PBT_APMSUSPEND,
    PBT_POWERSETTINGCHANGE, RegisterClassW, WM_POWERBROADCAST, WM_WTSSESSION_CHANGE, WNDCLASSW, WS_POPUP,
    WTS_CONSOLE_DISCONNECT, WTS_REMOTE_DISCONNECT, WTS_SESSION_LOCK, WTS_SESSION_LOGOFF,
};
use windows::core::{PCWSTR, w};

const NAME: PCWSTR = w!("nova-left");

/// From now on what was opened closes when the person goes.
pub fn hears() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| _ = std::thread::Builder::new().name("left".into()).spawn(listens));
}

fn listens() {
    // SAFETY: a class and a window of this thread, and the name lives as long as the program.
    unsafe {
        let class = WNDCLASSW { lpfnWndProc: Some(heard), lpszClassName: NAME, ..Default::default() };
        RegisterClassW(&class);
        let made = CreateWindowExW(Default::default(), NAME, None, WS_POPUP, 0, 0, 0, 0, None, None, None, None);
        let Ok(window) = made else { return };
        _ = WTSRegisterSessionNotification(window, NOTIFY_FOR_THIS_SESSION);
        let its = HANDLE(window.0);
        _ = RegisterPowerSettingNotification(its, &GUID_SESSION_DISPLAY_STATUS, DEVICE_NOTIFY_WINDOW_HANDLE);
        let mut said = MSG::default();
        while GetMessageW(&mut said, None, 0, 0).0 > 0 {
            DispatchMessageW(&said);
        }
    }
}

/// The screen is locked, another person or another computer has the session, the computer sleeps, or its screen went dark
/// because nobody was there for as long as the person set.
fn goes(what: u32, how: u32, more: LPARAM) -> bool {
    match (what, how) {
        (WM_WTSSESSION_CHANGE, WTS_SESSION_LOCK | WTS_SESSION_LOGOFF) => true,
        (WM_WTSSESSION_CHANGE, WTS_CONSOLE_DISCONNECT | WTS_REMOTE_DISCONNECT) => true,
        (WM_POWERBROADCAST, PBT_APMSUSPEND) => true,
        (WM_POWERBROADCAST, PBT_POWERSETTINGCHANGE) => {
            // SAFETY: Windows sends one with it, and it lives until this returns.
            let it = unsafe { (more.0 as *const POWERBROADCAST_SETTING).as_ref() };
            it.is_some_and(|it| it.PowerSetting == GUID_SESSION_DISPLAY_STATUS && it.Data[0] == 0)
        }
        _ => false,
    }
}

unsafe extern "system" fn heard(window: HWND, what: u32, how: WPARAM, more: LPARAM) -> LRESULT {
    if goes(what, how.0 as u32, more) {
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
