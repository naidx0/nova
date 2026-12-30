//! What no turn, no step back and no copy of a project needs any more goes from Nova's own store.

use crate::{Shelf, git::Result};

impl Shelf {
    /// Gives how many bytes went.
    pub fn clears(&self, _: &dyn Fn() -> bool) -> Result<u64> {
        Ok(0)
    }
}
