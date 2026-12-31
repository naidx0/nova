//! The newest version where no window is open and nobody may see one: the engine alone changes over. Its answer is the sign
//! of life. The version that ran before is the one that does all this, so it is there to go back to.

use crate::{Home, Id};
use std::{io, path::Path, process::Child};

/// The engine of the person's work, asked from outside. `program`: the file that runs.
pub trait Engine {
    /// A window is open. Then that one changes over and shows it.
    fn window(&self) -> bool;
    /// Whether this version can open the work, tried on a copy while everything goes on.
    fn reads(&self, program: &Path) -> bool;
    /// Waits until the engine that runs has made room for this one. False when that did not happen.
    fn leaves(&self, program: &Path) -> bool;
    fn starts(&self, program: &Path) -> io::Result<Child>;
    /// Whether this very program is the engine that answers now.
    fn answers(&self, program: &Path) -> bool;
}

#[derive(Debug, PartialEq, Eq)]
pub enum Behind {
    /// Nothing waits, or the engine did not make room.
    Nothing,
    /// A window is open, and it is its matter.
    Window,
    /// It cannot open the work as things are, so the one that runs was not even asked to go.
    Unread(Id),
    New(Id),
    /// It did not answer, and the one before it does again.
    Back(Id),
}

impl Home {
    pub fn behind(&self, _engine: &impl Engine) -> io::Result<Behind> {
        Ok(Behind::Nothing)
    }
}
