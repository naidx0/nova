//! A new version that shows no window is waited for, and meanwhile nothing of Nova is in sight. After a while a small window
//! of the system says that it is opening. It goes by itself.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use windows::Win32::Foundation::{HWND, LPARAM, S_OK, WPARAM};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::UI::Controls::{
    TASKDIALOG_NOTIFICATIONS, TASKDIALOGCONFIG, TASKDIALOGCONFIG_0, TD_INFORMATION_ICON, TDCBF_CLOSE_BUTTON,
    TDF_ALLOW_DIALOG_CANCELLATION, TDF_CALLBACK_TIMER, TDF_SIZE_TO_CONTENT, TDM_CLICK_BUTTON, TDN_TIMER,
};
use windows::Win32::UI::WindowsAndMessaging::{IDCLOSE, PostMessageW};
use windows::core::{BOOL, HRESULT, s, w};

/// Who opens a program waits so long without a doubt.
pub const OPENS: Duration = Duration::from_secs(5);
/// And who sees a window go, no longer than that: something is there again within two seconds.
pub const CHANGES: Duration = Duration::from_millis(1200);

/// As long as it lives somebody waits.
pub struct Waits(Arc<AtomicBool>);

impl Drop for Waits {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
    }
}

pub fn says(doubts: Duration) -> Waits {
    let over = Arc::new(AtomicBool::new(false));
    let its = over.clone();
    std::thread::spawn(move || {
        // A busy computer needs a second for it, and that is not to come on top.
        // SAFETY: the system's own library, which nobody lets go.
        let _ = unsafe { LoadLibraryW(w!("comctl32.dll")) };
        std::thread::sleep(doubts);
        if !its.load(Ordering::Acquire) {
            show(&its);
        }
    });
    Waits(over)
}

/// The system asks five times a second.
unsafe extern "system" fn hears(
    it: HWND,
    what: TASKDIALOG_NOTIFICATIONS,
    _: WPARAM,
    _: LPARAM,
    over: isize,
) -> HRESULT {
    // SAFETY: `show` holds it until this window is gone.
    if what == TDN_TIMER && unsafe { &*(over as *const AtomicBool) }.load(Ordering::Acquire) {
        // SAFETY: a press on the button of our own window.
        let _ = unsafe { PostMessageW(Some(it), TDM_CLICK_BUTTON.0 as u32, WPARAM(IDCLOSE.0 as usize), LPARAM(0)) };
    }
    S_OK
}

fn show(over: &AtomicBool) -> Option<()> {
    type Ask = unsafe extern "system" fn(*const TASKDIALOGCONFIG, *mut i32, *mut i32, *mut BOOL) -> HRESULT;
    let how = TASKDIALOGCONFIG {
        cbSize: size_of::<TASKDIALOGCONFIG>() as u32,
        dwFlags: TDF_ALLOW_DIALOG_CANCELLATION | TDF_SIZE_TO_CONTENT | TDF_CALLBACK_TIMER,
        dwCommonButtons: TDCBF_CLOSE_BUTTON,
        pszWindowTitle: w!("Nova"),
        Anonymous1: TASKDIALOGCONFIG_0 { pszMainIcon: TD_INFORMATION_ICON },
        pszContent: w!("Nova is opening. It takes longer than usual."),
        pfCallback: Some(hears),
        lpCallbackData: std::ptr::from_ref(over) as isize,
        ..Default::default()
    };
    let none = std::ptr::null_mut;
    // SAFETY: as in `off::chosen`: the function has this shape since Windows Vista, and all of it lives until it comes back.
    unsafe {
        let ask = GetProcAddress(LoadLibraryW(w!("comctl32.dll")).ok()?, s!("TaskDialogIndirect"))?;
        let ask: Ask = std::mem::transmute(ask);
        ask(&how, none(), none(), std::ptr::null_mut()).ok().ok()
    }
}
