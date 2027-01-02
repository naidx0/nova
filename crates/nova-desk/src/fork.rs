//! Another session begins with all that was said in one, and stands beside it.

use crate::Desk;
use nova_model::{Forked, ItemId, ThingId};

impl Desk {
    pub fn can_fork(&self, _: ThingId) -> bool {
        false
    }

    pub fn fork(&mut self, _: ThingId) -> Option<ThingId> {
        None
    }

    pub fn forked_at(&self, _: ThingId, _: ItemId) -> Option<&Forked> {
        None
    }

    pub fn in_copy(&self, _: ThingId) -> Option<bool> {
        None
    }

    pub fn works_in_copy(&mut self, _: ThingId, _: bool) {}
}
