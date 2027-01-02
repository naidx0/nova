//! Lending on Windows: what is open, a hand for each program of an agent, and the thread that hears the person.

mod act;
mod ear;
mod finger;
mod frame;
mod front;
mod held;
mod list;
mod live;
mod looks;
mod mouse;
mod old;
mod paint;
mod picture;
mod plays;
mod show;
mod start;
mod tells;
mod tree;
mod watch;

use windows::Win32::Media::{timeBeginPeriod, timeEndPeriod};
use windows::Win32::UI::WindowsAndMessaging::{SW_SHOWNOACTIVATE, ShowWindowAsync};

use crate::hand::work;
use crate::line::Line;
use crate::reach::Reach;
use crate::{Want, WindowId};

pub use ear::{holds, listen};
pub use list::open;
pub use live::{Live, Stage};
pub use mouse::idle;
pub use plays::{Behind, Does, HOW, Over, Plays, With};
pub use show::moves;
pub use start::{installed, is_of, starts};
pub use tells::{asks_for_messages, messages, page_of_messages};
pub use watch::{Watch, is_locked};

pub fn picture(line: Line) -> Result<Vec<u8>, String> {
    let root = list::window(line.shared.window);
    Ok(act::Win::new(line, root).picture(None)?.png)
}

/// The words for the person say why it cannot be. One that was made small is there again.
pub fn lends(window: WindowId) -> Result<(), String> {
    let it = list::window(window);
    if !list::is_there(it) {
        return Err("This window is closed.".into());
    }
    if let Some(no) = list::about(it).no {
        return Err(no.into());
    }
    if list::is_small(it) {
        // SAFETY: a wish. It is opened where it was, and stays behind what is in front.
        let _ = unsafe { ShowWindowAsync(it, SW_SHOWNOACTIVATE) };
    }
    Ok(())
}

/// Windows asks nobody.
pub fn may_work() -> Result<(), &'static str> {
    Ok(())
}

pub fn works(line: Line, want: &Want) {
    let _exact = Exact::new();
    let root = list::window(line.shared.window);
    let about = list::about(root);
    work(line.clone(), act::Win::new(line, root), about.name, about.program, want);
}

/// While it lives a wait of this program ends when it should. Otherwise each one may be 15 ms longer, and a program of an
/// agent waits after every step.
struct Exact;

impl Exact {
    fn new() -> Self {
        // SAFETY: given back in `drop`. It counts for this program only.
        let _ = unsafe { timeBeginPeriod(1) };
        Self
    }
}

impl Drop for Exact {
    fn drop(&mut self) {
        // SAFETY: as above.
        let _ = unsafe { timeEndPeriod(1) };
    }
}
