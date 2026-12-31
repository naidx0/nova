//! Keys with Ctrl, and dragging. A program that gets such a message asks Windows what is held meanwhile, and Windows
//! remembers that for each thread, or for two that share it. So this one shares it with that of the window for a moment. The
//! keys and the mouse of the person are not touched.

use std::time::Duration;

use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use super::list;
use super::old::{post, under};
use crate::line::{Line, Step};

/// A program has heard a message after so long, when it answers at all.
const HEARD: Duration = Duration::from_millis(15);
const STEPS: i32 = 12;
/// So long one that is told to give up may take for it.
const GIVES_UP: u32 = 100;

/// What the thread of a window takes for held, until this ends.
struct Holds {
    thread: u32,
    before: [u8; 256],
}

impl Holds {
    fn new(window: HWND, keys: &[VIRTUAL_KEY]) -> Step<Self> {
        const NO: &str = "Nothing was done: this window does not hear it in the background.";
        let mut before = [0; 256];
        // SAFETY: this thread has no window of its own, and both let go of each other in `drop`. The first makes the system
        // keep keys for this thread at all.
        unsafe {
            let _ = PeekMessageW(&mut MSG::default(), None, WM_USER, WM_USER, PM_NOREMOVE);
            let thread = GetWindowThreadProcessId(window, None);
            if thread == 0 || !AttachThreadInput(GetCurrentThreadId(), thread, true).as_bool() {
                return Err(NO.into());
            }
            let read = GetKeyboardState(&mut before);
            let it = Self { thread, before };
            read.map_err(|_| NO)?;
            let mut now = before;
            keys.iter().for_each(|key| now[usize::from(key.0)] |= 0x80);
            SetKeyboardState(&now).map_err(|_| NO)?;
            Ok(it)
        }
    }
}

impl Drop for Holds {
    fn drop(&mut self) {
        // SAFETY: as it was, and each has its own again.
        unsafe {
            let _ = SetKeyboardState(&self.before);
            let _ = AttachThreadInput(GetCurrentThreadId(), self.thread, false);
        }
    }
}

/// What is posted is heard after what is sent, so it is asked more than once.
fn is_heard(it: HWND, line: &Line) -> Step<()> {
    for _ in 0..3 {
        line.pause(HEARD)?;
        list::answers(it, 400);
    }
    Ok(())
}

pub fn key(it: HWND, code: u16, shift: bool, line: &Line) -> Step<()> {
    let mut held = vec![VK_CONTROL, VK_LCONTROL];
    if shift {
        held.extend([VK_SHIFT, VK_LSHIFT]);
    }
    line.go()?;
    let _holds = Holds::new(it, &held)?;
    // SAFETY: a question about the keyboard.
    let place = |key: u16| unsafe { MapVirtualKeyW(key.into(), MAPVK_VK_TO_VSC) } as isize;
    let far = [VK_UP, VK_DOWN, VK_LEFT, VK_RIGHT, VK_HOME, VK_END, VK_PRIOR, VK_NEXT, VK_DELETE];
    let how = 1 | place(code) << 16 | isize::from(far.iter().any(|it| it.0 == code)) << 24;
    post(it, WM_KEYDOWN, code.into(), how)?;
    // Held until the program has looked, also when this is cut off here.
    let heard = is_heard(it, line);
    post(it, WM_KEYUP, code.into(), how | 0xc000_0000u32 as i32 as isize)?;
    heard
}

/// Which window hears the mouse wherever it goes.
fn hears(root: HWND) -> HWND {
    let mut about = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
    // SAFETY: asks about the thread of a window that may be gone.
    let _ = unsafe { GetGUIThreadInfo(GetWindowThreadProcessId(root, None), &mut about) };
    about.hwndCapture
}

pub fn drag(root: HWND, from: (i32, i32), to: (i32, i32), line: &Line) -> Step<()> {
    let (it, _) = under(root, from).ok_or("Nothing was dragged: this place is not inside the window.")?;
    under(root, to).ok_or("Nothing was dragged: the other place is not inside the window.")?;
    // SAFETY: a question about a window that may be gone.
    if !unsafe { IsWindowEnabled(it) }.as_bool() {
        return Err("Nothing was dragged: what lies there is switched off.".into());
    }
    const HELD: usize = 1;
    let tells = |message: u32, held: usize, at: (i32, i32)| {
        // What it is in can move along.
        let mut place = POINT { x: at.0, y: at.1 };
        // SAFETY: a question about a window that may be gone.
        let _ = unsafe { ScreenToClient(it, &mut place) };
        post(it, message, held, (place.y << 16 | place.x & 0xffff) as isize)
    };
    line.go()?;
    let holds = Holds::new(it, &[VK_LBUTTON])?;
    tells(WM_MOUSEMOVE, 0, from)?;
    tells(WM_LBUTTONDOWN, HELD, from)?;
    let mut done = is_heard(it, line);
    let mut at = from;
    for step in 1..=STEPS {
        if done.is_err() {
            break;
        }
        let part = |a: i32, b: i32| a + (b - a) * step / STEPS;
        at = (part(from.0, to.0), part(from.1, to.1));
        done = tells(WM_MOUSEMOVE, HELD, at).and_then(|()| is_heard(it, line));
        let ears = hears(root);
        if !ears.is_invalid() && !list::belongs(ears, root) {
            gives_up(root, ears);
            return Err(
                "Nothing was dropped: Windows would carry this to where the person's own mouse is. Find another way, \
                        or use yourTurn(\"why\")."
                    .into(),
            );
        }
    }
    if done.is_err() {
        // Whoever stops it does not want it dropped half way.
        gives_up(root, it);
    }
    drop(holds);
    tells(WM_LBUTTONUP, 0, at)?;
    done
}

/// It is told to stop while the button is still held, for one that is let go drops what it has.
fn gives_up(root: HWND, ears: HWND) {
    let _ = post(ears, WM_KEYDOWN, VK_ESCAPE.0.into(), 1);
    for _ in 0..GIVES_UP {
        if hears(root).is_invalid() {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let _ = post(ears, WM_CANCELMODE, 0, 0);
}
