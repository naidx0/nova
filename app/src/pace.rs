//! When the window draws. A frame costs the same however little moves in it, so everything that moves for as long as work
//! lasts moves on one beat, and a window nobody can see draws nothing.

use std::time::Duration;

use stencil_ui::anim::grid_after;

/// Beats a second. Rates that divide 60 fall on frames the toolkit draws anyway.
const BEATS: f64 = 15.0;
/// Frames a second while words arrive.
const WORDS: f64 = 30.0;
/// Between two beats, in ms. The endless animations in nova.css step in the same time.
pub const BEAT: f64 = 1000.0 / BEATS;
/// While agents work, whether the window can be seen is asked this often, in ms; more often while it cannot.
const LOOK: f64 = 1000.0;
const PEEK: f64 = 250.0;

pub fn policy() -> Duration {
    Duration::from_secs_f64(1.0 / BEATS)
}

/// The first beat at or after a time.
pub fn beat(at: f64) -> f64 {
    grid_after(at - 1.0, BEATS)
}

/// When the next words may show.
pub fn word(now: f64) -> f64 {
    grid_after(now, WORDS)
}

/// Whether anybody can see the window.
#[derive(Default)]
pub struct Sight {
    pub hidden: bool,
    next: f64,
}

impl Sight {
    /// Looks when it is time to. Returns when to look again: never while nothing moves, for then nothing is drawn either.
    pub fn look(&mut self, now: f64, works: bool, covered: impl FnOnce() -> bool) -> Option<f64> {
        if !works && !self.hidden {
            return None;
        }
        if now >= self.next {
            self.hidden = covered();
            self.next = now + if self.hidden { PEEK } else { LOOK };
        }
        Some(self.next)
    }
}

/// Whether other windows cover this thread's window whole. The toolkit knows when it is minimised, and on a Mac this too.
#[cfg(windows)]
pub fn covered() -> bool {
    use windows_sys::Win32::{
        Foundation::{HWND, LPARAM, POINT, RECT},
        Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute},
        System::Threading::GetCurrentThreadId,
        UI::WindowsAndMessaging::{
            EnumThreadWindows, GA_ROOT, GWL_EXSTYLE, GetAncestor, GetWindowLongPtrW, GetWindowRect, IsWindowVisible,
            WS_EX_LAYERED, WindowFromPoint,
        },
    };
    type Found = (HWND, RECT);
    unsafe extern "system" fn largest(hwnd: HWND, found: LPARAM) -> i32 {
        // SAFETY: `found` is the `Found` below, which outlives the enumeration.
        let found = unsafe { &mut *(found as *mut Found) };
        let mut rect = RECT::default();
        let area = |r: &RECT| i64::from(r.right - r.left) * i64::from(r.bottom - r.top);
        // SAFETY: plain queries of a window of this thread.
        if unsafe { IsWindowVisible(hwnd) != 0 && GetWindowRect(hwnd, &mut rect) != 0 } && area(&rect) > area(&found.1)
        {
            *found = (hwnd, rect);
        }
        1
    }
    let mut found: Found = (std::ptr::null_mut(), RECT::default());
    // SAFETY: the callback only runs during the call.
    unsafe { EnumThreadWindows(GetCurrentThreadId(), Some(largest), &raw mut found as LPARAM) };
    let (own, r) = found;
    if own.is_null() {
        return false;
    }
    spots(r.left, r.top, r.right - r.left, r.bottom - r.top).into_iter().all(|(x, y)| {
        // SAFETY: plain queries; a window that is gone by now answers with nothing.
        unsafe {
            let over = GetAncestor(WindowFromPoint(POINT { x, y }), GA_ROOT);
            let mut cloaked = 0u32;
            if !over.is_null() {
                DwmGetWindowAttribute(over, DWMWA_CLOAKED as u32, (&raw mut cloaked).cast(), 4);
            }
            // What may be seen through covers nothing.
            over != own && cloaked == 0 && GetWindowLongPtrW(over, GWL_EXSTYLE) as u32 & WS_EX_LAYERED == 0
        }
    })
}

#[cfg(not(windows))]
pub fn covered() -> bool {
    false
}

/// Points spread over a window, close to its edges too, where a part of it would look out.
#[cfg_attr(not(windows), allow(dead_code))]
fn spots(x: i32, y: i32, w: i32, h: i32) -> Vec<(i32, i32)> {
    const ACROSS: i32 = 8;
    let at = |i: i32, long: i32| 12 + (long - 24) * i / (ACROSS - 1);
    (0..ACROSS * ACROSS).map(|i| (x + at(i % ACROSS, w), y + at(i / ACROSS, h))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_that_moves_falls_on_the_same_frames() {
        for ms in [0.0, 12.0, 999.0, 86_400_000.0] {
            let next = beat(ms);
            assert!(next >= ms - 1.0 && next < ms + BEAT, "{next} after {ms}");
            assert!((word(next - 1.0) - next).abs() < 0.01, "a beat is a time for words too");
            assert_eq!(beat(next), next, "a beat waits for no other");
        }
    }

    #[test]
    fn nobody_looks_while_nothing_works_and_a_hidden_window_is_looked_at_until_it_shows() {
        let mut sight = Sight::default();
        assert_eq!(sight.look(0.0, false, || unreachable!()), None);
        assert_eq!(sight.look(0.0, true, || true), Some(PEEK));
        assert!(sight.hidden);
        assert_eq!(sight.look(100.0, false, || unreachable!()), Some(PEEK), "not asked before its time");
        assert_eq!(sight.look(PEEK, false, || false), Some(PEEK + LOOK));
        assert!(!sight.hidden);
        assert_eq!(sight.look(PEEK + LOOK, false, || unreachable!()), None);
    }

    #[test]
    fn a_window_is_looked_at_up_to_its_edges() {
        let spots = spots(100, 50, 1280, 800);
        assert!(spots.contains(&(112, 62)) && spots.contains(&(1368, 838)));
        assert!(spots.iter().all(|(x, y)| (100..1380).contains(x) && (50..850).contains(y)));
    }
}
