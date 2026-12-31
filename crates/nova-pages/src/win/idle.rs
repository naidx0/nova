//! The person's next page is made ahead, and with it runs the whole engine.

use std::time::Duration;

use crate::Pages;

impl Pages {
    /// Whether a tab has a page, also one that is not loaded.
    pub fn stays_ready(&self, _: bool) {}

    /// Whether the empty page went since this was asked last.
    pub fn went_idle(&self) -> bool {
        false
    }

    /// How long that takes, for the tests.
    pub fn idle_after(&self, _: Duration) {}
}
