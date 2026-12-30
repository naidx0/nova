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
        let room = self.room(thing).filter(|r| !r.alone())?;
        Some(match room.may() {
            May::Read => words::ONLY_READ,
            May::Write => words::TO_THE_ROOM,
            May::Ask => words::TO_THE_ROOM_OR_AGENT,
        })
    }
}
