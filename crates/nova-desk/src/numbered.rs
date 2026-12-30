//! For a picture that is kept, and made anew only where something changed. The desk says of a line in the list, and of a row
//! of a talk, by which number it stands: as long as that is the same it looks the same. What more than its own row can change
//! has none, and is made anew each time.

use crate::{
    Desk, RowId, View,
    chat::{Chat, Slot},
    places::Tab,
};
use nova_model::{HostId, Mark, ThingId, computer};
use std::collections::HashSet;

/// What the lines of all sessions have in common. Is this another one, all of them are.
#[derive(Clone, Debug, PartialEq)]
pub struct Common {
    computers: Vec<(Option<HostId>, Option<ThingId>, [bool; 3], String, computer::Kind)>,
    projects: u64,
    moved: u64,
}

/// What says which sessions there are and in which order. Is this the same, only a line without a number can be another one.
#[derive(Clone, Debug, PartialEq)]
pub struct Order {
    pub common: Common,
    rows: u64,
    views: Vec<View>,
    threads: Vec<ThingId>,
    settled: Vec<ThingId>,
}

/// A row of a talk: whose it is, and by which number it stands, if it has one: the talk as it was opened this time, its number
/// there, and how deep it stands.
pub type RowStands = (RowId, Option<(u32, u32, u8)>);

impl Chat {
    pub(crate) fn stands(&self, slot: &Slot) -> RowStands {
        (slot.id, Some((self.born, slot.version, slot.inside)))
    }
}

impl Desk {
    fn common(&self) -> Common {
        let turns = self.rows.turns();
        let one = |at: usize| {
            let it = &self.hosts[at];
            (it.id, it.nova, [self.away(at), it.room(), it.over], self.nick(at), self.computer(at).made)
        };
        let computers = (0..self.hosts.len()).map(one).collect();
        Common { computers, projects: turns.projects, moved: turns.moved }
    }

    pub fn order(&self) -> Order {
        Order {
            common: self.common(),
            rows: self.rows.turns().all,
            views: self.places.tabs.iter().flat_map(Tab::views).collect(),
            threads: self.threads().to_vec(),
            settled: self.settled().to_vec(),
        }
    }

    /// Whether that is still so, without a copy of the lists.
    pub fn keeps(&self, it: &Order) -> bool {
        self.rows.turns().all == it.rows
            && self.threads() == it.threads
            && self.settled() == it.settled
            && self.places.tabs.iter().flat_map(Tab::views).eq(it.views.iter().copied())
            && self.common() == it.common
    }

    /// Of these more is known than their row: something is typed, kept or waits there, somebody helps them, or they
    /// need the person.
    pub fn told_beside(&self) -> HashSet<ThingId> {
        let words = self.slips.iter().filter(|(_, it)| it.waits_to_go() || !it.text.trim().is_empty());
        let words = words.map(|(id, _)| ThingId(*id)).chain(self.drafts.keys().copied());
        words.chain(self.has_helpers()).chain(self.needing()).collect()
    }

    /// The number of the line of this session. `beside`: as `told_beside` says.
    pub fn line_stands(&self, id: ThingId, beside: &HashSet<ThingId>) -> Option<u64> {
        let it = self.thing(id).filter(|_| !beside.contains(&id))?;
        // The words of a limit change with the time. One that works can wait for its computer, or was told to stop.
        let rests = !matches!(it.mark, Mark::Working { .. } | Mark::Asks) && it.limit.is_none();
        self.rows.get(&id.0).filter(|_| rests).map(|it| it.turn)
    }

    /// The numbers of the rows of this talk, in order.
    pub fn row_stands(&self, thing: ThingId) -> impl Iterator<Item = RowStands> {
        let chat = self.chat(thing);
        let rows = chat.map_or(&[][..], |it| it.rows());
        rows.iter().filter_map(move |it| Some(chat?.stands(it)))
    }
}
