//! What Nova is at.

use crate::Desk;
use nova_model::{Errand, ErrandId, Mark, Ms, Stands};
use std::cmp::Reverse;

/// So many that are over still show, and for so long.
const LATELY: usize = 3;
const DAY: Ms = 24 * 3_600_000;

impl Desk {
    /// Those that are not over, as they were given, and behind them what ended lately.
    pub fn errands(&self) -> Vec<&Errand> {
        let all = self.all::<Errand>().map(|it| it.0);
        let (mut over, mut open): (Vec<_>, Vec<_>) = all.partition(|it| it.state.over());
        open.sort_unstable_by_key(|it| (it.made, it.id));
        over.retain(|it| self.now - it.touched < DAY);
        over.sort_unstable_by_key(|it| (Reverse(it.touched), it.id));
        over.truncate(LATELY);
        open.extend(over);
        open
    }

    pub fn errand(&self, id: ErrandId) -> Option<&Errand> {
        self.one(id.0)
    }

    /// Whether the person has to do something before it goes on: it says so, its thread asks, or Nova asks and is at
    /// nothing else.
    pub fn errand_waits(&self, it: &Errand) -> bool {
        let asks = |id| self.thing(id).is_some_and(|t| t.is_thread() && t.mark == Mark::Asks);
        let alone = || self.errands().iter().filter(|it| !it.state.over()).count() == 1;
        match it.state {
            Stands::Waits(_) => true,
            Stands::AtIt => it.thing.is_some_and(asks) || self.nova().is_some_and(asks) && alone(),
            Stands::Done(_) | Stands::GaveUp(_) => false,
        }
    }
}
