//! Whether what the person copied is there to paste. While another program holds the clipboard of Windows, the kit tries for
//! a quarter of a second, and then drops the copy and says so only in its log. What lay there before stayed, and Nova had
//! said that it is copied. A Mac's clipboard cannot be held.

use std::time::{Duration, Instant};

use windows::Win32::System::DataExchange::GetClipboardSequenceNumber;

use crate::nova::Post;

/// So long after it the kit has given up, also on a slow computer.
const WAITS: Duration = Duration::from_secs(1);
const EACH: Duration = Duration::from_millis(50);

pub const HELD: &str = "Not copied: another program holds the clipboard. Copy it again.";

/// Right before the kit hands it to the system. That happens on another thread, so nobody waits here.
pub fn watches(post: Post) {
    // Where the system does not say how often it was written, nobody can say that a copy did not arrive.
    let Some(before) = changes() else { return };
    std::thread::spawn(move || {
        let end = Instant::now() + WAITS;
        while changes().is_none_or(|now| now == before) {
            if Instant::now() > end {
                return post.send(|nova| nova.tell(HELD));
            }
            std::thread::sleep(EACH);
        }
    });
}

/// How often the clipboard was written since the computer began. None when the system does not let us know.
fn changes() -> Option<u32> {
    // SAFETY: it takes nothing and opens nothing.
    Some(unsafe { GetClipboardSequenceNumber() }).filter(|it| *it != 0)
}

#[cfg(test)]
mod tests {
    use stencil_ui::PointerButton;
    use windows::Win32::Foundation::{HANDLE, HWND};
    use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData};
    use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};

    use super::*;
    use crate::tests::Screen;

    /// `CF_UNICODETEXT`
    const WORDS: u32 = 13;

    /// The clipboard, held as another program does it.
    struct Held;

    impl Held {
        fn new() -> Self {
            let end = Instant::now() + Duration::from_secs(5);
            // SAFETY: opened here and closed on this thread, when this goes.
            while unsafe { OpenClipboard(None::<HWND>) }.is_err() {
                assert!(Instant::now() < end, "somebody else holds it");
                std::thread::sleep(EACH);
            }
            Self
        }

        fn takes(&self, words: &str) {
            let all: Vec<u16> = words.encode_utf16().chain([0]).collect();
            // SAFETY: the memory is as large as what goes into it, and belongs to the system once it took it.
            unsafe {
                EmptyClipboard().unwrap();
                let memory = GlobalAlloc(GMEM_MOVEABLE, all.len() * 2).unwrap();
                GlobalLock(memory).cast::<u16>().copy_from_nonoverlapping(all.as_ptr(), all.len());
                let _ = GlobalUnlock(memory);
                SetClipboardData(WORDS, Some(HANDLE(memory.0))).unwrap();
            }
        }
    }

    impl Drop for Held {
        fn drop(&mut self) {
            let _ = unsafe { CloseClipboard() };
        }
    }

    fn copies(s: &mut Screen) -> String {
        let tab = s.one(".tab.on");
        s.press_with(tab, PointerButton::Secondary);
        s.run(300.0);
        s.choose("Copy a link");
        s.run(48.0);
        assert_eq!(s.says(".note"), "The link is copied.");
        s.clipboard().expect("the kit is asked to copy it")
    }

    /// One test for both: there is one clipboard for the whole computer.
    #[test]
    fn a_copy_that_does_not_reach_the_clipboard_says_so_and_one_that_does_is_quiet() {
        let mut s = Screen::new();
        s.say("say Hello");
        s.until("the answer", |s| s.says(".answer").contains("Hello"));
        // As with a window of the system.
        s.window.nova.window = Some(1);

        // Here the test does what the kit does.
        let link = copies(&mut s);
        Held::new().takes(&link);
        std::thread::sleep(WAITS + EACH * 6);
        s.run(48.0);
        assert_ne!(s.window.nova.note(), Some(HELD), "it is there");

        let held = Held::new();
        copies(&mut s);
        s.until("it says so", |s| s.window.nova.note() == Some(HELD));
        drop(held);
    }
}
