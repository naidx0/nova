//! Hears the person's own keys before a page gets them.
//!
//! A page in the window has no window of its own, so its mouse comes through `Pages::mouse` anyway. Keys go to the
//! engine directly, so Windows is asked to announce each one first. What an agent types goes through DevTools and never
//! passes here, so the two cannot be mixed up. It listens on its own thread, so a busy window never makes typing lag,
//! and only while an agent holds a page that is in front of the person.

use std::sync::{Arc, Mutex, mpsc};
use std::thread::JoinHandle;

use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::line::{Job, Shared};
use crate::{Chord, End, Holder, Ours};

struct Heard {
    window: isize,
    ours: Ours,
    pages: Vec<Arc<Shared>>,
}

static HEARD: Mutex<Option<Heard>> = Mutex::new(None);

/// Dropping it stops listening.
pub struct Ear {
    thread: u32,
    join: Option<JoinHandle<()>>,
}

/// Sets whose keys matter. Nothing listens while there is no page.
pub fn listen(ear: &mut Option<Ear>, window: isize, ours: Ours, pages: Vec<Arc<Shared>>) {
    let any = !pages.is_empty();
    *HEARD.lock().unwrap_or_else(|e| e.into_inner()) = any.then_some(Heard { window, ours, pages });
    if any != ear.is_some() {
        *ear = any.then(Ear::start);
    }
}

impl Ear {
    fn start() -> Self {
        let (ready, started) = mpsc::channel();
        let join = std::thread::spawn(move || {
            // SAFETY: the hook lives as long as this thread pumps messages and is removed before it ends.
            unsafe {
                let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), None, 0);
                let _ = ready.send(GetCurrentThreadId());
                let mut message = MSG::default();
                while GetMessageW(&mut message, None, 0, 0).as_bool() {}
                if let Ok(hook) = hook {
                    let _ = UnhookWindowsHookEx(hook);
                }
            }
        });
        Self { thread: started.recv().unwrap_or(0), join: Some(join) }
    }
}

impl Drop for Ear {
    fn drop(&mut self) {
        // SAFETY: posting to a thread by id is safe even when it is gone.
        let _ = unsafe { PostThreadMessageW(self.thread, WM_QUIT, WPARAM(0), LPARAM(0)) };
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

unsafe extern "system" fn on_key(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: Windows passes a live KBDLLHOOKSTRUCT for every announced key.
    unsafe {
        if code >= 0 && matches!(w.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN) {
            pressed((*(l.0 as *const KBDLLHOOKSTRUCT)).vkCode);
        }
        CallNextHookEx(None, code, w, l)
    }
}

fn pressed(key: u32) {
    let alone = [VK_SHIFT, VK_LSHIFT, VK_RSHIFT, VK_CONTROL, VK_LCONTROL, VK_RCONTROL, VK_MENU, VK_LMENU, VK_RMENU];
    if alone.iter().any(|k| u32::from(k.0) == key) {
        return;
    }
    let heard = HEARD.lock().unwrap_or_else(|e| e.into_inner());
    let Some(heard) = &*heard else { return };
    // SAFETY: only asks which window is in front.
    if unsafe { GetForegroundWindow() }.0 as isize != heard.window || (heard.ours)(Chord::now(key)) {
        return;
    }
    for page in &heard.pages {
        let taken = page.note(|board| {
            let taken = board.focused && matches!(board.holder, Holder::Agent(_));
            if taken {
                board.holder = Holder::Person;
                board.cut.get_or_insert(End::Taken);
            }
            taken.then_some(board.run)
        });
        if let Some(run) = taken {
            page.jobs().push(Job::Taken { page: page.page, run });
        }
    }
}
