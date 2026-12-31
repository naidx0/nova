//! How large what the window knows is, by owner.

use crate::Desk;

/// Something that takes memory: what it is, how many of them, and how large they are together.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Weight {
    pub what: &'static str,
    pub many: usize,
    pub bytes: usize,
}

impl Desk {
    /// All of it, the largest first.
    pub fn weighs(&self) -> Vec<Weight> {
        vec![]
    }
}
