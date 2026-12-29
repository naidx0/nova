//! What an agent works on without anybody looking: a page or a terminal that stands in no pane. The agent notices nothing of
//! where it is. One press brings it beside its session, and the cross there puts it back.

use nova_model::{Kind, ThingId};

use crate::Desk;
use crate::holds::GoesOn;
use crate::places::View;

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

    /// Whether a page stands in one of the tabs, in front or not.
    pub fn has_page_in_a_tab(&self) -> bool {
        let is_page =
            |v: View| v.thing().and_then(|t| self.thing(t)).is_some_and(|t| matches!(t.kind, Kind::Page { .. }));
        self.places.tabs.iter().any(|tab| tab.views().into_iter().any(is_page))
    }

    /// Whether what this agent opened for itself now begins there: as the person had it last in this session, else as the
    /// settings say. What it opens to be seen never does.
    pub(crate) fn goes_behind(&self, by: ThingId, tool: ThingId) -> bool {
        let Some(it) = self.thing(tool).filter(|it| it.kind.file().is_none()) else { return false };
        it.behind && self.places.watches.get(&by).map_or(!self.taste.pages_beside, |watches| !watches)
    }

    /// The person wants to see it: it stands in the side of its session, and so do the next ones.
    pub fn watch(&mut self, tool: ThingId) {
        self.places.behind.remove(&tool);
        if let Some(by) = self.thing(tool).and_then(|it| it.from) {
            self.places.watches.insert(by, true);
        }
        self.go(View::Thing(tool));
    }

    /// Nobody has to see it, and it goes on. So do the next ones of this session.
    pub fn put_behind(&mut self, tool: ThingId) {
        self.stale = true;
        let was = self.places.now;
        self.places.take_out(&[tool], false);
        self.begin_anew(was);
        self.places.behind.insert(tool);
        if let Some(by) = self.thing(tool).and_then(|it| it.from) {
            self.places.watches.insert(by, false);
        }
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
