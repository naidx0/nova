//! Another session begins with all that was said in one, and stands beside it.

use crate::{Desk, View};
use nova_model::{Act, Body, Copied, Forked, ItemId, Kind, Thing, ThingId};

impl Desk {
    /// Whether another one can begin with what was said here. Whether something was finished in it yet, its computer knows.
    pub fn can_fork(&self, id: ThingId) -> bool {
        let is = |it: &Thing| matches!(it.kind, Kind::Thread { pick: Some(_) }) && !it.inside && it.on.is_none();
        self.thing(id).is_some_and(is) && !self.is_nova(id) && !self.is_guest(id) && !self.is_left(id)
    }

    /// Whether what stands for itself over its box is what waits in its copy, and no goal.
    pub fn is_fork(&self, id: ThingId) -> bool {
        self.thing(id).is_some_and(|it| it.forked.is_some() && it.goal.is_none())
    }

    /// The person is in the new one at once. The computer that has the first one makes it.
    pub fn fork(&mut self, from: ThingId) -> Option<ThingId> {
        let h = self.host_of(from.0).filter(|_| self.can_fork(from))?;
        let id = ThingId(self.luck.id(self.now));
        self.act_on(h, id.0, Act::Fork { id, from });
        self.go(View::Thing(id));
        self.places.comes_after(View::Thing(id), View::Thing(from));
        Some(id)
    }

    /// Its computer said no: what stood there for it goes again.
    pub(crate) fn no_fork(&mut self, id: ThingId, from: ThingId) {
        let was = self.front() == View::Thing(id);
        if let Some(tab) = self.places.tab_of(View::Thing(id)).map(|it| it.id) {
            self.stale = true;
            self.places.close(tab, None);
        }
        if was {
            self.go(View::Thing(from));
        }
    }

    /// Where this line says from which one it was forked.
    pub fn forked_at(&self, thing: ThingId, item: ItemId) -> Option<&Forked> {
        let it = self.thing(thing)?.forked.as_deref()?;
        let line = self.chat(thing)?.item(item)?;
        (line.n == it.n && matches!(line.body, Body::Note(_))).then_some(it)
    }

    /// Whether a fork works in a copy of its project, as long as that can still be chosen.
    pub fn in_copy(&self, thing: ThingId) -> Option<bool> {
        let it = self.thing(thing)?;
        let project = self.space(it.workspace)?.0.folder.is_some();
        (project && it.forked.as_ref()?.fresh).then_some(it.copy.is_some())
    }

    pub fn works_in_copy(&mut self, thing: ThingId, on: bool) {
        if self.in_copy(thing).is_some_and(|now| now != on) {
            self.act(thing.0, Act::InCopy { thing, on });
        }
    }
}

/// What the row will be when its computer has done this.
pub(crate) fn apply(act: &Act, row: &mut Thing) {
    match act {
        Act::InCopy { on, .. } => row.copy = on.then(Box::<Copied>::default),
        Act::Say { text, files, .. } => {
            if let Some(it) = row.forked.as_mut().filter(|it| it.fresh) {
                it.fresh = false;
                row.called_after(text, files);
            }
        }
        _ => {}
    }
}
