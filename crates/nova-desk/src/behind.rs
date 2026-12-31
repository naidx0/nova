//! What an agent works on without anybody looking: a page or a terminal that stands in no pane. The agent notices nothing of
//! where it is. One press brings it beside its session, and the cross there puts it back.

use nova_model::{Kind, Thing, ThingId};

use crate::Desk;
use crate::holds::GoesOn;
use crate::places::{Strip, View};

/// Its agent works in it by itself, and did not open it for the person.
fn works_in(it: &Thing) -> bool {
    it.behind && !it.extra
}

impl Desk {
    /// What the agent of this session has in the background now, as it opened it.
    pub fn behind(&self, talk: ThingId) -> Vec<ThingId> {
        let mut all: Vec<_> = self
            .places
            .behind
            .iter()
            .copied()
            .filter(|it| self.is_used(*it) && self.thing(*it).is_some_and(|it| it.from == Some(talk)))
            .collect();
        all.sort_unstable_by_key(|it| (self.thing(*it).map(|it| it.made), *it));
        all
    }

    /// Its agent opened it and is at work.
    pub(crate) fn is_used(&self, tool: ThingId) -> bool {
        let Some(it) =
            self.thing(tool).filter(|it| !it.settled && matches!(it.kind, Kind::Page { .. } | Kind::Terminal { .. }))
        else {
            return false;
        };
        it.kind.file().is_none() && it.from.and_then(|by| self.thing(by)).is_some_and(|by| by.busy())
    }

    /// Whether a page has to be there: it stands in a tab, or an agent has it. A closed one is loaded again when it is opened.
    pub fn needs_page(&self, page: ThingId) -> bool {
        self.places.tab_of(View::Thing(page)).is_some()
            || self.is_used(page)
            || self.thing(page).is_some_and(|t| self.agent_page_at_work(t))
    }

    /// Whether a page stands beside a talk that is out of sight, or in no tab at all.
    pub fn is_aside(&self, page: ThingId) -> bool {
        let talks = |view: View| view.thing().and_then(|it| self.thing(it)).is_some_and(Thing::is_thread);
        self.places.tab_of(View::Thing(page)).is_none_or(|tab| {
            tab.strip == Strip::Agent
                && self.tab().is_none_or(|now| now.id != tab.id)
                && tab.views().into_iter().any(talks)
        })
    }

    /// The tab in which it stands. Two that stand side by side have the same. One that lies behind another in its side is in
    /// none: many can lie there, and nobody left them with this tab.
    pub fn tab_with(&self, page: ThingId) -> Option<crate::TabId> {
        let view = View::Thing(page);
        self.places.tab_of(view).filter(|tab| tab.all_panes().iter().any(|pane| pane.view == view)).map(|tab| tab.id)
    }

    /// Whether a page stands in one of the tabs, in front or not.
    pub fn has_page_in_a_tab(&self) -> bool {
        let is_page =
            |v: View| v.thing().and_then(|t| self.thing(t)).is_some_and(|t| matches!(t.kind, Kind::Page { .. }));
        self.places.tabs.iter().any(|tab| tab.views().into_iter().any(is_page))
    }

    /// Whether what this agent opened now begins there. A page that it works in: as the person had such a page last in this
    /// session, else as its setting says. All else that it opens for them has a setting of its own. What they asked for never
    /// does, and what its engine calls one too many, or closed by them, always.
    pub(crate) fn goes_behind(&self, by: ThingId, tool: ThingId) -> bool {
        let Some(it) = self.thing(tool) else { return false };
        if works_in(it) {
            return !self.places.watches.get(&by).copied().unwrap_or(self.taste.pages_beside);
        }
        it.extra || self.taste.no_opens && !it.wanted && it.from == Some(by)
    }

    /// How the person has the pages that this agent works in, from now on. What else it opened says nothing about them.
    fn watches(&mut self, tool: ThingId, on: bool) {
        if let Some(by) = self.thing(tool).filter(|it| works_in(it)).and_then(|it| it.from) {
            self.places.watches.insert(by, on);
        }
    }

    /// The pages in tabs whose agent is done with them, and that the person neither has in front of them nor ever took. A
    /// session that waits for a helper, for an answer or for its next message is not done.
    pub fn done_with(&self) -> Vec<ThingId> {
        let front = self.places.in_front();
        let goes = |it: &Thing| {
            let placed = it.pinned || it.group.is_some() || it.with.is_some_and(|with| Some(with) != it.from);
            let by = it.from.and_then(|by| self.thing(by));
            !placed && !it.wanted && works_in(it) && !by.is_some_and(Thing::busy) && !self.agent_page_at_work(it)
        };
        let all = self.places.lent.iter().copied().filter(|it| !front.contains(&View::Thing(*it)));
        all.filter(|it| self.places.tab_of(View::Thing(*it)).is_some() && self.thing(*it).is_some_and(goes)).collect()
    }

    /// The work is over, so these leave their tabs. Their rows stay and open them again, and the next ones of the session come
    /// as these did.
    pub fn done_working(&mut self, pages: &[ThingId]) {
        self.stale = true;
        let was = self.places.now;
        self.places.take_out(pages, false);
        self.begin_anew(was);
        for page in pages {
            self.places.lent.remove(page);
            self.places.behind.insert(*page);
        }
    }

    /// It came by itself, for its agent to work in. Its session may stand in no tab yet, and brings it along later.
    pub(crate) fn lends(&mut self, page: ThingId) {
        if !self.places.behind.contains(&page) && self.thing(page).is_some_and(works_in) {
            self.places.lent.insert(page);
        }
    }

    /// The person did something with it, so it stays until they close it.
    pub fn takes_hold(&mut self, page: ThingId) {
        self.places.lent.remove(&page);
    }

    /// The person wants to see it: it stands in the side of its session, and so do the next ones that its agent works in.
    pub fn watch(&mut self, tool: ThingId) {
        self.places.behind.remove(&tool);
        self.watches(tool, true);
        self.go(View::Thing(tool));
    }

    /// Nobody has to see it, and it goes on. So do the next ones of this session.
    pub fn put_behind(&mut self, tool: ThingId) {
        self.stale = true;
        let was = self.places.now;
        self.places.take_out(&[tool], false);
        self.begin_anew(was);
        self.places.lent.remove(&tool);
        self.places.behind.insert(tool);
        self.watches(tool, false);
    }

    /// The person closes it for good, also while its agent is at work.
    pub fn end_tool(&mut self, view: View) {
        match view {
            View::Thing(thing) if self.carrier(thing).is_some() => {
                self.can_reopen(view);
                self.going_on = self.runs_in(view).filter(|it| matches!(it, GoesOn::Job { .. }));
                self.settle(thing, true);
            }
            _ => self.shut_tool(view),
        }
    }
}
