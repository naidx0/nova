//! Files that the person gives to a talk on another computer. They go there first, piece after piece, and then with the
//! message.

use base64::prelude::{BASE64_STANDARD, Engine};

use super::*;

/// So much goes at once. What one types meanwhile goes between two of them.
const PIECE: usize = 256 << 10;

/// Whom they are for.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Whose {
    Talk(ThingId),
    /// A letter that the person writes.
    Letter(Uuid),
}

pub(crate) struct Gift {
    whose: Whose,
    h: usize,
    name: String,
    /// Where it lies here.
    from: String,
    data: Vec<u8>,
    at: usize,
    /// No more of it goes there, and what is there already is told to go away.
    over: bool,
}

impl Gift {
    /// Nobody wants it any more.
    pub(crate) fn ends(&mut self) {
        (self.data, self.over) = (vec![], true);
    }

    pub(crate) fn bytes(&self) -> usize {
        self.data.capacity()
    }

    pub(crate) fn is_of(&self, letter: Uuid) -> bool {
        self.whose == Whose::Letter(letter)
    }

    pub(crate) fn called(&self) -> (&str, u64) {
        (&self.name, self.data.len() as u64)
    }
}

impl Desk {
    /// Sends a file to the computer of this talk. It belongs to the next message when it is there.
    pub fn give(&mut self, thing: ThingId, from: String, data: Vec<u8>) {
        let h = self.host_for(thing);
        self.brings_to(h, Whose::Talk(thing), from, data);
        self.show(Show::Box(thing));
    }

    pub(crate) fn brings_to(&mut self, h: usize, whose: Whose, from: String, data: Vec<u8>) {
        let id = self.luck.id(self.now);
        let name = nova_model::files::names(&from).next().unwrap_or("file").to_owned();
        self.gifts.insert(id, Gift { whose, h, name, from, data, at: 0, over: false });
        self.give_on(id);
    }

    /// The names of those that are not there yet.
    pub fn gives(&self, thing: ThingId) -> impl Iterator<Item = &str> {
        self.gifts.values().filter(move |it| it.whose == Whose::Talk(thing)).map(|it| &*it.name)
    }

    /// Where a file that was sent to another computer lies on this one.
    pub fn given(&self, path: &str) -> Option<&str> {
        self.given.get(path).map(|it| &*it.1)
    }

    /// Its agent works on another computer than the one that the person sits at, or will.
    pub fn is_far(&self, thing: ThingId) -> bool {
        self.host_for(thing) != self.home() || self.thing(thing).is_some_and(|it| it.on.is_some())
    }

    /// These files in the box of this talk lie on its computer already, whatever has their names here: only the names were
    /// given, or they went there with words that came back.
    pub fn lies_there(&mut self, thing: ThingId, files: &[String]) {
        if self.host_for(thing) == self.home() {
            return;
        }
        let slip = self.slip(thing);
        let new = |it: &&String| slip.files.contains(it) && !slip.there.contains(it);
        let new: Vec<_> = files.iter().filter(new).cloned().collect();
        slip.there.extend(new);
    }

    /// Where this file lies here, when it is not on the computer of this talk: one chose another computer after it.
    pub fn astray<'a>(&'a self, thing: ThingId, path: &'a str) -> Option<&'a str> {
        let h = self.host_for(thing);
        match self.given.get(path) {
            Some((at, from)) => (*at != h).then_some(from),
            None => {
                let there = self.slips.get(&thing.0).is_some_and(|it| it.there.iter().any(|it| it == path));
                (h != self.home() && !there).then_some(path)
            }
        }
    }

    fn give_on(&mut self, id: Uuid) {
        // `gives_again` sends it once the line is up.
        let Some(it) = self.gifts.get(&id).filter(|it| self.hosts[it.h].listed()) else { return };
        // One that is over ends here with nothing more in it, so its computer says where it lies.
        let all = if it.over { it.at } else { it.data.len() };
        let end = (it.at + PIECE).min(all);
        let (piece, last) = (BASE64_STANDARD.encode(it.data.get(it.at..end).unwrap_or_default()), end == all);
        let (h, get) = (it.h, Get::Bring { id, name: it.name.clone(), at: it.at as u64, piece, last });
        self.ask(h, Asked::Bring(id, end), get);
    }

    /// Its computer is back: what was on its way goes on.
    pub(crate) fn gives_again(&mut self, h: usize) {
        let all: Vec<_> = self.gifts.iter().filter(|(_, it)| it.h == h).map(|(id, _)| *id).collect();
        all.into_iter().for_each(|id| self.give_on(id));
    }

    pub(crate) fn gift_came(&mut self, id: Uuid, end: usize, got: Result<Got, nova_model::No>) {
        if let (Ok(Got::Brought(None)), Some(it)) = (&got, self.gifts.get_mut(&id)) {
            it.at = end;
            return self.give_on(id);
        }
        let Some(it) = self.gifts.remove(&id) else { return };
        let thing = match it.whose {
            Whose::Talk(thing) => thing,
            Whose::Letter(id) => return self.letter_got(id, it.h, got),
        };
        self.show(Show::Box(thing));
        let mut files = self.paper(thing).files.to_vec();
        match got {
            Ok(Got::Brought(Some(path))) => {
                self.given.insert(path.clone(), (it.h, it.from));
                files.push(path);
            }
            // It stands at the box again, and the message stays there with it.
            Err(no) => {
                self.say_note(&no.words);
                files.push(it.from);
            }
            Ok(_) => return,
        }
        self.attach(thing, files);
    }
}
