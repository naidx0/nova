//! What a computer put away because nobody used it leaves this window: gently, and so that one press brings all of it back.
//! Its session is settled already. Here its tab goes and its row in the list, when nobody has their hands on anything.

use crate::{
    Desk, View,
    places::{Tab, TabId},
    settings,
    words::many,
};
use nova_model::{Act, Kind, Ms, Thing, ThingId};
use std::collections::BTreeSet;

/// For so long nobody typed, pressed, scrolled or dragged.
const STILL: Ms = 3_000;
/// Whoever comes back first sees what stood there.
const FIRST: Ms = 10 * 60_000;
/// Whoever did nothing for so long was away.
const AWAY: Ms = 60 * 60_000;
/// So many go at once, and then the next ones after a second.
const FEW: usize = 3;
const NEXT: Ms = 1_000;

/// When somebody had their hands here.
#[derive(Default)]
pub(crate) struct Hands {
    /// Since when they are here.
    came: Ms,
    last: Option<Ms>,
    /// When the last few went.
    went: Ms,
    /// A page has the keyboard, and nobody hears here what is typed there.
    in_page: bool,
    /// The pages here that do something, or in which something would be lost.
    awake: BTreeSet<ThingId>,
}

/// The line about what went by itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WentAway {
    pub says: String,
    /// It is the first one, so it explains itself, and "Never" stands beside it.
    pub never: bool,
}

impl Desk {
    /// Somebody presses, types, scrolls or drags something.
    pub fn hands_are_here(&mut self) {
        let hands = &mut self.hands;
        if hands.last.is_none_or(|last| !(0..AWAY).contains(&(self.now - last))) {
            hands.came = self.now;
        }
        hands.last = Some(self.now);
    }

    pub fn page_has_keyboard(&mut self, has: bool) {
        self.hands.in_page = has;
    }

    /// The window says which of its pages may not go now. All others sleep with nothing in them, or never loaded.
    pub fn pages_awake(&mut self, all: impl IntoIterator<Item = ThingId>) {
        self.hands.awake = all.into_iter().collect();
    }

    /// When the next few may go. Nothing: none waits, or nobody is here, and whoever comes says so.
    pub(crate) fn tidies_next(&self) -> Option<Ms> {
        let last = self.hands.last.filter(|last| (0..AWAY).contains(&(self.now - last)))?;
        let still = !self.list.hold && !self.places.walks() && !(self.focus && self.hands.in_page);
        let waits = still && !self.places.goes.is_empty();
        waits.then(|| (last + STILL).max(self.hands.came + FIRST).max(self.hands.went + NEXT))
    }

    /// It is put away since just now, and nobody pressed that in this window.
    pub(crate) fn goes_soon(&mut self, it: &Thing) {
        let known = self.used_at(it.id).is_some_and(|at| at > it.put_away());
        let tab = self.places.tab_of(View::Thing(it.id)).is_some();
        if it.is_thread() && !it.inside && !known && (tab || it.tidied) {
            self.places.goes.insert(it.id);
        }
    }

    /// It is there again, whoever brought it back, and its tab is where it stood.
    pub(crate) fn is_there_again(&mut self, id: ThingId) {
        self.places.goes.remove(&id);
        if self.places.tab_of(View::Thing(id)).is_none() {
            self.places.puts_back(View::Thing(id));
        }
    }

    /// Its row in the list waits as its tab does.
    pub(crate) fn still_stands(&self, it: &Thing) -> bool {
        it.tidied && self.places.goes.contains(&it.id)
    }

    pub(crate) fn tidies(&mut self) {
        if self.tidies_next().is_none_or(|at| at > self.now) {
            return;
        }
        self.hands.went = self.now;
        self.stale = true;
        self.show(crate::Show::Tidied);
        for id in self.places.goes.iter().copied().take(FEW).collect::<Vec<_>>() {
            self.places.goes.remove(&id);
            if let Some(tab) = self.may_go(id) {
                self.places.puts_by(tab, self.now, self.thing(id).is_some_and(|it| it.tidied));
            }
        }
    }

    /// The tab of this session, when nothing in it is of any use to the person now.
    fn may_go(&self, id: ThingId) -> Option<TabId> {
        let tab = self.places.tab_of(View::Thing(id))?;
        let seen = self.in_sight();
        let front = self.places.now == Some(tab.id) || tab.views().iter().any(|it| seen.contains(it));
        (!front && tab.views().into_iter().all(|it| self.is_over(it))).then_some(tab.id)
    }

    fn is_over(&self, view: View) -> bool {
        let Some(id) = view.thing() else { return false };
        if self.has_draft(id) || self.slips.get(&id.0).is_some_and(crate::Slip::has_words) {
            return false;
        }
        if matches!(view, View::New(_)) {
            return true;
        }
        let Some(it) = self.thing(id) else { return false };
        if it.is_thread() {
            return it.settled;
        }
        let of = self.carrier(id).and_then(|of| self.thing(of)).filter(|of| of.settled);
        // Its computer asked about its pages before it put one away by itself. In every other way nobody did.
        of.is_some_and(|of| of.tidied || !matches!(it.kind, Kind::Page { .. }))
    }

    /// The sessions that went by themselves since the person was told of that last, and how many tabs of them. Those that
    /// still wait for a still moment are none of them.
    fn tidied(&self) -> (Vec<ThingId>, usize) {
        let gone: Vec<_> = self.rows.tidied().map(|it| it.id).filter(|it| !self.places.goes.contains(it)).collect();
        let tabs = self.places.put_by().filter(|tab| gone.iter().any(|it| tab.pane_of(View::Thing(*it)).is_some()));
        let tabs = tabs.count();
        (gone, tabs)
    }

    /// One line about all of it. It stays until the person brings it back or closes the line, in whichever window.
    pub fn went_away(&self) -> Option<WentAway> {
        let (gone, tabs) = self.tidied();
        if gone.is_empty() {
            return None;
        }
        let sessions = many(gone.len(), "session", "sessions");
        let closed = if tabs == 0 { String::new() } else { format!(" and closed {}", many(tabs, "tab", "tabs")) };
        let hours = self.tidies_after();
        let never = !self.taste.knows_tidy && hours > 0;
        let says = if never {
            let long = settings::tidy_name(hours);
            format!("Nova settled {sessions} that you had not used for {long}{closed}. Nothing is deleted.")
        } else {
            format!("Settled {sessions}{closed}")
        };
        Some(WentAway { says, never })
    }

    /// All of it is as it was. Whoever is somewhere stays there.
    pub fn bring_back_tidied(&mut self) {
        self.taste.knows_tidy = true;
        self.tidied().0.into_iter().for_each(|id| self.press_settle(id, false));
    }

    /// The person closes the line. What went stays where it is, with the time at which it went.
    pub fn heard_of_tidied(&mut self) {
        self.taste.knows_tidy = true;
        for id in self.tidied().0 {
            let at = self.thing(id).map(Thing::put_away);
            self.act(id.0, Act::Settle { id, settled: true, at });
        }
    }
}

impl crate::places::Places {
    /// It goes and can be opened again as every tab that was closed. `tidied`: until the person has heard of it, it also comes
    /// back by itself with its session.
    fn puts_by(&mut self, id: TabId, now: Ms, tidied: bool) {
        self.close(id, Some(now));
        if let Some(tab) = self.closed_mut().find(|it| it.id == id) {
            tab.tidied = tidied;
        }
    }

    /// The person knows that it went. Its tab is a closed one as every other.
    pub(crate) fn is_heard_of(&mut self, view: View) {
        self.closed_mut().filter(|it| it.pane_of(view).is_some()).for_each(|it| it.tidied = false);
    }

    fn put_by(&self) -> impl Iterator<Item = &Tab> {
        self.all_closed().filter(|it| it.tidied)
    }
}
