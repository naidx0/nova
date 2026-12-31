//! What a system has to be able to do with one window. Windows is in `win`, the Mac in `mac`.

use crate::Room;
use crate::line::{No, Step};

/// One element of a window as its program describes it for screen readers.
#[derive(Clone, Debug, Default)]
pub struct Part {
    /// Stays the same as long as the element lives.
    pub key: Vec<i32>,
    pub deep: usize,
    pub role: Role,
    pub name: String,
    /// What stands in it. Never there for a password.
    pub value: String,
    /// It has a value that was not asked for: a password.
    pub hidden: bool,
    pub room: Room,
    /// It can be seen when nothing lies over the window: neither scrolled away nor folded in.
    pub seen: bool,
    pub states: Vec<&'static str>,
    /// It can take words.
    pub field: bool,
    /// Which one it is in the system's own list of this look.
    pub at: usize,
    /// In a Chromium document, which answers a press later.
    #[cfg(windows)]
    pub page: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Role {
    /// Can be pressed, typed into or chosen, so it gets a number.
    Thing(&'static str),
    /// Holds others and is worth a line when it has a name.
    Group(&'static str),
    Words,
    /// One field of a row.
    Cell,
    #[default]
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Press {
    pub right: bool,
    pub times: u32,
}

/// A picture of the window: PNG.
#[derive(Clone)]
pub struct Picture {
    pub png: Vec<u8>,
    /// How many dots of it are one on the screen.
    pub scale: f64,
    /// Where it begins, counted from the corner of the window.
    pub corner: (i32, i32),
}

/// Said of a part when nothing in the background works.
pub const NEEDS_PERSON: &str = "needs the person: this cannot be done in the background. Use yourTurn(\"why\").";

/// The keys that a window can get without the person's keyboard. Each system has its number for each, in this order.
pub const KEYS: &str =
    "Enter Tab Escape Backspace Delete Space ArrowUp ArrowDown ArrowLeft ArrowRight Home End PageUp PageDown F2";

pub fn code(key: &str, codes: &[u16; 15]) -> Option<u16> {
    KEYS.split(' ').position(|it| it == key).map(|n| codes[n])
}

/// Every call ends with the thing done, or with a reason and nothing done. None of them may bring the window to the
/// front or move the person's mouse, except `mouse`.
pub trait Reach {
    /// The window is still there.
    fn lives(&self) -> bool;
    /// The tree, parents first. `all`: also the lines of lists that are scrolled away.
    fn look(&self, all: bool) -> Step<Vec<Part>>;
    /// Everything that stands in one of them.
    fn read(&self, part: &Part) -> Step<String>;
    fn press(&self, part: &Part, how: Press) -> Step<()>;
    /// The same at a place, counted from the corner, for what no tree tells of. `still` as for `mouse`. The program gets it
    /// as a message, and nobody knows whether it listens to those.
    fn press_at(&self, at: (i32, i32), how: Press, still: &dyn Fn(bool) -> Step<()>) -> Step<()>;
    /// Only into one that takes words.
    fn write(&self, part: &Part, words: &str, add: bool) -> Step<()>;
    fn choose(&self, part: &Part, option: &str) -> Step<()>;
    fn menu(&self, path: &[String]) -> Step<()>;
    /// One of `KEYS`, or one letter.
    fn key(&self, part: Option<&Part>, key: &str) -> Step<()>;
    /// The same with Ctrl, or Cmd on a Mac, held: one of `KEYS`, or one letter or digit.
    fn held_key(&self, part: Option<&Part>, key: &str, shift: bool) -> Step<()>;
    /// From one place to another, both counted from the corner, as the program would hear it of a mouse. `still` as for
    /// `mouse`.
    fn drag(&self, from: (i32, i32), to: (i32, i32), still: &dyn Fn(bool) -> Step<()>) -> Step<()>;
    /// False at the end.
    fn scroll(&self, part: Option<&Part>, down: bool) -> Step<bool>;
    fn bring_into_sight(&self, part: &Part) -> Step<()>;
    fn picture(&self, part: Option<&Part>) -> Step<Picture>;
    /// What the menus of the window hold, a line for each, when that can be read without opening them.
    fn menus(&self) -> Vec<String>;
    /// Where the window begins on the screen.
    fn corner(&self) -> (i32, i32);
    /// With the person's own mouse, after their yes. The place counts from the corner. `still` says whether what they
    /// said yes to is there: asked once before the pointer goes there, and once more, with true, when it is over it.
    fn mouse(&self, at: (i32, i32), how: Press, still: &dyn Fn(bool) -> Step<()>) -> Step<()>;
}

impl Part {
    /// For the words beside the pointer.
    pub fn short_name(&self) -> String {
        match self.role {
            Role::Thing(role) | Role::Group(role) if self.name.trim().is_empty() => format!("a {role}"),
            _ => crate::words::short(&self.name),
        }
    }

    /// Why something was not done to it: its name, and then these words.
    pub fn no(&self, why: &str) -> No {
        No::Why(format!("{} {why}", self.name_or_role()))
    }

    pub fn name_or_role(&self) -> String {
        match self.role {
            Role::Thing(role) | Role::Group(role) if self.name.is_empty() => format!("The {role}"),
            _ => format!("\"{}\"", crate::words::short(&self.name)),
        }
    }
}
