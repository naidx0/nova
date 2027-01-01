//! Groups of tabs in the browser, as people keep a trip or a search together: a name and a colour, folded to that name with a
//! press, moved as one. The page itself says in which group it is, so a group is there on every computer, and one that is
//! closed is only one of whose pages none is open: nothing has to be saved.
//!
//! The groups at the left are for sessions. No page stands there, and no session here.

use std::collections::HashMap;

use nova_model::{Act, Thing, ThingId};

use crate::{
    Desk, Onto, Strip, TabId,
    places::{Tab, View},
};

/// So many colours there are, the first one for a new group.
pub const COLOURS: u8 = 8;
/// What a new one is called until it gets its name.
pub const NEW: &str = "New group";

/// One group, as its pages carry it: `3:Lisbon`. Two that differ in one of both are two groups.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Bundle {
    pub name: String,
    pub colour: u8,
}

impl Bundle {
    fn read(carried: &str) -> Self {
        let parts = carried.split_once(':').and_then(|(colour, name)| Some((colour.parse().ok()?, name)));
        match parts.filter(|(colour, _)| *colour < COLOURS) {
            Some((colour, name)) => Self { name: name.into(), colour },
            None => Self { name: carried.into(), colour: 0 },
        }
    }

    fn carried(&self) -> String {
        format!("{}:{}", self.colour, self.name)
    }
}

impl Desk {
    /// The group of this page.
    pub fn bundle_of(&self, page: ThingId) -> Option<Bundle> {
        let it = self.thing(page).filter(|it| it.kind.is_site())?;
        it.group.as_deref().map(Bundle::read)
    }

    /// The group of a tab: that of the first page in it.
    pub fn bundle_in(&self, tab: TabId) -> Option<Bundle> {
        self.bundle_of(self.page_in(self.places.tab(tab)?)?)
    }

    fn page_in(&self, tab: &Tab) -> Option<ThingId> {
        let page = |view: View| view.thing().filter(|_| self.strip(view) == Strip::Browser);
        tab.views().into_iter().filter(|_| tab.strip == Strip::Browser).find_map(page)
    }

    /// The open tabs of a group, in their order.
    pub fn bundled(&self, it: &Bundle) -> Vec<TabId> {
        self.places.tabs.iter().filter(|tab| self.bundle_in(tab.id).as_ref() == Some(it)).map(|tab| tab.id).collect()
    }

    /// The groups that stand in the strip, each once.
    pub fn bundles(&self) -> Vec<Bundle> {
        let mut all: Vec<Bundle> = vec![];
        for it in self.places.tabs.iter().filter_map(|tab| self.bundle_in(tab.id)) {
            if !all.contains(&it) {
                all.push(it);
            }
        }
        all
    }

    /// The groups that are closed, by their names, with their pages in the order in which they stood.
    pub fn kept_bundles(&self) -> Vec<(Bundle, Vec<&Thing>)> {
        let open = self.bundles();
        let mut all: HashMap<Bundle, Vec<&Thing>> = HashMap::new();
        for page in self.things().filter(|it| !it.settled) {
            if let Some(it) = self.bundle_of(page.id).filter(|it| !open.contains(it)) {
                all.entry(it).or_default().push(page);
            }
        }
        let mut all: Vec<_> = all.into_iter().collect();
        for (it, pages) in &mut all {
            let stood = self.taste.bundled.get(&it.carried());
            let at = |id: ThingId| stood.and_then(|all| all.iter().position(|one| *one == id)).unwrap_or(usize::MAX);
            pages.sort_by_key(|page| (at(page.id), page.made, page.id));
        }
        all.sort_by_cached_key(|(it, _)| (it.name.to_lowercase(), it.clone()));
        all
    }

    pub(crate) fn carries(&mut self, page: ThingId, it: Option<&Bundle>) {
        if self.bundle_of(page).as_ref() != it {
            self.act(page.0, Act::Group { id: page, group: it.map(Bundle::carried) });
            self.stale = true;
        }
    }

    /// Puts the page of a tab into a group, behind the others there, or out of its own.
    pub fn bundle(&mut self, tab: TabId, it: Option<&Bundle>) {
        let Some(page) = self.places.tab(tab).and_then(|tab| self.page_in(tab)) else { return };
        let last = it.or(self.bundle_in(tab).as_ref()).and_then(|it| self.bundled(it).last().copied());
        if let Some(last) = last.filter(|last| *last != tab) {
            let behind = self.places.tabs.iter().skip_while(|it| it.id != last).nth(1).map(|it| it.id);
            if behind != Some(tab) {
                self.places.put(crate::Hold::Tab(tab), Onto::Strip(behind), Strip::Browser);
            }
        }
        self.carries(page, it);
    }

    /// A new group with this tab in it. No other has its name, and its colour is one that no open one has.
    pub fn new_bundle(&mut self, tab: TabId) -> Option<Bundle> {
        self.places.tab(tab).and_then(|tab| self.page_in(tab))?;
        let all: Vec<Bundle> =
            self.bundles().into_iter().chain(self.kept_bundles().into_iter().map(|it| it.0)).collect();
        let names = std::iter::once(NEW.to_owned()).chain((2..).map(|n| format!("{NEW} {n}")));
        let name = names.into_iter().find(|name| all.iter().all(|it| it.name != *name))?;
        let open = self.bundles();
        let colour = (0..COLOURS).find(|colour| open.iter().all(|it| it.colour != *colour)).unwrap_or(0);
        let it = Bundle { name, colour };
        self.bundle(tab, Some(&it));
        Some(it)
    }

    fn all_bundled(&self, it: &Bundle) -> Vec<ThingId> {
        self.things().map(|page| page.id).filter(|page| self.bundle_of(*page).as_ref() == Some(it)).collect()
    }

    /// Another name or colour. One that is there already takes it in.
    pub fn rename_bundle(&mut self, was: &Bundle, to: Bundle) {
        let to = Bundle { name: to.name.trim().into(), ..to };
        if to.name.is_empty() || *was == to {
            return;
        }
        if self.places.folded.remove(&was.carried()) {
            self.places.folded.insert(to.carried());
        }
        if let Some(stood) = self.taste.bundled.remove(&was.carried()) {
            self.taste.bundled.insert(to.carried(), stood);
        }
        self.all_bundled(was).into_iter().for_each(|page| self.carries(page, Some(&to)));
    }

    /// The group goes, and its pages stay where they are. Of one that is closed nothing is left.
    pub fn drop_bundle(&mut self, it: &Bundle) {
        self.places.folded.remove(&it.carried());
        self.taste.bundled.remove(&it.carried());
        self.all_bundled(it).into_iter().for_each(|page| self.carries(page, None));
    }

    /// One that was closed is there again as it was, with these pages in their order.
    pub fn keep_bundle(&mut self, it: &Bundle, pages: &[ThingId]) {
        self.taste.bundled.insert(it.carried(), pages.to_vec());
        pages.iter().for_each(|page| self.carries(*page, Some(it)));
    }

    pub fn is_folded(&self, it: &Bundle) -> bool {
        self.places.folded.contains(&it.carried())
    }

    pub fn fold_bundle(&mut self, it: &Bundle) {
        if !self.places.folded.remove(&it.carried()) {
            self.places.folded.insert(it.carried());
        }
        self.stale = true;
    }

    /// Whether a tab waits behind the name of its group. The one in front never does.
    pub fn is_away(&self, tab: TabId) -> bool {
        self.places.now != Some(tab) && self.bundle_in(tab).is_some_and(|it| self.is_folded(&it))
    }

    /// The tab in front has the page that opened this one.
    pub fn is_opened_here(&self, tab: TabId) -> bool {
        self.places.now.is_some_and(|here| self.places.opened_by(tab) == Some(here))
    }

    /// Closes all its tabs, and keeps it.
    pub fn close_bundle(&mut self, it: &Bundle) {
        let tabs = self.bundled(it);
        let pages: Vec<_> = tabs.iter().filter_map(|tab| self.page_in(self.places.tab(*tab)?)).collect();
        self.taste.bundled.insert(it.carried(), pages);
        self.places.folded.remove(&it.carried());
        // The one in front goes last, so that nothing of the group comes there on the way.
        let now = self.places.now;
        let (front, others): (Vec<_>, Vec<_>) = tabs.into_iter().partition(|tab| now == Some(*tab));
        others.into_iter().chain(front).for_each(|tab| self.puts_away(tab));
    }

    /// Opens all that is in one that was closed, and goes to its first page.
    pub fn open_bundle(&mut self, it: &Bundle) {
        let all = self.kept_bundles().into_iter().find(|(one, _)| one == it).map(|it| it.1);
        let pages: Vec<ThingId> = all.into_iter().flatten().map(|page| page.id).collect();
        pages.iter().for_each(|page| self.go(View::Thing(*page)));
        // One comes back to the place that it had, and that can be between others.
        for (at, page) in pages.iter().enumerate().skip(1) {
            let of = |desk: &Self, page: ThingId| desk.places.tab_of(View::Thing(page)).map(|tab| tab.id);
            if let Some((before, tab)) = of(self, pages[at - 1]).zip(of(self, *page)) {
                let behind = self.places.tabs.iter().skip_while(|it| it.id != before).nth(1).map(|it| it.id);
                if behind != Some(tab) {
                    self.places.put(crate::Hold::Tab(tab), Onto::Strip(behind), Strip::Browser);
                }
            }
        }
        if let Some(first) = pages.first() {
            self.go(View::Thing(*first));
        }
    }

    /// One page of a group is closed by itself: it is not in the group any more, as long as another one is there.
    pub(crate) fn leaves_bundle(&mut self, tab: TabId) {
        let Some(_) = self.bundle_in(tab).filter(|it| self.bundled(it).len() > 1) else { return };
        if let Some(page) = self.places.tab(tab).and_then(|tab| self.page_in(tab)) {
            self.carries(page, None);
        }
    }

    /// A tab is let go in the strip at the edge of the group of `of`, and is in it.
    pub fn put_in_bundle(&mut self, tab: TabId, of: TabId, before: Option<TabId>) {
        let it = self.bundle_in(of);
        self.put_down(crate::Hold::Tab(tab), Onto::Strip(before));
        if let Some(page) = self.places.tab(tab).and_then(|tab| self.page_in(tab)) {
            self.carries(page, it.as_ref());
        }
    }

    /// A tab was let go in the strip: between two of a group it is in it, and else in none. One that is alone in its group
    /// takes that along.
    pub(crate) fn landed(&mut self, tab: TabId) {
        let Some(at) = self.places.tabs.iter().position(|it| it.id == tab) else { return };
        let of = |at: usize| self.places.tabs.get(at).and_then(|it| self.bundle_in(it.id));
        let (left, right) = (at.checked_sub(1).and_then(of), of(at + 1));
        let alone = |it: &Bundle| self.bundled(it).len() == 1;
        let into = if left.is_some() && left == right { left } else { of(at).filter(alone) };
        if let Some(page) = self.page_in(&self.places.tabs[at]) {
            self.carries(page, into.as_ref());
        }
    }

    /// The group of this tab goes before that one, and never into another group.
    pub(crate) fn move_bundle(&mut self, tab: TabId, before: Option<TabId>) {
        let Some(it) = self.bundle_in(tab) else { return };
        let around = before.and_then(|before| self.bundle_in(before));
        if around.as_ref() == Some(&it) {
            return;
        }
        let before = around.and_then(|it| self.bundled(&it).first().copied()).or(before);
        for tab in self.bundled(&it) {
            self.places.put(crate::Hold::Tab(tab), Onto::Strip(before), Strip::Browser);
        }
        self.stale = true;
    }

    /// All tabs of a group stand together, where its first one is.
    pub(crate) fn stand_together(&mut self) {
        let mut first: HashMap<Bundle, usize> = HashMap::new();
        let place = |(at, tab): (usize, &Tab)| match self.bundle_in(tab.id) {
            Some(it) => (tab.id, *first.entry(it).or_insert(at)),
            None => (tab.id, at),
        };
        let places: HashMap<TabId, usize> = self.places.tabs.iter().enumerate().map(place).collect();
        self.places.tabs.sort_by_key(|tab| places[&tab.id]);
    }
}
