//! What is remembered about the person is one and the same on all their computers. Each keeps a copy of its own, and the
//! last word about it counts, also when that is that it is forgotten. The window sees all of them, so it carries to each
//! what that one lacks: there is no road between two engines for this. One that is away gets it when it is back.

use crate::{Desk, Reach};
use nova_model::{Act, Gone, HostId, Memory, MemoryId, Row};
use std::{cmp::Reverse, collections::HashMap};
use uuid::Uuid;

/// Under what a row stands here. A sentence has a place for each computer that has it.
pub(crate) fn place(host: Option<HostId>, row: &Row) -> Option<Uuid> {
    match row {
        Row::Memory(Memory { id, .. }) | Row::Gone(Gone::Memory(id)) => Some(copy(host, *id)),
        _ => row.id(),
    }
}

fn copy(host: Option<HostId>, id: MemoryId) -> Uuid {
    host.map_or(id.0, |host| Uuid::new_v5(&host.0, id.0.as_bytes()))
}

impl Desk {
    /// The last word about each sentence, also about one that is forgotten, and who has it. Of those with the same word
    /// the one that can be asked now and had a use for it last.
    pub(crate) fn sentences(&self) -> HashMap<MemoryId, (usize, &Memory)> {
        let mut all = HashMap::new();
        for (it, h) in self.all::<Memory>().filter(|(_, h)| !self.hosts[*h].room()) {
            let last = all.entry(it.id).or_insert((h, it));
            if self.is_later((h, it), *last) {
                *last = (h, it);
            }
        }
        all
    }

    /// Where it is, as long as it is not forgotten.
    pub(crate) fn sentence(&self, id: MemoryId) -> Option<(usize, &Memory)> {
        let all = self.hosts.iter().enumerate().filter(|(_, host)| !host.room());
        let all = all.filter_map(|(h, host)| Some((h, self.one::<Memory>(copy(host.id, id))?)));
        all.reduce(|last, it| if self.is_later(it, last) { it } else { last }).filter(|(_, it)| !it.gone())
    }

    fn is_later(&self, (h, it): (usize, &Memory), (at, old): (usize, &Memory)) -> bool {
        let near = |h: usize, used| (self.hosts[h].reach == Reach::Here, used, Reverse(h));
        it.after(old) || !old.after(it) && near(h, it.used) > near(at, old.used)
    }

    fn has_word(&self, h: usize, it: &Memory) -> bool {
        self.one::<Memory>(copy(self.hosts[h].id, it.id)).is_some_and(|its| !it.after(its))
    }

    /// The computers of the person that do not know this yet, by name.
    pub fn unheard(&self, it: &Memory) -> Vec<&str> {
        let own = self.hosts.iter().enumerate().filter(|(_, host)| host.id.is_some() && !host.room());
        own.filter(|(h, _)| !self.has_word(*h, it)).map(|(_, host)| host.called.as_str()).collect()
    }

    /// Something about a sentence, written down on this computer.
    pub(crate) fn act_on_sentence(&mut self, h: usize, id: MemoryId, act: Act) {
        self.act_on(h, copy(self.hosts[h].id, id), act);
    }

    /// Whoever lacks the last word about something gets it, once for each time that it is reached.
    pub(crate) fn carry(&mut self) {
        if !std::mem::take(&mut self.carries) {
            return;
        }
        self.carry_face();
        self.carry_tidy();
        self.carry_panels();
        self.carry_heads();
        self.carry_board();
        self.carry_outs();
        let own = |h: &usize| self.hosts[*h].listed() && !self.hosts[*h].room();
        let own: Vec<usize> = (0..self.hosts.len()).filter(own).collect();
        // An edit with no link to deliver it travels with the time it was made.
        let stranded = |key: &Uuid| {
            self.slips.get(key).is_some_and(|slip| {
                let host = &self.hosts[slip.h];
                host.road.is_none() || host.reach != Reach::Here && !slip.acts.iter().any(|s| s.said && !s.done)
            })
        };
        let shared = |it: &Memory| it.folder.is_none() && it.counts();
        let mut lacks = vec![];
        for (at, it) in self.sentences().into_values().filter(|(_, it)| shared(it)) {
            let key = copy(self.hosts[at].id, it.id);
            if !self.under.contains_key(&key) || stranded(&key) {
                lacks.extend(own.iter().filter(|h| !self.has_word(**h, it)).map(|h| (*h, it.clone())));
            }
        }
        // Know is not saved. Keep the edit until a computer confirms it or a later word.
        let confirmed = self
            .under
            .keys()
            .copied()
            .filter(stranded)
            .filter(|&key| {
                self.one::<Memory>(key).filter(|it| shared(it)).is_some_and(|it| {
                    own.iter()
                        .any(|&h| !self.under.contains_key(&copy(self.hosts[h].id, it.id)) && self.has_word(h, it))
                })
            })
            .collect::<Vec<_>>();
        for key in confirmed {
            self.throw_away(nova_model::ThingId(key));
            self.overlay(key);
        }
        lacks.sort_by_key(|(h, it)| (*h, it.changed, it.id));
        for (h, mut it) in lacks {
            // Two computers can edit in the same millisecond. The later word still has to reach the others.
            let told = &mut self.hosts[h].told;
            if told.get(&it.id).is_some_and(|(at, text)| (*at, text) == (it.changed, &it.text)) {
                continue;
            }
            told.insert(it.id, (it.changed, it.text.clone()));
            // A project it superseded belongs only on its own computer.
            it.over = it.over.filter(|old| old.folder.is_none());
            self.act_on_sentence(h, it.id, Act::Know(Box::new(it)));
        }
    }
}
