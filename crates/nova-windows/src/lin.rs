//! For tests alone: on Linux Nova sees no other window, hears nobody and sends no messages, so none can be lent.

use std::sync::Weak;

use crate::lend::Inner;
use crate::line::Line;
use crate::{Ear, Installed, Messages, Open, Room, Said, Still, Want, WindowId};

const NONE: &str = "Not on Linux.";

pub struct Live;

impl Live {
    pub fn new(_: WindowId, _: usize) -> Option<Self> {
        None
    }

    pub fn size(&self) -> Option<(i32, i32)> {
        None
    }

    pub fn place(&self, _: Room, _: Room) {}

    pub fn hide(&self) {}
}

/// The system plays nothing here.
pub enum Plays {}

impl Plays {
    pub fn new(_: isize) -> Option<Self> {
        None
    }

    pub fn turns(&self, _: &[Still], _: &[f64], _: Room, _: f64, _: f32) -> bool {
        match *self {}
    }

    pub fn passes(&self, _: &Still, _: Room, _: f64, _: f64, _: f64, _: f32) -> bool {
        match *self {}
    }

    #[allow(clippy::too_many_arguments, reason = "as where there is one")]
    pub fn shines(&self, _: &Still, _: [f64; 4], _: &Still, _: Room, _: [f64; 2], _: f64, _: f64) -> bool {
        match *self {}
    }
}

pub struct Stage;

impl Stage {
    pub fn new(_: WindowId, _: usize) -> Self {
        Self
    }

    pub fn goes(&mut self, _: Option<(Room, Room)>) {}
}

pub struct Watch;

impl Watch {
    pub fn start(_: Weak<Inner>) -> Option<Self> {
        None
    }

    pub fn look_again(&self) {}

    pub fn ear(&self) -> Self {
        Self
    }

    pub fn hears(&self) -> bool {
        false
    }
}

pub fn is_locked() -> bool {
    false
}

pub fn moves() -> bool {
    true
}

pub fn open() -> Vec<Open> {
    vec![]
}

pub fn installed() -> Vec<Installed> {
    vec![]
}

pub fn starts(_: &Installed) -> Result<(), String> {
    Err(NONE.into())
}

pub fn is_of(_: WindowId, _: &Installed) -> bool {
    false
}

pub fn picture(_: Line) -> Result<Vec<u8>, String> {
    Err(NONE.into())
}

pub fn lends(_: WindowId) -> Result<(), String> {
    Err(NONE.into())
}

pub fn may_work() -> Result<(), &'static str> {
    Err(NONE)
}

pub fn works(_: Line, _: &Want) {}

pub fn listen(_: Said) -> Result<Box<dyn Ear>, String> {
    Err(NONE.into())
}

pub fn holds() -> bool {
    false
}

pub fn messages(_: &str, then: impl Fn(Messages)) {
    then(Messages::Free);
}

pub fn asks_for_messages(_: &str, then: impl Fn(Messages)) {
    then(Messages::Free);
}

pub fn page_of_messages(_: &str) -> String {
    String::new()
}
