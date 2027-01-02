//! Another session begins with all that was said in one, and stands beside it.

use crate::{Desk, View};
use nova_model::{Act, Body, Copied, Forked, ItemId, Kind, Thing, ThingId};

impl Desk {
    /// Whether another one can begin with what was said here. Whether something was finished in it yet, its computer knows.
    pub fn can_fork(&self, id: ThingId) -> bool {
        let is = |it: &Thing| matches!(it.kind, Kind::Thread { pick: Some(_) });
        self.thing(id).is_some_and(is) && !self.is_nova(id) && !self.is_guest(id) && self.why_no_fork(id).is_none()
    }

    /// What its computer would say, for whoever types the word for it.
    pub(crate) fn why_no_fork(&self, id: ThingId) -> Option<&'static str> {
        let it = self.thing(id).filter(|_| !self.is_nova(id) && !self.is_guest(id))?;
        if it.inside {
            return Some(Forked::INSIDE);
        }
        if it.on.is_some() || it.cloud || self.is_left(id) {
            return Some(Forked::FAR);
        }
        let (mut at, mut depth) = (Some(it), 0);
        while let Some(it) = at.filter(|_| depth < 8) {
            if it.routine.is_some() {
                return Some(Forked::ALONE);
            }
            if it.caller.is_some() {
                return Some(Forked::CALLED);
            }
            (at, depth) = (it.from.and_then(|from| self.thing(from)), depth + 1);
        }
        None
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

    /// Its computer still makes it. Asked for now it would have nothing of it, and then tell the line alone.
    pub(crate) fn is_forked_now(&self, id: ThingId) -> bool {
        self.slips.get(&id.0).is_some_and(|it| it.acts.iter().any(|it| !it.done && matches!(it.act, Act::Fork { .. })))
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

    /// Whether there is a choice: the folder of the first one is that of the project, and nothing lies in the copy alone.
    pub fn picks_folder(&self, thing: ThingId) -> bool {
        let Some(it) = self.thing(thing).filter(|_| self.in_copy(thing).is_some()) else { return false };
        it.forked.as_ref().is_some_and(|it| !it.apart) && it.copy.as_ref().is_none_or(|it| !it.waits() && !it.moves())
    }

    pub fn works_in_copy(&mut self, thing: ThingId, on: bool) {
        if self.picks_folder(thing) && self.in_copy(thing) != Some(on) {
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
