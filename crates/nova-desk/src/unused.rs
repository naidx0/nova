//! What a computer put away because nobody used it leaves this window: gently, and so that one press brings all of it back.
//! Its session is settled already. Here its tab goes and its row in the list, when nobody has their hands on anything.

use crate::{
    Desk, View,
    places::{Tab, TabId},
    settings,
    words::{door, many},
};
use nova_model::{Act, Job, JobState, Kind, Mark, Ms, Thing, ThingId};
use std::collections::{BTreeSet, HashSet};

/// For so long nobody typed, pressed, scrolled or dragged.
const STILL: Ms = 3_000;
/// Whoever comes back first sees what stood there.
const FIRST: Ms = 10 * 60_000;
/// Whoever did nothing for so long was away.
const AWAY: Ms = 60 * 60_000;
/// What somebody had in hand since then no sweep takes away.
const JUST_NOW: Ms = 10 * 60_000;
/// So many go at once, and then the next ones after a second.
const FEW: usize = 3;
const NEXT: Ms = 1_000;

/// When somebody had their hands here.
#[derive(Default)]
pub(crate) struct Hands {
    /// Since when they are here.
    came: Ms,
    last: Option<Ms>,
    /// How many tabs nobody had in hand for some minutes.
    idle: usize,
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

/// A tab that was closed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Closed<'a> {
    /// Nothing: a terminal that runs on, and no tab of it is kept.
    pub id: Option<TabId>,
    /// What it is called after, of what comes back with it.
    pub main: View,
    pub name: &'a str,
    /// Nothing: an older Nova closed it.
    pub at: Option<Ms>,
    pub by_itself: bool,
    /// A terminal that goes on without its tab.
    pub runs: bool,
}

impl Desk {
    /// Somebody presses, types, scrolls or drags something.
    pub fn hands_are_here(&mut self) {
        let hands = &mut self.hands;
        if hands.last.is_none_or(|last| !(0..AWAY).contains(&(self.now - last))) {
            hands.came = self.now;
        }
        hands.last = Some(self.now);
        self.counts_rests();
    }

    pub fn page_has_keyboard(&mut self, has: bool) {
        self.hands.in_page = has;
    }

    /// A page has it, and no window hears what is typed there.
    pub fn is_in_page(&self) -> bool {
        self.hands.in_page
    }

    /// The window says which of its pages may not go now. All others sleep with nothing in them, or never loaded.
    pub fn pages_awake(&mut self, all: BTreeSet<ThingId>) {
        self.hands.awake = all;
    }

    /// When the next few may go. Nothing: none waits, or nobody is here, and whoever comes says so.
    pub(crate) fn tidies_next(&self) -> Option<Ms> {
        let pages = self.pages_leave().map(|it| it.1).min().and_then(|since| self.still_moment(since));
        pages.into_iter().chain(self.tabs_next()).min()
    }

    /// The same without the pages that an agent is done with.
    fn tabs_next(&self) -> Option<Ms> {
        let since = if self.places.goes.is_empty() { self.tabs_go().map(|it| it.1).min()? } else { 0 };
        self.still_moment(since.max(self.hands.came + FIRST))
    }

    /// The first moment from then on in which nobody has their hands on anything. Whoever is away by then has to come back
    /// first.
    fn still_moment(&self, since: Ms) -> Option<Ms> {
        let last = self.hands.last.filter(|last| (0..AWAY).contains(&(self.now - last)))?;
        let still = !self.stands_still() && !self.places.walks() && !(self.focus && self.hands.in_page);
        (still && since < last + AWAY).then(|| since.max(last + STILL).max(self.hands.went + NEXT))
    }

    /// The pages beside a session that came only for its agent to work in, when that is over, and from when on each may go.
    /// One in sight waits until the person goes elsewhere. What was done while nobody was here they see first. The last one of
    /// a server of their own stays with its session: it is mostly what the work was for.
    fn pages_leave(&self) -> impl Iterator<Item = (ThingId, Ms)> {
        let on = self.nova().is_some() && self.closes_tabs_after() > 0;
        let seen = self.in_sight();
        self.places.lent.iter().filter(move |_| on).filter_map(move |id| {
            let (view, it) = (View::Thing(*id), self.thing(*id)?);
            let by = self.thing(it.from?)?;
            let placed = it.wanted || it.group.is_some() || it.with.is_some_and(|with| with != by.id);
            let stays = placed || seen.contains(&view) || !self.has_tab(view) || !self.is_through(by);
            let stays = stays || self.last_served(by.id) == Some(*id);
            (!stays && self.loses_nothing(view, &self.hands.awake))
                .then(|| (*id, if by.touched < self.hands.came { self.hands.came + FIRST } else { 0 }))
        })
    }

    /// The page of a server on one of the person's own computers to which this agent went last.
    fn last_served(&self, by: ThingId) -> Option<ThingId> {
        let own = |id: ThingId| self.host_of(id.0).is_some_and(|h| !self.hosts[h].room());
        let served = |it: &Thing| matches!(&it.kind, Kind::Page { url, .. } if door(url).is_some());
        let its = |id: &ThingId| self.thing(*id).is_some_and(|it| it.from == Some(by) && served(it)) && own(*id);
        self.places.lent.iter().rev().copied().find(its)
    }

    /// Each can be opened again as a tab that closed by itself. No line tells of them: that would be one after each piece of
    /// work.
    fn closes_pages(&mut self, pages: &[ThingId]) {
        let was = self.places.now;
        for view in pages.iter().copied().map(View::Thing) {
            let Some(tab) = self.places.tab_of(view) else { continue };
            match tab.pane_of(view).and_then(|pane| self.whose_side(tab, pane)) {
                Some(of) => self.places.closed_tool(view, View::Thing(of), self.now, true),
                None if tab.is_only(view) => self.places.puts_by(tab.id, self.now, false, true),
                None => {}
            }
        }
        self.places.take_out(pages, false);
        self.begin_anew(was);
        for page in pages {
            self.places.lent.retain(|it| it != page);
            self.places.behind.insert(*page);
        }
    }

    /// The tabs of this window that may close by themselves, and from when on each may. A session stays where it is in the
    /// list, and only its tab goes.
    fn tabs_go(&self) -> impl Iterator<Item = (TabId, Ms)> {
        // Before a computer of the person is known nobody can say what they chose.
        let long = if self.nova().is_some() { Ms::from(self.closes_tabs_after()) * 60 * 60_000 } else { 0 };
        self.places.tabs.iter().filter(move |_| long > 0).filter_map(move |tab| {
            let views = tab.views();
            if self.places.now == Some(tab.id) || !views.iter().all(|it| self.loses_nothing(*it, &self.hands.awake)) {
                return None;
            }
            // One that has no time yet begins to count with the next look, see `counts_tabs`.
            let used = views.iter().map(|it| self.used_or_new(*it)).collect::<Option<Vec<_>>>()?;
            Some((tab.id, used.into_iter().max()? + long))
        })
    }

    /// The tabs that nobody needs now, for whoever wants them all to go at once: not the one in front, none in which something
    /// works, asks or was not read, none with words that were not sent, none that is pinned, none that an agent has in hand,
    /// and none of the last ten minutes. `needed`: the pages that do something, or in which something would be lost.
    pub fn can_sweep(&self, needed: &BTreeSet<ThingId>) -> Vec<TabId> {
        let goes = |tab: &&Tab| {
            let rests = |it: View| self.lies_idle(it) && self.loses_nothing(it, needed) && !self.is_lent(it);
            self.places.now != Some(tab.id) && tab.views().into_iter().all(rests)
        };
        self.places.tabs.iter().filter(goes).map(|it| it.id).collect()
    }

    /// A tab that was in hand is one that a sweep may take, minutes later, and nothing else says so. No window wakes for
    /// that: it is seen when somebody does something there.
    fn counts_rests(&mut self) {
        let rests = self.places.tabs.iter().filter(|tab| tab.views().into_iter().all(|it| self.lies_idle(it))).count();
        if std::mem::replace(&mut self.hands.idle, rests) != rests {
            self.show(crate::Show::Tabs);
        }
    }

    /// Nobody had it in hand for some minutes.
    fn lies_idle(&self, view: View) -> bool {
        self.used_or_new(view).is_some_and(|at| at + JUST_NOW <= self.now)
    }

    /// An agent goes on with it: a page that it opened, or a window of another program that somebody lends to it.
    fn is_lent(&self, view: View) -> bool {
        let Some(it) = view.thing().and_then(|id| self.thing(id)) else { return false };
        let by = it.from.filter(|_| !it.is_thread()).and_then(|by| self.thing(by));
        by.is_some_and(|by| by.is_thread() && !by.settled) || self.lent.iter().any(|lent| lent.to == it.id)
    }

    /// How many of the last sweep can still be had back at once.
    pub fn many_swept(&self) -> usize {
        self.places.many_swept()
    }

    /// They close, and how many that were. The person did that, so each can be opened again as any that they closed.
    pub fn sweep(&mut self, needed: &BTreeSet<ThingId>) -> usize {
        let all = self.can_sweep(needed);
        if !all.is_empty() {
            self.stale = true;
            self.places.swept.clone_from(&all);
            all.iter().for_each(|it| self.places.puts_by(*it, self.now, false, false));
        }
        all.len()
    }

    /// All of the last sweep is where it stood, and the person stays where they are.
    pub fn undo_sweep(&mut self) {
        self.stale = true;
        self.places.unsweep().into_iter().filter_map(View::thing).for_each(|it| self.uses(it));
    }

    /// When the person had it in hand last, or something new came into it.
    fn used_or_new(&self, view: View) -> Option<Ms> {
        let id = view.thing()?;
        let new = self.thing(id).filter(|it| it.is_thread()).map_or(0, |it| it.touched.min(self.now));
        self.used_at(id).map(|at| at.max(new))
    }

    /// Whether nothing would be lost or missed with its tab. What is in a file or a terminal nobody here knows for sure.
    fn loses_nothing(&self, view: View, awake: &BTreeSet<ThingId>) -> bool {
        let Some(id) = view.thing() else { return false };
        if self.has_draft(id) || self.slips.get(&id.0).is_some_and(crate::Slip::has_words) {
            return false;
        }
        match view {
            View::New(_) | View::Plan(_) | View::Changes(_) => true,
            View::Thing(_) => self.thing(id).is_some_and(|it| !it.pinned && self.is_at_rest(it, awake)),
            _ => false,
        }
    }

    fn is_at_rest(&self, it: &Thing, awake: &BTreeSet<ThingId>) -> bool {
        match &it.kind {
            Kind::Page { .. } => it.kind.file().is_none() && !awake.contains(&it.id) && !self.is_used(it.id),
            _ if !it.is_thread() || self.is_nova(it.id) => false,
            _ => {
                let runs = |it: &&Job| it.state == JobState::Runs;
                it.mark != Mark::Fresh && self.is_through(it) && self.jobs_of(it.id).iter().all(|it| !runs(it))
            }
        }
    }

    /// This session neither works nor waits for anything.
    fn is_through(&self, it: &Thing) -> bool {
        let helped = self.helpers(it.id) > 0 || self.helper_asks(it.id);
        !it.busy() && !it.waits() && it.again.is_none() && !helped
    }

    /// What nobody had in hand here since Nova counts that is as new.
    pub(crate) fn counts_tabs(&mut self) {
        let all = self.places.tabs.iter().flat_map(Tab::views).filter_map(View::thing);
        let new: Vec<_> = all.filter(|it| self.used_at(*it).is_none()).collect();
        new.into_iter().for_each(|it| self.uses(it));
        // One that went and is open again, whoever opened it, is none of those that went.
        let again: Vec<_> =
            self.tabs_went().filter(|tab| tab.views().iter().any(|it| self.has_tab(*it))).map(|it| it.id).collect();
        self.stale |= !again.is_empty();
        self.places.closed_mut().filter(|it| again.contains(&it.id)).for_each(|it| it.tidied = false);
    }

    /// Whether this page went by itself, and the person has not heard of that. Until then it is as it was, only out of sight.
    pub fn went_by_itself(&self, page: ThingId) -> bool {
        self.places.put_by().any(|tab| tab.views().contains(&View::Thing(page)))
    }

    /// It is put away since just now, and nobody pressed that in this window.
    pub(crate) fn goes_soon(&mut self, it: &Thing) {
        let known = self.used_at(it.id).is_some_and(|at| at > it.put_away());
        let tab = self.places.tab_of(View::Thing(it.id)).is_some();
        if it.is_thread() && !it.inside && !known && (tab || it.tidied) {
            self.places.goes.insert(it.id);
        }
    }

    /// It is there again, whoever brought it back, and its tab is where it stood. Whoever does that wants it, so it is as new.
    pub(crate) fn is_there_again(&mut self, id: ThingId) {
        self.uses_at_once(id);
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
        let tabs = self.tabs_next().is_some_and(|at| at <= self.now);
        self.hands.went = self.now;
        self.stale = true;
        self.show(crate::Show::Tidied);
        let pages: Vec<_> = self.pages_leave().filter(|it| it.1 <= self.now).map(|it| it.0).collect();
        self.closes_pages(&pages);
        if !tabs {
            return;
        }
        if self.places.goes.is_empty() {
            let tabs: Vec<_> = self.tabs_go().filter(|it| it.1 <= self.now).map(|it| it.0).take(FEW).collect();
            return tabs.into_iter().for_each(|it| self.places.puts_by(it, self.now, true, true));
        }
        for id in self.places.goes.iter().copied().take(FEW).collect::<Vec<_>>() {
            self.places.goes.remove(&id);
            if let Some(tab) = self.may_go(id) {
                let (tidied, by_itself) = self.thing(id).map_or((false, false), |it| (it.tidied, it.by_itself));
                self.places.puts_by(tab, self.now, tidied, by_itself);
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
        let tabs = tabs.count() + self.tabs_went().count();
        (gone, tabs)
    }

    /// The tabs that went by themselves while what stood in them went on. Those of a session that settled come back with it.
    fn tabs_went(&self) -> impl Iterator<Item = &Tab> {
        let stays = |it: View| match it {
            View::New(_) => true,
            _ => it.thing().and_then(|id| self.thing(id)).is_some_and(|it| !it.settled),
        };
        self.places.put_by().filter(move |tab| tab.views().into_iter().all(stays))
    }

    /// One line about all of it. It stays until the person brings it back or closes the line, in whichever window.
    pub fn went_away(&self) -> Option<WentAway> {
        let (gone, tabs) = self.tidied();
        let closed = many(tabs, "tab", "tabs");
        let sessions = many(gone.len(), "session", "sessions");
        let hours = if gone.is_empty() { self.closes_tabs_after() } else { self.settles_after() };
        let never = !self.taste.knows_tidy && hours > 0;
        let says = if never {
            let long = settings::tidy_name(hours);
            match (gone.len(), tabs) {
                (0, 0) => return None,
                (0, _) => format!("Nova closed {closed} that you had not used for {long}. Nothing is deleted."),
                (_, 0) => format!("Nova settled {sessions} that you had not used for {long}. Nothing is deleted."),
                _ => {
                    format!(
                        "Nova settled {sessions} that you had not used for {long} and closed {closed}. Nothing is deleted."
                    )
                }
            }
        } else {
            match (gone.len(), tabs) {
                (0, 0) => return None,
                (0, _) => format!("Closed {closed}"),
                (_, 0) => format!("Settled {sessions}"),
                _ => format!("Settled {sessions} and closed {closed}"),
            }
        };
        Some(WentAway { says, never })
    }

    /// All of it is as it was. Whoever is somewhere stays there.
    pub fn bring_back_tidied(&mut self) {
        self.taste.knows_tidy = true;
        self.tidied().0.into_iter().for_each(|id| self.press_settle(id, false));
        let tabs: Vec<_> = self.tabs_went().map(Tab::views).collect();
        for views in tabs {
            views.first().into_iter().for_each(|it| self.places.puts_back(*it));
            views.into_iter().filter_map(View::thing).for_each(|it| self.uses(it));
            self.stale = true;
        }
    }

    /// What was closed in this window and is open nowhere in it: what runs on, and then the last one first. Of what went by
    /// itself only the last ones: a list has to be read, and the line about them brings back all.
    pub fn closed_tabs(&self) -> Vec<Closed<'_>> {
        let there = |it: &View| match it {
            View::New(id) => self.slips.get(&id.0).is_some_and(crate::Slip::has_words),
            _ => it.thing().is_none_or(|id| self.thing(id).is_some()),
        };
        let runs = |it: View| {
            let ended = |it: &Thing| it.settled || matches!(it.mark, Mark::Seen | Mark::Fresh | Mark::Stopped);
            let it = it.thing().and_then(|id| self.thing(id)).filter(|it| matches!(it.kind, Kind::Terminal { .. }));
            it.is_some_and(|it| !ended(it))
        };
        let (mut seen, mut went) = (HashSet::new(), 0);
        let mut all = vec![];
        for tab in self.places.all_closed().rev() {
            went += usize::from(tab.by_itself);
            if tab.by_itself && went > crate::places::CLOSED {
                continue;
            }
            let views = tab.views();
            let mut can = views.iter().filter(|it| there(it) && !self.has_tab(**it) && !seen.contains(*it));
            let Some(first) = can.next().copied() else { continue };
            let main = Some(tab.parent()).filter(|it| *it == first || can.any(|other| other == it)).unwrap_or(first);
            seen.extend(views);
            all.push(Closed {
                id: Some(tab.id),
                main,
                name: self.look(main).name,
                at: tab.closed,
                by_itself: tab.by_itself,
                runs: runs(main),
            });
        }
        // Whatever runs here has to be found, also when its tab was closed long ago or in another window.
        for id in self.list.threads.iter().filter(|it| !seen.contains(&View::Thing(**it))) {
            if let Some(it) = self.thing(*id).filter(|it| matches!(it.kind, Kind::Terminal { .. })) {
                all.push(Closed {
                    id: None,
                    main: View::Thing(*id),
                    name: &it.name,
                    at: None,
                    by_itself: false,
                    runs: runs(View::Thing(*id)),
                });
            }
        }
        // Nothing else says of these that they go on.
        all.sort_by_key(|it| !it.runs);
        all
    }

    pub fn has_closed_tabs(&self) -> bool {
        !self.closed_tabs().is_empty()
    }

    /// It is open again where it stood, and the person is in it.
    pub fn open_closed(&mut self, id: TabId) {
        self.stale = true;
        if let Some(back) = self.places.reopen_this(id) {
            self.is_back(back);
        }
    }

    /// When this one settled by itself. Nothing: somebody settled it, or it is not settled.
    pub fn settled_by_itself(&self, id: ThingId) -> Option<Ms> {
        self.thing(id).filter(|it| it.settled && it.by_itself).map(Thing::put_away)
    }

    /// Those that settled by themselves on the day that it is at the wall.
    pub fn settled_today(&self) -> Vec<ThingId> {
        let day = |at| crate::table::day_of(at, self.ahead);
        let today = |id: &ThingId| self.settled_by_itself(*id).is_some_and(|at| day(at) == day(self.now));
        self.put_by().into_iter().filter(today).collect()
    }

    pub fn bring_back_today(&mut self) {
        self.settled_today().into_iter().for_each(|id| self.press_settle(id, false));
    }

    /// The person closes the line. What went stays where it is, with the time at which it went.
    pub fn heard_of_tidied(&mut self) {
        self.taste.knows_tidy = true;
        let tabs: Vec<_> = self.tabs_went().map(|it| it.id).collect();
        self.stale |= !tabs.is_empty();
        self.places.closed_mut().filter(|it| tabs.contains(&it.id)).for_each(|it| it.tidied = false);
        for id in self.tidied().0 {
            let at = self.thing(id).map(Thing::put_away);
            self.act(id.0, Act::Settle { id, settled: true, at });
        }
    }
}

impl crate::places::Places {
    /// It goes and can be opened again as every tab that was closed. `tidied`: until the person has heard of it, it also comes
    /// back by itself with its session. `by_itself`: nobody closed it, also when they heard of that elsewhere.
    fn puts_by(&mut self, id: TabId, now: Ms, tidied: bool, by_itself: bool) {
        if let Some(tab) = self.tabs.iter_mut().find(|it| it.id == id) {
            (tab.tidied, tab.by_itself) = (tidied, tidied || by_itself);
        }
        self.close(id, Some(now));
    }

    /// The person knows that it went. Its tab is a closed one as every other.
    pub(crate) fn is_heard_of(&mut self, view: View) {
        self.closed_mut().filter(|it| it.pane_of(view).is_some()).for_each(|it| it.tidied = false);
    }

    fn put_by(&self) -> impl Iterator<Item = &Tab> {
        self.all_closed().filter(|it| it.tidied)
    }
}
