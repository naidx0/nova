//! What Nova knows as panels: one for each thing it is about, with what sessions were given most on it, and how much they were
//! given on each of the last days.

use crate::{Asked, Desk, Sentence, table::day_of, whence::Known};
use nova_model::{Get, Given, Memory, MemoryId, Ms};
use std::{cmp::Reverse, collections::HashMap};

/// So many sentences a computer has, when the last of them was used, and which day it was.
pub(crate) type Stood = (usize, Ms, i64);

/// Four weeks, today the last.
pub const DAYS: usize = 28;

pub struct Panel {
    pub of: Known,
    /// Among the projects this one came so late: that tells them apart, and stays when others come.
    pub nth: usize,
    /// What was given most first, and of what is new the newest.
    pub rows: Vec<MemoryId>,
    /// How often sessions were given any of it in these weeks.
    pub used: u64,
    /// The same day by day. Of what is new nobody can say it yet.
    pub days: [u64; DAYS],
}

impl Desk {
    /// How it stands there, as long as the numbers of that were not asked for.
    fn given_lacks(&self, h: usize) -> Option<Stood> {
        let its = self.all::<Memory>().filter(|(_, at)| *at == h);
        let today = day_of(self.now, self.ahead);
        let now = its.fold((0, 0, today), |(n, last, _), (it, _)| (n + 1, last.max(it.used), today));
        let asked = || self.asked.values().any(|(at, asked)| *at == h && matches!(asked, Asked::Given));
        (self.hosts[h].given_of != Some(now) && !asked()).then_some(now)
    }

    /// A session was given something since the numbers were asked for, or it is another day.
    pub fn given_due(&self) -> bool {
        self.own_here().into_iter().any(|h| self.given_lacks(h).is_some())
    }

    /// The person looks at it.
    pub fn ask_given(&mut self) {
        for h in self.own_here() {
            if let Some(now) = self.given_lacks(h) {
                self.hosts[h].given_of = Some(now);
                self.ask(h, Asked::Given, Get::Given);
            }
        }
    }

    /// What each computer of the person has counted.
    fn counted(&self) -> impl Iterator<Item = &Given> {
        (0..self.hosts.len()).filter(|h| self.counts(*h)).filter_map(|h| self.hosts[h].given.as_ref())
    }

    /// How often sessions were given each of these, on all computers together.
    fn times_given(&self) -> HashMap<MemoryId, u64> {
        let mut all = HashMap::new();
        for (id, times) in self.counted().flat_map(|it| &it.of) {
            *all.entry(*id).or_default() += times;
        }
        all
    }

    /// What waits for the person first, then what is new, then what is about them, and the projects, the most used first.
    /// What is new stands in its own place, too: there it is still when it is new no longer.
    pub fn panels(&self) -> Vec<Panel> {
        let times = self.times_given();
        let mut all: Vec<Panel> = vec![];
        for it in &self.memories() {
            let own = match it.folder_words() {
                _ if !it.counts() => Known::Waits,
                Some(folder) => Known::Project(self.project_name(folder).to_owned()),
                None => Known::You,
            };
            let new = (it.counts() && self.came_lately(it)).then_some(Known::New);
            for of in [Some(own), new].into_iter().flatten() {
                match all.iter_mut().find(|it| it.of == of) {
                    Some(panel) => panel.rows.push(it.id),
                    None => all.push(Panel { of, nth: 0, rows: vec![it.id], used: 0, days: [0; DAYS] }),
                }
            }
        }
        let began = |it: &Panel| it.rows.iter().filter_map(|id| self.sentence_of(*id)).map(|it| it.made).min();
        all.sort_by_cached_key(began);
        for (nth, it) in all.iter_mut().filter(|it| matches!(it.of, Known::Project(_))).enumerate() {
            it.nth = nth;
        }
        let last = |id: &MemoryId| self.sentence_of(*id).map(|it| (it.used, it.made));
        for panel in &mut all {
            let given = |id: &MemoryId| times.get(id).copied().unwrap_or_default();
            // Of what is new and of what waits the last word comes first: nobody had time to use it.
            let fresh = matches!(panel.of, Known::New | Known::Waits);
            panel.rows.sort_by_cached_key(|id| {
                Reverse(if fresh { (0, last(id).map(|it| (it.1, it.0))) } else { (given(id), last(id)) })
            });
            panel.used = panel.rows.iter().map(given).sum();
        }
        let today = day_of(self.now, self.ahead);
        for it in self.counted().flat_map(|it| &it.days) {
            let of = it.folder.as_deref().map_or(Known::You, |it| Known::Project(self.project_name(it).to_owned()));
            let day = usize::try_from(it.day - today + DAYS as i64 - 1).ok().filter(|day| *day < DAYS);
            if let Some((panel, day)) = all.iter_mut().find(|it| it.of == of).zip(day) {
                panel.days[day] += it.times;
            }
        }
        all.sort_by_key(|it| {
            let first = [Known::Waits, Known::New, Known::You].iter().position(|of| *of == it.of).unwrap_or(3);
            (first, Reverse(it.used))
        });
        all
    }

    /// The sentences of one of them, the newest first.
    pub fn on_panel(&self, of: &Known) -> Vec<Sentence<'_>> {
        let rows = self.panels().into_iter().find(|it| it.of == *of).map(|it| it.rows).unwrap_or_default();
        let mut all: Vec<_> = rows.into_iter().filter_map(|id| self.sentence_of(id)).collect();
        all.sort_by_key(|it| Reverse((it.made, it.id)));
        all
    }
}
