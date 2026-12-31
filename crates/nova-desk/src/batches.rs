//! The helpers of a session by the message that started them, as both views of the page of helpers show them.

use crate::{Desk, words::Stand};
use nova_model::{BatchId, Ms, StartedBy, ThingId};

#[derive(Clone, Debug, PartialEq)]
pub struct Batch {
    /// Nothing: their engine is from before batches. Then nothing can be done with all of them at once.
    pub id: Option<BatchId>,
    /// Nothing: nobody wrote down what started them.
    pub by: Option<StartedBy>,
    pub began: Ms,
    /// When the last of them ended, once nobody works any more. Nothing also when nobody wrote that down.
    pub ended: Option<Ms>,
    /// With those that helpers of it started, in the order in which they were started.
    pub all: Vec<ThingId>,
    pub stand: Stand,
    /// So many are at work that their agent cannot end alone. They end with the turn of their session.
    pub stays: usize,
    /// All of them are put away.
    pub away: bool,
}

impl Desk {
    /// What began last is first.
    pub fn batches(&self, _of: ThingId) -> Vec<Batch> {
        vec![]
    }

    /// Everybody in it who can be stopped now, and nobody who comes later.
    pub fn stop_batch(&mut self, _batch: BatchId) {}

    /// Everybody in it, in one press.
    pub fn put_batch_away(&mut self, _batch: BatchId) {}

    /// Those that such a press took, and not one that was away before.
    pub fn bring_batch_back(&mut self, _batch: BatchId) {}
}
