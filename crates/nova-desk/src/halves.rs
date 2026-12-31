//! Who splits the view has an empty half. The tabs that are open are offered there.

use nova_model::{Ms, ThingId};

use crate::{Desk, TabId, View};

/// An open tab that can come into the half.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CanCome {
    pub id: TabId,
    /// What it is called after.
    pub main: View,
    /// When somebody had it in hand last.
    pub used: Option<Ms>,
}

impl Desk {
    /// The other tabs for this half, the one used last first.
    pub fn offered(&self, _new: ThingId) -> Vec<CanCome> {
        vec![]
    }

    /// This tab stands in the half now, and is none of its own any more.
    pub fn comes_into(&mut self, _new: ThingId, _from: TabId) {}

    /// The same for one that was looked for, open or not.
    pub fn finds_into(&mut self, _new: ThingId, it: ThingId) {
        self.visit(View::Thing(it));
    }
}
