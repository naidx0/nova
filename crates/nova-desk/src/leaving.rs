//! A whole session goes on at another computer: where it can, what stands in the way there, what stays here, and the line over
//! the box of the one that was left.

use nova_model::{Act, Elsewhere, Get, Got, HostId, Kind, Leaving, No, Place, Thing, ThingId, afar};

use crate::{
    Asked, Desk, Reach, Show,
    relay::{Next, Stands},
    words,
};

/// The computers at which this one can go on, as its engine says. Nobody presses twice at once, so one is enough.
#[derive(Default)]
pub(crate) struct Where {
    of: Option<ThingId>,
    places: Option<Result<Vec<Place>, String>>,
}

/// One computer to go on at, before anybody presses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Way {
    pub host: HostId,
    pub name: String,
    /// What stands in the way there, or what stays here. Empty: nothing.
    pub says: String,
    /// All that stays, for whoever wants to know.
    pub stays: String,
    pub goes: bool,
}

impl Desk {
    /// It is a session of the person that works here, and there is another computer.
    pub fn can_go_elsewhere(&self, id: ThingId) -> bool {
        false
    }

    /// The person looks where it can go on, so its engine is asked how it is there now.
    pub fn look_elsewhere(&mut self, id: ThingId) {
        
    }

    pub(crate) fn elsewhere_came(&mut self, id: ThingId, got: Result<Got, No>) {
        
    }

    /// Each other computer. Until the engine has looked, those that this window knows, and nobody can press yet.
    /// An error: why it can go to none at all.
    pub fn ways_elsewhere(&self, id: ThingId) -> Result<Vec<Way>, &str> {
        Ok(vec![])
    }

    pub fn go_elsewhere(&mut self, id: ThingId, on: HostId) {
        
    }

    pub fn stay_here(&mut self, id: ThingId) {
        
    }

    /// It goes on elsewhere, so nobody writes here any more.
    pub fn is_left(&self, id: ThingId) -> bool {
        false
    }

    /// Where it went, or that it goes there.
    pub(crate) fn stands_elsewhere(&self, it: &Thing) -> Option<Stands> {
        None
    }
}
