//! Following another computer of the person while it brings itself to the newest Nova. Not through the connection of a window:
//! that ends when the two no longer speak the same words, and this must not.

use crate::Road;
use nova_model::{HowFar, Newest};
use tokio::sync::{mpsc, watch};

#[derive(Clone, Debug, PartialEq)]
pub enum Stands {
    /// It was not heard yet.
    Dials,
    Says(HowFar),
    /// A press is kept until it is back.
    Away,
    /// It went to change over, and was not heard since.
    NotBack,
    /// Its Nova is from before it could be asked. That one is updated there.
    Old,
}

/// Lives as long as somebody looks or a press is under way. Dropped, it ends nothing at the other computer.
pub struct Follows {
    asks: mpsc::UnboundedSender<Newest>,
    pub stands: watch::Receiver<Stands>,
}

impl Follows {
    /// The person wants it. Kept while the other one is away, and said again after a break until it is there.
    pub fn brings(&self, now: bool) {
        _ = self.asks.send(Newest { begins: true, now });
    }

    /// What it waits for is cut off.
    pub fn hurries(&self) {
        _ = self.asks.send(Newest { begins: false, now: true });
    }
}

pub fn follow(_road: impl Road) -> Follows {
    let (asks, _) = mpsc::unbounded_channel();
    Follows { asks, stands: watch::channel(Stands::Dials).1 }
}
