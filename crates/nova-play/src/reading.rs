//! One open file per phone. A lost connection closes the dialog, as does
//! choosing a different card. The person can then open the first card again.
use crate::{Result, issue, tab};
use nova_desk::Desk;
use nova_model::{Down, ItemId, ThingId, Up};
use serde_json::json;
use std::collections::{BTreeSet, VecDeque};

#[derive(Clone, Copy)]
pub struct Card {
    pub index: usize,
    pub thread: ThingId,
    pub item: ItemId,
}

#[derive(Default)]
pub struct Copies {
    reader: tab::Reading,
    serial: u32,
    pending: Option<Card>,
    closed: VecDeque<Card>,
    pub reopened: BTreeSet<usize>,
    pub seen: BTreeSet<usize>,
}

impl Copies {
    pub fn press(&mut self, desk: &Desk, card: Card) -> Option<Up> {
        let request = self.serial + 1;
        let message = json!({"action":"read","thread":card.thread,"item":card.item,"request":request});
        let up = self.reader.ask(desk, &message.to_string())?;
        if let Some(previous) = self.pending.replace(card) {
            self.closed.push_back(previous);
        }
        self.serial = request;
        Some(up)
    }

    pub fn hear(&mut self, desk: &Desk, down: &Down) -> Result<bool> {
        let handled = self.reader.hear(down);
        if matches!(down, Down::Bye { .. })
            && let Some(card) = self.pending.take()
        {
            self.closed.push_back(card);
        }
        if handled && let Some(reply) = self.reader.take(desk) {
            let card = self.pending.take().ok_or_else(|| issue("copy", "an old reply reopened the phone copy"))?;
            if reply["request"] != self.serial
                || reply["text"] != format!("Open at eight, counter {}", card.index)
                || !self.seen.insert(card.index)
            {
                return Err(issue("copy", "the phone showed a different, old or repeated copy"));
            }
        }
        Ok(handled)
    }

    // Only a confirmed close permits another press. A live, unanswered
    // request keeps waiting until the ordinary five-second verdict.
    pub fn again(&mut self, desk: &Desk) -> Option<Up> {
        if self.pending.is_some() {
            return None;
        }
        let card = *self.closed.front()?;
        let up = self.press(desk, card)?;
        self.closed.pop_front();
        self.reopened.insert(card.index);
        println!("read again card={} request={}", card.index, self.serial);
        Some(up)
    }
}
