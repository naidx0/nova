//! On a Mac the empty page stays ready.

use crate::Pages;

impl Pages {
    pub fn stays_ready(&self, _: bool) {}

    pub fn went_idle(&self) -> bool {
        false
    }
}

pub fn looks() {}
