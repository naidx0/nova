//! What agents said to each other. Nothing is written down a second time for it: the messages, the steps that sent them and
//! what is still waited for say all of it.

use crate::{Finder, PLACES, Result, Write, column};
use nova_model::{Answered, Body, Hop, Item, ItemId, Ms, Said, Sent, ThingId, Who, said_line};
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

/// Under this name it is kept that a call took the answer to its message, which then stands in no message of its own.
const TOOK: &str = "took";

/// When it came, and the last words of the one that gave it.
#[derive(Serialize, Deserialize)]
struct Took {
    at: Ms,
    last: Option<ItemId>,
}

/// Where the message is said in the talk of the one that sent it.
pub fn step_of(message: ItemId) -> ItemId {
    ItemId(Uuid::new_v5(&message.0, b"did"))
}

/// Its place in the order of time, over all talks: the moment, and within it something that is always the same.
fn place(at: Ms, id: ItemId) -> u64 {
    ((at.max(0) as u64) << 20) | (id.0.as_u128() as u64 & 0xF_FFFF)
}

impl Write<'_> {
    pub fn took_answer(&mut self, message: ItemId, last: Option<ItemId>) -> Result<()> {
        self.keep(TOOK, message.0, Some(&Took { at: self.now, last }))
    }
}

impl Finder {
    /// What was said in the work that began in this thread, in it and in all that it started: the newest `count` before
    /// that place, and whether there are more.
    pub fn hops(&self, thing: ThingId, before: Option<u64>, count: usize) -> Result<(Vec<Hop>, bool)> {
        let before = before.unwrap_or(u64::MAX);
        let mut all: HashMap<(ItemId, bool), Hop> = HashMap::new();
        let sql = "WITH RECURSIVE work (id) AS (SELECT ? UNION SELECT chains.thing FROM chains JOIN work ON chains.by = work.id)
                   SELECT rows.key FROM work JOIN rows ON rows.id = work.id";
        let mut talks = self.0.prepare_cached(sql)?;
        let talks = talks.query_map([thing.0], |r| r.get::<_, i64>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
        // A message by an agent, or what one did, which may be the step that sent it. That stands at the front, before all
        // words, so nobody's words can look like it. No index: to make one held up the first start on a large file for 2 s.
        let sql = "SELECT json FROM items WHERE key > ? AND key < ?
                   AND (instr(substr(json, 1, 300), '\"body\":{\"said\":{\"by\":{\"agent\":') > 0
                     OR instr(substr(json, 1, 300), '\"body\":{\"did\":') > 0) ORDER BY key DESC";
        let mut items = self.0.prepare_cached(sql)?;
        for key in talks {
            // Twice as many as are wanted: the two ends of one message are not quite equally old.
            let mut newest: Vec<u64> = all.values().map(|hop| hop.n).collect();
            newest.sort_unstable_by_key(|n| std::cmp::Reverse(*n));
            let (enough, mut here) = (newest.get(2 * count).copied().unwrap_or(0), HashSet::new());
            for item in items.query_map([key * PLACES, (key + 1) * PLACES], column::<Item>)? {
                let hops = self.hops_of(item?)?;
                let old = hops.iter().any(|hop| hop.n < enough);
                for hop in hops.into_iter().filter(|hop| hop.n < before) {
                    here.insert(hop.n);
                    // The step knows where it was said, and both know the rest.
                    let known = all.entry((hop.id, hop.answer)).or_insert_with(|| hop.clone());
                    known.item = known.item.or(hop.item);
                }
                // The oldest of them is older than whatever is left of this talk.
                if old || here.len() > count {
                    break;
                }
            }
        }
        let mut all: Vec<Hop> = all.into_values().collect();
        all.sort_unstable_by_key(|hop| std::cmp::Reverse(hop.n));
        // Two of one moment can have the same place, and the next page asks for what is before it: so both or none.
        let shown = all.partition_point(|hop| hop.n >= all.get(count.saturating_sub(1)).map_or(0, |last| last.n));
        let older = all.len() > shown;
        all.truncate(shown);
        for hop in all.iter_mut().filter(|hop| !hop.answer) {
            let sent =
                self.item(hop.id)?.and_then(|it| if let Body::Said(said) = it.body { Some(said.sent) } else { None });
            // Whoever got it is gone.
            hop.sent = sent.unwrap_or(Sent::Unsure);
            hop.item = Some(step_of(hop.id))
                .filter(|step| hop.item == Some(*step) || self.item(*step).is_ok_and(|it| it.is_some()));
            hop.waits = self.0.prepare_cached("SELECT 1 FROM waits WHERE id = ?")?.exists([hop.id.0])?;
        }
        Ok((all, older))
    }

    fn hops_of(&self, item: Item) -> Result<Vec<Hop>> {
        let Item { id, thing, at, body, .. } = item;
        let message = |id, from, to, line, item| Hop {
            n: place(at, id),
            id,
            answer: false,
            from,
            to,
            at,
            line,
            sent: Sent::Unsure,
            waits: false,
            item,
        };
        Ok(match body {
            Body::Said(Said { by: Who::Agent(from), answers, .. }) if from == thing => {
                let hop = |it: Answered| Hop {
                    n: place(at, it.to),
                    id: it.to,
                    answer: true,
                    from: it.from,
                    to: thing,
                    at,
                    line: it.line,
                    sent: Sent::Taken,
                    waits: false,
                    item: it.last,
                };
                answers.into_iter().map(hop).collect()
            }
            Body::Said(Said { by: Who::Agent(from), text, .. }) => {
                vec![message(id, from, thing, said_line(&text), None)]
            }
            Body::Did(did) => {
                let (Some(said), Some(to)) = (did.said, did.thing) else { return Ok(vec![]) };
                let mut hops = vec![];
                if let Some(Took { at, last }) = self.took(said.id)? {
                    let words = last.map_or(Ok(None), |last| self.item(last))?;
                    let line = words.and_then(|it| {
                        if let Body::Words { text, .. } = it.body { Some(said_line(&text)) } else { None }
                    });
                    hops.push(Hop {
                        n: place(at, said.id),
                        id: said.id,
                        answer: true,
                        from: to,
                        to: thing,
                        at,
                        line: line.unwrap_or_default(),
                        sent: Sent::Taken,
                        waits: false,
                        item: last,
                    });
                }
                hops.push(message(said.id, thing, to, said.line, Some(id)));
                hops
            }
            _ => vec![],
        })
    }

    fn took(&self, message: ItemId) -> Result<Option<Took>> {
        let mut one = self.0.prepare_cached("SELECT json FROM kept WHERE kind = ? AND id = ?")?;
        Ok(one.query_row(params![TOOK, message.0], column).optional()?)
    }

    pub fn item(&self, id: ItemId) -> Result<Option<Item>> {
        let sql = "SELECT items.json FROM items JOIN rows ON rows.key = items.key >> 32 WHERE items.id = ?";
        Ok(self.0.prepare_cached(sql)?.query_row([id.0], column).optional()?)
    }
}
