//! A question that the person put aside: it waits as one line over the box until they want it. That is this window's own.
//! Its agent waits on or works on, and nobody else hears of it.

use nova_model::{AskId, ItemId, ThingId};
use uuid::Uuid;

use crate::Desk;

/// What can wait over the box of a session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AtBox {
    Asks(AskId),
    /// A card of this answer, and which one of them.
    Card(ItemId, usize),
    /// A plan, as it was when they saw it.
    Plan(Uuid),
}

impl Desk {
    pub fn puts_aside(&mut self, _thing: ThingId, _all: &[AtBox], _aside: bool) {}

    pub fn is_put_aside(&self, _thing: ThingId, _it: AtBox) -> bool {
        false
    }

    /// What is ticked in a question that stands alone, before it is given.
    pub fn ticked(&self, _thing: ThingId, _ask: AskId) -> Vec<u32> {
        vec![]
    }

    pub fn ticks(&mut self, _thing: ThingId, _ask: AskId, _all: Vec<u32>) {}
}
