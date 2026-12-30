//! The window in front stays the person's.

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::*;

use super::list;
use crate::line::Shared;

/// Remembers what was in front before a step.
pub struct Keep<'a> {
    shared: &'a Shared,
    root: HWND,
    front: HWND,
}

impl<'a> Keep<'a> {
    pub fn new(shared: &'a Shared, root: HWND) -> Self {
        shared.step(true);
        // SAFETY: a question, and a wish that Windows grants only to the program in front.
        let front = unsafe {
            let _ = LockSetForegroundWindow(LSFW_LOCK);
            GetForegroundWindow()
        };
        Self { shared, root, front }
    }

    /// Puts it back when the step brought the lent window to the front.
    pub fn back(self) {
        // SAFETY: a question, and a wish.
        unsafe {
            let now = GetForegroundWindow();
            if now != self.front && list::belongs(now, self.root) && !list::belongs(self.front, self.root) {
                let _ = LockSetForegroundWindow(LSFW_UNLOCK);
                let _ = SetForegroundWindow(self.front);
            }
        }
    }
}

impl Drop for Keep<'_> {
    fn drop(&mut self) {
        self.shared.step(false);
        // SAFETY: a wish.
        let _ = unsafe { LockSetForegroundWindow(LSFW_UNLOCK) };
    }
}
