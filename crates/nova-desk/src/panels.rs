//! What Nova knows as panels: one for each thing it is about, with what sessions were given most on it, and how much they were
//! given on each of the last days.

use crate::{Asked, Desk, Sentence, table::day_of, whence::Known};
use nova_model::{Act, Get, Given, Memory, MemoryId, Ms, Sorted, SortedBy, Thing};
use std::{
    cmp::Reverse,
    collections::{BTreeMap, HashMap},
};

/// So many sentences a computer has, when the last of them was used, and which day it was.
pub(crate) type Stood = (usize, Ms, i64);

/// Four weeks, today the last.
pub const DAYS: usize = 28;

pub struct Panel {
    pub of: Known,
    /// What was given most first, and how often. Of what waits the newest first.
    pub rows: Vec<(MemoryId, u64)>,
    /// How often sessions were given any of it in these weeks.
    pub used: u64,
    /// The same day by day.
    pub days: [u64; DAYS],
}

/// What was given most stands first. Of what waits nobody was given any, so the newest does.
fn most(it: &Sentence, times: u64) -> Reverse<(u64, Ms, Ms, MemoryId)> {
    Reverse(if it.counts() { (times, it.used, it.made, it.id) } else { (0, it.made, it.made, it.id) })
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

    /// The same for one of them.
    pub fn given_times(&self, id: MemoryId) -> u64 {
        self.counted().flat_map(|it| &it.of).filter(|it| it.0 == id).map(|it| it.1).sum()
    }

    /// The agents that were given any of it in these weeks, by their name, and who was given most first.
    pub fn given_agents(&self) -> Vec<(String, u64)> {
        let mut all = BTreeMap::<&str, u64>::new();
        for (agent, times) in self.counted().flat_map(|it| &it.agents) {
            *all.entry(agent).or_default() += times;
        }
        let name = |id| crate::known::known(id).map_or(id, |it| it.label).to_owned();
        let mut all: Vec<_> = all.into_iter().map(|(id, times)| (name(id), times)).collect();
        all.sort_by_key(|it| Reverse(it.1));
        all
    }

    /// The first day that anything was counted, on any of the computers. Nothing when all of these weeks are.
    pub fn counted_since(&self) -> Option<i64> {
        let first = |it: &Given| it.since.or_else(|| it.days.iter().map(|it| it.day).min());
        let since = self.counted().filter_map(first).min()?;
        (since > day_of(self.now, self.ahead) + 1 - DAYS as i64).then_some(since)
    }

    /// What it is about. Each folder is asked for its name once.
    fn known<'a>(&'a self, it: &Sentence<'a>, names: &mut HashMap<&'a str, &'a str>) -> Known {
        match it.folder_words() {
            _ if !it.counts() => Known::Waits,
            Some(folder) => {
                Known::Project((*names.entry(folder).or_insert_with(|| self.project_name(folder))).to_owned())
            }
            None => Known::You,
        }
    }

    /// What waits for the person first, and all others in the order that the person wants.
    pub fn panels(&self) -> Vec<Panel> {
        let (times, memories) = (self.times_given(), self.memories());
        let mut names = HashMap::new();
        let mut all: Vec<(Panel, Vec<&Sentence>)> = vec![];
        let mut at = HashMap::new();
        for it in &memories {
            let of = self.known(it, &mut names);
            let at = *at.entry(of.clone()).or_insert_with(|| {
                all.push((Panel { of, rows: vec![], used: 0, days: [0; DAYS] }, vec![]));
                all.len() - 1
            });
            all[at].1.push(it);
        }
        let given = |it: &Sentence| times.get(&it.id).copied().unwrap_or_default();
        let mut newest = HashMap::new();
        let mut all: Vec<_> = all
            .into_iter()
            .map(|(mut panel, mut its)| {
                its.sort_by_key(|it| most(it, given(it)));
                panel.rows = its.iter().map(|it| (it.id, given(it))).collect();
                panel.used = its.iter().map(|it| given(it)).sum();
                newest.insert(panel.of.clone(), its.iter().map(|it| it.made).max());
                panel
            })
            .collect();
        let today = day_of(self.now, self.ahead);
        for it in self.counted().flat_map(|it| &it.days) {
            let of = it.folder.as_deref().map_or(Known::You, |it| Known::Project(self.project_name(it).to_owned()));
            let day = usize::try_from(it.day - today + DAYS as i64 - 1).ok().filter(|day| *day < DAYS);
            if let Some((panel, day)) = all.iter_mut().find(|it| it.of == of).zip(day) {
                panel.days[day] += it.times;
            }
        }
        let sorted = self.sorted().cloned().unwrap_or_default();
        // What waits stays on top.
        let top = |it: &Panel| it.of != Known::Waits;
        all.sort_by_cached_key(|it| (top(it), Reverse(it.used), it.of != Known::You));
        match sorted.by {
            SortedBy::Used => {}
            SortedBy::Newest => all.sort_by_cached_key(|it| (top(it), Reverse(newest[&it.of]))),
            SortedBy::Name => all.sort_by_cached_key(|it| (top(it), it.of.name().to_lowercase())),
            // What came since the person put them stands behind them.
            SortedBy::Hand => all.sort_by_cached_key(|it| {
                let at = it.of.place().and_then(|name| sorted.hand.iter().position(|it| it == name));
                (top(it), at.unwrap_or(usize::MAX))
            }),
        }
        all
    }

    /// What its bars are, in words, for the pointer and for who cannot see them. Without bars it is nothing.
    pub fn says_days(&self, it: &Panel) -> String {
        let today = day_of(self.now, self.ahead);
        let mut week = [0; 7];
        // Four weeks have each day of the week four times.
        for (n, times) in it.days.iter().enumerate() {
            week[(today + 1 - DAYS as i64 + n as i64).rem_euclid(7) as usize] += times;
        }
        let (all, most) = (week.iter().sum::<u64>(), week.iter().copied().max().unwrap_or_default());
        let mut at = (0..7_i64).filter(|day| week[*day as usize] == most);
        let day = at.next().filter(|_| at.next().is_none()).map(crate::words::weekday);
        match (all, day) {
            (0, _) => String::new(),
            (1, Some(day)) => format!("Used once in four weeks, on {day}"),
            (_, Some(day)) => format!("Used {all} times in four weeks, most on {day}"),
            // Two days have as much, so none has most.
            (_, None) => format!("Used {all} times in four weeks"),
        }
    }

    /// The last word of the person about their order, on whichever computer they said it.
    pub fn sorted(&self) -> Option<&Sorted> {
        self.own_novas().filter_map(|(_, it)| it.panels.as_ref()).max_by_key(|it| it.at)
    }

    fn sorts(&mut self, by: SortedBy, hand: Vec<String>) {
        let at = self.now.max(self.sorted().map_or(0, |it| it.at + 1));
        let panels = Sorted { by, hand, at };
        for id in self.own_novas().map(|(_, it)| it.id).collect::<Vec<_>>() {
            self.act(id.0, Act::Panels { id, panels: panels.clone() });
        }
    }

    /// How the person put them once is kept, and they can go back to it.
    pub fn sort_panels(&mut self, by: SortedBy) {
        if self.sorted().map_or(SortedBy::Used, |it| it.by) != by {
            let hand = self.sorted().map_or(vec![], |it| it.hand.clone());
            self.sorts(by, hand);
        }
    }

    /// One of them is put before another one, or behind all. All others stay as they stand now.
    pub fn put_panel(&mut self, of: &Known, before: Option<&Known>) {
        let Some(name) = of.place().map(str::to_owned) else { return };
        let was: Vec<_> = self.panels().iter().filter_map(|it| Some(it.of.place()?.to_owned())).collect();
        let mut hand: Vec<_> = was.iter().filter(|it| **it != name).cloned().collect();
        let at = before.and_then(Known::place).and_then(|to| hand.iter().position(|it| it == to));
        // Before the one on top there is no place but the first.
        let first = before.is_some_and(|it| it.place().is_none());
        hand.insert(if first { 0 } else { at.unwrap_or(hand.len()) }, name.clone());
        if !was.contains(&name) || hand == was || before == Some(of) {
            return;
        }
        // One whose sentences are out of sight now, or on a computer that is away, keeps its place behind the one it stood
        // behind.
        let old = self.sorted().map_or(vec![], |it| it.hand.clone());
        for (n, gone) in old.iter().enumerate().filter(|(_, it)| !was.contains(it)) {
            let at = old[..n].iter().rev().find_map(|it| hand.iter().position(|one| one == it)).map_or(0, |at| at + 1);
            hand.insert(at, gone.clone());
        }
        self.sorts(SortedBy::Hand, hand);
    }

    /// A computer that was away while the person put them gets the later order once it is back.
    pub(crate) fn carry_panels(&mut self) {
        let Some(panels) = self.sorted().cloned() else { return };
        let old = |it: &Thing| it.panels.as_ref().is_none_or(|old| old.at < panels.at);
        let lacks: Vec<_> =
            self.own_novas().filter(|(h, it)| self.hosts[*h].listed() && old(it)).map(|(_, it)| it.id).collect();
        lacks.into_iter().for_each(|id| self.act(id.0, Act::Panels { id, panels: panels.clone() }));
    }

    /// The sentences of one of them, as they stand on it.
    pub fn on_panel(&self, of: &Known) -> Vec<Sentence<'_>> {
        let (mut all, mut names, times) = (self.memories(), HashMap::new(), self.times_given());
        all.retain(|it| self.known(it, &mut names) == *of);
        all.sort_by_key(|it| most(it, times.get(&it.id).copied().unwrap_or_default()));
        all
    }
}
