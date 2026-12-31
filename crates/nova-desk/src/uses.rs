//! What the person had in hand in this window, and when. The computer of a session puts away what nobody used for long, so
//! it has to hear of that. It is told how long ago, never at what time: this clock may be wrong.

use crate::{Desk, Reach, Said, View, has_items};
use nova_model::{Ms, ThingId, Up, Uses, drafts::LONG};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) const PIECE: &str = "uses";
/// No computer is told more often that something was used.
const MINUTE: Ms = 60_000;
/// Longer than anybody can wish that Nova waits.
const LONGEST: Ms = 31 * 24 * 60 * MINUTE;

#[derive(Default)]
pub(crate) struct Used {
    /// For as long as it can count. All of it is told again after a break.
    at: BTreeMap<ThingId, Ms>,
    /// Used since that was told last.
    new: BTreeSet<ThingId>,
    /// What stood in front of the person when that was looked at last.
    sight: Vec<ThingId>,
    /// Where words lie that only this window has, as it was told last.
    only_here: BTreeSet<ThingId>,
    told: Option<Ms>,
}

impl Used {
    /// The clock was put back. Nothing was used in a time that is still to come.
    fn goes_back(&mut self, now: Ms) {
        self.told = None;
        self.at.values_mut().for_each(|at| *at = now.min(*at));
    }
}

impl Desk {
    pub(crate) fn read_uses(&mut self, bytes: &[u8]) -> bool {
        let read = serde_json::from_slice(bytes).map(|at| self.used.at = at).is_ok();
        self.used.goes_back(self.now);
        read
    }

    /// Now: whatever the person does there.
    pub(crate) fn uses(&mut self, thing: ThingId) {
        self.used.at.insert(thing, self.now);
        self.used.new.insert(thing);
    }

    /// The same, and its computer hears it with this, not within a minute.
    pub(crate) fn uses_at_once(&mut self, thing: ThingId) {
        self.uses(thing);
        self.used.told = None;
    }

    /// When the person had it in hand here last.
    pub(crate) fn used_at(&self, thing: ThingId) -> Option<Ms> {
        self.used.at.get(&thing).copied()
    }

    /// Somebody presses, types or scrolls.
    pub(crate) fn uses_what_is_seen(&mut self) {
        let front = if self.focus { self.in_sight() } else { vec![] };
        front.into_iter().filter_map(View::thing).for_each(|it| self.uses(it));
    }

    /// What came into sight and what left it was read until now. As long as it stays its talk is open, and that holds it.
    fn sight_moves(&mut self) {
        let front = if self.focus { self.in_sight() } else { vec![] };
        let new: Vec<_> = front.into_iter().filter_map(View::thing).collect();
        let old = std::mem::replace(&mut self.used.sight, new.clone());
        old.iter().filter(|it| !new.contains(it)).for_each(|it| self.uses(*it));
        new.iter().filter(|it| !old.contains(it)).for_each(|it| self.uses(*it));
    }

    /// The words, files and notes that its computer does not have, so that it cannot know that they are there.
    fn words_only_here(&self) -> BTreeSet<ThingId> {
        let mut all = BTreeSet::new();
        for (about, slip) in &self.slips {
            let thing = ThingId(*about);
            let refused = slip.acts.iter().any(|it| it.no.is_some()) || self.is_draft_refused(thing);
            if (!slip.files.is_empty() || !slip.notes.is_empty() || slip.text.len() > LONG || refused)
                && matches!(self.rows.get(about).map(|it| &it.row), Some(Said::Thing(it)) if has_items(&it.kind))
            {
                all.insert(thing);
            }
        }
        all
    }

    /// With what happens anyway, and no window wakes up for it: what is not told yet is a minute at most, and that much too
    /// early is nothing in hours. Where words lie that only this window has is told at once, as nothing may go there.
    /// `leaves`: the window goes, so there is no later.
    pub(crate) fn tell_uses(&mut self, leaves: bool) {
        if self.used.told.is_some_and(|at| at > self.now) {
            self.used.goes_back(self.now);
        }
        self.sight_moves();
        self.counts_tabs();
        let only_here = self.words_only_here();
        let other = only_here != self.used.only_here;
        let soon = !leaves && self.used.told.is_some_and(|at| at + MINUTE > self.now);
        if !other && (soon || self.used.new.is_empty()) {
            return;
        }
        self.used.told = Some(self.now);
        self.used.only_here = only_here;
        let new = std::mem::take(&mut self.used.new);
        for h in 0..self.hosts.len() {
            if other || new.iter().any(|it| self.host_of(it.0) == Some(h)) {
                self.tell_uses_to(h, &new);
            }
        }
        let now = self.now;
        self.used.at.retain(|_, at| now - *at < LONGEST);
        let at = std::mem::take(&mut self.used.at);
        self.keep(PIECE.into(), Some(&at), leaves);
        self.used.at = at;
    }

    /// All of its list is there. It hears everything, as nobody knows what was on its way when the line broke. Also when
    /// that is nothing: so it knows that this window tells it.
    pub(crate) fn tell_all_uses(&mut self, h: usize) {
        self.sight_moves();
        let all = self.used.at.keys().copied().collect();
        self.tell_uses_to(h, &all);
    }

    fn tell_uses_to(&mut self, h: usize, things: &BTreeSet<ThingId>) {
        if self.hosts[h].reach != Reach::Here || !self.hosts[h].there || self.hosts[h].room() {
            return;
        }
        let its = |it: &&ThingId| self.rows.get(&it.0).is_some_and(|row| row.h == h);
        let ago = |it: &ThingId| Some((*it, (self.now - self.used.at.get(it)?).max(0)));
        let things = things.iter().filter(its).filter_map(ago).collect();
        let only_here = self.words_only_here().iter().filter(its).copied().collect();
        self.tell(h, Up::Uses(Uses { window: self.me, things, only_here }));
    }
}
