//! Who splits the view has an empty half. The tabs that are open are offered there, and one of them comes into it with all
//! that stands beside it, as if somebody had carried it there.

use nova_model::{Kind, Ms, ThingId};

use crate::{Desk, Opens, PaneId, Strip, Tab, TabId, View, words};

/// An open tab that can come into the half.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CanCome {
    pub id: TabId,
    /// What it is called after.
    pub main: View,
    /// When somebody had it in hand last.
    pub used: Option<Ms>,
}

impl Desk {
    /// Where the empty half with this box stands. None: it is a tab of its own, or a place in the side of a session.
    fn half(&self, new: ThingId) -> Option<(&Tab, PaneId)> {
        let tab = self.places.tab_of(View::New(new))?;
        let pane = tab.pane_of(View::New(new)).filter(|it| !tab.tooled(*it))?;
        (tab.all_ids().len() > 1).then_some((tab, pane))
    }

    /// What stands in the same tab as this half: one sees it already.
    pub fn beside_half(&self, new: ThingId) -> Vec<ThingId> {
        self.half(new).map_or(vec![], |(tab, _)| tab.views().into_iter().filter_map(View::thing).collect())
    }

    /// The other tabs for this half, the one used last first.
    pub fn offered(&self, new: ThingId) -> Vec<CanCome> {
        let Some((half, _)) = self.half(new).filter(|_| !self.whole_halves.contains(&new)) else { return vec![] };
        self.places
            .last_used()
            .filter(|tab| self.can_come(tab, half))
            .map(|tab| {
                let used = tab.views().into_iter().filter_map(View::thing).filter_map(|it| self.used_at(it)).max();
                CanCome { id: tab.id, main: self.names(tab), used }
            })
            .collect()
    }

    /// A new tab where the keyboard is. In the empty half of a split that is the half itself: it offers no open tab any more.
    /// What stands in a half is a tab of its own again, in the side of a session one more comes there, and without a split it
    /// is a new tab like any other.
    pub fn new_here(&mut self) {
        let Some(tab) = self.tab() else { return drop(self.new_tab(Strip::Agent)) };
        let (id, pane, all) = (tab.id, tab.at, tab.all_panes());
        if tab.tooled(pane) {
            return self.open_tool(pane, Opens::Page);
        }
        let split = all.iter().filter(|it| !tab.tooled(it.id)).count() > 1;
        let Some(view) = all.iter().find(|it| it.id == pane && split).map(|it| it.view) else {
            return drop(self.new_tab(Strip::Agent));
        };
        self.stale = true;
        if let View::New(new) = view {
            return drop(self.whole_halves.insert(new));
        }
        let new = ThingId(self.luck.id(self.now));
        self.keep_tab(view);
        self.places.makes_room(id, pane, View::New(new), self.strip(view));
        self.talk_in(view).into_iter().for_each(|it| self.brings_side(it));
        self.places.find(View::New(new));
        self.whole_halves.insert(new);
    }

    fn can_come(&self, tab: &Tab, half: &Tab) -> bool {
        // The half has a place already. One more session than that needs room, as in `has_room_beside`.
        let many = half.sessions_beside() - 1 + tab.sessions_beside();
        let fits = tab.sessions_beside() < 2 || self.most_beside.is_none_or(|most| many <= most);
        let empty = tab.views().into_iter().all(|it| matches!(it, View::New(_)) && !self.waits_in_box(it));
        let there = !empty && tab.front() != View::Usage && self.look(self.names(tab)).name != words::GONE_TAB;
        tab.id != half.id && !self.is_novas(tab) && fits && there
    }

    fn waits_in_box(&self, view: View) -> bool {
        view.thing().and_then(|it| self.slips.get(&it.0)).is_some_and(crate::Slip::has_words)
    }

    /// This tab stands in the half now, and is none of its own any more. What was typed there can be opened again.
    pub fn comes_into(&mut self, new: ThingId, from: TabId) {
        let Some((home, pane)) = self.half(new).map(|(tab, pane)| (tab.id, pane)) else { return };
        let Some(tab) = self.places.tab(from).filter(|it| self.can_come(it, self.places.tab(home).unwrap_or(it)))
        else {
            return;
        };
        self.stale = true;
        let (view, front) = (tab.parent(), tab.front());
        let talk = self.talk_at(self.places.tab(home).unwrap_or(tab), pane);
        let tool = |it: &ThingId| {
            self.thing(*it).is_some_and(|it| matches!(it.kind, Kind::Page { .. } | Kind::Terminal { .. }))
        };
        let tool = view.thing().filter(|it| view == View::Thing(*it) && tab.is_only(view) && tool(it));
        self.keep_tab(front);
        match tool.filter(|_| talk.is_some()) {
            // Beside a session it is one of its own, as when it is opened there.
            Some(it) => {
                self.places.take_out(&[it], false);
                self.places.tool(home, pane, view, true);
            }
            None => self.places.instead(home, pane, from),
        }
        self.places.find(front);
        self.keep_typed(View::New(new));
        tool.into_iter().for_each(|it| self.belongs(it));
    }

    /// Escape in its box, with nothing written there: the half closes. False: it is none, or it has words.
    pub fn leaves_half(&mut self, new: ThingId) -> bool {
        let Some((_, pane)) = self.half(new).filter(|_| !self.waits_in_box(View::New(new))) else { return false };
        self.close_pane(pane);
        true
    }

    /// `comes_into` for one that was looked for, open or not. What cannot come is opened where it stands.
    pub fn finds_into(&mut self, new: ThingId, it: ThingId) {
        let view = View::Thing(it);
        let home = self.half(new).map(|(tab, _)| tab.id);
        self.visit(view);
        let (Some(home), Some(tab)) = (home, self.places.tab_of(view)) else { return };
        // One that helps another stands beside that one, and only the whole tab could come.
        let from = tab.id;
        if self.names(tab) == view && self.can_come(tab, self.places.tab(home).unwrap_or(tab)) {
            self.comes_into(new, from);
        }
    }
}
