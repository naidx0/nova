//! Which other programs may start sessions, as the person sees it, and what they do about that. The door is on each computer
//! by itself: opening it and saying yes count only at that computer, and taking back counts from every one of them.

use crate::{Desk, connected::here};
use nova_model::{Act, DoDoor, door::Door};

pub const PROGRAMS: &str = "Other programs";
pub const OPEN: &str = "Let programs on this computer start sessions";
/// What a yes means, in full.
pub const OPEN_ABOUT: &str = "Each one asks you first. It sees all of the sessions that it started, and no others.";
pub const TAKE_BACK: &str = "Take back";
pub const LET_IN: &str = "Let it in";
/// Where the person says yes.
pub const GETS_NONE: &str = "Its sessions get neither your Inbox nor your connected services.";
pub const HERE_NOW: &str = "Here now";
pub const NOTHING_YET: &str = "It did nothing yet";

pub fn asks(code: &str) -> String {
    format!("Asks to start sessions. Only if it shows {code}")
}

/// Over what it says, so that no name of a program can be taken for a person.
pub fn program(name: &str) -> String {
    format!("{name}, a program")
}

pub struct Doors<'a> {
    pub at: usize,
    /// The computer of this window, where all of it can be said.
    pub here: bool,
    /// What it is called, where that has to be said.
    pub on: String,
    pub door: &'a Door,
}

impl Desk {
    /// This computer first, and of the person's others those where a program may something.
    pub fn doors(&self) -> Vec<Doors<'_>> {
        let own = here(self);
        let all = self.own_computers().into_iter().filter_map(|(at, _)| {
            let (door, is_here) = (self.hosts[at].door.as_ref()?, Some(at) == own);
            let shows = is_here || door.open || !door.programs.is_empty();
            shows.then(|| Doors { at, here: is_here, on: self.nick(at), door })
        });
        let mut all: Vec<_> = all.collect();
        all.sort_by_key(|it| !it.here);
        all
    }

    pub fn do_door(&mut self, at: usize, does: DoDoor) {
        self.tell_do(at, Act::Door(does));
    }
}
