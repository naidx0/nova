//! What the person said and nobody has read stands at the box and not in the talk, in the order in which it goes. There its
//! words are changed in place. Nobody reads it meanwhile, and only the person ends that: `nova_model::waiting`.

use nova_model::{
    Act, Body, DoWaiting, Item, ItemId, Ms, Pick, Sent, ThingId,
    parts::Back,
    rooms::{Chosen, moves},
    waiting::{Held, SILENT, Words},
};

use serde::{Deserialize, Serialize};

use crate::acts::is_there;
use crate::chat::{Chat, State};
use crate::{Desk, Show, words};

/// One line of them.
#[derive(Clone, Debug, PartialEq)]
pub struct Waits<'a> {
    pub item: ItemId,
    pub text: &'a str,
    pub files: &'a [String],
    pub pick: Option<&'a Pick>,
    /// What there is to know of it beside its words.
    pub note: Option<String>,
    /// The same without the command that it names, which can be as long as a page.
    pub short: Option<&'static str>,
    /// It is in the turn already, and not read as far as anybody knows.
    pub there: bool,
    /// It went into the work, so it stands there as one that was sent. The others wait for the end of it.
    pub sent: bool,
    /// It can still be changed and taken away.
    pub changes: bool,
    /// "Send now".
    pub now: bool,
    /// It is being changed here.
    pub edit: Option<&'a Words>,
}

/// A message that is being changed in this window.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Edit {
    pub item: ItemId,
    pub words: Words,
    /// Only on the disk, too: whom one chose in these words.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub chosen: Vec<Chosen>,
    /// What its computer has heard of it, and when.
    #[serde(skip)]
    told: Option<(Words, Ms)>,
}

/// What becomes of one that was taken away, when its agent has said whether it read it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Undo {
    Can,
    /// It had new words that did not go yet. Those come into the box.
    New(Words),
    /// The person pressed it before that.
    Wants,
    /// A stop took it away, and its new words are in the box.
    Never,
}

fn is_same(it: &Waits, words: &Words) -> bool {
    it.text == words.text && it.files == words.files && it.pick == words.pick.as_ref()
}

/// So long after the last letter its computer hears the draft, and at least so often that the person is still there.
const TELLS: Ms = 700;
const AGAIN: Ms = SILENT / 3;
/// An engine that has a message hands it over right behind that. So long after it one that still waits says so.
const GOES: Ms = 1_000;
/// The same when nothing at all came back from its engine.
const SILENT_LINE: Ms = 10_000;

impl Desk {
    /// In the order in which they go.
    pub fn said_waiting(&self, thing: ThingId) -> Vec<Waits<'_>> {
        let Some(chat) = self.chat(thing) else { return vec![] };
        let held = self.thing(thing).and_then(|it| it.waiting.held.as_deref());
        let mut all: Vec<_> = chat.listed().iter().filter_map(|id| self.one_waits(thing, chat, held, *id)).collect();
        // What goes into the work is read before what waits for its end.
        all.sort_by_key(|it| !it.sent);
        all
    }

    /// It goes into the turn that runs, so it stands there as sent from now on. One whose agent takes nothing meanwhile waits.
    pub(crate) fn goes_in(&mut self, thing: ThingId, item: ItemId) {
        if self.thing(thing).is_some_and(nova_model::Thing::busy) && self.takes_at_work(thing) {
            // One that its engine has already is only handed over.
            let has = self.chat(thing).is_some_and(|it| it.item(item).is_some());
            self.goes_in.push((thing, item, self.now + if has { GOES } else { SILENT_LINE }));
        }
    }

    /// Its engine has these. From then on it says soon whether they wait.
    pub(crate) fn goes_in_heard(&mut self, items: &[Item]) {
        let until = self.now + GOES;
        for it in self.goes_in.iter_mut().filter(|it| items.iter().any(|item| item.id == it.1)) {
            it.2 = it.2.min(until);
        }
    }

    /// Whether who works there takes words before the end of the turn.
    pub fn takes_at_work(&self, thing: ThingId) -> bool {
        self.can_at_work(thing).is_some_and(|can| can.steer)
    }

    pub(crate) fn goes_in_due(&self) -> Option<Ms> {
        self.goes_in.iter().map(|it| it.2).min()
    }

    /// The time went on.
    pub(crate) fn goes_in_over(&mut self) {
        let over: Vec<_> = self.goes_in.extract_if(.., |it| it.2 <= self.now).collect();
        over.into_iter().for_each(|it| self.show(Show::Box(it.0)));
    }

    fn one_waits<'a>(
        &'a self,
        thing: ThingId,
        chat: &'a Chat,
        held: Option<&'a Held>,
        id: ItemId,
    ) -> Option<Waits<'a>> {
        let typed = chat.typed_here(id);
        let item = typed.map(|it| &it.item).or_else(|| chat.item(id))?;
        let Body::Said(said) = &item.body else { return None };
        let edit = self.edits.get(&thing).filter(|it| it.item == id).map(|it| &it.words);
        let there = is_there(item);
        let can = chat.hears.can.unwrap_or_default();
        let first = chat.listed().first() == Some(&id);
        // `at` is by the clock of its computer. With another one here this says it too long or too short, and no more than
        // that: whether somebody may change it only its computer decides, by its own.
        let elsewhere = held.is_some_and(|it| it.item == id && it.by != self.me && self.now - it.at < SILENT);
        let sending = self.is_sending(thing, id);
        // It was wanted back, and its agent has not said yet whether it read it.
        let gone = self.wants_back.contains(&id);
        let changes = !elsewhere && !gone && (!there || can.take_back || can.leaves_out);
        let after = chat.keeps_waiting().filter(|_| there);
        let away = matches!(typed.map(|it| &it.state), Some(State::Comes | State::Away(_) | State::Lost(..)));
        let goes = !there && !away && !elsewhere && !gone && edit.is_none();
        let goes = goes && self.goes_in.iter().any(|it| it.1 == id && self.now < it.2);
        let next = said.pick.as_ref().filter(|_| !there).and_then(|it| self.answers_next(thing, it));
        let goes = goes && next.is_none();
        let mut short = None;
        let mut names = |says: String| {
            short = Some(words::AFTER_STEP);
            Some(says)
        };
        let note = match typed.map(|it| &it.state) {
            Some(State::Away(name) | State::Lost(name, _)) => Some(words::waits_for(name)),
            _ if elsewhere => Some(words::CHANGED_ELSEWHERE.into()),
            _ if edit.is_some() && !self.thing(thing).is_some_and(nova_model::Thing::busy) => {
                Some(words::WAITS_FOR_YOU.into())
            }
            _ if edit.is_none() && held.is_some_and(|it| it.item == id && !it.done) => {
                Some(words::WERE_CHANGING.into())
            }
            _ if let Some(call) = after => names(words::reads_after(&words::short(&call.tool, &call.target))),
            _ if there || goes => Some(words::SENT.into()),
            _ if sending || edit.is_some() => None,
            _ if next.is_some() => next,
            // Of those behind it that says nothing new.
            _ if first => {
                chat.holding().and_then(|call| names(words::waits_behind(&words::short(&call.tool, &call.target))))
            }
            _ => None,
        };
        // Said here with new words, and its computer has not answered yet, or its agent has the old ones.
        let agreed = held.filter(|it| it.item == id && !it.read).and_then(Held::agreed);
        let kept = self.kept_here(thing, id).or(agreed);
        Some(Waits {
            item: id,
            text: kept.map_or(&said.text, |it| &it.text),
            files: kept.map_or(&said.files, |it| &it.files),
            pick: kept.and_then(|it| it.pick.as_ref()).or(said.pick.as_ref()),
            note,
            short,
            there,
            sent: there || goes,
            changes,
            now: typed.is_none() && said.sent != Sent::NotSent && !sending && !gone && (!there || after.is_some()),
            edit,
        })
    }

    fn kept_here(&self, thing: ThingId, id: ItemId) -> Option<&Words> {
        let kept = self.slips.get(&thing.0)?.waits().filter_map(|it| match &it.act {
            Act::Waiting { does: DoWaiting::Keep { item, words, .. }, .. } if *item == id => Some(words),
            _ => None,
        });
        kept.last()
    }

    /// What the person made of it that is not in it yet: typed here, kept, or typed in a window that is gone. Whoever takes
    /// the message away has to give these back.
    fn new_words(&self, thing: ThingId, item: ItemId) -> Option<Words> {
        let gone = |it: &Held| it.done || it.by == self.me || self.now - it.at >= SILENT;
        let held = self.thing(thing).and_then(|it| it.waiting.held.as_deref());
        let held = held.filter(|it| it.item == item && gone(it)).map(|it| &it.draft);
        let edit = self.edits.get(&thing).filter(|it| it.item == item).map(|it| &it.words);
        let new = edit.or(self.kept_here(thing, item)).or(held)?;
        let said =
            self.chat(thing).and_then(|chat| chat.typed_here(item).map(|it| &it.item).or_else(|| chat.item(item)));
        let same =
            matches!(said.map(|it| &it.body), Some(Body::Said(it)) if it.text == new.text && it.files == new.files);
        let empty = new.text.trim().is_empty() && new.files.is_empty();
        (!same && !empty).then(|| new.clone())
    }

    /// The message that is being changed here in this session.
    pub fn edits(&self, thing: ThingId) -> Option<(ItemId, &Words)> {
        self.edits.get(&thing).map(|it| (it.item, &it.words))
    }

    fn does(&mut self, thing: ThingId, does: DoWaiting) {
        self.act(thing.0, Act::Waiting { thing, does });
        self.show(Show::Box(thing));
    }

    /// A press on it. One that was being changed there already is done with that. False: that cannot be. In somebody else's
    /// room it comes back into the box instead.
    pub fn edit(&mut self, thing: ThingId, item: ItemId) -> bool {
        if self.edits.get(&thing).is_some_and(|it| it.item == item) {
            return true;
        }
        let Some(it) = self.said_waiting(thing).into_iter().find(|it| it.item == item) else { return false };
        if !it.changes {
            let why = it.note.unwrap_or_default();
            self.say_note(&why);
            return false;
        }
        if self.is_guest(thing) {
            self.take_back(thing, item);
            return true;
        }
        let mut words = Words { text: it.text.into(), files: it.files.to_vec(), pick: it.pick.cloned() };
        // Somebody began it in a window that is gone.
        if let Some(held) = self.thing(thing).and_then(|it| it.waiting.held.as_deref()).filter(|it| it.item == item) {
            words = held.draft.clone();
        }
        // Its computer keeps one at a time from being read, and the one before may not be back from its agent yet.
        let other = self.holds_other(thing, item);
        self.keep_edit(thing);
        if other || self.waits_for_other(thing, item) {
            self.say_note(words::ONE_AT_A_TIME);
            return false;
        }
        // Its computer has one place for words that are in no message.
        if let Some(late) = self.late_goes(thing, false) {
            self.late_back(thing, &late);
            self.say_note(words::WAS_READ);
        }
        self.edits.insert(thing, Edit { item, words, chosen: vec![], told: None });
        self.keep_edits(thing);
        self.tell_edits();
        self.show(Show::Box(thing));
        true
    }

    /// New words for a message that was read before they could go, and whose window is gone. They are in no message and in no
    /// box, so they stand in the list until the person sends them or takes them away.
    pub fn changed_late(&self, thing: ThingId) -> Option<&Words> {
        let it = self.thing(thing)?;
        let held = it.waiting.held.as_deref()?;
        let said = self.chat(thing).and_then(|chat| chat.item(held.item)).and_then(|it| match &it.body {
            Body::Said(said) => Some(said),
            _ => None,
        });
        // After a turn that was cut off nobody will say any more whether it was read.
        let read = held.read || said.is_some_and(|said| said.sent == Sent::Unsure) && !it.busy();
        let new = said.is_none_or(|it| it.text != held.draft.text || it.files != held.draft.files);
        // What this window changes itself goes into its box: `read_meanwhile`.
        let here = held.by == self.me && said.is_some();
        (read && new && !here && !self.is_waiting_for(thing, held.item)).then_some(&held.draft)
    }

    /// They go, as a message of their own, or away. What they were, for an Undo.
    pub fn late_goes(&mut self, thing: ThingId, goes: bool) -> Option<Words> {
        let words = self.changed_late(thing)?.clone();
        let item = self.thing(thing)?.waiting.held.as_ref()?.item;
        self.does(thing, DoWaiting::TooLate { item, goes });
        self.late.insert(thing, item);
        Some(words)
    }

    /// The Undo of that: they are in the box.
    pub fn late_back(&mut self, thing: ThingId, words: &Words) {
        let item = self.late.get(&thing).copied().unwrap_or_default();
        self.back_in_box(thing, item, words);
    }

    /// Another one that waits is held, and not by what is being changed in this window.
    fn holds_other(&self, thing: ThingId, item: ItemId) -> bool {
        let Some(held) = self.thing(thing).and_then(|it| it.waiting.held.as_deref()) else { return false };
        let mine = self.edits.get(&thing).is_some_and(|it| held.item == it.item || held.was == Some(it.item));
        let waits = self.chat(thing).is_some_and(|it| it.listed().contains(&held.item));
        held.item != item && waits && (held.done || !mine)
    }

    /// Done here with another one that its agent has: it stays held until that has said whether it was read.
    fn waits_for_other(&self, thing: ThingId, item: ItemId) -> bool {
        let Some(chat) = self.chat(thing) else { return false };
        let mut there = chat.listed().iter().filter(|id| **id != item && chat.item(**id).is_some_and(is_there));
        there.any(|id| self.is_waiting_for(thing, *id))
    }

    /// Somebody else was quicker, or its computer is too old to know of this, so nothing keeps it from being read. What was
    /// typed is in the box. When it was read already, `read_meanwhile` says so. `why`: it takes no change at all.
    pub(crate) fn hold_refused(&mut self, thing: ThingId, item: ItemId, why: Option<&str>) {
        let held = self.thing(thing).and_then(|it| it.waiting.held.as_deref());
        if !held.map_or(why.is_some(), |it| it.item != item || it.by != self.me) {
            return;
        }
        let Some(Edit { words, .. }) = self.edits.get(&thing).filter(|it| it.item == item).cloned() else { return };
        self.edit_ends(thing);
        let as_it_was = self.said_waiting(thing).iter().any(|it| it.item == item && is_same(it, &words));
        if as_it_was {
            self.say_note(why.unwrap_or(words::ONE_AT_A_TIME));
        } else {
            self.back_in_box(thing, item, &words);
            self.say_note(why.unwrap_or(words::NOT_KEPT));
        }
    }

    /// From the box to the last of them, and from each to the one before or behind it. False: there is none.
    pub fn edit_next(&mut self, thing: ThingId, down: bool) -> bool {
        let now = self.edits.get(&thing).map(|it| it.item);
        // What was given to a card is changed in the card.
        let writes = |it: &Waits| it.changes && Back::read(it.text).is_none();
        let all: Vec<_> = self.said_waiting(thing).into_iter().filter(writes).map(|it| it.item).collect();
        let at = now.and_then(|now| all.iter().position(|it| *it == now)).unwrap_or(all.len());
        let to = if down { Some(at + 1) } else { at.checked_sub(1) };
        to.and_then(|at| all.get(at)).is_some_and(|it| self.edit(thing, *it))
    }

    /// What is typed, chosen or taken away in it.
    pub fn edited(&mut self, thing: ThingId, change: impl FnOnce(&mut Words)) {
        if let Some(it) = self.edits.get_mut(&thing) {
            change(&mut it.words);
            self.keep_edits(thing);
            self.show(Show::Box(thing));
        }
    }

    /// Its computer does not hear of the change now, so nobody but this window knows the words.
    pub(crate) fn only_here(&self, thing: ThingId) -> Option<&Edit> {
        let it = self.edits.get(&thing)?;
        (!self.reaches(thing) || self.never_said(thing, it.item).is_some()).then_some(it)
    }

    /// The same, or its computer has not heard the last letters yet. After a restart these are in the box, when they are new.
    pub(crate) fn untold(&self, thing: ThingId) -> Option<&Edit> {
        let it = self.edits.get(&thing)?;
        // It is on its way until the answer is here.
        let goes =
            |s: &crate::acts::Sending| matches!(&s.act, Act::Waiting { does: DoWaiting::Hold { .. }, .. }) && !s.done;
        let goes = self.slips.get(&thing.0).is_some_and(|slip| slip.acts.iter().any(goes));
        let told = !goes && it.told.as_ref().is_some_and(|(words, _)| *words == it.words);
        (self.only_here(thing).is_some() || !told && self.new_words(thing, it.item).is_some()).then_some(it)
    }

    /// "Send now" sends what is said there. Words that were typed for it in a window that is gone come into the box.
    pub(crate) fn sent_as_it_was(&mut self, thing: ThingId, item: ItemId) {
        let held =
            self.thing(thing).and_then(|it| it.waiting.held.as_deref()).is_some_and(|it| it.item == item && !it.done);
        let kept = self.kept_here(thing, item).is_some();
        if let Some(words) = self.new_words(thing, item).filter(|_| held && !kept) {
            self.back_in_box(thing, item, &words);
        }
    }

    /// They are written down as what stands in the box is.
    fn keep_edits(&mut self, thing: ThingId) {
        if self.untold(thing).is_some() {
            self.slip(thing);
        }
    }

    fn edit_ends(&mut self, thing: ThingId) -> Option<Edit> {
        if self.slips.contains_key(&thing.0) {
            self.typing.insert(thing.0);
        }
        self.edits.remove(&thing)
    }

    /// When its computer is to hear of each edit. One that never left here is held by nobody but this window.
    fn edits_told(&self) -> impl Iterator<Item = (ThingId, Ms)> {
        let hears = |(thing, _): &(&ThingId, &Edit)| self.only_here(**thing).is_none();
        self.edits.iter().filter(hears).map(|(thing, it)| {
            let at = it.told.as_ref();
            (*thing, at.map_or(self.now, |(words, at)| at + if *words == it.words { AGAIN } else { TELLS }))
        })
    }

    pub(crate) fn edits_due(&self) -> Option<Ms> {
        self.edits_told().map(|it| it.1).min()
    }

    /// Its computer hears what is typed so far, and that somebody is still at it.
    pub(crate) fn tell_edits(&mut self) {
        let due: Vec<_> = self.edits_told().filter(|it| it.1 <= self.now).map(|it| it.0).collect();
        for thing in due {
            if self.slips.contains_key(&thing.0) {
                self.typing.insert(thing.0);
            }
            let Some(it) = self.edits.get_mut(&thing) else { continue };
            it.told = Some((it.words.clone(), self.now));
            let (item, draft) = (it.item, it.words.clone());
            self.act(thing.0, Act::Waiting { thing, does: DoWaiting::Hold { item, by: self.me, draft } });
        }
    }

    /// Done: it goes with these words, and unchanged as it was. False: it was emptied, so it is gone and can be undone.
    pub fn keep_edit(&mut self, thing: ThingId) -> bool {
        let Some(Edit { item, words, told, .. }) = self.edit_ends(thing) else { return true };
        if words.text.trim().is_empty() && words.files.is_empty() {
            // Emptied on purpose, so Undo brings what it was before.
            return !self.removes(thing, item, None);
        }
        if self.said_waiting(thing).iter().any(|it| it.item == item && is_same(it, &words)) {
            self.lets_go(thing, item, told.is_some());
            return true;
        }
        if !self.never_left(thing, item, &words) {
            if told.is_none() {
                // Its computer was away all the time. It takes new words only for one that is held.
                self.does(thing, DoWaiting::Hold { item, by: self.me, draft: words.clone() });
            }
            self.does(thing, DoWaiting::Keep { item, by: self.me, words });
        }
        true
    }

    /// Done, and it stays as it was.
    pub fn let_go(&mut self, thing: ThingId) {
        if let Some(Edit { item, told, .. }) = self.edit_ends(thing) {
            self.lets_go(thing, item, told.is_some());
        }
    }

    fn lets_go(&mut self, thing: ThingId, item: ItemId, told: bool) {
        if told {
            self.does(thing, DoWaiting::LetGo { item, by: self.me });
        }
        self.leaves_now(thing);
        self.show(Show::Box(thing));
    }

    /// It waited here for the end of the change: see `hand_over`.
    fn leaves_now(&mut self, thing: ThingId) {
        if let Some(h) = self.host_of(thing.0) {
            self.hand_over(h);
        }
    }

    /// Its computer is away and has not heard of it, so it is changed right here.
    fn never_left(&mut self, thing: ThingId, item: ItemId, words: &Words) -> bool {
        let Some(slip) = self.slips.get_mut(&thing.0) else { return false };
        let Some(it) =
            slip.acts.iter_mut().find(|it| !it.left && matches!(it.act, Act::Say { item: of, .. } if of == item))
        else {
            return false;
        };
        let Act::Say { text, files, pick, chosen, by_hand, .. } = &mut it.act else { return false };
        moves(chosen, text, &words.text, None);
        // Nobody knows how the new ones came there.
        by_hand.clear();
        (text.clone_from(&words.text), files.clone_from(&words.files));
        if words.pick.is_some() {
            pick.clone_from(&words.pick);
        }
        self.keep_slip(thing.0, true);
        self.overlay(thing.0);
        self.leaves_now(thing);
        self.show(Show::Box(thing));
        true
    }

    /// Away with it, and `undo_removed` brings it back. False: its words come into the box.
    pub fn remove(&mut self, thing: ThingId, item: ItemId) -> bool {
        let new = self.new_words(thing, item);
        self.removes(thing, item, new)
    }

    fn removes(&mut self, thing: ThingId, item: ItemId, new: Option<Words>) -> bool {
        if self.edits.get(&thing).is_some_and(|it| it.item == item) {
            self.edit_ends(thing);
        }
        // Its row can still be the one that was typed here when its computer has it already.
        let here = self.never_said(thing, item).is_some();
        // A guest has no place to put it back to: it comes into the box.
        let undo = !here && !self.is_guest(thing);
        if undo {
            self.removed.push((thing, item, new.map_or(Undo::Can, Undo::New)));
        }
        self.take_back(thing, item);
        self.leaves_now(thing);
        self.show(Show::Box(thing));
        undo
    }

    /// The one that was removed last from this session waits again, where it stood.
    pub fn undo_removed(&mut self, thing: ThingId) {
        // Those that are wanted again already wait for their agent.
        let can = |it: &(ThingId, ItemId, Undo)| it.0 == thing && matches!(it.2, Undo::Can | Undo::New(_));
        let Some(at) = self.removed.iter().rposition(can) else { return };
        let item = self.removed[at].1;
        if let Undo::New(words) = std::mem::replace(&mut self.removed[at].2, Undo::Never) {
            return self.back_in_box(thing, item, &words);
        }
        if self.wants_back.contains(&item) || self.is_sending(thing, item) {
            // Its agent has not said yet whether it read it.
            self.removed[at].2 = Undo::Wants;
        } else {
            self.removed.remove(at);
            self.does(thing, DoWaiting::Back { item });
        }
    }

    /// It is back from its agent, or was left out. Whether that is said already, because the person removed it.
    pub(crate) fn is_removed(&mut self, thing: ThingId, item: ItemId) -> bool {
        let Some(at) = self.removed.iter().position(|it| it.1 == item) else { return false };
        if self.removed[at].2 == Undo::Wants {
            self.removed.remove(at);
            self.does(thing, DoWaiting::Back { item });
        }
        true
    }

    /// A stop puts all that waits back into the box, and of the one that is being changed the new words.
    /// Those that its computer has: they are to come back from there.
    pub(crate) fn all_back(&mut self, thing: ThingId) -> Vec<ItemId> {
        let mut left = vec![];
        let listed = self.chat(thing).map(|it| it.listed().to_vec()).unwrap_or_default();
        let mut all = self.chat(thing).map(Chat::unread).unwrap_or_default();
        // Those that never left are in no turn that its computer knows of.
        let here: Vec<_> = listed.iter().copied().filter(|it| self.never_said(thing, *it).is_some()).collect();
        all.extend(here);
        all.extend(self.just_left(thing));
        // The last one first: each goes above what stands in the box.
        all.sort_by_key(|it| std::cmp::Reverse(listed.iter().position(|id| id == it)));
        for item in all {
            let edit = self.edits.get(&thing).filter(|it| it.item == item).map(|it| it.words.clone());
            if edit.is_some() {
                self.edit_ends(thing);
            }
            if let Some(words) = edit.or_else(|| self.new_words(thing, item)) {
                self.back_in_box(thing, item, &words);
                if let Some(at) = self.never_said(thing, item) {
                    // It never left, and its old words are nowhere else but here.
                    let acts = self.slips.get_mut(&thing.0).map(|it| &mut it.acts);
                    if let Some(old) = acts.map(|it| it.remove(at)) {
                        self.acts.remove(&old.id);
                    }
                    self.overlay(thing.0);
                } else {
                    // Its old words are in no box, and no Undo is about it.
                    self.removed.push((thing, item, Undo::Never));
                    self.take_back(thing, item);
                    left.push(item);
                }
            } else {
                self.take_back(thing, item);
                left.push(item);
            }
        }
        left
    }

    /// What the person said into the turn that runs, and its computer has not shown yet that it has it.
    fn just_left(&self, thing: ThingId) -> Vec<ItemId> {
        let Some((chat, slip)) = self.chat(thing).filter(|it| it.has_turn()).zip(self.slips.get(&thing.0)) else {
            return vec![];
        };
        let back = |id: ItemId| slip.acts.iter().any(|it| matches!(it.act, Act::TakeBack { item } if item == id));
        let left = slip.acts.iter().filter(|it| it.left && it.no.is_none()).filter_map(|it| match it.act {
            Act::Say { item, .. } => Some(item),
            _ => None,
        });
        left.filter(|id| chat.item(*id).is_none() && !back(*id)).collect()
    }

    /// Until then the window that changes a message there may still say something.
    pub(crate) fn is_changed_until(&self, thing: &nova_model::Thing) -> Option<Ms> {
        let held =
            thing.waiting.held.as_ref().filter(|it| !it.done && !it.read && !self.edits.contains_key(&thing.id))?;
        Some(held.at + SILENT)
    }

    /// The message that somebody was changing goes: as it was, or with what they had typed.
    pub fn goes_changed(&mut self, thing: ThingId, with: bool) {
        let Some(Held { item, draft, .. }) = self.thing(thing).and_then(|it| it.waiting.held.as_deref()).cloned()
        else {
            return;
        };
        let by = self.me;
        if with {
            self.does(thing, DoWaiting::Hold { item, by, draft: draft.clone() });
            self.does(thing, DoWaiting::Keep { item, by, words: draft });
        } else {
            self.does(thing, DoWaiting::LetGo { item, by });
        }
    }

    /// Only the person themselves moves and joins what waits, and no guest.
    pub fn moves_waiting(&self, thing: ThingId) -> bool {
        !self.is_guest(thing)
    }

    /// It goes at this place among those that are not in the turn yet.
    pub fn place_waiting(&mut self, thing: ThingId, item: ItemId, at: usize) {
        if !self.moves_waiting(thing) {
            return;
        }
        let mut items: Vec<_> = self.said_waiting(thing).into_iter().filter(|it| !it.there).map(|it| it.item).collect();
        let Some(was) = items.iter().position(|it| *it == item) else { return };
        let at = at.min(items.len() - 1);
        if was != at {
            let it = items.remove(was);
            items.insert(at, it);
            self.does(thing, DoWaiting::Order { items });
        }
    }

    pub fn step_waiting(&mut self, thing: ThingId, item: ItemId, down: bool) {
        let mut all = self.said_waiting(thing).into_iter().filter(|it| !it.there).map(|it| it.item);
        if let Some(at) = all.position(|it| it == item) {
            self.place_waiting(thing, item, if down { at + 1 } else { at.saturating_sub(1) });
        }
    }

    /// The one that it would be joined with: both are said to the same one, and neither is in the turn or being changed.
    pub fn joins(&self, thing: ThingId, item: ItemId) -> Option<ItemId> {
        if !self.moves_waiting(thing) {
            return None;
        }
        let all = self.said_waiting(thing);
        let at = all.iter().position(|it| it.item == item)?;
        let (one, before) = (&all[at], &all[at.checked_sub(1)?]);
        // With other words in it a card does not know what was given to it any more.
        let free = |it: &Waits| !it.there && it.changes && it.now && it.edit.is_none() && Back::read(it.text).is_none();
        (free(one) && free(before) && one.pick == before.pick).then_some(before.item)
    }

    pub fn join_waiting(&mut self, thing: ThingId, item: ItemId) {
        if let Some(with) = self.joins(thing, item) {
            self.does(thing, DoWaiting::Join { item, with });
        }
    }

    /// A message was read, or taken away elsewhere, while its words were being changed here. The new ones stand in the box.
    pub(crate) fn read_meanwhile(&mut self) {
        let mut all = vec![];
        for chat in &self.chats {
            let thing = chat.thing;
            let held = self.thing(thing).and_then(|it| it.waiting.held.as_deref()).filter(|it| it.by == self.me);
            let edit = self.edits.get(&thing);
            let Some(item) = edit.map(|it| it.item).or(held.map(|it| it.item)) else { continue };
            // Nobody changes it any more: the person removed it, or a stop put its words into the box.
            if edit.is_none() && self.removed.iter().any(|it| it.1 == item) {
                continue;
            }
            let Some(Body::Said(said)) = chat.item(item).map(|it| &it.body) else { continue };
            // Its agent was told to leave it out, and the hold went on to the message that has its words now.
            if said.left_out {
                if let Some(new) = held.filter(|it| edit.is_some() && it.item != item && !it.done) {
                    all.push((thing, new.item, None));
                }
                continue;
            }
            if matches!(said.sent, Sent::Taken | Sent::TakenBack | Sent::Unsure) && !self.is_waiting_for(thing, item) {
                let held = held.filter(|it| it.item == item).map(|it| &it.draft);
                let words = edit.map(|it| &it.words).or(held).cloned().unwrap_or_default();
                // Another window sent them while this one slept.
                let went = |i: &Item| {
                    let is = |it: &nova_model::Said| it.by == nova_model::Who::Me && it.text == words.text;
                    i.id != item
                        && matches!(&i.body, Body::Said(it) if is(it) && it.files == words.files && it.sent != Sent::TakenBack)
                };
                let went = held.is_none() && chat.newest().take_while(|i| i.id != item).any(went);
                // Nothing was changed, or only until Escape. So there is nothing to give back.
                let pick = words.pick.is_none() || words.pick == said.pick;
                let words = (!went && (!pick || words.text != said.text || words.files != said.files)).then_some(words);
                let why = if said.sent == Sent::TakenBack { words::WAS_REMOVED } else { words::WAS_READ };
                all.push((thing, item, Some((words, held.is_some(), why))));
            }
        }
        for (thing, item, read) in all {
            let Some((words, held, why)) = read else {
                self.edits.entry(thing).and_modify(|it| it.item = item);
                continue;
            };
            self.edit_ends(thing);
            if let Some(words) = words {
                self.back_in_box(thing, item, &words);
                self.say_note(why);
            }
            if held {
                self.does(thing, DoWaiting::LetGo { item, by: self.me });
            }
        }
    }

    fn is_waiting_for(&self, thing: ThingId, item: ItemId) -> bool {
        let mut all = self.slips.get(&thing.0).into_iter().flat_map(|it| it.waits());
        all.any(|it| matches!(&it.act, Act::Waiting { does: DoWaiting::LetGo { item: of, .. } | DoWaiting::Keep { item: of, .. } | DoWaiting::TooLate { item: of, .. }, .. } if *of == item))
    }
}
