//! The window's own mouse, for the page that lies under the pointer.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use windows::Win32::Foundation::{LPARAM, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime;
use windows::Win32::UI::WindowsAndMessaging::*;

use super::Inner;
use crate::{Button, Does, Mouse, PageId};

#[derive(Clone, Copy)]
struct Press {
    button: Button,
    at: (i32, i32),
    when: u32,
}

// What is held, as a mouse message says it.
const LEFT: i32 = 0x01;
const RIGHT: i32 = 0x02;
const SHIFT: i32 = 0x04;
const CTRL: i32 = 0x08;
const MIDDLE: i32 = 0x10;
const SIDES: i32 = 0x60;

/// The window says what lies under the pointer when it draws again. A turn of the wheel does not wait for that, so it
/// is kept for so many milliseconds.
const EARLY: u32 = 250;
/// By then it has said it.
const SAID: u32 = 100;

#[derive(Default)]
pub struct Pointer {
    over: Cell<Option<PageId>>,
    /// Where a button went down that is still held.
    pressed: Cell<Option<PageId>>,
    /// When it last moved.
    moved: Cell<u32>,
    /// The last press. The window's class does not tell double presses by itself.
    last: Cell<Option<Press>>,
    /// Turns of the wheel over no page yet, and when.
    early: RefCell<Vec<(u32, WPARAM, LPARAM, u32)>>,
}

impl Pointer {
    pub fn forget(&self, id: PageId) {
        for of in [&self.over, &self.pressed] {
            if of.get() == Some(id) {
                of.set(None);
            }
        }
    }

    fn is_double(&self, button: Button, at: (i32, i32)) -> bool {
        // SAFETY: these only read numbers.
        let (now, within, near) =
            unsafe { (GetTickCount(), GetDoubleClickTime(), GetSystemMetrics(SM_CXDOUBLECLK).max(4)) };
        let double = self.last.get().is_some_and(|last| {
            last.button == button
                && now.wrapping_sub(last.when) <= within
                && (at.0 - last.at.0).abs() <= near
                && (at.1 - last.at.1).abs() <= near
        });
        self.last.set((!double).then_some(Press { button, at, when: now }));
        double
    }
}

fn low(l: isize) -> i32 {
    i32::from(l as u16 as i16)
}

fn high(l: isize) -> i32 {
    i32::from((l >> 16) as u16 as i16)
}

impl Inner {
    /// Whether this turn of the wheel, or this step of a hand that pulls something in a page, is the page's alone. The window
    /// would draw itself anew for each, with nothing new in it, and the page would wait for that. Where the pointer just moved,
    /// the window may still have to say that something lies there.
    pub fn is_a_pages(&self, message: u32, w: WPARAM) -> bool {
        // SAFETY: only reads a number.
        let still = || unsafe { GetTickCount() }.wrapping_sub(self.pointer.moved.get()) >= SAID;
        match message {
            WM_MOUSEWHEEL | WM_MOUSEHWHEEL => self.pointer.over.get().is_some() && still(),
            WM_MOUSEMOVE => low(w.0 as isize) & (LEFT | MIDDLE) != 0 && self.pointer.pressed.get().is_some(),
            _ => false,
        }
    }

    pub fn pointer_over(self: &Rc<Self>, id: Option<PageId>) {
        let before = self.pointer.over.replace(id);
        if let Some(left) = before.filter(|_| before != id && self.pointer.pressed.get() != before) {
            self.leave(left);
        }
        let early = self.pointer.early.take();
        if id.is_some() {
            // SAFETY: only reads a number.
            let now = unsafe { GetTickCount() };
            for (message, w, l, _) in early.into_iter().filter(|(.., when)| now.wrapping_sub(*when) < EARLY) {
                self.mouse_message(message, w, l);
            }
        }
    }

    fn leave(self: &Rc<Self>, id: PageId) {
        self.mouse(id, Mouse { does: Does::Leave, at: (0, 0), held: [false; 3], ctrl: false, shift: false });
    }

    /// One message of the window's mouse.
    pub fn mouse_message(self: &Rc<Self>, message: u32, w: WPARAM, l: LPARAM) {
        if message == windows::Win32::UI::Controls::WM_MOUSELEAVE {
            return self.pointer.over.get().into_iter().for_each(|id| self.leave(id));
        }
        if message == WM_MOUSEMOVE {
            // SAFETY: only reads a number.
            self.pointer.moved.set(unsafe { GetTickCount() });
        }
        let flags = low(w.0 as isize);
        let on = |bits: i32| flags & bits != 0;
        let held = [on(LEFT), on(RIGHT), on(MIDDLE)];
        let any = held.iter().any(|h| *h) || on(SIDES);
        let side = if high(w.0 as isize) == 1 { Button::Back } else { Button::Forward };
        let mut point = POINT { x: low(l.0), y: high(l.0) };
        let (button, down) = match message {
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => (Button::Left, true),
            WM_RBUTTONDOWN | WM_RBUTTONDBLCLK => (Button::Right, true),
            WM_MBUTTONDOWN | WM_MBUTTONDBLCLK => (Button::Middle, true),
            WM_XBUTTONDOWN | WM_XBUTTONDBLCLK => (side, true),
            WM_LBUTTONUP => (Button::Left, false),
            WM_RBUTTONUP => (Button::Right, false),
            WM_MBUTTONUP => (Button::Middle, false),
            _ => (side, false),
        };
        let does = match message {
            WM_MOUSEMOVE => Does::Move,
            WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
                // SAFETY: a live window; these come with a place on the screen.
                let _ = unsafe { ScreenToClient(self.window, &mut point) };
                let by = high(w.0 as isize);
                if message == WM_MOUSEWHEEL { Does::Wheel(by) } else { Does::WheelAcross(by) }
            }
            _ if down && self.pointer.is_double(button, (point.x, point.y)) => Does::Double(button),
            _ if down => Does::Down(button),
            WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP | WM_XBUTTONUP => Does::Up(button),
            _ => return,
        };
        let (over, pressed) = (self.pointer.over.get(), self.pointer.pressed.get());
        let to = match does {
            // Something of the window is dragged across the page.
            Does::Move if any && pressed.is_none() => None,
            // The press was on something of the window.
            Does::Up(_) => pressed,
            _ => pressed.or(over),
        };
        if to.is_none() && matches!(does, Does::Wheel(_) | Does::WheelAcross(_)) {
            let mut early = self.pointer.early.borrow_mut();
            // SAFETY: only reads a number.
            let now = unsafe { GetTickCount() };
            early.retain(|(.., when)| now.wrapping_sub(*when) < EARLY);
            early.push((message, w, l, now));
        }
        if down {
            self.pointer.pressed.set(to);
        } else if !any {
            self.pointer.pressed.set(None);
        }
        let Some(place) = to.and_then(|id| self.page(id)?.room()) else { return };
        let mouse =
            Mouse { does, at: (point.x - place[0], point.y - place[1]), held, ctrl: on(CTRL), shift: on(SHIFT) };
        let Some(id) = to else { return };
        self.mouse(id, mouse);
        if !any && pressed.is_some() && over != pressed {
            self.leave(id);
        }
    }
}
