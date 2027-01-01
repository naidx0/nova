//! The letters that the person writes, those of all their computers together. The words of one lie at the engine that has its
//! mailbox. Here is what the fields have before that one knows it, so nobody waits for a line while they write.

use super::*;
use crate::{
    came::Id,
    came::Of,
    given::{Gift, Whose},
};
use nova_model::{
    No,
    brain::{AskBrain, GotBrain},
    wrote::{Begins, DoLetter, HEAVY, Says, Stage, Wrote, address_of},
};

/// What only this window has of them.
pub(crate) const PIECE: &str = "wrote";
/// After the last key.
const PAUSE: Ms = 400;
/// When the line did not hold.
const LATER: Ms = 5_000;
/// So long the foot of the page says that it went.
const SAID: Ms = 6_000;
/// More names than one looks at are none.
const NAMES: usize = 8;

/// What was asked of its engine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Did {
    Begins,
    Keeps,
    Sends,
    Rest,
}

#[derive(Clone, Debug, Default)]
pub struct Letter {
    /// The computer that has its mailbox.
    pub on: HostId,
    pub it: Wrote,
    /// Whom it goes to is not known yet, and may still be asked.
    pub begins: bool,
    /// Why it is not kept, or did not go.
    pub wrong: String,
    /// Another number whenever something else than these fields changed its words.
    pub turn: u64,
    /// When it goes, by the clock of this computer.
    pub until: Ms,
    /// It went while this window looked, at that time.
    pub went: Option<Ms>,
    /// The letter that it was begun at.
    pub of: Option<Id>,
    /// From then on its engine is to hear the words that it does not have yet.
    typed: Option<Ms>,
    /// The question that is on its way.
    asks: Option<(u64, Did)>,
    /// The line broke after Send, before this question. It is not known whether its engine heard it.
    broke: Option<u64>,
    /// Its engine has it since this question.
    kept: Option<u64>,
    /// Files of this computer that wait until it is begun.
    waits: Vec<String>,
    /// It lies on this computer, because the one that has its mailbox does not know it yet.
    here: bool,
    /// Its words were on their way when the window closed. Unless its engine has a newer one, they are the last.
    perhaps: bool,
    /// The last press on Send did not arrive or was refused, or nobody knows. It says so until the next one.
    missed: bool,
    /// What stood in it when its mailbox was asked once more.
    again: Option<Says>,
    /// The words of the last press on Send, as long as nobody knows whether they went.
    pressed: Option<Says>,
    /// When Send was pressed, while its mailbox still says to whom it goes.
    pub soon: Option<Ms>,
}

/// One of which its engine does not have all, as it lies on this computer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Here {
    on: HostId,
    it: Wrote,
    begins: bool,
    of: Option<Id>,
    waits: Vec<String>,
    /// It was given to a line that held.
    perhaps: bool,
    /// Perhaps it went with these words. Its engine names it no more.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pressed: Option<Says>,
}

impl Letter {
    pub fn is_draft(&self) -> bool {
        matches!(self.it.stage, Stage::Draft | Stage::Unknown)
    }

    /// It is there again after a restart.
    pub fn is_kept(&self) -> bool {
        self.kept.is_some() || self.here
    }

    /// Send was pressed, and it goes as soon as its mailbox has said to whom.
    pub fn is_soon(&self) -> bool {
        self.soon.is_some()
    }

    /// Nobody knows whether it went, and its engine names it no more: its words are only here.
    fn is_lost(&self) -> bool {
        self.missed && self.it.stage == Stage::Unknown
    }

    /// The press on Send is on its way.
    pub fn sends(&self) -> bool {
        self.asks.is_some_and(|it| it.1 == Did::Sends)
    }
}

#[derive(Default)]
pub struct Writes {
    all: Vec<Letter>,
    /// What one looks for in the names, and what was found.
    names: (String, Vec<String>),
    /// Those that lie on this computer.
    here: Vec<Here>,
}

/// A mailbox that a letter can go from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mailbox {
    pub on: HostId,
    pub key: String,
    pub name: String,
}

/// Whether this one is meant by what one typed of them.
pub fn fits(who: &str, words: &str) -> bool {
    who.to_lowercase().contains(&words.trim().to_lowercase())
}

impl Desk {
    /// Those that the person writes or has just sent, the one that was changed last first.
    pub fn writing(&self) -> impl Iterator<Item = &Letter> {
        self.writes.all.iter()
    }

    pub fn letter(&self, id: Uuid) -> Option<&Letter> {
        self.writes.all.iter().find(|it| it.it.id == id)
    }

    fn letter_mut(&mut self, id: Uuid) -> Option<&mut Letter> {
        self.writes.all.iter_mut().find(|it| it.it.id == id)
    }

    /// The person pressed Send on one, and it is not known yet what became of it.
    pub fn has_letter_going(&self) -> bool {
        let going = |it: &Letter| matches!(it.it.stage, Stage::Holds(_) | Stage::Goes);
        self.writing().any(|it| going(it) || it.sends() || it.is_soon() || it.broke.is_some())
    }

    /// The answer to this letter that one began. One that goes on to somebody else is none.
    pub fn letter_to(&self, of: Id) -> Option<&Letter> {
        let answers = |it: &&Letter| it.is_draft() && !it.is_soon() && it.it.begins != Begins::Forward;
        self.writing().filter(answers).find(|it| it.of == Some(of) || it.on == of.on && it.it.talk == Some(of.n))
    }

    /// Where a letter can go from now. The mailbox that one looks at comes first, then those of this computer.
    pub fn mailboxes(&self) -> Vec<Mailbox> {
        let own: Vec<_> =
            self.own_came().into_iter().filter(|(h, on)| !self.away(*h) && self.takes_letters(*on)).collect();
        let feeds = self.came().feeds();
        let mut all: Vec<Mailbox> = vec![];
        for (_, on) in own {
            for feed in feeds {
                let mut there = self.came().sources(&feed.key).iter().filter(|it| it.0 == on);
                if let Some((_, key)) = there.find(|it| it.1.starts_with("mail:"))
                    && all.iter().all(|it| it.name != feed.name)
                {
                    all.push(Mailbox { on, key: key.clone(), name: feed.name.clone() });
                }
            }
        }
        let looks = self.came().look.feed.as_ref().and_then(|key| self.came().feed(key)).map(|it| &it.name);
        all.sort_by_key(|it| Some(&it.name) != looks);
        all
    }

    /// The mailbox of this letter, when the person can write from it now.
    pub fn writes_to(&self, of: Id) -> Option<Mailbox> {
        let feed = &self.came().of(of)?.feed;
        let name = &self.came().feed(feed)?.name;
        let there = self.came_at(of.on).is_some_and(|h| !self.away(h)) && self.takes_letters(of.on);
        let key = self.came().sources(feed).iter().find(|it| it.0 == of.on && it.1.starts_with("mail:"));
        key.filter(|_| there).map(|it| Mailbox { on: of.on, key: it.1.clone(), name: name.clone() })
    }

    /// Begins one, or goes on with the answer that is there already. The fields are there at once, and whom it goes to as soon
    /// as the mailbox has said it.
    pub fn begin_letter(&mut self, begins: Begins, of: Option<Id>) -> Option<Uuid> {
        if let Some(it) = of.filter(|_| begins != Begins::Forward).and_then(|of| self.letter_to(of)) {
            return Some(it.it.id);
        }
        let from = match of {
            Some(of) => self.writes_to(of)?,
            None => self.mailboxes().into_iter().next()?,
        };
        let id = self.luck.id(self.now);
        let it = Wrote { id, feed: from.key, begins, talk: of.map(|it| it.n), at: 0, ..Wrote::default() };
        self.writes.all.insert(0, Letter { on: from.on, it, of, begins: true, ..Letter::default() });
        self.asks_letter(id, Did::Begins);
        self.show(Show::Control);
        Some(id)
    }

    /// Why it cannot go to its computer now, and nothing when it can. Of one to which a line is made nobody knows that it is away.
    fn keeps_letter_here(&self, on: HostId) -> String {
        let Some(h) = self.came_at(on) else { return words::COMPUTER_AWAY.into() };
        match self.absent(h) {
            Some(it) => it.says(),
            None if self.hosts[h].reach == Reach::Here => String::new(),
            None => words::connects(&self.nick(h)),
        }
    }

    fn asks_letter(&mut self, id: Uuid, did: Did) {
        let Some(it) = self.letter(id) else { return };
        let (on, says) = (it.on, it.it.says.clone());
        let ask = match did {
            Did::Begins => {
                let Wrote { feed, begins, talk, .. } = it.it.clone();
                DoLetter::Begin { id, feed, begins, talk }
            }
            Did::Keeps => DoLetter::Keep { id, says },
            Did::Sends => DoLetter::Send { id, says },
            Did::Rest => return,
        };
        let away = self.came_at(on).is_none_or(|h| self.away(h));
        let (asked, later) =
            (if away { None } else { self.ask_came(on, Of::Letter(id, did), AskBrain::Letter(ask)) }, self.now + LATER);
        let wrong = self.keeps_letter_here(on);
        let Some(it) = self.letter_mut(id) else { return };
        let lost = it.is_lost();
        if let Some(ask) = asked {
            it.asks = Some((ask, did));
            if did == Did::Sends && !lost {
                it.pressed = Some(it.it.says.clone());
            }
            it.missed &= did == Did::Keeps;
            it.typed.take_if(|_| did != Did::Begins);
        } else {
            // It stands in its fields, and goes there when that one is back. Of one that its engine names no more the words are
            // only here.
            it.missed &= did == Did::Keeps || lost;
            it.typed = (!lost).then_some(later);
        }
        // While a line is made it waits in the link, which a letter says only when it has said before that it does not go. And
        // that a press on Send did not arrive stays said, until the next one does not even leave.
        if !it.missed && (asked.is_none() || !it.wrong.is_empty()) || asked.is_none() && did == Did::Sends {
            it.wrong = wrong;
        }
    }

    /// What stands in its fields now.
    pub fn type_letter(&mut self, id: Uuid, change: impl FnOnce(&mut Says)) {
        let now = self.now;
        let Some(it) = self.letter_mut(id).filter(|it| it.is_draft() && !it.is_soon()) else { return };
        let was = it.it.says.clone();
        change(&mut it.it.says);
        if it.it.says == was {
            return;
        }
        if it.is_lost() {
            self.letters_here(false);
        } else {
            it.typed = Some(now + PAUSE);
        }
    }

    /// The press on Send. False: something is missing, and it says what.
    pub fn send_letter(&mut self, id: Uuid) -> bool {
        let Some(it) = self.letter(id).filter(|it| it.is_draft()) else { return false };
        let asks = it.begins && it.asks.is_some() && matches!(it.it.begins, Begins::Answer | Begins::All);
        if asks && it.waits.is_empty() && self.letter_gifts(id).next().is_none() {
            let now = self.now;
            if let Some(it) = self.letter_mut(id) {
                it.soon.get_or_insert(now);
            }
            self.show(Show::Control);
            return true;
        }
        let nobody = [&it.it.says.to, &it.it.says.cc, &it.it.says.bcc].iter().all(|it| it.is_empty());
        let words = if it.begins {
            "One moment, its mailbox still says to whom it goes."
        } else if nobody {
            "Say to whom it goes."
        } else if self.letter_gifts(id).next().is_some() || !it.waits.is_empty() || it.it.comes {
            "Its files are still on their way."
        } else {
            self.asks_letter(id, Did::Sends);
            self.show(Show::Control);
            return self.letter(id).is_some_and(Letter::sends);
        };
        self.say_note(words);
        false
    }

    /// Back into its fields, as it was.
    pub fn take_letter_back(&mut self, id: Uuid) {
        if self.letter_mut(id).is_some_and(|it| it.soon.take().is_some()) {
            return self.show(Show::Control);
        }
        self.does_letter(DoLetter::Back(id));
    }

    /// Nobody wants it any more. No more of its files goes to another computer, and what is there already goes away.
    pub fn drop_letter(&mut self, id: Uuid) {
        self.gifts.values_mut().filter(|it| it.is_of(id)).for_each(Gift::ends);
        self.does_letter(DoLetter::Drop(id));
        self.writes.all.retain(|it| it.it.id != id);
        self.letters_here(false);
        self.show(Show::Control);
    }

    /// One leaves its fields. What has no word in it was none.
    pub fn leave_letter(&mut self, id: Uuid) {
        let blank = self.letter(id).is_some_and(|it| {
            let says = &it.it.says;
            it.it.begins != Begins::Forward
                && says.text.trim().is_empty()
                && it.it.files.is_empty()
                && it.waits.is_empty()
                && (it.it.begins != Begins::New || says.subject.is_empty() && says.to.is_empty())
        });
        if blank && self.letter_gifts(id).next().is_none() {
            self.drop_letter(id);
        } else {
            self.keeps_letters(true);
        }
    }

    fn does_letter(&mut self, it: DoLetter) {
        if let Some(on) = self.letter(it.id()).map(|it| it.on) {
            self.ask_came(on, Of::Letter(it.id(), Did::Rest), AskBrain::Letter(it));
        }
    }

    /// It goes from this mailbox. One on another computer begins it there with the same words, and here it is over.
    pub fn letter_from(&mut self, id: Uuid, from: &Mailbox) {
        let Some(it) = self.letter(id).filter(|it| it.it.begins == Begins::New) else { return };
        if it.on == from.on {
            self.does_letter(DoLetter::From { id, feed: from.key.clone() });
            if let Some(it) = self.letter_mut(id) {
                it.it.feed.clone_from(&from.key);
            }
        } else if !it.it.files.is_empty() || self.letter_gifts(id).next().is_some() {
            return self.say_note("Take its files out first. They lie at the other computer.");
        } else {
            let (says, old) = (it.it.says.clone(), it.on);
            self.ask_came(old, Of::Letter(id, Did::Rest), AskBrain::Letter(DoLetter::Drop(id)));
            let now = self.now;
            if let Some(it) = self.letter_mut(id) {
                let new = Wrote { id, feed: from.key.clone(), says, ..Wrote::default() };
                *it =
                    Letter { on: from.on, it: new, begins: true, turn: it.turn, typed: Some(now), ..Letter::default() };
            }
            self.asks_letter(id, Did::Begins);
        }
        self.show(Show::Control);
    }

    /// Files are read here first, for a letter whose mailbox is on another computer.
    pub fn is_letter_far(&self, id: Uuid) -> bool {
        self.letter(id).is_some_and(|it| self.came_at(it.on) != Some(self.home()))
    }

    /// Those on their way there, and how large each is.
    pub fn letter_gifts(&self, id: Uuid) -> impl Iterator<Item = (&str, u64)> {
        self.gifts.values().filter(move |it| it.is_of(id)).map(|it| it.called())
    }

    /// Whether so many bytes more still go with it. If not, it says so.
    pub fn letter_holds(&mut self, id: Uuid, name: &str, size: u64) -> bool {
        let Some(it) = self.letter(id) else { return false };
        let had: u64 = it.it.files.iter().map(|it| it.size).chain(self.letter_gifts(id).map(|it| it.1)).sum();
        if had + size > HEAVY {
            self.say_note(&format!("{name} makes it larger than 25 MB, and mail takes no more in one letter."));
            return false;
        }
        true
    }

    /// This file goes with it. `data`: its mailbox is on another computer, so it goes there first.
    pub fn give_letter(&mut self, id: Uuid, path: String, data: Option<Vec<u8>>) {
        let Some(it) = self.letter_mut(id) else { return };
        if let Some(data) = data {
            let Some(h) = self.letter(id).and_then(|it| self.came_at(it.on)) else { return };
            self.brings_to(h, Whose::Letter(id), path, data);
        } else if it.begins {
            it.waits.push(path);
        } else {
            self.does_letter(DoLetter::File { id, path, gift: false });
        }
        self.show(Show::Control);
    }

    /// It is at the other computer. Its engine takes it from there, also when the letter is no more: then it only goes away.
    pub(crate) fn letter_got(&mut self, id: Uuid, h: usize, got: Result<Got, No>) {
        match got {
            Ok(Got::Brought(Some(path))) => {
                let Some(on) = self.hosts[h].id else { return };
                self.ask_came(on, Of::Letter(id, Did::Rest), AskBrain::Letter(DoLetter::File { id, path, gift: true }));
            }
            Err(no) if self.letter(id).is_some() => self.say_note(&no.words),
            _ => {}
        }
        self.show(Show::Control);
    }

    pub fn take_file_out(&mut self, id: Uuid, name: &str) {
        self.does_letter(DoLetter::NoFile { id, name: name.into() });
    }

    /// Whose name or address begins like this, of all with whom the person wrote.
    pub fn look_for_names(&mut self, words: &str) {
        let words = words.trim();
        if self.writes.names.0 == words {
            return;
        }
        // Those that still fit stand until the others are here: nothing blinks while one types.
        self.writes.names.0 = words.into();
        self.writes.names.1.retain(|it| !words.is_empty() && fits(it, words));
        self.show(Show::Control);
        if words.is_empty() {
            return;
        }
        for (h, on) in self.own_came() {
            if !self.away(h) && self.takes_letters(on) {
                self.ask_came(on, Of::Names(words.into()), AskBrain::Names(words.into()));
            }
        }
    }

    pub fn names_found(&self) -> &[String] {
        &self.writes.names.1
    }

    pub(crate) fn names_came(&mut self, words: &str, found: Vec<String>) {
        if self.writes.names.0 != words {
            return;
        }
        let had = std::mem::take(&mut self.writes.names.1);
        let mut all: Vec<String> = vec![];
        for it in found.into_iter().chain(had) {
            if all.len() < NAMES && all.iter().all(|had| address_of(had) != address_of(&it)) {
                all.push(it);
            }
        }
        self.writes.names.1 = all;
        self.show(Show::Control);
    }

    /// What its engine says of it.
    fn letter_in(&mut self, on: HostId, it: Wrote, clock: Ms) {
        let shift = self.now - clock;
        let until = if let Stage::Holds(at) = it.stage { at + shift } else { 0 };
        let now = self.now;
        let Some(had) = self.letter_mut(it.id) else {
            self.writes.all.push(Letter { on, it, until, turn: 1, kept: Some(0), ..Letter::default() });
            return;
        };
        if it.at < had.it.at {
            return;
        }
        // What goes is what its engine has.
        let goes = !matches!(it.stage, Stage::Draft | Stage::Unknown);
        if goes {
            (had.typed, had.broke) = (None, None);
            had.wrong.clear();
        }
        if std::mem::take(&mut had.perhaps) && it.at == had.it.at && !goes {
            had.typed = Some(now);
        }
        let own = had.typed.is_some() || had.asks.is_some();
        let says = if own && had.is_draft() && !goes { had.it.says.clone() } else { it.says.clone() };
        if says != had.it.says {
            had.turn += 1;
        }
        if had.it.stage != it.stage {
            had.until = until;
            had.went = matches!(it.stage, Stage::Sent(_)).then_some(now);
        }
        // One reads something else by then.
        let back = matches!(had.it.stage, Stage::Holds(_) | Stage::Goes)
            && (it.stage == Stage::Unknown || it.stage == Stage::Draft && !it.wrong.is_empty());
        had.it = Wrote { says, ..it };
        if back {
            let words = words::did_not_go(&had.it);
            self.say_note(&words);
        }
    }

    /// All that this computer has. The question tells which of them it could know.
    pub(crate) fn letters_look(&mut self, on: HostId, asked: u64, all: Vec<Wrote>, clock: Ms) {
        let ids: Vec<_> = all.iter().map(|it| it.id).collect();
        let was = self.writes.all.clone();
        for it in all {
            self.letter_in(on, it, clock);
        }
        let name = self.came_at(on).map(|h| self.nick(h)).unwrap_or_default();
        for it in self.writes.all.iter_mut().filter(|it| it.on == on) {
            if it.broke.take_if(|since| *since < asked).is_some() && it.it.stage == Stage::Draft {
                it.missed = true;
                if ids.contains(&it.it.id) {
                    it.wrong = words::did_not_arrive(&name);
                } else {
                    // One that went is not named any more after a while. Its words stay here.
                    (it.it.stage, it.typed) = (Stage::Unknown, None);
                    it.wrong.clear();
                }
            }
        }
        self.writes.all.retain(|it| {
            let gone = it.on == on && it.kept.is_some_and(|since| since < asked) && !ids.contains(&it.it.id);
            // What one still writes in is not taken from under the hands.
            !gone || it.typed.is_some() || it.asks.is_some() || it.is_lost()
        });
        self.letters_here(false);
        self.writes.all.sort_by_key(|it| (it.it.at != 0, -it.it.at));
        if self.writes.all.len() != was.len() || self.writes.all.iter().zip(&was).any(|(a, b)| a.it != b.it) {
            self.show(Show::Control);
        }
    }

    pub(crate) fn letter_did(&mut self, on: HostId, ask: u64, id: Uuid, did: Did, got: Result<GotBrain, No>) {
        let (now, asks) = (self.now, self.asks);
        let Some(had) = self.letter_mut(id) else { return };
        had.asks.take_if(|it| it.0 == ask);
        let again = had.again.take_if(|_| did == Did::Begins);
        let (mut soon, mut stays) = (false, false);
        match got {
            Ok(GotBrain::Letter(mut it)) if did == Did::Begins => {
                let sends = had.sends();
                // What was typed meanwhile stands over what it brings.
                let mut typed = std::mem::take(&mut had.it.says);
                // Nobody changed this since it was asked once more: what its engine says of it is the newer one.
                if let Some(was) = again.filter(|_| !sends) {
                    for (now, was) in [(&mut typed.to, was.to), (&mut typed.cc, was.cc), (&mut typed.bcc, was.bcc)] {
                        if *now == was {
                            now.clear();
                        }
                    }
                }
                // One that is asked again had them already.
                if !typed.text.is_empty() && it.begins == Begins::Forward && had.begins {
                    it.says.text.insert_str(0, &typed.text);
                } else if !typed.text.is_empty() {
                    it.says.text = typed.text;
                }
                for (new, typed) in
                    [(&mut it.says.to, typed.to), (&mut it.says.cc, typed.cc), (&mut it.says.bcc, typed.bcc)]
                {
                    if !typed.is_empty() {
                        *new = typed;
                    }
                }
                if !typed.subject.is_empty() {
                    it.says.subject = typed.subject;
                }
                had.typed = had.typed.map(|_| now);
                (had.begins, had.turn, had.it) = (false, had.turn + 1, *it);
                had.wrong.clear();
                // It goes by itself only to whom one would think. Another address is seen first.
                if had.soon.take().is_some() {
                    soon = had.it.lacks.is_empty() && had.it.elsewhere.is_empty() && !had.it.says.to.is_empty();
                    stays = !soon;
                }
                for path in std::mem::take(&mut had.waits) {
                    self.does_letter(DoLetter::File { id, path, gift: false });
                }
            }
            // Other words than those that went. They are no letter that was sent.
            Ok(GotBrain::Letter(it))
                if did == Did::Sends
                    && matches!(it.stage, Stage::Sent(_))
                    && had.it.stage == Stage::Unknown
                    && had.pressed.as_ref().is_some_and(|it| *it != had.it.says) =>
            {
                had.missed = true;
                had.wrong = words::FIRST_ONE_WENT.into();
                let words = words::of_letter(&had.it, &had.wrong);
                self.say_note(&words);
            }
            Ok(GotBrain::Letter(it)) => {
                had.kept = Some(asks);
                // Its computer has the words now. That a press on Send did not arrive stays said.
                if did != Did::Rest && !had.missed {
                    had.wrong.clear();
                }
                let clock = if let Stage::Holds(_) = it.stage { it.at } else { now };
                self.letter_in(on, *it, clock);
            }
            // It was dropped.
            Ok(_) => {}
            Err(no) if did == Did::Sends && no.words == nova_model::BROKE => self.send_broke(id),
            // It went with the words of the press on Send, and says so itself.
            Err(_) if did == Did::Keeps && !had.is_draft() => {}
            Err(no) => match did {
                Did::Begins => {
                    stays = had.soon.take().is_some();
                    had.wrong = no.words;
                    had.typed = had.typed.map(|_| now + LATER);
                }
                // The words of that press are nowhere but here.
                Did::Sends => {
                    (had.wrong, had.missed) = (no.words, true);
                    had.typed = (!had.is_lost()).then_some(now + PAUSE);
                    let words = words::of_letter(&had.it, &had.wrong);
                    self.say_note(&words);
                }
                Did::Keeps => (had.wrong, had.typed) = (no.words, Some(now + LATER)),
                Did::Rest => self.say_note(&no.words),
            },
        }
        if soon {
            self.asks_letter(id, Did::Sends);
        } else if stays {
            self.has_not_gone(id);
        }
        self.letters_here(false);
        self.show(Show::Control);
    }

    /// The line to this computer ended. A press on Send ends with it: hours later the letter can say something else.
    pub(crate) fn letters_lost(&mut self, on: HostId) {
        let sends = |it: &&Letter| it.on == on && it.sends();
        let lost: Vec<_> = self.writes.all.iter().filter(sends).map(|it| (it.it.id, it.asks)).collect();
        for (id, ask) in lost {
            ask.map(|it| self.asked.remove(&it.0));
            self.send_broke(id);
        }
        // The words that were on their way wait in the link. A line that is only being made is back in a moment.
        if self.came_at(on).is_some_and(|h| self.away(h)) {
            let wrong = self.keeps_letter_here(on);
            let waits = |it: &&mut Letter| it.on == on && it.asks.is_some() && !it.missed;
            self.writes.all.iter_mut().filter(waits).for_each(|it| it.wrong.clone_from(&wrong));
        }
        let soon = self.writes.all.iter_mut().filter(|it| it.on == on);
        let soon: Vec<_> = soon.filter_map(|it| it.soon.take().map(|_| it.it.id)).collect();
        soon.into_iter().for_each(|id| self.has_not_gone(id));
        self.letters_here(false);
    }

    /// What its computer does not know of a letter lies on this one, and only so long. `leaves`: also what is on its way,
    /// because this window will not hear whether it arrived.
    pub(crate) fn letters_here(&mut self, leaves: bool) {
        let here = |h: usize| self.hosts[h].reach == Reach::Here;
        let mut all = vec![];
        let lines: Vec<_> = self.writes.all.iter().map(|it| self.came_at(it.on).is_some_and(here)).collect();
        for (it, line) in self.writes.all.iter_mut().zip(lines) {
            let new = it.typed.is_some() || it.asks.is_some() || it.begins || it.perhaps;
            let has = it.it.says != Says::default() || !it.waits.is_empty();
            it.here = has && it.is_draft() && (it.is_lost() || new && (leaves || !line));
            if it.here {
                let Letter { on, begins, of, waits, pressed, .. } = it.clone();
                let (perhaps, pressed) = (line || it.perhaps, pressed.filter(|_| it.is_lost()));
                all.push(Here { on, it: it.it.clone(), begins, of, waits, perhaps, pressed });
            }
        }
        if all != self.writes.here {
            self.keep(PIECE.into(), Some(&all).filter(|it| !it.is_empty()), true);
            self.writes.here = all;
        }
    }

    pub(crate) fn read_letters(&mut self, bytes: &[u8]) -> bool {
        let Ok(all) = serde_json::from_slice::<Vec<Here>>(bytes) else { return false };
        self.writes.here.clone_from(&all);
        let now = self.now;
        self.writes.all.extend(all.into_iter().map(|Here { on, it, begins, of, waits, perhaps, pressed }| {
            let missed = pressed.is_some();
            let perhaps = perhaps && !begins && !missed;
            let (typed, kept) = ((!perhaps && !missed).then_some(now), (!begins).then_some(0));
            let of_it = Letter { missed, pressed, turn: 1, here: true, ..Letter::default() };
            Letter { on, it, begins, of, waits, perhaps, typed, kept, ..of_it }
        }));
        true
    }

    /// Send was pressed before one could see to whom it goes, and now one has to look.
    fn has_not_gone(&mut self, id: Uuid) {
        let words = self.letter(id).map(|it| words::of_letter(&it.it, "It has not gone. Look to whom it goes."));
        words.into_iter().for_each(|it| self.say_note(&it));
    }

    fn send_broke(&mut self, id: Uuid) {
        let on = self.letter(id).and_then(|it| self.came_at(it.on)).map(|h| self.nick(h)).unwrap_or_default();
        let (asks, now) = (self.asks, self.now);
        let Some(it) = self.letter_mut(id) else { return };
        (it.asks, it.broke, it.wrong) = (None, Some(asks), words::line_broke(&on));
        // The words of that press as well are perhaps nowhere but here.
        it.typed = Some(now + LATER);
        let words = words::of_letter(&it.it, &it.wrong);
        self.say_note(&words);
        self.show(Show::Control);
    }

    /// It is asked again to whom it goes.
    pub fn begin_again(&mut self, id: Uuid) {
        if let Some(it) = self.letter_mut(id).filter(|it| !it.begins) {
            it.again = Some(it.it.says.clone());
            // Its engine sees by them whether the person named somebody else.
            if it.typed.is_some() {
                self.asks_letter(id, Did::Keeps);
            }
        }
        self.asks_letter(id, Did::Begins);
        self.show(Show::Control);
    }

    /// When something of them is due. Call `writing_turn` then.
    pub fn writing_due(&self) -> Option<Ms> {
        let one = |it: &Letter| {
            let lost = it.asks.is_some_and(|ask| !self.asked.contains_key(&ask.0));
            let typed = it.typed.filter(|_| it.asks.is_none());
            let went = it.went.map(|at| at + SAID);
            [lost.then_some(self.now), typed, went].into_iter().flatten().min()
        };
        self.writes.all.iter().filter_map(one).min()
    }

    pub fn writing_turn(&mut self) {
        let now = self.now;
        for n in 0..self.writes.all.len() {
            let Some((ask, did)) = self.writes.all[n].asks.filter(|ask| !self.asked.contains_key(&ask.0)) else {
                continue;
            };
            // The line broke. When it is back the next look says what its engine heard of it.
            let wrong = self.keeps_letter_here(self.writes.all[n].on);
            let it = &mut self.writes.all[n];
            debug_assert!(it.asks == Some((ask, did)));
            it.asks = None;
            let stays = it.soon.take().is_some();
            if !it.missed {
                it.wrong = wrong;
            }
            if did == Did::Keeps || it.it.says != Says::default() {
                it.typed = Some(now + LATER);
            }
            if stays {
                self.has_not_gone(self.writes.all[n].it.id);
            }
        }
        for it in &mut self.writes.all {
            it.went.take_if(|at| *at + SAID <= now);
        }
        self.keeps_letters(false);
        self.letters_here(false);
        self.show(Show::Control);
    }

    /// Tells the engines what they do not have yet. `all`: also what was typed just now.
    pub(crate) fn keeps_letters(&mut self, all: bool) {
        let now = self.now;
        let due = |it: &&Letter| it.asks.is_none() && it.typed.is_some_and(|at| all || at <= now);
        let did = |it: &Letter| (it.it.id, if it.begins { Did::Begins } else { Did::Keeps });
        let ids: Vec<_> = self.writes.all.iter().filter(due).map(did).collect();
        ids.into_iter().for_each(|(id, did)| self.asks_letter(id, did));
    }
}
