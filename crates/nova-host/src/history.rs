//! What stands behind a message in a talk, read from its end and only as far back as somebody looks.

use nova_model::{Body, Ended, Item, RunId, ThingId};
use nova_store::{Result, Write};

const PAGE: u32 = 500;

/// One thread in one write, so several questions about it read it once.
pub struct History {
    thing: ThingId,
    /// The newest first, without a gap.
    items: Vec<Item>,
    /// All from this place on are there.
    from: u64,
}

impl History {
    pub fn of(thing: ThingId) -> Self {
        Self { thing, items: vec![], from: u64::MAX }
    }

    /// Reads on towards this place. False: all behind it is there.
    fn reads(&mut self, w: &Write, after: u64) -> Result<bool> {
        if self.from <= after + 1 {
            return Ok(false);
        }
        let more = w.newest_before(self.thing, after, self.from, PAGE)?;
        self.from = more.last().filter(|_| more.len() == PAGE as usize).map_or(after + 1, |last| last.n);
        self.items.extend(more);
        Ok(true)
    }

    /// The newest behind this place that has what is looked for.
    pub fn find<T>(&mut self, w: &Write, after: u64, mut has: impl FnMut(&Item) -> Option<T>) -> Result<Option<T>> {
        let mut at = 0;
        loop {
            while let Some(item) = self.items.get(at) {
                if item.n <= after {
                    return Ok(None);
                }
                if let Some(it) = has(item) {
                    return Ok(Some(it));
                }
                at += 1;
            }
            if !self.reads(w, after)? {
                return Ok(None);
            }
        }
    }

    /// Everything behind this place, the newest first.
    pub fn after(&mut self, w: &Write, after: u64) -> Result<&[Item]> {
        while self.reads(w, after)? {}
        Ok(&self.items[..self.items.partition_point(|it| it.n > after)])
    }

    /// The last message with which the work of this run was handed on, also one that still waits for its turn.
    pub fn handed_on(&mut self, w: &Write, after: u64, mut run: RunId) -> Result<Option<Item>> {
        let (mut last, mut end) = (None, after);
        loop {
            let next = self.find(w, end, |it| match &it.body {
                Body::Ended(Ended { goes_on, .. }) if it.run == Some(run) => Some((it.n, *goes_on)),
                _ => None,
            })?;
            let Some((n, Some(next))) = next else { return Ok(last) };
            // One that fell back to whoever had it before can still name this very run.
            end = n;
            last = w.item(next)?;
            let Some(next) = last.as_ref().and_then(|it| it.run) else { return Ok(last) };
            run = next;
        }
    }

    /// The last turn of the work that this one was a part of. None: it was handed on and waits.
    pub fn last_run(&mut self, w: &Write, after: u64, run: RunId) -> Result<Option<RunId>> {
        Ok(self.handed_on(w, after, run)?.map_or(Some(run), |item| item.run))
    }
}
