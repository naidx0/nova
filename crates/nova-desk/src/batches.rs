//! The helpers of a session by the message that started them, as both views of the page of helpers show them.

use crate::{Desk, acts::Slip, words::Stand};
use nova_model::{Act, BatchId, DoBatch, Kind, Ms, StartedBy, Thing, ThingId, of_account};
use std::{
    cmp::Reverse,
    collections::{HashMap, HashSet},
};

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

/// So many helpers one above the other at most. Two that name each other would be a chain without an end.
const DEEP: usize = 8;

impl Desk {
    /// What began last is first.
    pub fn batches(&self, of: ThingId) -> Vec<Batch> {
        let above = self.batch_above(of);
        let mut by: HashMap<Option<BatchId>, Vec<&Thing>> = HashMap::new();
        for top in self.sent_by(of) {
            let its = by.entry(top.batch.or(above)).or_default();
            its.push(top);
            self.below(top.id, 0, its);
        }
        let mut all: Vec<_> = by.into_iter().map(|(id, its)| self.batch(id, its)).collect();
        all.sort_by_key(|it| (Reverse(it.began), it.id));
        all
    }

    fn sent_by(&self, of: ThingId) -> impl Iterator<Item = &Thing> {
        self.rows.kin(of).filter(move |it| it.from == Some(of) && it.is_thread())
    }

    fn below<'a>(&'a self, of: ThingId, deep: usize, all: &mut Vec<&'a Thing>) {
        if deep < DEEP {
            for it in self.sent_by(of) {
                all.push(it);
                self.below(it.id, deep + 1, all);
            }
        }
    }

    /// The batch that this helper is in: that of the one on top. Nothing: it is none, or nobody said so.
    fn batch_above(&self, id: ThingId) -> Option<BatchId> {
        let mut it = self.thing(id)?;
        for _ in 0..DEEP {
            if it.batch.is_some() {
                break;
            }
            it = self.thing(it.from?)?;
        }
        it.batch
    }

    fn batch(&self, id: Option<BatchId>, mut its: Vec<&Thing>) -> Batch {
        let row = id.and_then(|id| self.one::<nova_model::Batch>(id.0));
        its.sort_by_key(|it| (it.made, it.id));
        let put = row.map(|it| self.put_by_presses(it)).unwrap_or_default();
        let stand = Stand::of(its.iter().map(|it| (it.stands(self.now()), it.over())));
        Batch {
            // Without its row nobody there knows of it.
            id: row.map(|it| it.id),
            by: row.and_then(|it| it.by.clone()),
            began: its.iter().map(|it| it.made).min().unwrap_or_default(),
            ended: its.iter().filter_map(|it| it.ended()).max().filter(|_| stand.over()),
            stand,
            stays: its.iter().filter(|it| !it.over() && !self.ends_alone(it)).count(),
            away: its.iter().all(|it| put.away(it)),
            all: its.into_iter().map(|it| it.id).collect(),
        }
    }

    /// Within an agent's program only some can be stopped without the others.
    fn ends_alone(&self, it: &Thing) -> bool {
        let Kind::Thread { pick: Some(pick) } = &it.kind else { return !it.inside };
        let ends = |from| {
            let mut all = self.agents(from)?.iter();
            all.find(|agent| agent.name == of_account(&pick.agent).0).map(|agent| agent.can.ends_helper)
        };
        !it.inside || it.call.is_some() && it.from.and_then(ends).unwrap_or(false)
    }

    /// Those in it that are so now.
    fn in_batch(&self, batch: BatchId, is: impl Fn(&Self, &Put, &Thing) -> bool) -> Vec<ThingId> {
        let Some(row) = self.one::<nova_model::Batch>(batch.0) else { return vec![] };
        let mut all = vec![];
        for top in self.sent_by(row.of).filter(|it| it.batch == Some(batch)) {
            all.push(top);
            self.below(top.id, 0, &mut all);
        }
        let put = self.put_by_presses(row);
        all.retain(|it| is(self, &put, it));
        all.sort_by_key(|it| (it.made, it.id));
        all.into_iter().map(|it| it.id).collect()
    }

    /// Everybody in it who can be stopped now, and nobody who comes later.
    pub fn stop_batch(&mut self, batch: BatchId) {
        let things = self.in_batch(batch, |desk, _, it| !it.over() && desk.ends_alone(it) && !desk.stopping(it.id));
        if things.is_empty() || !self.stops_here(ThingId(batch.0)) {
            return;
        }
        for id in things.iter().filter(|id| self.thing(**id).is_some_and(|it| !it.inside)).copied().collect::<Vec<_>>()
        {
            self.says_stopping(id);
        }
        self.act(batch.0, Act::Batch { batch, things, does: DoBatch::Stop, at: None });
    }

    /// Everybody in it, in one press.
    pub fn put_batch_away(&mut self, batch: BatchId) {
        let things = self.in_batch(batch, |_, put, it| !put.away(it));
        if things.is_empty() {
            return;
        }
        self.out_of_sight(&things, &things);
        let at = Some(self.settles_at());
        self.act(batch.0, Act::Batch { batch, things, does: DoBatch::PutAway, at });
    }

    /// Those that such a press took, and not one that was away before.
    pub fn bring_batch_back(&mut self, batch: BatchId) {
        self.act(batch.0, Act::Batch { batch, things: vec![], does: DoBatch::BringBack, at: None });
    }

    fn put_by_presses(&self, row: &nova_model::Batch) -> Put {
        let mut put = Put { took: row.away.iter().copied().collect(), ..Put::default() };
        for sending in self.slips.get(&row.id.0).into_iter().flat_map(Slip::waits) {
            match &sending.act {
                Act::Batch { does: DoBatch::PutAway, things, .. } => {
                    put.back.retain(|it| !things.contains(it));
                    put.waits.extend(things);
                }
                Act::Batch { does: DoBatch::BringBack, .. } => {
                    put.back.extend(put.took.drain().chain(put.waits.drain()));
                }
                _ => {}
            }
        }
        put
    }
}

/// What the presses for a whole batch did with those in it, also the presses that its computer did not hear of yet.
#[derive(Default)]
struct Put {
    took: HashSet<ThingId>,
    waits: HashSet<ThingId>,
    back: HashSet<ThingId>,
}

impl Put {
    /// The row of one within an agent's program is settled anyway, so only the press says it.
    fn away(&self, it: &Thing) -> bool {
        let took = if it.inside { self.took.contains(&it.id) } else { it.settled && !self.back.contains(&it.id) };
        !it.busy() && (took || self.waits.contains(&it.id))
    }
}
