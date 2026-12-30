//! The people in a thread, as a window knows them.

use crate::{Desk, words};
use nova_model::{
    Act, ItemId, PersonId, RoomId, ThingId,
    rooms::{DoRoom, May, Room, See, Share},
};

impl Desk {
    /// Who else is in this thread. Nothing: nobody ever was.
    pub fn room(&self, thing: ThingId) -> Option<&Room> {
        self.one(RoomId::of(thing).0)
    }

    /// The same while anybody is in it beside its owner. An invitation that nobody used, and one that ended, change nothing.
    pub fn company(&self, thing: ThingId) -> Option<&Room> {
        self.room(thing).filter(|room| !room.alone())
    }

    /// Every thread that is or was a room, on any computer.
    pub fn rooms(&self) -> impl Iterator<Item = &Room> {
        self.all().map(|it| it.0)
    }

    /// Makes an invitation for one person. Its id is what the road is told, which then gives the link and the digits.
    pub fn invite(&mut self, thing: ThingId, may: May, see: See) -> PersonId {
        self.invite_to(thing, false, may, see)
    }

    pub fn invite_to(&mut self, thing: ThingId, workspace: bool, may: May, see: See) -> PersonId {
        let guest = PersonId(self.luck.id(self.now));
        self.act(thing.0, Act::Room(DoRoom::Invite { workspace, thing, guest, may, see }));
        guest
    }

    pub fn let_guest(&mut self, thing: ThingId, guest: PersonId, may: May) {
        self.act(thing.0, Act::Room(DoRoom::Let { guest, may }));
    }

    /// At once. Also for an invitation that nobody used yet.
    pub fn end_guest(&mut self, thing: ThingId, guest: PersonId) {
        self.act(thing.0, Act::Room(DoRoom::End { guest }));
    }

    /// Puts something into this room, for everybody in it now.
    pub fn put_in(&mut self, thing: ThingId, what: Share) {
        let id = ItemId(self.luck.id(self.now));
        self.act(thing.0, Act::Room(DoRoom::Share { thing, id, what }));
    }

    pub fn unshare(&mut self, thing: ThingId, id: ItemId) {
        self.act(thing.0, Act::Room(DoRoom::Unshare { thing, id }));
    }

    /// What the others in this room call the person at this window.
    pub fn call_me(&mut self, thing: ThingId, name: &str) {
        self.act(thing.0, Act::Room(DoRoom::Name { thing, name: name.into() }));
    }

    pub fn leave_room(&mut self, thing: ThingId) {
        self.act(thing.0, Act::Room(DoRoom::Leave { thing }));
    }

    pub(crate) fn room_hint(&self, thing: ThingId) -> Option<&'static str> {
        let room = self.company(thing)?;
        Some(match room.may() {
            May::Read => words::ONLY_READ,
            May::Write => words::TO_THE_ROOM,
            May::Ask => words::TO_THE_ROOM_OR_AGENT,
        })
    }
}

impl Desk {
    /// It was taken from the list of a room, and its `@` stands at this place of the words. They go along alone so far.
    pub fn chooses(&mut self, _thing: ThingId, _at: usize, _it: &crate::Offer) {}

    pub fn room_names(&self, room: &Room, typed: &str, adding: bool) -> Vec<crate::Offer> {
        use crate::{Offer, Offered};
        use nova_model::{Body, Kind};
        let mut all = vec![];
        let needle = typed.to_lowercase();
        let mut add = |group: &str, name: String, writes: String, why: &str, is| {
            if name.to_lowercase().contains(&needle) || writes.to_lowercase().contains(&needle) {
                all.push(Offer { group: group.into(), name, about: why.into(), touched: None, writes, is });
            }
        };
        let thing = room.thing;
        let agents = self.agents_for(thing);
        let told = agents.iter().any(|a| a.can.rooms);
        let mut seen = std::collections::HashSet::new();
        let mut agent = |id: &str| {
            let id = nova_model::of_account(id).0;
            if !seen.insert(id.to_owned()) {
                return;
            }
            let info = agents.iter().find(|a| a.name == id);
            let why = match info {
                _ if room.may() < May::Ask => "Only writing",
                Some(a) if a.version.is_none() => "Not installed",
                Some(a) if a.signed_in == Some(false) => "Signed out",
                Some(a) if !a.can.alone && !a.can.rooms => "Can leave the folder",
                Some(a) if told && !a.can.rooms => "Shares personal instructions",
                _ => "",
            };
            let is = if why.is_empty() { Offered::Word } else { Offered::Unavailable };
            add("Agent", self.maker(id), format!("@{id}"), why, is);
        };
        if adding {
            if room.me.is_some() {
                return vec![];
            }
            for a in agents {
                agent(&a.name);
            }
            return all;
        }
        if let Some(Kind::Thread { pick: Some(pick) }) = self.thing(thing).map(|t| &t.kind) {
            agent(&pick.agent);
        }
        // An engine from before does not say what is there, and then this window knows what it has of the talk.
        let recent = || self.chat(thing).into_iter().flat_map(|chat| chat.newest().take(1000));
        if let Some(used) = &room.agents {
            used.iter().for_each(|it| agent(it));
        } else {
            for item in recent() {
                if let Body::Said(said) = &item.body
                    && let Some(pick) = &said.pick
                {
                    agent(&pick.agent);
                }
            }
        }
        for who in std::iter::once(&room.owner).chain(room.guests.iter().map(|g| &g.who)) {
            if who.id != room.me.unwrap_or(room.owner.id) {
                add("Person", who.name.clone(), format!("@{}", who.name), "", Offered::Word);
            }
        }
        let mut shared = |it: &nova_model::rooms::Shared| {
            if it.open {
                add("Shared", it.name.clone(), format!("@{}", it.name), "", Offered::Word);
            }
        };
        if room.me.is_none() {
            room.shared.iter().for_each(shared);
            add("", "Add an agent".into(), String::new(), "", Offered::AddAgent);
        } else if room.agents.is_some() {
            room.open.iter().rev().for_each(shared);
        } else {
            for item in recent() {
                if let Body::Shared(it) = &item.body {
                    shared(it);
                }
            }
        }
        all
    }
}
