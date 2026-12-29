//! The fine frame around a window that an agent has, where the pill stands, and how small windows of ours go.
//!
//! Four pictures of their own just outside the window, so that nothing ever lies over what one works on. They let every
//! press through, take no keyboard, and stand right above the window in the order of windows: what covers the window
//! covers them, too. They belong to this program, so they are gone when it is.

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR};

use super::list;
use super::looks::HAND;
use super::paint::Sheet;
use crate::Room;

/// Blue, green and red of an agent's hand.
const COLOR: [u32; 3] = [HAND & 0xff, HAND >> 8 & 0xff, HAND >> 16];
/// Two dots, and the round corner of a window, before the screen's scale.
const WIDE: f64 = 2.0;
const ROUND: f64 = 8.0;
/// Between the window and its pill.
pub const GAP: f64 = 10.0;
/// Outside of every screen. What is there can still be shown in Nova.
pub const AWAY: i32 = -20_000;

pub struct Frame {
    /// Above, below, left, right.
    sides: Vec<HWND>,
    /// How large each is, and how wide and round the line.
    drawn: Option<([Dots; 4], i32, i32)>,
    at: [Dots; 4],
}

/// What the window's screen says.
pub struct Screen {
    pub whole: Room,
    /// Without the bar of Windows.
    pub free: Room,
    pub scale: f64,
}

/// Our own small windows and where they go, so that all of them go at once.
pub type Moves = Vec<(HWND, Dots)>;
/// Across and down.
type Dots = (i32, i32);

/// A small window of ours that lets every press through, is in no list, and never takes the keyboard.
pub fn small(class: &HSTRING, name: &HSTRING, hears: WNDPROC, through: bool) -> Option<HWND> {
    // SAFETY: a window of this thread.
    unsafe {
        RegisterClassW(&WNDCLASSW { lpfnWndProc: hears, lpszClassName: PCWSTR(class.as_ptr()), ..Default::default() });
        let outer = WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW;
        let outer = if through { outer | WS_EX_TRANSPARENT } else { outer };
        CreateWindowExW(outer, class, name, WS_POPUP, AWAY, AWAY, 0, 0, None, None, None, None).ok()
    }
}

pub unsafe extern "system" fn nothing(it: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: Windows calls this with a live window of this thread.
    unsafe { DefWindowProcW(it, message, w, l) }
}

impl Frame {
    pub fn new() -> Self {
        let class = HSTRING::from("nova-windows-frame");
        let sides = (0..4).filter_map(|_| small(&class, &HSTRING::new(), Some(nothing), true));
        Self { sides: sides.collect(), drawn: None, at: [(AWAY, AWAY); 4] }
    }

    pub fn windows(&self) -> &[HWND] {
        &self.sides
    }

    /// Around this room, or on its edge when it has all of the screen and so no outside.
    pub fn follow(&mut self, room: Room, whole: bool, screen: &Screen, moves: &mut Moves) {
        let wide = (WIDE * screen.scale).round() as i32;
        let round = if whole { 0 } else { (ROUND * screen.scale).round() as i32 };
        let inner = if whole {
            let seen = room.cut(screen.whole);
            Room { left: seen.left + wide, top: seen.top + wide, right: seen.right - wide, bottom: seen.bottom - wide }
        } else {
            room
        };
        let (left, right) = (inner.left - wide, inner.right + wide);
        // The corners belong to the upper and the lower one.
        let edge = wide + round;
        let rooms = [
            Room { left, right, top: inner.top - wide, bottom: inner.top - wide + edge },
            Room { left, right, top: inner.bottom + wide - edge, bottom: inner.bottom + wide },
            Room { left, right: inner.left, top: inner.top + round, bottom: inner.bottom - round },
            Room { left: inner.right, right, top: inner.top + round, bottom: inner.bottom - round },
        ];
        // Only another size is another picture. A window that is moved takes the ones it has along.
        let sizes = (rooms.map(|r| (r.wide(), r.high())), wide, round);
        let same = self.drawn == Some(sizes);
        for ((side, room), before) in self.sides.iter().zip(rooms).zip(&mut self.at) {
            let at = (room.left, room.top);
            let moved = std::mem::replace(before, at) != at;
            if same {
                moves.extend(moved.then_some((*side, at)));
            } else if !room.any() || !paint(*side, room, |x, y| lit(inner, wide, round, x, y)) {
                hide(*side);
            }
        }
        self.drawn = Some(sizes);
    }
}

impl Drop for Frame {
    fn drop(&mut self) {
        for side in &self.sides {
            // SAFETY: a window of this thread.
            let _ = unsafe { DestroyWindow(*side) };
        }
    }
}

const STILL: SET_WINDOW_POS_FLAGS = SET_WINDOW_POS_FLAGS(SWP_NOACTIVATE.0 | SWP_NOOWNERZORDER.0 | SWP_NOREDRAW.0);

pub fn hide(it: HWND) {
    // SAFETY: a window of this thread.
    let _ = unsafe { ShowWindow(it, SW_HIDE) };
}

/// All of them in one go, so that nothing is seen apart.
pub fn go(moves: &[(HWND, Dots)]) {
    if moves.is_empty() {
        return;
    }
    // SAFETY: moves windows of this thread.
    unsafe {
        let Ok(mut all) = BeginDeferWindowPos(moves.len() as i32) else { return };
        for (it, (x, y)) in moves {
            match DeferWindowPos(all, *it, None, *x, *y, 0, 0, STILL | SWP_NOSIZE | SWP_NOZORDER) {
                Ok(more) => all = more,
                Err(_) => return,
            }
        }
        let _ = EndDeferWindowPos(all);
    }
}

pub fn can_be_seen(root: HWND) -> bool {
    // SAFETY: a question about a window that may be gone.
    unsafe { IsWindowVisible(root) }.as_bool() && !list::is_small(root) && !list::is_cloaked(root)
}

pub fn screen(root: HWND) -> Screen {
    let mut about = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let (mut dots, mut same) = (96, 96);
    // SAFETY: questions about the screen the window is on.
    unsafe {
        let screen = MonitorFromWindow(root, MONITOR_DEFAULTTONEAREST);
        let _ = GetMonitorInfoW(screen, &mut about);
        let _ = GetDpiForMonitor(screen, MDT_EFFECTIVE_DPI, &mut dots, &mut same);
    }
    Screen { whole: about.rcMonitor.into(), free: about.rcWork.into(), scale: f64::from(dots) / 96.0 }
}

/// Puts ours right above a window, one on the other, and leaves them when they are there already.
pub fn above(root: HWND, ours: &[HWND]) {
    // SAFETY: questions about the order of windows, and a new place in it for our own.
    unsafe {
        let mut next = root;
        let mut in_place = 0;
        loop {
            next = match GetWindow(next, GW_HWNDPREV) {
                Ok(it) if !it.is_invalid() => it,
                _ => HWND_TOP,
            };
            if next == HWND_TOP || !ours.contains(&next) {
                break;
            }
            in_place += 1;
        }
        let shown = |it: &&HWND| !IsWindowVisible(**it).as_bool();
        if in_place == ours.len() && ours.iter().find(shown).is_none() {
            return;
        }
        for it in ours {
            let _ = SetWindowPos(*it, Some(next), 0, 0, 0, 0, STILL | SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW);
        }
    }
}

/// Where the pill stands: above the window, else below it, else inside where it covers the least. `before`: where it is
/// inside already. There it stays as long as nothing lies under it, for one may be about to press it.
pub fn spot(
    room: Room,
    (wide, high): (i32, i32),
    free: Room,
    things: &[Room],
    gap: i32,
    before: Option<(i32, i32)>,
) -> (i32, i32) {
    let across = |x: i32| x.min(free.right - wide - gap).max(free.left + gap);
    let middle = across((room.left + room.right - wide) / 2);
    if room.top - gap - high >= free.top {
        return (middle, room.top - gap - high);
    }
    if room.bottom + gap + high <= free.bottom {
        return (middle, room.bottom + gap);
    }
    let seen = room.cut(free);
    let (top, bottom) = (seen.top + gap, seen.bottom - gap - high);
    let (left, right) = (across(seen.left + gap), across(seen.right - gap - wide));
    let covers = |&(x, y): &(i32, i32)| {
        let pill = Room { left: x, top: y, right: x + wide, bottom: y + high };
        things.iter().map(|thing| thing.cut(pill).area()).sum::<i64>()
    };
    let places = [(middle, bottom), (right, bottom), (left, bottom), (middle, top), (right, top), (left, top)];
    // The least of all, and among equal ones where it is, then the first.
    let best = places.iter().map(covers).min().unwrap_or(0);
    let stays = before.filter(|at| places.contains(at) && covers(at) == best);
    stays.or_else(|| places.into_iter().find(|at| covers(at) == best)).unwrap_or((middle, bottom))
}

/// How much of a dot on the screen belongs to the frame, 0 to 1.
fn lit(inner: Room, wide: i32, round: i32, x: i32, y: i32) -> f64 {
    let (x, y, r) = (f64::from(x) + 0.5, f64::from(y) + 0.5, f64::from(round));
    // From the middle of the nearest corner; on the straight sides only one way counts.
    let across = (f64::from(inner.left) + r - x).max(x - (f64::from(inner.right) - r)).max(0.0);
    let down = (f64::from(inner.top) + r - y).max(y - (f64::from(inner.bottom) - r)).max(0.0);
    let far = if across > 0.0 && down > 0.0 { across.hypot(down) } else { across.max(down) };
    let edge = |at: f64| (at + 0.5).clamp(0.0, 1.0);
    if round == 0 {
        return f64::from(u8::from(!inner.holds((x as i32, y as i32))));
    }
    edge(far - r) * edge(r + f64::from(wide) - far)
}

/// Gives a window its picture and its place at once.
fn paint(it: HWND, room: Room, lit: impl Fn(i32, i32) -> f64) -> bool {
    let Ok(mut sheet) = Sheet::new((room.wide(), room.high())) else { return false };
    for (n, dot) in sheet.dots().iter_mut().enumerate() {
        let n = n as i32;
        let much = (lit(room.left + n % room.wide(), room.top + n / room.wide()) * 255.0).round() as u32;
        let [b, g, r] = COLOR.map(|c| c * much / 255);
        *dot = (much << 24) | (r << 16) | (g << 8) | b;
    }
    sheet.shows(it, (room.left, room.top), u8::MAX).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Room = Room { left: 0, top: 0, right: 1920, bottom: 1040 };

    fn room(left: i32, top: i32, right: i32, bottom: i32) -> Room {
        Room { left, top, right, bottom }
    }

    #[test]
    fn the_pill_stands_outside_when_there_is_room() {
        let size = (400, 40);
        assert_eq!(spot(room(100, 200, 900, 800), size, SCREEN, &[], 10, None), (300, 150), "above, in the middle");
        assert_eq!(spot(room(100, 20, 900, 800), size, SCREEN, &[], 10, None), (300, 810), "below");
        assert_eq!(spot(room(-600, 200, 200, 800), size, SCREEN, &[], 10, None), (10, 150), "never outside the screen");
        assert_eq!(spot(room(1800, 200, 2600, 800), size, SCREEN, &[], 10, None), (1510, 150));
        let second = room(1920, -300, 4480, 1100);
        assert_eq!(spot(room(2000, 0, 3000, 900), size, second, &[], 10, None), (2300, -50), "on its own screen");
    }

    #[test]
    fn inside_it_covers_as_little_as_it_can() {
        let (size, whole) = ((400, 40), room(0, 0, 1920, 1040));
        assert_eq!(spot(whole, size, SCREEN, &[], 10, None), (760, 990));
        let line = [room(0, 960, 1920, 1040)];
        assert_eq!(spot(whole, size, SCREEN, &line, 10, None), (760, 10), "a line for words is at the bottom");
        let both = [room(0, 960, 1400, 1040), room(0, 0, 1920, 60)];
        assert_eq!(spot(whole, size, SCREEN, &both, 10, None), (1510, 990));
        assert_eq!(spot(whole, size, SCREEN, &[], 10, Some((10, 990))), (10, 990), "it stays where it is");
        assert_eq!(spot(whole, size, SCREEN, &line, 10, Some((10, 990))), (760, 10), "until something lies under it");
    }

    #[test]
    fn the_frame_is_outside_and_follows_the_round_corner() {
        let inner = room(100, 100, 300, 200);
        assert_eq!(lit(inner, 2, 8, 200, 99), 1.0);
        assert_eq!(lit(inner, 2, 8, 200, 98), 1.0);
        assert_eq!((lit(inner, 2, 8, 200, 97), lit(inner, 2, 8, 200, 100)), (0.0, 0.0));
        assert_eq!((lit(inner, 2, 8, 99, 150), lit(inner, 2, 8, 100, 150)), (1.0, 0.0));
        assert_eq!(lit(inner, 2, 8, 98, 98), 0.0, "the corner is round");
        assert!(lit(inner, 2, 8, 101, 101) > 0.4, "and goes along the window's own");
        for (x, y) in [(110, 110), (150, 100), (299, 150), (105, 105)] {
            assert_eq!(lit(inner, 2, 8, x, y), 0.0, "nothing over {x} {y}");
        }
        assert_eq!((lit(inner, 2, 0, 98, 98), lit(inner, 2, 0, 100, 100)), (1.0, 0.0), "square when it is square");
    }
}
