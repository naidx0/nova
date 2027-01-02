//! Where the person looks: tabs, the panes of each, and the order the tabs were used in. It knows ids only. What a tab
//! shows lives on a computer and goes on without it; it is in one open tab at most.
//!
//! **A session carries its tools.** A tab begins with one session, and that one is its parent. The pages and terminals
//! opened beside a thread belong to it (`Thing::with`, or `from` when its agent opened them): they come back with it,
//! settle and go with it, and stand in no list by themselves unless one needs the person. A tab that is closed ends
//! nothing, and opening its session again brings all that stood in it. They stand in the **side** of that session: a pane
//! with tabs of its own at its right, which the person hides and shows as it was.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

use nova_model::{ItemId, Ms, ServerId, ThingId, WorkspaceId};
use serde::{Deserialize, Serialize};

pub type PaneId = u64;
pub type TabId = u64;
/// The command centre among the tabs that were used. No tab has this number.
const CENTRE: TabId = 0;
/// How many closed tabs can be opened again.
pub(crate) const CLOSED: usize = 50;
/// How many of those that went by themselves. One press brings back all that the line about them counts, so these are more
/// than anybody has open.
const WENT: usize = 500;
/// How many columns stand side by side in this part.
fn columns(tree: &Tree) -> f32 {
    match tree {
        Tree::Pane { .. } => 1.0,
        Tree::Split { down: true, parts, .. } => columns(&parts[0]).max(columns(&parts[1])),
        Tree::Split { parts, .. } => columns(&parts[0]) + columns(&parts[1]),
    }
}

/// What a talk has of the room when its side is open for the first time.
const TALK: f32 = 0.54;
/// No pane gets smaller than this part of the room it shares.
const LEAST: f32 = 0.1;
/// A plan has no more beside its talk than it needs: the window gives a side at least what one can read in.
const PLAN: f32 = 1.0 - LEAST;

/// What the line under the box and that at the bottom can say.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Fact {
    /// The folder that the session works in.
    Folder,
    Branch,
    /// How full the memory of its agent is.
    Talk,
    Processor,
    Memory,
    Computers,
    /// How much of each plan is used.
    #[default]
    Plans,
    Network,
    /// Room on the disk. An older one could not read it, so `Taste::no_disk` keeps it.
    #[serde(skip)]
    Disk,
}

/// What a pane shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum View {
    /// The command centre: what needs a decision and what runs. It is in no tab.
    #[default]
    Control,
    /// What is used of the plans of all computers. It belongs to no session.
    Usage,
    /// An empty page with a box. The thing it will become has its id already, so its draft never moves.
    New(ThingId),
    Thing(ThingId),
    Plan(ThingId),
    Changes(ThingId),
    /// The windows of other programs that are lent to this thread, live.
    Windows(ThingId),
    /// What agents said to each other in the work that began in this thread. An older window does not know it, so it is
    /// never kept.
    #[serde(skip)]
    Trace(ThingId),
    /// All who help this session, to look through them and to do something with several. Never kept, as the one
    /// before.
    #[serde(skip)]
    Helpers(ThingId),
    /// The Inbox at the side of this session. It is the one Inbox, so it stands beside one of them at a time. Never kept: only
    /// that the person wants it there is, see `Table`.
    #[serde(skip)]
    Inbox(ThingId),
    /// The page on which a service asks the person for their Allow. No thing stands behind it: no engine and no agent knows
    /// it, its address is only with the window, and it is neither kept nor opened again.
    #[serde(skip)]
    Allow(ServerId),
    /// What the person has connected, and what they could. It belongs to no session. An older window does not know it, so it is
    /// never kept.
    #[serde(skip)]
    Connections,
}

impl View {
    pub fn thing(self) -> Option<ThingId> {
        match self {
            Self::Control | Self::Usage | Self::Connections | Self::Allow(_) => None,
            Self::New(t)
            | Self::Thing(t)
            | Self::Plan(t)
            | Self::Changes(t)
            | Self::Windows(t)
            | Self::Trace(t)
            | Self::Helpers(t)
            | Self::Inbox(t) => Some(t),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
    Up,
    Down,
}

/// A part of the room for panes. All of it is 0, 0, 1, 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

const ALL: Area = Area { x: 0.0, y: 0.0, w: 1.0, h: 1.0 };
/// How much of the room a talk has beside what fills it: 400 of 1440.
const SLIM: f32 = 0.28;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pane {
    pub id: PaneId,
    pub view: View,
    pub area: Area,
}

/// The line between two parts. `area` is what both share: dragging gives the first one its share of that.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Divider {
    pub id: PaneId,
    /// The second part is below the first, not at its right.
    pub down: bool,
    pub share: f32,
    pub area: Area,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Tree {
    /// With `tabs` it is where tools stand: all of them in their order, and `view` is the one in front.
    Pane {
        id: PaneId,
        view: View,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        tabs: Vec<View>,
        /// The person hid it. An older one shows it.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        hidden: bool,
        /// Of tools: the session that they stand beside. Its place alone does not say it once several sessions are in a tab.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        of: Option<View>,
    },
    Split {
        id: PaneId,
        down: bool,
        share: f32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        before_even: Option<f32>,
        parts: Box<[Tree; 2]>,
    },
}

impl Tree {
    fn walk(&self, area: Area, panes: &mut Vec<Pane>, dividers: &mut Vec<Divider>) {
        match self {
            Self::Pane { hidden: true, .. } => {}
            Self::Pane { id, view, .. } => panes.push(Pane { id: *id, view: *view, area }),
            // What is hidden leaves its room to the other part.
            Self::Split { parts, .. } if parts.iter().any(Self::is_hidden) => {
                parts.iter().for_each(|part| part.walk(area, panes, dividers));
            }
            Self::Split { id, down, share, parts, .. } => {
                dividers.push(Divider { id: *id, down: *down, share: *share, area });
                let Area { x, y, w, h } = area;
                let (first, second) = if *down {
                    (Area { h: h * share, ..area }, Area { y: y + h * share, h: h * (1.0 - share), ..area })
                } else {
                    (Area { w: w * share, ..area }, Area { x: x + w * share, w: w * (1.0 - share), ..area })
                };
                parts[0].walk(first, panes, dividers);
                parts[1].walk(second, panes, dividers);
            }
        }
    }

    /// The empty page beside which these tools stand became this.
    fn owned(&mut self, was: View, now: View) {
        match self {
            Self::Pane { of, .. } => *of = if *of == Some(was) { Some(now) } else { *of },
            Self::Split { parts, .. } => parts.iter_mut().for_each(|part| part.owned(was, now)),
        }
    }

    fn is_hidden(&self) -> bool {
        match self {
            Self::Pane { hidden, .. } => *hidden,
            Self::Split { parts, .. } => parts.iter().all(Self::is_hidden),
        }
    }

    /// Hides or shows those of these panes.
    fn hide(&mut self, these: &dyn Fn(PaneId) -> bool, on: bool) {
        match self {
            Self::Pane { id, hidden, .. } => *hidden = if these(*id) { on } else { *hidden },
            Self::Split { parts, .. } => parts.iter_mut().for_each(|part| part.hide(these, on)),
        }
    }

    /// The numbers of all panes and splits, also of what is hidden.
    fn ids(&self) -> Vec<PaneId> {
        match self {
            Self::Pane { id, .. } => vec![*id],
            Self::Split { id, parts, .. } => parts.iter().flat_map(Self::ids).chain([*id]).collect(),
        }
    }

    /// Other numbers for all of them.
    fn numbered(&mut self, new: &BTreeMap<PaneId, PaneId>) {
        match self {
            Self::Pane { id, .. } => *id = new[id],
            Self::Split { id, parts, .. } => {
                *id = new[id];
                parts.iter_mut().for_each(|part| part.numbered(new));
            }
        }
    }

    fn any(&self, is: &dyn Fn(View) -> bool) -> bool {
        match self {
            Self::Pane { view, tabs, .. } => is(*view) || tabs.iter().any(|v| is(*v)),
            Self::Split { parts, .. } => parts.iter().any(|p| p.any(is)),
        }
    }

    /// Every pane with all that is in it.
    fn stacks(&self) -> Vec<(PaneId, &[View])> {
        match self {
            Self::Pane { id, view, tabs, .. } => {
                vec![(*id, if tabs.is_empty() { std::slice::from_ref(view) } else { tabs })]
            }
            Self::Split { parts, .. } => parts.iter().flat_map(Self::stacks).collect(),
        }
    }

    /// Without what goes. What stood beside a pane takes its room, and the tool behind one in front comes to the front.
    fn without(self, goes: &dyn Fn(PaneId, View) -> bool) -> Option<Self> {
        match self {
            Self::Pane { id, view, tabs, hidden, of } => {
                let at = tabs.iter().position(|v| *v == view).unwrap_or(0);
                let left: Vec<View> = tabs.iter().copied().filter(|v| !goes(id, *v)).collect();
                let next = if goes(id, view) { *left.get(at.min(left.len().max(1) - 1))? } else { view };
                Some(Self::Pane { id, view: next, tabs: left, hidden, of })
            }
            Self::Split { id, down, mut share, mut before_even, parts } => {
                let [first, second] = *parts;
                match (first.without(goes), second.without(goes)) {
                    (Some(a), Some(b)) => {
                        if before_even.is_some() && columns(&a) + columns(&b) == 2.0 {
                            share = before_even.take().filter(|s| (0.0..=1.0).contains(s)).unwrap_or(share);
                        }
                        Some(Self::Split { id, down, share, before_even, parts: Box::new([a, b]) })
                    }
                    (one, other) => one.or(other),
                }
            }
        }
    }

    fn find(&self, wanted: PaneId) -> Option<&Self> {
        match self {
            _ if self.id() == wanted => Some(self),
            Self::Pane { .. } => None,
            Self::Split { parts, .. } => parts.iter().find_map(|p| p.find(wanted)),
        }
    }

    fn id(&self) -> PaneId {
        match self {
            Self::Pane { id, .. } | Self::Split { id, .. } => *id,
        }
    }

    /// The least that all in it need beside each other.
    fn least(&self, needs: impl Fn(&Pane) -> f32 + Copy) -> f32 {
        match self {
            Self::Pane { hidden: true, .. } => 0.0,
            Self::Pane { id, view, .. } => needs(&Pane { id: *id, view: *view, area: ALL }),
            Self::Split { down, parts, .. } => {
                let [first, second] = [parts[0].least(needs), parts[1].least(needs)];
                if *down { first.max(second) } else { first + second }
            }
        }
    }

    /// Pulls every edge no further than what stands at its sides needs, from the whole `room` on.
    fn make_room(&mut self, room: f32, needs: impl Fn(&Pane) -> f32 + Copy) {
        let Self::Split { down, share, parts, .. } = self else { return };
        // Those before it need all there is.
        if room <= 0.0 {
            return;
        }
        let mut rooms = [room, room];
        if !*down && !parts.iter().any(Self::is_hidden) {
            let (least, most) = (parts[0].least(needs) / room, 1.0 - parts[1].least(needs) / room);
            // Where it is just enough the two are the same but for the last digit.
            *share = share.clamp(least, most.max(least));
            rooms = [room * *share, room * (1.0 - *share)];
        }
        parts.iter_mut().zip(rooms).for_each(|(part, room)| part.make_room(room, needs));
    }

    /// Every column is as wide as the others, but for a plan beside its talk.
    fn even(&mut self, added: Option<PaneId>) {
        let plan = self.is_plan();
        if let Self::Split { id, down, share, before_even, parts } = self {
            if !*down && !plan {
                let [first, second] = [columns(&parts[0]), columns(&parts[1])];
                if added.is_some_and(|new| new != *id) {
                    before_even.get_or_insert(*share);
                }
                *share = first / (first + second);
            }
            parts.iter_mut().for_each(|part| part.even(added));
        }
    }

    /// The side has what a plan needs, and nobody pulled it.
    fn is_plan(&self) -> bool {
        matches!(self, Self::Split { share, down: false, .. } if *share == PLAN)
    }

    /// The split right over the pane with this id.
    fn over(&mut self, pane: PaneId) -> Option<&mut Self> {
        let Self::Split { parts, .. } = &*self else { return None };
        if parts.iter().any(|part| part.id() == pane) {
            return Some(self);
        }
        let Self::Split { parts, .. } = self else { return None };
        parts.iter_mut().find_map(|part| part.over(pane))
    }

    /// The pane or the split with this id.
    fn part(&mut self, wanted: PaneId) -> Option<&mut Self> {
        match self {
            Self::Pane { id, .. } | Self::Split { id, .. } if *id == wanted => Some(self),
            Self::Pane { .. } => None,
            Self::Split { parts, .. } => parts.iter_mut().find_map(|p| p.part(wanted)),
        }
    }
}

/// The two sides of the strip on top.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Strip {
    /// At the left: what an agent does, and everything that is not a page.
    Agent,
    /// Behind the divider: pages.
    Browser,
}

/// A tab on top, and its panes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Tab {
    pub id: TabId,
    /// What it began with decides this. A browser tab goes with the sessions when only sessions and their tools remain.
    pub strip: Strip,
    tree: Tree,
    /// The pane that has the keyboard.
    pub at: PaneId,
    /// This one fills the room, and the others wait behind it.
    #[serde(default, rename = "large")]
    pub full: Option<PaneId>,
    /// What the person left the talk of the room when they pulled its side. It counts for the next side too.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    talk: Option<f32>,
    /// The project of the tab that the person was in when they made it.
    pub project: Option<WorkspaceId>,
    /// Their group that they stood in then.
    #[serde(default)]
    pub group: Option<String>,
    /// When it was closed. Nothing while it is open, and of one that an older Nova closed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) closed: Option<Ms>,
    /// It went by itself with its session, and the person has not heard of that yet.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) tidied: bool,
    /// The same, for as long as it is closed.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) by_itself: bool,
    /// The tab with the page that opened this one, or the Inbox. Only as long as this window lives.
    #[serde(skip)]
    from: Option<TabId>,
}

impl Tab {
    /// What a talk has of the room beside a side.
    fn talk_share(&self) -> f32 {
        self.talk.filter(|it| (LEAST..=1.0 - LEAST).contains(it)).unwrap_or(TALK)
    }

    fn all(&self) -> (Vec<Pane>, Vec<Divider>) {
        let (mut panes, mut dividers) = (vec![], vec![]);
        self.tree.walk(ALL, &mut panes, &mut dividers);
        (panes, dividers)
    }

    pub(crate) fn all_panes(&self) -> Vec<Pane> {
        self.all().0
    }

    /// The panes that can be seen, and where.
    pub fn panes(&self) -> Vec<Pane> {
        let mut panes = self.all().0;
        if let Some(full) = self.full {
            // The talk that a tool belongs to stays beside it, in one narrow column.
            let talk = self.owner(full);
            let part = if talk.is_some() { SLIM } else { 0.0 };
            panes.retain(|p| p.id == full || Some(p.id) == talk);
            panes.sort_by_key(|p| p.id == full);
            for pane in &mut panes {
                pane.area =
                    if pane.id == full { Area { x: part, w: 1.0 - part, ..ALL } } else { Area { w: part, ..ALL } };
            }
        }
        panes
    }

    /// What stands in front in this pane, also in one that is hidden.
    pub(crate) fn view_in(&self, pane: PaneId) -> Option<View> {
        if let Tree::Pane { view, .. } = self.tree.find(pane)? { Some(*view) } else { None }
    }

    /// The pane with the session whose tools stand in this one. In an older tab the last before it that has none, else the
    /// first.
    pub fn owner(&self, pane: PaneId) -> Option<PaneId> {
        if let Some(of) = self.said(pane) {
            return self.pane_of(of);
        }
        let all = self.all_ids();
        // An empty half has none.
        let is = |id: &PaneId| !self.tooled(*id) && !matches!(self.view_in(*id), Some(View::New(_)));
        let before = all.iter().copied().take_while(|id| *id != pane).filter(is).last();
        before.or_else(|| all.iter().copied().find(is)).filter(|_| self.tooled(pane))
    }

    /// Where something new goes that is to stand on this side of a pane, so that it comes between no session and its tools.
    fn beside(&self, pane: PaneId, side: Side) -> PaneId {
        let owner = self.owner(pane).unwrap_or(pane);
        let its: Vec<_> = self.tooled_panes().into_iter().filter(|it| self.owner(*it) == Some(owner)).collect();
        if its.last() == Some(&pane) && matches!(side, Side::Right | Side::Down) {
            return pane;
        }
        let mut part = &self.tree;
        while let Tree::Split { parts, .. } = part {
            let all = |it: &&Tree| its.iter().chain([&owner]).all(|id| it.find(*id).is_some());
            let Some(less) = parts.iter().find(all) else { break };
            part = less;
        }
        part.id()
    }

    /// Another pane has the keyboard. When something else filled the room, it does now.
    fn to(&mut self, pane: PaneId) {
        if self.panes().iter().all(|p| p.id != pane) {
            self.full = Some(pane);
        }
        self.at = pane;
    }

    pub fn dividers(&self) -> Vec<Divider> {
        if self.full.is_some() { vec![] } else { self.all().1 }
    }

    /// How far a line at whose sides panes stand can be pulled, so that each pane keeps the part of the room it needs.
    pub fn ends(&self, line: &Divider, needs: impl Fn(&Pane) -> f32) -> (f32, f32) {
        let (from, cut) = (line.area.x, line.area.x + line.area.w * line.share);
        let its = |p: &Pane| p.area.x >= from - 0.001 && p.area.x + p.area.w <= from + line.area.w + 0.001;
        let least = |left: bool| {
            let side = self.panes().into_iter().filter(its).filter(|p| (p.area.x < cut - 0.001) == left);
            side.map(|p| needs(&p) / p.area.w).fold(0.0, f32::max)
        };
        (line.share * least(true), 1.0 - (1.0 - line.share) * least(false))
    }

    /// Pull an edge only on the copy being shown, before putting any panes away.
    pub fn fit_width(&mut self, needs: impl Fn(&Pane) -> f32 + Copy) -> bool {
        let fits = |t: &Tab| t.panes().iter().all(|p| p.area.w * 1.001 >= needs(p));
        if fits(self) {
            return true;
        }
        let was = self.tree.clone();
        for line in self.dividers().into_iter().filter(|line| !line.down) {
            let (least, most) = self.ends(&line, needs);
            if least <= most
                && let Some(Tree::Split { share, .. }) = self.tree.part(line.id)
            {
                *share = share.clamp(least, most);
            }
        }
        if fits(self) {
            return true;
        }
        // One edge after the other is not enough where one side stands within the other.
        self.tree.make_room(1.0, needs);
        let there = fits(self);
        if !there {
            self.tree = was;
        }
        there
    }

    /// The tab as it can be shown when only so much `fits`: with panes less, the farthest from the keyboard first, and
    /// those that had to go. An empty one goes before any other. Of three sessions or
    /// more none goes before a page does.
    pub fn fitting(&self, fits: impl Fn(&mut Self) -> bool) -> (Self, Vec<Pane>) {
        let (mut tab, mut behind) = (self.clone(), vec![]);
        if let Some(full) = tab.full {
            if !fits(&mut tab) {
                (tab.at, tab.full) = (full, None);
                tab.cut(&|id, _| id != full);
            }
            let shown = tab.panes();
            let gone = self.all_panes().into_iter().filter(|p| shown.iter().all(|it| it.id != p.id)).collect();
            return (tab, gone);
        }
        while !fits(&mut tab) {
            let (all, many) = (tab.all_panes(), tab.sessions_beside() > 2);
            let Some(at) = all.iter().find(|p| p.id == tab.at).map(|p| p.area) else { break };
            let far = |p: &Pane| (p.area.x - at.x).abs() + (p.area.y - at.y).abs();
            let empty = |p: &Pane| matches!(p.view, View::New(_));
            // No tool is left beside another session than its own: that one goes after it.
            let holds = |p: &Pane| all.iter().any(|it| tab.owner(it.id) == Some(p.id));
            let waits = |p: &Pane| many && tab.owner(p.id).is_some();
            let order = |a: &&Pane, b: &&Pane| {
                holds(b)
                    .cmp(&holds(a))
                    .then(waits(a).cmp(&waits(b)))
                    .then(empty(a).cmp(&empty(b)))
                    .then(far(a).total_cmp(&far(b)))
            };
            let Some(goes) = all.iter().filter(|p| p.id != tab.at).max_by(order).copied() else { break };
            tab.cut(&|id, _| id == goes.id);
            tab.tree.even(None);
            behind.push(goes);
        }
        (tab, behind)
    }

    /// The session it began with, which all the others in it stand beside.
    pub fn parent(&self) -> View {
        self.views()[0]
    }

    /// The first matching view outside the sides of sessions, without collecting the panes or their tools.
    pub(crate) fn first_plain(&self, fits: &dyn Fn(View) -> bool) -> Option<View> {
        fn first(tree: &Tree, fits: &dyn Fn(View) -> bool) -> Option<View> {
            match tree {
                Tree::Pane { view, tabs, .. } => (tabs.is_empty() && fits(*view)).then_some(*view),
                Tree::Split { parts, .. } => parts.iter().find_map(|part| first(part, fits)),
            }
        }
        first(&self.tree, fits)
    }

    /// Everything in it, also what waits behind a full pane.
    pub fn views(&self) -> Vec<View> {
        self.tree.stacks().into_iter().flat_map(|(_, views)| views).copied().collect()
    }

    /// The tools in this pane, in their order. None when it is a pane of another kind.
    pub fn tools(&self, pane: PaneId) -> &[View] {
        self.tree.stacks().into_iter().find(|(id, _)| *id == pane && self.tooled(*id)).map_or(&[], |(_, views)| views)
    }

    /// How many stand beside each other, without what stands beside one of them as its own. Also while one fills the room.
    pub fn sessions_beside(&self) -> usize {
        let mut all: Vec<_> =
            self.all_panes().into_iter().filter(|it| !self.tooled(it.id)).map(|it| it.area.x).collect();
        all.sort_by(f32::total_cmp);
        all.dedup_by(|a, b| (*a - *b).abs() < 0.001);
        all.len()
    }

    pub(crate) fn tooled(&self, pane: PaneId) -> bool {
        self.tree.find(pane).is_some_and(|p| matches!(p, Tree::Pane { tabs, .. } if !tabs.is_empty()))
    }

    /// Every pane, also those of a side that is hidden.
    pub(crate) fn all_ids(&self) -> Vec<PaneId> {
        self.tree.stacks().into_iter().map(|(id, _)| id).collect()
    }

    /// The panes with tools: none, one, or two halves.
    pub fn tooled_panes(&self) -> Vec<PaneId> {
        self.tree.stacks().into_iter().map(|(id, _)| id).filter(|id| self.tooled(*id)).collect()
    }

    /// The panes in which the tools of this session stand, `its` own: the one that they were put beside or, in an older tab,
    /// the last before them that `talks`, or the first of all.
    pub(crate) fn side(&self, its: View, talks: &dyn Fn(View) -> bool) -> Vec<PaneId> {
        let (mut last, mut all) = (self.views().into_iter().find(|v| talks(*v)), vec![]);
        for (id, views) in self.tree.stacks() {
            if !self.tooled(id) {
                last = views.first().copied().filter(|v| talks(*v)).or(last);
            } else if self.said(id).filter(|v| talks(*v)).or(last) == Some(its) {
                all.push(id);
            }
        }
        all
    }

    /// Beside whom these tools were put, when that one is here and is no tool itself.
    fn said(&self, pane: PaneId) -> Option<View> {
        let Tree::Pane { of, .. } = self.tree.find(pane)? else { return None };
        of.filter(|of| self.pane_of(*of).is_some_and(|at| !self.tooled(at)))
    }

    pub(crate) fn hides(&self, pane: PaneId) -> bool {
        self.tree.find(pane).is_some_and(Tree::is_hidden)
    }

    /// Hides these panes, or shows them as they were. The keyboard goes to `to` when it was in one that is hidden.
    pub(crate) fn hide(&mut self, these: &[PaneId], on: bool, to: PaneId) {
        self.tree.hide(&|id| these.contains(&id), on);
        if on {
            self.at = if these.contains(&self.at) { to } else { self.at };
            self.full = self.full.filter(|id| !these.contains(id));
        }
    }

    /// What the pane with the keyboard shows.
    pub fn front(&self) -> View {
        self.all().0.iter().find(|p| p.id == self.at).map_or(View::Control, |p| p.view)
    }

    pub fn pane_of(&self, view: View) -> Option<PaneId> {
        self.tree.stacks().into_iter().find(|(_, views)| views.contains(&view)).map(|(id, _)| id)
    }

    /// This pane, or that part of the tab in which nothing but its own side stands with it.
    fn with_side(&self, pane: PaneId) -> PaneId {
        let tools = |part: &Tree| part.stacks().iter().all(|(id, _)| self.tooled(*id));
        let over = self.tree.clone().over(pane).cloned();
        match over {
            Some(Tree::Split { id, parts, .. }) if !self.tooled(pane) && parts[0].id() == pane && tools(&parts[1]) => {
                id
            }
            _ => pane,
        }
    }

    /// A closed one that stood in the side of a session: of which, and what it was.
    pub(crate) fn was_beside(&self) -> Option<(View, View)> {
        match &self.tree {
            Tree::Pane { view, tabs, of: Some(of), .. } if tabs.len() == 1 => Some((*of, *view)),
            _ => None,
        }
    }

    /// Whether this is the only thing in it that shows.
    pub fn is_only(&self, view: View) -> bool {
        matches!(&self.tree, Tree::Pane { view: v, tabs, .. } if *v == view && tabs.len() < 2)
    }

    /// The nearest pane on this side of the one with the keyboard.
    pub(crate) fn next(&self, side: Side) -> Option<PaneId> {
        self.near(self.at, side)
    }

    /// The nearest pane on this side of that one.
    pub(crate) fn near(&self, pane: PaneId, side: Side) -> Option<PaneId> {
        let all = self.all().0;
        let from = all.iter().find(|p| p.id == pane)?.area;
        // As if the side were always to the right: how far away, and how far off the middle.
        let turn = |a: Area| match side {
            Side::Right => (a.x, a.x + a.w, a.y, a.h),
            Side::Left => (1.0 - a.x - a.w, 1.0 - a.x, a.y, a.h),
            Side::Down => (a.y, a.y + a.h, a.x, a.w),
            Side::Up => (1.0 - a.y - a.h, 1.0 - a.y, a.x, a.w),
        };
        let (_, end, top, size) = turn(from);
        let fits = |p: &Pane| {
            let (start, _, t, s) = turn(p.area);
            let beside = start > end - 0.001 && t < top + size - 0.001 && top < t + s - 0.001;
            beside.then_some((start - end, (t + s / 2.0 - top - size / 2.0).abs(), p.id))
        };
        let near = all.iter().filter_map(fits);
        near.min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1))).map(|(.., id)| id)
    }

    /// Brings a tool to the front of its pane, and out of hiding.
    pub(crate) fn show(&mut self, tool: View) {
        if let Some(Tree::Pane { view, hidden, .. }) = self.pane_of(tool).and_then(|p| self.tree.part(p)) {
            (*view, *hidden) = (tool, false);
        }
    }

    /// Takes panes out. False when nothing is left, and then nothing was taken.
    fn cut(&mut self, goes: &dyn Fn(PaneId, View) -> bool) -> bool {
        let near = [Side::Left, Side::Up, Side::Right, Side::Down].map(|side| self.next(side));
        let Some(tree) = self.tree.clone().without(goes) else { return false };
        self.tree = tree;
        if self.tree.is_hidden() {
            self.tree.hide(&|_| true, false);
        }
        let left = self.all().0;
        let there = |id: &PaneId| left.iter().any(|p| p.id == *id);
        if !there(&self.at) {
            self.at = near.into_iter().flatten().find(there).unwrap_or(left[0].id);
            self.full = None;
        }
        self.full = self.full.filter(there);
        true
    }
}

/// What the person takes hold of to put it somewhere else.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Held {
    Tab(TabId),
    Pane(PaneId),
    /// Out of the list at the left.
    Thing(ThingId),
    /// The whole group that this tab is in.
    Bundle(TabId),
}

/// Where they let go of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Onto {
    /// On the strip, before this tab or at the end: a tab of its own.
    Strip(Option<TabId>),
    /// On a tab: at the right of all that is in it.
    Tab(TabId),
    Pane(PaneId, Side),
    /// On the list at the left: into the group with this place in `Desk::group`, or back to Default.
    Group(Option<usize>),
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Places {
    pub tabs: Vec<Tab>,
    /// Where an open session stood when opened: true in its folder, false in Default.
    pub in_folder: BTreeMap<ThingId, bool>,
    /// Nothing is the command centre.
    pub now: Option<TabId>,
    /// Every open tab, the last used one first, and the command centre among them.
    used: Vec<TabId>,
    /// The tab of a session that was only looked at, and how much stood in it then. The next one takes its place.
    pub visited: Option<(TabId, usize)>,
    /// The last closed at the end, with the place it had.
    closed: Vec<(usize, Tab)>,
    /// Those that the last sweep closed. All of them are kept until the next one, so that one press has them back.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) swept: Vec<TabId>,
    /// The groups that are open at the left, by their names, and whether the first one is not.
    pub open: BTreeSet<String>,
    pub shut: bool,
    /// The groups of tabs that are folded to their name.
    pub folded: BTreeSet<String>,
    /// In the first all that goes on shows, and behind it all folders.
    pub more: bool,
    pub every: bool,
    /// How wide the person made the list. Nothing is as it comes.
    #[serde(default)]
    pub left_wide: Option<u16>,
    /// It is one column of letters.
    #[serde(default)]
    pub slim: bool,
    /// The person has the plan of a session beside its talk, and the next one comes there by itself.
    #[serde(default)]
    pub plans: bool,
    /// What agents work on without anybody looking, and what the person said last about that in each session: whether it
    /// goes on out of sight.
    pub behind: BTreeSet<ThingId>,
    pub watches: BTreeMap<ThingId, bool>,
    /// The pages that came into a tab by themselves, for an agent to work in. When the work is over they leave it again. What
    /// the person did something with is none of these. The one that its agent opened last is the last.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub lent: Vec<ThingId>,
    /// The pages and terminals in tabs that were put away already when the person opened them, and since when.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub away: BTreeMap<ThingId, Ms>,
    /// The sessions that are put away, whose tab and row wait for a still moment to go.
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub goes: BTreeSet<ThingId>,
    /// Where the person read in a talk when they left it, if that was further up: what stood on top, and its place.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) read: BTreeMap<ThingId, (ItemId, u64)>,
    /// The sessions that were in this window and are deleted, the last one at the end. Nobody looks for them at a computer that
    /// is off. See `Desk::may_be_at`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub lost: Vec<ThingId>,
    /// How wide Nova's glass, the same way.
    pub nova_wide: Option<u16>,
    /// How wide what Nova does by itself, beside its talk. Nothing is as it comes, and 0 is shut.
    pub panel: Option<u16>,
    /// Of the two that stand there the person chose what Nova made, last.
    #[serde(default)]
    pub library: bool,
    #[serde(default)]
    pub made_by: crate::table::MadeBy,
    #[serde(default)]
    pub made_in: crate::table::MadeIn,
    #[serde(default)]
    pub memory_as: crate::table::MemoryAs,
    /// The last number that a tab, a pane or a split got.
    last: u64,
    /// How far back Ctrl+Tab has gone while Ctrl is held.
    #[serde(skip)]
    walk: Option<usize>,
}

pub struct Stood {
    now: Option<TabId>,
    used: Vec<TabId>,
}

fn is_allow(view: View) -> bool {
    matches!(view, View::Allow(_))
}

impl Places {
    pub fn tab(&self, id: TabId) -> Option<&Tab> {
        self.tabs.iter().find(|t| t.id == id)
    }

    pub fn tab_mut(&mut self, id: TabId) -> Option<&mut Tab> {
        self.tabs.iter_mut().find(|t| t.id == id)
    }

    pub fn here(&self) -> Option<&Tab> {
        self.tab(self.now?)
    }

    pub fn here_mut(&mut self) -> Option<&mut Tab> {
        self.tab_mut(self.now?)
    }

    fn every(&mut self) -> impl Iterator<Item = &mut Tab> {
        self.tabs.iter_mut().chain(self.closed.iter_mut().map(|(_, t)| t))
    }

    /// The open tab where a pane shows this.
    pub fn tab_of(&self, view: View) -> Option<&Tab> {
        self.tabs.iter().find(|t| t.tree.any(&|v| v == view))
    }

    /// Whether this is open or can be opened again.
    pub fn holds(&self, view: View) -> bool {
        self.tab_of(view).is_some() || self.closed.iter().any(|(_, t)| t.tree.any(&|v| v == view))
    }

    /// Everything the person can see.
    pub fn in_front(&self) -> Vec<View> {
        self.here().map_or(vec![View::Control], |t| t.panes().iter().map(|p| p.view).collect())
    }

    fn id(&mut self) -> u64 {
        self.last += 1;
        self.last
    }

    pub fn go(&mut self, id: TabId) {
        self.now = Some(id).filter(|id| *id != CENTRE);
        if self.walk.is_none() {
            self.used.retain(|u| *u != id);
            self.used.insert(0, id);
        }
    }

    /// Where the person is, and where they were before.
    pub fn stands(&self) -> Stood {
        Stood { now: self.now, used: self.used.clone() }
    }

    /// The person stays there. What was opened in the meantime is the last one they were in.
    pub fn stay(&mut self, was: Stood) {
        if was.now.is_some_and(|it| self.tab(it).is_none()) {
            return;
        }
        let new: Vec<_> = self.used.iter().copied().filter(|id| !was.used.contains(id)).collect();
        self.now = was.now;
        self.used = was.used;
        self.used.extend(new);
    }

    pub fn control(&mut self) {
        self.walk = None;
        self.go(CENTRE);
    }

    /// Back to where the person was before it.
    pub fn leave_control(&mut self) {
        self.used.retain(|id| *id != CENTRE);
        self.now = self.used.first().copied();
    }

    /// Goes to the pane that shows this. False when no open tab has it.
    pub fn find(&mut self, view: View) -> bool {
        let Some(id) = self.tab_of(view).map(|t| t.id) else { return false };
        self.walk = None;
        self.go(id);
        if let Some(tab) = self.here_mut()
            && let Some(pane) = tab.pane_of(view)
        {
            tab.show(view);
            tab.to(pane);
        }
        true
    }

    /// Opens this in a tab of its own. With `used_up` it takes the place of the empty one the person is in.
    pub fn open(&mut self, view: View, strip: Strip, project: Option<WorkspaceId>, used_up: bool) {
        self.walk = None;
        let (id, at) = (self.id(), self.id());
        let here = self.now.filter(|_| used_up).and_then(|now| self.tabs.iter().position(|t| t.id == now));
        if let Some(at) = here {
            self.remove(at);
        }
        let tab = Tab {
            id,
            strip,
            tree: Tree::Pane { id: at, view, tabs: vec![], hidden: false, of: None },
            at,
            full: None,
            talk: None,
            project,
            group: None,
            closed: None,
            tidied: false,
            by_itself: false,
            from: None,
        };
        self.tabs.insert(here.unwrap_or(self.tabs.len()), tab);
        self.go(id);
    }

    /// The empty tab in front is a new one again, in its place.
    pub fn afresh(&mut self, view: View, project: Option<WorkspaceId>) {
        self.walk = None;
        let at = self.id();
        if let Some(tab) = self.here_mut() {
            tab.tree = Tree::Pane { id: at, view, tabs: vec![], hidden: false, of: None };
            (tab.at, tab.full, tab.project) = (at, None, project);
        }
    }

    /// The tab in front was made while they stood in this group.
    pub fn stood_in(&mut self, group: Option<String>) {
        if let Some(tab) = self.now.and_then(|now| self.tab_mut(now)) {
            tab.group = group;
        }
    }

    /// One more tool in a pane of them. Without `show` it waits behind the one in front.
    pub fn tool(&mut self, tab: TabId, pane: PaneId, new: View, show: bool) {
        if let Some(Tree::Pane { view, tabs, .. }) = self.tab_mut(tab).and_then(|t| t.tree.part(pane)) {
            tabs.push(new);
            *view = if show { new } else { *view };
        }
        // What comes to a plan wants the room that a side has.
        if let Some(tab) = self.tab_mut(tab) {
            let talk = tab.talk_share();
            if let Some(Tree::Split { share, .. }) = tab.tree.over(pane).filter(|it| it.is_plan()) {
                *share = talk;
            }
        }
    }

    /// The first tool beside this pane, at its right. The keyboard stays where it is.
    pub fn first_tool(&mut self, tab: TabId, pane: PaneId, view: View) {
        let id = self.id();
        let of = self.tab(tab).and_then(|it| it.view_in(pane));
        self.graft(tab, pane, Side::Right, Tree::Pane { id, view, tabs: vec![view], hidden: false, of });
        let Some(tab) = self.tab_mut(tab) else { return };
        let talk = tab.talk_share();
        if let Some(Tree::Split { share, .. }) = tab.tree.over(id) {
            *share = talk;
        }
    }

    /// The side that this is alone in is as narrow as a plan has it.
    pub fn narrow(&mut self, view: View) {
        let Some(id) = self.tab_of(view).map(|it| it.id) else { return };
        let Some(tab) = self.tab_mut(id) else { return };
        let Some(pane) = tab.pane_of(view).filter(|it| tab.tools(*it) == [view]) else { return };
        if let Some(Tree::Split { share, down: false, .. }) = tab.tree.over(pane) {
            *share = PLAN;
        }
    }

    /// A new pane beside this one. The keyboard stays where it is.
    pub fn beside(&mut self, tab: TabId, pane: PaneId, side: Side, view: View) -> PaneId {
        let id = self.id();
        let part = self.tab(tab).map_or(pane, |it| it.beside(pane, side));
        self.graft(tab, part, side, Tree::Pane { id, view, tabs: vec![], hidden: false, of: None });
        id
    }

    fn graft(&mut self, tab: TabId, part: PaneId, side: Side, new: Tree) {
        let plan = matches!(new, Tree::Pane { view: View::Plan(_), .. });
        let id = self.id();
        let Some(old) = self.tab_mut(tab).and_then(|t| t.tree.part(part)) else { return };
        let parts = if matches!(side, Side::Left | Side::Up) { [new, old.clone()] } else { [old.clone(), new] };
        let down = matches!(side, Side::Up | Side::Down);
        *old = Tree::Split { id, down, share: 0.5, before_even: None, parts: Box::new(parts) };
        // One more column takes from all of them, not half of the one it came to. A plan takes only from its talk.
        if let Some(tab) = self.tab_mut(tab).filter(|t| !down && !plan && columns(&t.tree) > 2.0) {
            tab.tree.even(Some(id));
        }
    }

    /// An empty page stands in this pane, as large as it was, and what stood there is a tab of its own right behind.
    pub fn makes_room(&mut self, tab: TabId, pane: PaneId, new: View, strip: Strip) {
        let (id, own) = (self.id(), self.id());
        let Some(at) = self.tabs.iter().position(|it| it.id == tab) else { return };
        let project = self.tabs[at].project;
        let home = &mut self.tabs[at];
        let Some(Tree::Pane { view, tabs, .. }) = home.tree.part(pane) else { return };
        let (was, tabs) = (std::mem::replace(view, new), std::mem::take(tabs));
        let tree = Tree::Pane { id: own, view: was, tabs, hidden: false, of: None };
        let group = home.group.clone();
        let tab = Tab {
            id,
            strip,
            tree,
            at: own,
            full: None,
            talk: None,
            project,
            group,
            closed: None,
            tidied: false,
            by_itself: false,
            from: None,
        };
        self.tabs.insert(at + 1, tab);
    }

    /// Puts something somewhere else. `strip` is the side for a tab of its own.
    pub fn put(&mut self, held: Held, onto: Onto, strip: Strip) {
        let with = |id: PaneId| self.tabs.iter().find(|t| t.all().0.iter().any(|p| p.id == id));
        let (from, pane) = match held {
            Held::Tab(id) => (self.tab(id), None),
            Held::Pane(id) => (with(id), Some(id)),
            Held::Bundle(_) => return,
            Held::Thing(id) => {
                let tab = self.tab_of(View::Thing(id));
                (tab, tab.and_then(|t| t.pane_of(View::Thing(id))))
            }
        };
        let to = match onto {
            Onto::Strip(_) | Onto::Group(_) => None,
            Onto::Tab(id) => self.tab(id),
            Onto::Pane(id, _) => with(id),
        };
        let new = matches!(held, Held::Thing(_)) && from.is_none();
        // A tool that is dragged by its own tab leaves the others where they are.
        let others = matches!(held, Held::Thing(_)) && from.zip(pane).is_some_and(|(f, p)| f.tools(p).len() > 1);
        // A session goes with its side.
        let part = pane.zip(from).map(|(p, f)| if others { p } else { f.with_side(p) });
        let whole = from.is_some_and(|f| pane.is_none() || !others && part == Some(f.tree.id()));
        let (from, to) = (from.map(|t| t.id), to.map(|t| t.id));
        match onto {
            _ if from.is_none() && !new => return,
            Onto::Strip(before) if whole => return self.reorder(from.unwrap_or(0), before),
            Onto::Strip(_) => {}
            Onto::Group(_) => return,
            // On itself.
            _ if to.is_none() || from == to && (whole || matches!(onto, Onto::Tab(_))) => return,
            Onto::Pane(id, _) if pane == Some(id) && !others => return,
            // On its own side, which would go with it.
            Onto::Pane(id, _)
                if !others
                    && from
                        .zip(part)
                        .and_then(|(f, p)| self.tab(f)?.tree.find(p))
                        .is_some_and(|t| t.ids().contains(&id)) =>
            {
                return;
            }
            _ => {}
        }
        // Out of where it was.
        let (at, tree) = match (from.and_then(|id| self.tabs.iter().position(|t| t.id == id)), pane) {
            (Some(at), _) if whole => {
                let tab = self.remove(at);
                (tab.at, tab.tree)
            }
            (Some(at), Some(pane)) if !others => {
                let Some(tree) = self.tabs[at].tree.find(part.unwrap_or(pane)).cloned() else { return };
                let its = tree.ids();
                self.tabs[at].cut(&|id, _| its.contains(&id));
                (pane, tree)
            }
            (at, _) => {
                let Held::Thing(thing) = held else { return };
                let (id, view) = (self.id(), View::Thing(thing));
                if let Some(at) = at {
                    self.tabs[at].cut(&|_, v| v == view);
                }
                (id, Tree::Pane { id, view, tabs: if others { vec![view] } else { vec![] }, hidden: false, of: None })
            }
        };
        // Alone in a tab it is no tool of anything.
        let tree = match tree {
            Tree::Pane { id, view, tabs, .. } if to.is_none() && tabs.len() == 1 => {
                Tree::Pane { id, view, tabs: vec![], hidden: false, of: None }
            }
            Tree::Pane { id, view, tabs, hidden, .. } if !tabs.is_empty() => {
                let beside = if let Onto::Pane(pane, _) = onto {
                    to.and_then(|to| self.tab(to))
                        .and_then(|it| it.view_in(it.owner(pane).unwrap_or(pane)))
                        .filter(|it| matches!(it, View::Thing(_)))
                } else {
                    None
                };
                Tree::Pane { id, view, tabs, hidden, of: beside }
            }
            tree => tree,
        };
        // Into where it goes.
        let id = match (onto, to) {
            (Onto::Pane(pane, side), Some(tab)) => {
                let tools = matches!(&tree, Tree::Pane { tabs, .. } if !tabs.is_empty());
                let part = self.tab(tab).filter(|_| !tools).map_or(pane, |it| it.beside(pane, side));
                self.graft(tab, part, side, tree);
                tab
            }
            (_, Some(tab)) => {
                let root = self.tab(tab).map_or(0, |t| t.tree.id());
                self.graft(tab, root, Side::Right, tree);
                tab
            }
            _ => {
                let id = self.id();
                self.tabs.push(Tab {
                    id,
                    strip,
                    tree,
                    at,
                    full: None,
                    talk: None,
                    project: None,
                    group: None,
                    closed: None,
                    tidied: false,
                    by_itself: false,
                    from: None,
                });
                self.used.push(id);
                self.reorder(id, if let Onto::Strip(before) = onto { before } else { None });
                id
            }
        };
        self.walk = None;
        self.go(id);
        if let Some(tab) = self.here_mut() {
            (tab.at, tab.full) = (at, None);
        }
    }

    pub fn share(&mut self, divider: PaneId, new: f32) {
        if new.is_finite()
            && let Some(Tree::Split { share, before_even, .. }) = self.here_mut().and_then(|t| t.tree.part(divider))
        {
            *before_even = None;
            *share = new.clamp(LEAST, 1.0 - LEAST);
            self.keep_talk(divider);
        }
    }

    /// The next side of this tab is as wide as the person made this one.
    fn keep_talk(&mut self, divider: PaneId) {
        if let Some(tab) = self.here_mut()
            && let Some(Tree::Split { share, down: false, parts, .. }) = tab.tree.find(divider)
            && let [Tree::Pane { tabs: talk, .. }, Tree::Pane { tabs: tools, .. }] = &**parts
            && talk.is_empty()
            && !tools.is_empty()
        {
            tab.talk = Some(*share);
        }
    }

    /// As it was before anybody pulled it.
    pub fn share_again(&mut self, divider: PaneId) {
        if let Some(Tree::Split { share, down, parts, before_even, .. }) =
            self.here_mut().and_then(|t| t.tree.part(divider))
        {
            *before_even = None;
            let tools = |part: &Tree| matches!(part, Tree::Pane { tabs, .. } if !tabs.is_empty());
            *share = if !*down && !tools(&parts[0]) && tools(&parts[1]) { TALK } else { 0.5 };
            self.keep_talk(divider);
        }
    }

    pub fn step_pane(&mut self, side: Side) {
        if let Some(tab) = self.here_mut()
            && let Some(next) = tab.next(side)
        {
            tab.to(next);
        }
    }

    /// Closes panes of the tab in front that are not all it has.
    pub fn close_panes(&mut self, panes: &[PaneId]) {
        if let Some(tab) = self.here_mut() {
            tab.cut(&|id, _| panes.contains(&id));
        }
    }

    /// Takes one thing out of a tab that has more.
    pub fn shut(&mut self, tab: TabId, view: View) {
        if let Some(tab) = self.tab_mut(tab) {
            tab.cut(&|_, v| v == view);
        }
    }

    /// `again`: it can be opened again as it is, and was closed now.
    pub fn close(&mut self, id: TabId, again: Option<Ms>) {
        self.walk = None;
        let Some(at) = self.tabs.iter().position(|t| t.id == id) else { return };
        let tab = self.remove(at);
        if again.is_some() {
            self.closes(at, Tab { closed: again, ..tab });
        }
    }

    /// The tab in front stands where this one stood, which can be opened again.
    pub fn replaces(&mut self, old: TabId, now: Ms) {
        let next = self.tabs.iter().position(|it| it.id == old).and_then(|at| self.tabs.get(at + 1)).map(|it| it.id);
        let new = self.now;
        self.close(old, Some(now));
        if let Some(new) = new {
            self.reorder(new, next);
        }
    }

    /// Whether the person is on their way through the tabs with Ctrl held.
    pub fn walks(&self) -> bool {
        self.walk.is_some()
    }

    fn closes(&mut self, at: usize, mut tab: Tab) {
        // With its sign-in it is over.
        if tab.tree.any(&is_allow) && !tab.cut(&|_, view| is_allow(view)) {
            return;
        }
        let went = tab.by_itself;
        self.closed.push((at, tab));
        // None of the one kind pushes out one of the other.
        let swept = &self.swept;
        let same = |it: &(usize, Tab)| it.1.by_itself == went && !swept.contains(&it.1.id);
        if self.closed.iter().filter(|it| same(it)).count() > if went { WENT } else { CLOSED }
            && let Some(first) = self.closed.iter().position(same)
        {
            self.closed.remove(first);
        }
    }

    /// A tool that goes out of the side of `of` is kept among them, as a tab of its own that says beside whom it stood.
    pub fn closed_tool(&mut self, view: View, of: View, now: Ms, by_itself: bool) {
        self.closed_one(view, vec![view], Some(of), now, by_itself);
    }

    /// What went out of a tab that stays is kept among them as a tab of its own.
    pub fn closed_alone(&mut self, view: View, now: Ms) {
        self.closed_one(view, vec![], None, now, false);
    }

    fn closed_one(&mut self, view: View, tabs: Vec<View>, of: Option<View>, now: Ms, by_itself: bool) {
        let (id, at) = (self.id(), self.id());
        let tree = Tree::Pane { id: at, view, tabs, hidden: false, of };
        let strip = Strip::Agent;
        let closed = Some(now);
        self.closes(
            0,
            Tab {
                id,
                strip,
                tree,
                at,
                full: None,
                talk: None,
                project: None,
                group: None,
                closed,
                tidied: false,
                by_itself,
                from: None,
            },
        );
    }

    fn remove(&mut self, at: usize) -> Tab {
        let tab = self.tabs.remove(at);
        self.used.retain(|u| *u != tab.id);
        if self.now == Some(tab.id) {
            self.now = self.used.first().copied().filter(|id| *id != CENTRE);
        }
        tab
    }

    /// The Inbox opened this one, or led to it: whoever closes it is back there.
    pub(crate) fn of_control(&mut self, id: TabId) {
        self.tab_mut(id).into_iter().for_each(|it| it.from = Some(CENTRE));
    }

    /// Without this one the person is in the Inbox again, where they came from.
    pub(crate) fn leads_to_control(&self, id: TabId) -> bool {
        self.now == Some(id)
            && self.opened_by(id) == Some(CENTRE)
            && self.used.iter().find(|it| **it != id).is_none_or(|it| *it == CENTRE)
    }

    /// The open tabs, the one used last first.
    pub(crate) fn last_used(&self) -> impl Iterator<Item = &Tab> {
        self.used.iter().filter_map(|id| self.tab(*id))
    }

    /// All of this tab stands where that pane of the other one was, as large as it.
    pub(crate) fn instead(&mut self, to: TabId, pane: PaneId, from: TabId) {
        self.walk = None;
        let Some(at) = self.tabs.iter().position(|it| it.id == from && it.id != to) else { return };
        if self.tab(to).is_none_or(|it| it.tree.find(pane).is_none()) {
            return;
        }
        let Tab { tree, at: front, .. } = self.remove(at);
        self.go(to);
        if let Some(tab) = self.here_mut() {
            if let Some(part) = tab.tree.part(pane) {
                *part = tree;
            }
            (tab.at, tab.full) = (front, None);
        }
    }

    /// Out of this window, and not among what was closed: it is open in another one.
    pub fn lift(&mut self, id: TabId) -> Option<Tab> {
        self.walk = None;
        let at = self.tabs.iter().position(|it| it.id == id)?;
        Some(self.remove(at))
    }

    /// One that was lifted out of another window comes to the front, under numbers of this one.
    pub fn land(&mut self, mut tab: Tab) {
        if !self.is_left(&mut tab) {
            return;
        }
        let new: BTreeMap<PaneId, PaneId> = tab.tree.ids().into_iter().map(|id| (id, self.id())).collect();
        tab.tree.numbered(&new);
        (tab.at, tab.full) = (new[&tab.at], tab.full.map(|id| new[&id]));
        (tab.id, tab.closed, tab.tidied, tab.by_itself) = (self.id(), None, false, false);
        let id = tab.id;
        self.tabs.push(tab);
        self.go(id);
    }

    /// Without what is open in another tab by now, and the tools of a session that is. False when nothing is left.
    fn is_left(&self, tab: &mut Tab) -> bool {
        let gone: Vec<_> = tab
            .tooled_panes()
            .into_iter()
            .filter(|id| tab.said(*id).is_some_and(|of| self.tab_of(of).is_some()))
            .collect();
        tab.cut(&|id, view| gone.contains(&id) || self.tab_of(view).is_some())
    }

    /// Opens the last closed tab again, where it was, without what is in another one by now: first those that the person
    /// closed, then those that went by themselves. When it was a tool, that is for the desk to do: whose it is, and the tool.
    pub fn reopen(&mut self) -> Option<(ThingId, View)> {
        while let Some(last) = self.closed.iter().rfind(|it| !it.1.by_itself).or(self.closed.last()).map(|it| it.1.id) {
            if let Some(back) = self.reopen_this(last) {
                return back;
            }
        }
        None
    }

    /// The same for this one. Nothing: all that was in it is open by now.
    pub(crate) fn reopen_this(&mut self, id: TabId) -> Option<Option<(ThingId, View)>> {
        self.walk = None;
        let (at, mut tab) = self.takes(self.closed.iter().rposition(|it| it.1.id == id)?);
        if !self.is_left(&mut tab) {
            return None;
        }
        if let Some((of, view)) = tab.was_beside() {
            return Some(of.thing().map(|of| (of, view)));
        }
        (tab.closed, tab.tidied, tab.by_itself) = (None, false, false);
        self.tabs.insert(at.min(self.tabs.len()), tab);
        self.go(id);
        Some(None)
    }

    /// Out of those that were closed, with the place where it stood.
    fn takes(&mut self, which: usize) -> (usize, Tab) {
        let (mut at, tab) = self.closed.remove(which);
        // Those that went after it counted their places without it, whichever of them comes back first.
        for (its, _) in &mut self.closed[which..] {
            if *its < at { at -= 1 } else { *its += 1 }
        }
        (at, tab)
    }

    pub(crate) fn all_closed(&self) -> impl DoubleEndedIterator<Item = &Tab> {
        self.closed.iter().map(|it| &it.1)
    }

    pub(crate) fn closed_mut(&mut self) -> impl Iterator<Item = &mut Tab> {
        self.closed.iter_mut().map(|it| &mut it.1)
    }

    /// The tab that went by itself with this one stands where it stood. Nobody goes there.
    pub fn puts_back(&mut self, view: View) {
        let Some(last) = self.closed.iter().rposition(|(_, it)| it.tidied && it.pane_of(view).is_some()) else {
            return;
        };
        self.stands_again(last);
    }

    /// What went out of the side of this session by itself and is open nowhere.
    pub(crate) fn left_by_itself(&self, of: View) -> Vec<View> {
        let its = |it: &Tab| it.was_beside().filter(|it| it.0 == of).map(|it| it.1);
        let all = self.all_closed().filter(|it| it.by_itself).filter_map(its);
        all.filter(|it| self.tab_of(*it).is_none()).collect()
    }

    /// Whether this went out of the side of its session by itself and is open nowhere. It is among the closed ones no more.
    pub(crate) fn comes_back(&mut self, view: View) -> bool {
        let went = |it: &(usize, Tab)| it.1.by_itself && it.1.was_beside().is_some_and(|it| it.1 == view);
        let Some(at) = self.closed.iter().rposition(went).filter(|_| self.tab_of(view).is_none()) else { return false };
        self.takes(at);
        true
    }

    pub(crate) fn many_swept(&self) -> usize {
        self.swept.iter().filter(|id| self.closed.iter().any(|it| it.1.id == **id)).count()
    }

    /// Those of the last sweep stand where they stood, and nobody goes there. What is in them.
    pub(crate) fn unsweep(&mut self) -> Vec<View> {
        let mut back = vec![];
        for id in std::mem::take(&mut self.swept).into_iter().rev() {
            if let Some(at) = self.closed.iter().position(|it| it.1.id == id) {
                self.stands_again(at);
                back.extend(self.tab(id).map(Tab::views).unwrap_or_default());
            }
        }
        back
    }

    fn stands_again(&mut self, which: usize) {
        let (at, mut tab) = self.takes(which);
        if self.is_left(&mut tab) {
            (tab.closed, tab.tidied, tab.by_itself) = (None, false, false);
            self.used.push(tab.id);
            self.tabs.insert(at.min(self.tabs.len()), tab);
        }
    }

    /// The last closed one first.
    #[cfg(test)]
    pub fn closed(&self) -> impl Iterator<Item = &Tab> {
        self.closed.iter().rev().map(|it| &it.1)
    }

    /// Opens the tab again that was closed with this session as its parent, at the end, with all that stood in it and is
    /// open nowhere else. False when there was none.
    pub fn restore(&mut self, parent: View) -> bool {
        let Some(at) = self.closed.iter().rposition(|(_, t)| t.parent() == parent && !t.tooled(t.at)) else {
            return false;
        };
        let (_, mut tab) = self.closed.remove(at);
        if self.tab_of(parent).is_some() || !self.is_left(&mut tab) {
            return false;
        }
        (tab.closed, tab.tidied, tab.by_itself) = (None, false, false);
        let id = tab.id;
        self.tabs.push(tab);
        self.go(id);
        true
    }

    /// One step through the tabs as they were last used. The order changes when Ctrl is let go.
    pub fn step(&mut self, back: bool) {
        let tabs: Vec<_> = self.used.iter().copied().filter(|id| *id != CENTRE).collect();
        let all = tabs.len();
        if all == 0 {
            return;
        }
        let at = match self.walk {
            Some(at) => at + if back { all - 1 } else { 1 },
            None if back => all - 1,
            // From the command centre to the last one, from there to the one before.
            None => usize::from(self.now.is_some()),
        } % all;
        self.walk = Some(at);
        self.go(tabs[at]);
    }

    pub fn step_ends(&mut self) {
        if self.walk.take().is_some()
            && let Some(now) = self.now
        {
            self.go(now);
        }
    }

    fn reorder(&mut self, id: TabId, before: Option<TabId>) {
        let Some(at) = self.tabs.iter().position(|t| t.id == id && before != Some(id)) else { return };
        let tab = self.tabs.remove(at);
        let to = before.and_then(|b| self.tabs.iter().position(|t| t.id == b)).unwrap_or(self.tabs.len());
        self.tabs.insert(to, tab);
    }

    /// The tab with this page stands right of the one whose page opened it, behind all that came from there before.
    pub fn stands_beside(&mut self, new: View, opener: View) {
        let id_of = |it: &Self, view| it.tab_of(view).filter(|t| t.strip == Strip::Browser).map(|t| t.id);
        let Some((new, opener)) = id_of(self, new).zip(id_of(self, opener)).filter(|(new, opener)| new != opener)
        else {
            return;
        };
        let mut family = vec![opener];
        let after = self.tabs.iter().skip_while(|t| t.id != opener).skip(1);
        let before = after.filter(|t| t.id != new).find(|t| {
            let is_one = t.from.is_some_and(|it| family.contains(&it));
            family.extend(is_one.then_some(t.id));
            !is_one
        });
        let before = before.map(|t| t.id);
        self.reorder(new, before);
        self.tab_mut(new).into_iter().for_each(|t| t.from = Some(opener));
    }

    /// The tab with this one stands right of the other's, and in its group.
    pub fn comes_after(&mut self, new: View, other: View) {
        let id_of = |it: &Self, view| it.tab_of(view).map(|t| (t.id, t.group.clone()));
        let (Some((new, _)), Some((other, group))) = (id_of(self, new), id_of(self, other)) else { return };
        if new == other {
            return;
        }
        let next = self.tabs.iter().skip_while(|t| t.id != other).skip(1).find(|t| t.id != new).map(|t| t.id);
        self.reorder(new, next);
        self.tab_mut(new).into_iter().for_each(|t| t.group.clone_from(&group));
    }

    pub fn opened_by(&self, tab: TabId) -> Option<TabId> {
        self.tabs.iter().find(|t| t.id == tab)?.from
    }

    /// The empty page is that thing now, and a tab that was only this page is on the side of such things. It stands between
    /// the two sides, so it stays where it is.
    pub fn begun(&mut self, thing: ThingId, strip: Option<Strip>) {
        let new = View::New(thing);
        if let Some(strip) = strip {
            self.every().filter(|tab| tab.is_only(new)).for_each(|tab| tab.strip = strip);
        }
        self.becomes(new, View::Thing(thing));
    }

    /// Where this one stands is that one now.
    pub fn becomes(&mut self, was: View, is: View) {
        for tab in self.every().filter(|t| t.tree.any(&|v| v == was)) {
            tab.tree.owned(was, is);
            if let Some(Tree::Pane { view, tabs, .. }) = tab.pane_of(was).and_then(|p| tab.tree.part(p)) {
                tabs.iter_mut().chain([view]).filter(|v| **v == was).for_each(|v| *v = is);
            }
        }
    }

    /// Takes out every pane about these. A tab with nothing left closes. With `closed` they cannot come back either.
    pub fn take_out(&mut self, things: &[ThingId], closed: bool) {
        self.takes_out(&|v| v.thing().is_some_and(|t| things.contains(&t)), closed);
    }

    /// There is nothing more to see there, and it is not among what was closed either.
    pub fn forget(&mut self, view: View) {
        self.takes_out(&|v| v == view, true);
    }

    fn takes_out(&mut self, goes: &dyn Fn(View) -> bool, closed: bool) {
        let stays = |t: &mut Tab| !t.tree.any(goes) || t.cut(&|_, v| goes(v));
        if closed {
            self.closed.retain_mut(|(_, t)| stays(t));
        }
        while let Some(at) = self.tabs.iter_mut().position(|t| !stays(t)) {
            self.remove(at);
        }
    }

    /// As it is written down.
    pub fn kept(&self) -> Cow<'_, Self> {
        // One that has no word for the disk would take all others with it.
        let goes = |view| {
            matches!(view, View::Trace(_) | View::Helpers(_) | View::Inbox(_) | View::Connections) || is_allow(view)
        };
        let any = self.tabs.iter().chain(self.closed.iter().map(|it| &it.1)).any(|tab| tab.tree.any(&goes));
        if !any {
            return Cow::Borrowed(self);
        }
        let mut kept = self.clone();
        // One that is nothing else goes whole, and what was in front before it is in front.
        kept.takes_out(&goes, true);
        Cow::Owned(kept)
    }

    /// What a file from another version says, unless nothing here could work with it.
    pub fn check(self) -> Option<Self> {
        let known = |id: &TabId| self.tab(*id).is_some();
        let used = self.used.iter().filter(|id| **id != CENTRE).all(known)
            && self.tabs.iter().all(|t| self.used.contains(&t.id));
        let mut ids = vec![];
        for tab in self.tabs.iter().chain(self.closed.iter().map(|(_, t)| t)) {
            let mut open = tab.clone();
            open.tree.hide(&|_| true, false);
            let (panes, dividers) = open.all();
            // The one in front is one of its tools.
            let fronts = panes.iter().all(|p| tab.tools(p.id).is_empty() || tab.tools(p.id).contains(&p.view));
            if !fronts
                || !tab.all_panes().iter().any(|p| p.id == tab.at)
                || !dividers.iter().all(|d| (0.0..=1.0).contains(&d.share))
            {
                return None;
            }
            ids.extend(tab.tree.ids().into_iter().chain([tab.id]));
        }
        let count = ids.len();
        ids.sort_unstable();
        ids.dedup();
        let numbers = ids.len() == count && ids.last().is_none_or(|id| *id <= self.last);
        (used && self.now.is_none_or(|id| known(&id)) && numbers).then_some(self)
    }
}
