//! What is different since the last picture. An area asks it whether it has to draw at all.

use std::any::TypeId;
use std::collections::HashSet;

use nova_desk::{Desk, Show};
use nova_model::ThingId;

#[cfg(test)]
thread_local! {
    /// What came and how often, for a test that wants to say why something was drawn.
    pub static CAME: std::cell::RefCell<Option<std::collections::BTreeMap<String, usize>>> =
        const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
fn notes(name: impl FnOnce() -> String) {
    CAME.with_borrow_mut(|all| {
        if let Some(all) = all {
            *all.entry(name()).or_default() += 1;
        }
    });
}

#[derive(Default)]
pub struct News {
    shows: Vec<Show>,
    own: Vec<TypeId>,
    /// For an area that was just made: whatever it asks about is new to it.
    first: bool,
}

impl News {
    pub fn first() -> Self {
        Self { first: true, ..Self::default() }
    }

    /// A new pane needs everything, including a request to reveal a particular row.
    pub fn for_new_area(&self) -> Self {
        Self { shows: self.shows.clone(), ..Self::first() }
    }

    pub fn add(&mut self, show: Show) {
        #[cfg(test)]
        notes(|| format!("{show:?}"));
        self.shows.push(show);
    }

    pub fn add_own<T: 'static>(&mut self) {
        #[cfg(test)]
        notes(|| std::any::type_name::<T>().into());
        let own = TypeId::of::<T>();
        if !self.own.contains(&own) {
            self.own.push(own);
        }
    }

    pub fn is_empty(&self) -> bool {
        !self.first && self.shows.is_empty() && self.own.is_empty()
    }

    /// Nothing but these, if anything.
    pub fn is_only(&self, is: impl Fn(&Show) -> bool) -> bool {
        !self.first && self.own.is_empty() && self.shows.iter().all(is)
    }

    /// Any of these: `news.any(|show| matches!(show, Show::List | Show::Computers))`.
    pub fn any(&self, is: impl Fn(&Show) -> bool) -> bool {
        self.first || self.shows.iter().any(is)
    }

    /// Whether a session is another one that is among these, or helps one of them or goes with it. Who is gone counts too.
    pub fn about(&self, desk: &Desk, shown: &HashSet<ThingId>) -> bool {
        self.any(|show| {
            let Show::Thing(id) = show else { return false };
            let with = |it: &nova_model::Thing| [it.from, it.with].iter().flatten().any(|of| shown.contains(of));
            shown.contains(id) || desk.thing(*id).is_none_or(with)
        })
    }

    /// In the order in which they happened.
    pub fn all(&self) -> impl Iterator<Item = &Show> {
        self.shows.iter()
    }

    /// Something an area remembers for itself: `nova.my::<T>()` was asked for.
    pub fn own<T: 'static>(&self) -> bool {
        self.first || self.own.contains(&TypeId::of::<T>())
    }
}
