//! One press with the person's own mouse, after they let it.
//!
//! It waits until their hand rests, brings the window to the front, presses, and puts the pointer and the front window
//! back. The moment they move the mouse it is given up. What it sends carries our mark, so that it is not taken for them.

use std::time::Duration;

use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use super::list;
use super::watch::OURS;
use crate::line::{Line, Step};
use crate::reach::Press;

/// So long their hand has to rest first.
const RESTS: u32 = 400;

pub fn press(root: HWND, at: (i32, i32), how: Press, still: &dyn Fn(bool) -> Step<()>, line: &Line) -> Step<()> {
    rest(line)?;
    let ours = Ours::new(line, root);
    ours.front()?;
    still(false)?;
    let room = list::room(root);
    let at = POINT { x: room.left + at.0, y: room.top + at.1 };
    ours.moves(at)?;
    line.pause(Duration::from_millis(30))?;
    still(true)?;
    let (down, up) = if how.right {
        (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP)
    } else {
        (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP)
    };
    for _ in 0..how.times {
        ours.still_ours()?;
        // Where the pointer really is, for there it presses, and not where it was sent.
        let mut there = POINT::default();
        // SAFETY: a question about the pointer, and one about the place.
        let under = unsafe {
            let _ = GetCursorPos(&mut there);
            WindowFromPoint(there)
        };
        if there != at || !list::belongs(under, root) {
            return Err("Nothing was pressed: something else lies over this place, or it is outside the window.".into());
        }
        // Down and up go together, so that nobody is ever left with a button that is held.
        send(&[event(down, 0, 0), event(up, 0, 0)])?;
        line.pause(Duration::from_millis(40))?;
    }
    line.pause(Duration::from_millis(80))
}

/// The count of the system begins anew after 49 days, and the difference does not mind.
pub fn idle() -> i64 {
    let mut last = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    // SAFETY: a question about when something was pressed last.
    unsafe {
        let _ = GetLastInputInfo(&mut last);
        i64::from(GetTickCount().wrapping_sub(last.dwTime))
    }
}

/// Waits until the person does nothing with their mouse and keys.
fn rest(line: &Line) -> Step<()> {
    for _ in 0..200 {
        let mut last = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
        // SAFETY: questions about when and what was pressed last.
        let rests = unsafe {
            let _ = GetLastInputInfo(&mut last);
            let held = [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON].iter().any(|b| GetAsyncKeyState(b.0.into()) < 0);
            !held && GetTickCount().wrapping_sub(last.dwTime) >= RESTS
        };
        if rests {
            return Ok(());
        }
        line.pause(Duration::from_millis(50))?;
    }
    Err("Nothing was pressed: the person is using their mouse. Try again later.".into())
}

/// While it lives the mouse is ours. After it everything is where it was.
struct Ours<'a> {
    line: &'a Line,
    root: HWND,
    pointer: POINT,
    before: HWND,
}

impl<'a> Ours<'a> {
    fn new(line: &'a Line, root: HWND) -> Self {
        line.shared.use_mouse(true);
        let mut pointer = POINT::default();
        // SAFETY: two questions.
        let before = unsafe {
            let _ = GetCursorPos(&mut pointer);
            GetForegroundWindow()
        };
        Self { line, root, pointer, before }
    }

    fn still_ours(&self) -> Step<()> {
        self.line.go()?;
        if self.line.shared.has_mouse() {
            return Ok(());
        }
        Err("The person moved their mouse, so this press was given up. Ask again, or find another way.".into())
    }

    fn front(&self) -> Step<()> {
        for n in 0..30 {
            // SAFETY: a question, and a wish that Windows grants after the person's yes in one of our windows.
            unsafe {
                if list::belongs(GetForegroundWindow(), self.root) {
                    return Ok(());
                }
                if n % 10 == 0 {
                    let _ = SetForegroundWindow(self.root);
                }
            }
            self.still_ours()?;
            self.line.pause(Duration::from_millis(20))?;
        }
        Err("Nothing was pressed: the window did not come to the front.".into())
    }

    fn moves(&self, to: POINT) -> Step<()> {
        self.still_ours()?;
        // SAFETY: sizes of all screens together.
        let [left, top, wide, high] = unsafe {
            [SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN].map(|n| GetSystemMetrics(n))
        };
        // Windows counts a screen in 65536 steps; the middle of a dot is the one that comes back as that dot.
        let step = |at: i32, all: i32| ((i64::from(at) * 65_536 + 32_768) / i64::from(all.max(1))) as i32;
        let how = MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK;
        send(&[event(how, step(to.x - left, wide), step(to.y - top, high))])
    }
}

impl Drop for Ours<'_> {
    fn drop(&mut self) {
        // Not when they took the window: then it is where they want it, and so is the pointer once they moved it.
        // SAFETY: puts back what we changed.
        unsafe {
            if !self.line.over() && self.before != self.root && list::is_there(self.before) {
                let _ = SetForegroundWindow(self.before);
            }
            if !self.line.over() && self.line.shared.has_mouse() {
                let _ = SetCursorPos(self.pointer.x, self.pointer.y);
            }
        }
        self.line.shared.use_mouse(false);
    }
}

fn event(what: MOUSE_EVENT_FLAGS, x: i32, y: i32) -> INPUT {
    let mi = MOUSEINPUT { dx: x, dy: y, dwFlags: what, dwExtraInfo: OURS, ..Default::default() };
    INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi } }
}

fn send(all: &[INPUT]) -> Step<()> {
    // SAFETY: plain values.
    let sent = unsafe { SendInput(all, size_of::<INPUT>() as i32) };
    if sent as usize == all.len() {
        return Ok(());
    }
    Err("Nothing was pressed: Windows did not let us.".into())
}
