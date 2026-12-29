//! The window over the whole screen, for a video.

use std::cell::Cell;

use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow};
use windows::Win32::UI::WindowsAndMessaging::*;

/// How the window stood before.
#[derive(Default)]
pub struct Before(Cell<Option<(isize, WINDOWPLACEMENT)>>);

impl Before {
    pub fn fill(&self, window: HWND, on: bool) {
        // SAFETY: a live window of this thread; every structure says its own size.
        unsafe {
            if on && self.0.get().is_none() {
                let mut place = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
                let mut screen = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
                let monitor = MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST);
                if GetWindowPlacement(window, &mut place).is_err() || !GetMonitorInfoW(monitor, &mut screen).as_bool() {
                    return;
                }
                let style = GetWindowLongPtrW(window, GWL_STYLE);
                self.0.set(Some((style, place)));
                SetWindowLongPtrW(window, GWL_STYLE, style & !(WS_OVERLAPPEDWINDOW.0 as isize));
                let to = screen.rcMonitor;
                let (wide, high) = (to.right - to.left, to.bottom - to.top);
                let how = SWP_NOOWNERZORDER | SWP_FRAMECHANGED;
                let _ = SetWindowPos(window, Some(HWND_TOP), to.left, to.top, wide, high, how);
            } else if !on && let Some((style, place)) = self.0.take() {
                SetWindowLongPtrW(window, GWL_STYLE, style);
                let _ = SetWindowPlacement(window, &place);
                let how = SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_FRAMECHANGED;
                let _ = SetWindowPos(window, None, 0, 0, 0, 0, how);
            }
        }
    }
}
