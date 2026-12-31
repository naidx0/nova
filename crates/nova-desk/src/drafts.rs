//! What is typed and not sent follows the person. The box says what the computer of the thread knows of it, and that
//! computer keeps one draft for each device: see `nova_model::DoDraft`. What nobody touched here follows the others.
//! What was typed here stays until a press.

use crate::{Desk, Said, Show, has_items};
use nova_model::{
    Act, ActId, Do, DoDraft, Draft, DraftId, Ms, Outcome, Rev, ThingId, Up, begins, drafts::LONG, rooms::moves,
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// It is written at most this often, and a long one more seldom.
const PAUSE: Ms = 1_000;
const MORE: usize = 10_000;
/// The piece with the id of this device.
pub(crate) const PIECE: &str = "me";

/// How the box stands to what its computer keeps. On the disk with the words.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Known {
    /// What is in the box, as far as that computer knows.
    text: String,
    /// It keeps these for this device.
    mine: bool,
    /// Earlier sends do not account for words typed again on this device.
    #[serde(skip_serializing_if = "Option::is_none")]
    rev: Option<Rev>,
    /// The next words start a new draft even if a save from before Send still needs its receipt.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    sent: bool,
    /// A manual clear starts fresh too, but an unanswered save still needs its receipt.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    cleared: bool,
    /// Retry the very same save if the window dies before its receipt.
    #[serde(skip_serializing_if = "Option::is_none")]
    pending: Option<Box<(ActId, DoDraft)>>,
    /// The save was answered, but the list never showed these words.
    unseen: bool,
    /// They are from another device, and nothing was typed into them here.
    from: Option<(DraftId, Rev)>,
    /// They are in the box now, because the person wanted that, and go with the next word to the computer.
    over: Vec<(DraftId, Rev)>,
    /// The person left them where they are.
    left: Vec<(DraftId, Rev)>,
}

/// What nobody has to know after a restart.
#[derive(Default)]
pub(crate) struct Boxed {
    /// When the last one went out, or typing began.
    wrote: Ms,
    /// It has no answer yet.
    out: Option<ActId>,
    /// Do not repeat a refused save until the words change or the link comes back.
    rejected: Option<String>,
    /// It has one, so it can be forgotten there.
    last: Option<ActId>,
    /// The computer said that these are gone. What is only missing can be missing by mistake.
    gone: Vec<DraftId>,
    /// They were there when this box was emptied, so they do not fill it.
    apart: Vec<DraftId>,
}

/// What to do with the words of another device.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum With {
    /// In place of those here.
    Take,
    /// Behind those here.
    Both,
    Leave,
}

impl Known {
    pub(crate) fn cleared(&mut self) {
        self.cleared |= self.mine || self.from.is_some() || self.pending.is_some() || !self.over.is_empty();
    }

    fn is(&self, text: &str) -> bool {
        !self.sent && !self.cleared && self.text == text && self.over.is_empty()
    }

    pub(crate) fn follows(&self, text: &str) -> bool {
        self.from.is_some() && !self.mine && !self.unseen && self.is(text)
    }
}

impl Desk {
    /// What the other devices call this one. A window on a computer has the name of that.
    pub fn called(&mut self, name: &str) {
        self.called = Some(name.into());
    }

    /// Typed on a page that hears a moment later what is in the box: `was` stood there when the person changed it. Did
    /// something else come into the box meanwhile, both stay.
    pub fn typed_over(&mut self, thing: ThingId, was: &str, text: &str) {
        let slip = self.slip(thing);
        if slip.text != was {
            slip.known = Known {
                sent: slip.known.sent,
                pending: slip.known.pending.take(),
                left: std::mem::take(&mut slip.known.left),
                ..Known::default()
            };
        }
        self.typed(thing, text);
    }

    /// Words from another device that are not in this box.
    pub fn also(&self, thing: ThingId) -> Option<&Draft> {
        let (text, known) = self.slips.get(&thing.0).map_or(("", None), |s| (&*s.text, Some(&s.known)));
        let apart = |it: &Draft| self.boxes.get(&thing).is_some_and(|b| b.apart.contains(&it.id));
        let known = |it: &Draft| {
            known.is_some_and(|k| {
                k.from.iter().chain(&k.over).any(|f| f.0 == it.id) || k.left.contains(&(it.id, it.rev))
            })
        };
        let shows = |it: &&Draft| !known(it) && !begins(text, &it.text) && (!text.trim().is_empty() || apart(it));
        self.others(thing).filter(shows).max_by_key(|it| (it.at, it.id))
    }

    pub fn take_draft(&mut self, thing: ThingId, offered: (DraftId, Rev), with: With) {
        let Some(it) = self.also(thing).filter(|it| (it.id, it.rev) == offered).cloned() else { return };
        let slip = self.slip(thing);
        match with {
            With::Leave => {
                slip.known.left.retain(|left| left.0 != it.id);
                slip.known.left.push(offered);
            }
            With::Both if !slip.text.trim().is_empty() => {
                let text = format!("{}\n\n{}", slip.text.trim_end(), it.text);
                moves(&mut slip.chosen, &slip.text, &text, Some(text.len()));
                slip.text = text;
                slip.known.over.push(offered);
            }
            With::Take | With::Both => {
                slip.text = it.text;
                // Whoever wrote these chose for themselves.
                slip.chosen.clear();
                // Those that only came along stay where they are.
                slip.known.from = None;
                slip.known.over.push(offered);
            }
        }
        self.show(Show::Box(thing));
    }

    /// When there is something to write. Call `take` then.
    pub fn drafts_due(&self) -> Option<Ms> {
        self.unsent.iter().filter_map(|about| Some(self.boxes.get(&ThingId(*about))?.wrote + self.pause(*about))).min()
    }

    /// Something is typed or kept there, on any device.
    pub(crate) fn has_draft(&self, thing: ThingId) -> bool {
        self.slips.get(&thing.0).is_some_and(|s| !s.text.trim().is_empty()) || self.others(thing).next().is_some()
    }

    /// Its computer did not take what is typed there.
    pub(crate) fn is_draft_refused(&self, thing: ThingId) -> bool {
        self.boxes.get(&thing).is_some_and(|it| it.rejected.is_some())
    }

    fn pause(&self, about: Uuid) -> Ms {
        let long = self.slips.get(&about).map_or(0, |s| s.text.len() / MORE);
        PAUSE * (1 + long as Ms)
    }

    fn own(&self, thing: ThingId) -> DraftId {
        DraftId::of(thing, self.me)
    }

    fn draft_row(&self, id: DraftId) -> Option<&Draft> {
        if let Some(Said::Draft(it)) = self.rows.get(&id.0).map(|r| &r.row) { Some(it) } else { None }
    }

    fn others(&self, thing: ThingId) -> impl Iterator<Item = &Draft> {
        let own = self.own(thing);
        let all = self.drafts.get(&thing).into_iter().flatten();
        all.filter(move |id| **id != own).filter_map(|id| self.draft_row(*id))
    }

    /// The row of one came, changed or went.
    pub(crate) fn draft_in(&mut self, old: Option<Draft>, new: Option<&Draft>) {
        let Some(thing) = old.as_ref().or(new).map(|it| it.thing) else { return };
        if old.is_none() || new.is_none() {
            self.show(Show::Thing(thing));
        }
        if let Some(old) = old {
            self.drafts.entry(thing).or_default().remove(&old.id);
        }
        if let Some(new) = new {
            self.drafts.entry(thing).or_default().insert(new.id);
            if new.id == self.own(thing)
                && let Some(slip) = self.slips.get_mut(&thing.0)
                && slip.known.unseen
                && slip.known.text == new.text
            {
                slip.known.unseen = false;
                slip.known.rev = Some(new.rev);
                self.typing.insert(thing.0);
            }
        }
        self.unsent.insert(thing.0);
        self.show(Show::Box(thing));
    }

    /// The computer said so, and it does not only miss it.
    pub(crate) fn draft_gone(&mut self, id: DraftId) {
        let thing = self.draft_row(id).map(|it| it.thing).or_else(|| {
            let mut all = self.slips.iter().map(|(about, s)| (ThingId(*about), s.known.from));
            all.find(|(thing, from)| from.is_some_and(|f| f.0 == id) || self.own(*thing) == id).map(|(thing, _)| thing)
        });
        if let Some(thing) = thing {
            self.boxes.entry(thing).or_default().gone.push(id);
            self.unsent.insert(thing.0);
        }
    }

    /// The thread is gone. What its computer had of the box is gone with it, and the person knows that.
    pub(crate) fn drafts_go(&mut self, thing: ThingId) {
        if let Some(slip) = self.slips.get_mut(&thing.0).filter(|s| !s.known.unseen && s.known.is(&s.text)) {
            (slip.text, slip.known) = (String::new(), Known::default());
            slip.chosen.clear();
            self.typing.insert(thing.0);
        }
    }

    /// All of the list of this computer is there, so what is missing is missing.
    pub(crate) fn drafts_listed(&mut self, h: usize) {
        for (about, _) in self.slips.iter().filter(|(_, s)| s.h == h) {
            if let Some(it) = self.boxes.get_mut(&ThingId(*about)) {
                it.rejected = None;
            }
            self.unsent.insert(*about);
        }
        self.unsent.extend(self.drafts.keys().map(|thing| thing.0));
    }

    /// Another link: it was told nothing yet.
    pub(crate) fn drafts_unlinked(&mut self, h: usize) {
        for (thing, it) in &mut self.boxes {
            if self.slips.get(&thing.0).is_none_or(|s| s.h == h) {
                it.out = None;
            }
        }
    }

    pub(crate) fn draft_sent(&mut self, thing: ThingId) {
        let kept = self.draft_row(self.own(thing)).is_some();
        let Some(slip) = self.slips.get_mut(&thing.0) else { return };
        if slip.text.trim().is_empty() {
            return;
        }
        let known = &mut slip.known;
        known.sent |= kept || known.pending.is_some() || known.mine || known.from.is_some() || !known.over.is_empty();
        if let Some(it) = self.boxes.get_mut(&thing) {
            it.rejected = None;
        }
    }

    /// True when this was about a box.
    pub(crate) fn draft_done(&mut self, h: usize, id: ActId, outcome: &Outcome) -> bool {
        let Some((&thing, it)) = self.boxes.iter_mut().find(|(_, it)| it.out == Some(id)) else {
            return false;
        };
        let Some(slip) = self.slips.get_mut(&thing.0).filter(|s| s.h == h) else { return false };
        it.out = None;
        let Some(pending) = slip.known.pending.take() else { return false };
        let (_, act) = *pending;
        it.last = Some(id);
        if let Outcome::No(no) = outcome {
            let empty = act.text.trim().is_empty();
            it.rejected = (empty || !slip.known.sent).then_some(act.text);
            // After a refused clear or first save, fresh typing still starts a new draft.
            slip.known.sent |= empty || !act.again;
            self.keep_slip(thing.0, true);
            self.unsent.insert(thing.0);
            self.say_note(&no.words);
            return true;
        }
        it.gone.clear();
        let known = &mut slip.known;
        if act.text.trim().is_empty() {
            known.sent = false;
            known.cleared = false;
        }
        known.rev = match self.rows.get(&act.draft.0).map(|r| &r.row) {
            Some(Said::Draft(d)) if d.text == act.text => Some(d.rev),
            _ => None,
        };
        // A save arriving after Delete also gets a receipt, without a draft row.
        known.unseen = !act.text.is_empty() && known.rev.is_none();
        // A later edit still starts at the revision in the unanswered save.
        if known.unseen && slip.text != act.text && !slip.text.trim().is_empty() {
            known.rev = act.over.iter().map(|(_, rev)| *rev).max();
        }
        known.from = known.from.filter(|from| !act.over.contains(from));
        known.over.retain(|over| !act.over.contains(over));
        known.mine = !act.text.trim().is_empty();
        if known.mine && act.again {
            // Unless it is there: then it was gone, and all of it is in something else.
            it.gone.push(act.draft);
        }
        known.text = act.text;
        self.typing.insert(thing.0);
        self.unsent.insert(thing.0);
        true
    }

    /// Looks at every box that something happened to. `leaves`: the window goes, so there is no later.
    pub(crate) fn write_drafts(&mut self, leaves: bool) {
        let mut all = std::mem::take(&mut self.unsent);
        all.extend(&self.typing);
        for about in all {
            if self.draft(about, leaves) {
                self.unsent.insert(about);
            }
        }
    }

    /// True when it has to be looked at again without anything else happening.
    fn draft(&mut self, about: Uuid, leaves: bool) -> bool {
        let thing = ThingId(about);
        // Both sides must still have the session. While Delete is on its way
        // the old row underneath it would refill the box we just cleared.
        let Some(row) = self.rows.get(&about) else { return false };
        let h = row.h;
        let there = self.under.get(&about).map_or(Some(&row.row), Option::as_ref);
        if !self.hosts[h].listed()
            || self.hosts[h].room()
            || !matches!(there, Some(Said::Thing(t)) if has_items(&t.kind))
        {
            return false;
        }
        let own = self.own(thing);
        let row = self.draft_row(own);
        let kept_rev = row.map(|it| it.rev);
        let kept_text = row.map(|it| it.text.clone());
        let kept = kept_text.is_some();
        let it = self.boxes.entry(thing).or_default();
        if it.out.is_some() {
            return false;
        }
        if let Some(slip) = self.slips.get_mut(&about)
            && let Some((id, act)) = slip.known.pending.as_deref()
            && act.thing == thing
            && act.draft == own
        {
            if !slip.known.sent || act.text.trim().is_empty() {
                it.out = Some(*id);
                let save = Do { id: *id, act: Act::Draft(act.clone()) };
                self.tell(h, Up::Do(save));
                return false;
            }
            // Send and the pending save share a slip. After a break the send can go first,
            // so replaying the earlier words would put them back on every device.
            it.last = Some(*id);
            slip.known.pending = None;
            self.typing.insert(about);
        }
        if kept {
            it.gone.retain(|id| *id != own);
        }
        let (mut text, mut known) =
            self.slips.get(&about).map_or_else(Default::default, |s| (s.text.clone(), s.known.clone()));
        let before = (text.clone(), known.clone());
        let gone = |id: DraftId| self.boxes.get(&thing).is_some_and(|it| it.gone.contains(&id));
        if text.is_empty() && !known.mine {
            known.rev = None;
        }
        let mut restore = false;
        // What nobody touched here goes the way of what it is.
        if known.is(&text) {
            let mut left = std::mem::take(&mut known.left);
            left.retain(|(id, _)| self.draft_row(*id).is_some());
            match known.from {
                // Its computer has more than was written down here before this window was killed.
                from if kept_text.as_ref().is_some_and(|kept| match known.mine {
                    true => *kept != text && begins(kept, &text),
                    false => text.is_empty() || from.is_some(),
                }) =>
                {
                    text = kept_text.clone().unwrap_or_default();
                    known = Known { text: text.clone(), mine: true, rev: kept_rev, ..Known::default() };
                }
                _ if known.mine && kept_text.as_ref().is_some_and(|kept| *kept == text) => known.rev = kept_rev,
                _ if known.mine && gone(own) => (text, known) = Default::default(),
                // The computer lost it, perhaps with an old copy of its file.
                _ if known.mine => known.text = String::new(),
                Some((from, rev)) => match self.draft_row(from) {
                    Some(it) if it.rev == rev => {}
                    Some(it) => {
                        text.clone_from(&it.text);
                        known = Known { text: it.text.clone(), from: Some((from, it.rev)), ..Known::default() };
                    }
                    None if gone(from) => (text, known) = Default::default(),
                    // A full list omits deletions. Ask whether these words were sent
                    // before putting them back, keeping their origin until the answer.
                    None => restore = true,
                },
                None => {}
            }
            known.left = left;
            if text.is_empty() {
                let apart = self.boxes.get(&thing).map_or(&[][..], |it| &it.apart);
                let new = |it: &&Draft| !apart.contains(&it.id) && !known.left.contains(&(it.id, it.rev));
                if let Some(it) = self.others(thing).filter(new).max_by_key(|it| (it.at, it.id)) {
                    text.clone_from(&it.text);
                    (known.text, known.from) = (it.text.clone(), Some((it.id, it.rev)));
                }
            }
        }
        let empty = text.trim().is_empty();
        let mut over: Vec<_> = known.over.iter().copied().chain(known.from).collect();
        // The row can disappear between queuing this save and replaying it after a crash.
        // The old local revision can only account for words from before the clear.
        if !empty
            && !known.cleared
            && let Some(rev) = known.rev.or(kept_rev)
        {
            over.push((own, rev));
        }
        let changed = restore || !known.is(&text);
        if changed && empty {
            let apart = self.others(thing).filter(|it| !over.contains(&(it.id, it.rev))).map(|it| it.id).collect();
            self.boxes.entry(thing).or_default().apart = apart;
        }
        let silent = empty && !kept && over.is_empty();
        if changed && silent {
            (known.text, known.mine) = (text.clone(), false);
            known.sent = false;
            known.cleared = false;
        }
        let fresh = known.sent || known.cleared;
        let again = (empty || !fresh) && (known.from.is_some() || known.mine || kept);
        let at_once = leaves || empty || !known.over.is_empty();
        if (&text, &known) != (&before.0, &before.1) {
            let slip = self.slip(thing);
            let other = slip.text != text;
            moves(&mut slip.chosen, &slip.text, &text, None);
            (slip.text, slip.known) = (text.clone(), known);
            if other {
                self.show(Show::Box(thing));
                self.show(Show::Thing(thing));
            }
        }
        let (now, pause, home) = (self.now, self.pause(about), self.home());
        let it = self.boxes.entry(thing).or_default();
        if it.rejected.as_ref() == Some(&text) {
            return false;
        }
        it.rejected = None;
        if !changed || silent || text.len() > LONG {
            return false;
        }
        if !at_once && (it.wrote..it.wrote + pause).contains(&now) {
            return true;
        }
        let id = ActId(self.luck.id(now));
        let on = self.called.clone().or_else(|| Some(self.hosts.get(home)?.name.clone())).unwrap_or_default();
        let act = DoDraft { thing, draft: own, on, text, again, over, last: it.last.take() };
        (it.wrote, it.out) = (now, Some(id));
        let known = &mut self.slip(thing).known;
        if !empty && fresh {
            known.sent = false;
            known.cleared = false;
            // An old receipt must not make a rejected first save look up to date.
            known.text.clear();
            known.mine = false;
            known.unseen = false;
            known.rev = None;
        }
        known.pending = Some(Box::new((id, act.clone())));
        self.keep_slip(about, true);
        self.tell(h, Up::Do(Do { id, act: Act::Draft(act) }));
        false
    }

    /// A box that was as its computer has it is typed into: the next word goes there a second from now.
    pub(crate) fn begins_to_type(&mut self, thing: ThingId) {
        let slip = self.slips.get(&thing.0);
        let same = slip.is_none_or(|s| s.known.is(&s.text));
        // A first save can disappear before its receipt. Remember what we had heard
        // when typing began, before a send can arrive during the pause.
        if same
            && slip.is_none_or(|s| {
                s.text.is_empty() && !s.known.mine && s.known.from.is_none() && s.known.pending.is_none()
            })
            && let Some(row) = self.rows.get(&thing.0)
        {
            let host = &self.hosts[row.h];
            let chat = self.chat(thing).and_then(|c| c.since);
            let rev = [host.since, chat].into_iter().flatten().max_by_key(|s| (Some(s.start) == host.start, s.rev));
            self.slip(thing).known.rev = rev.map(|s| s.rev);
        }
        let now = self.now;
        let it = self.boxes.entry(thing).or_default();
        if same && !(it.wrote..it.wrote + PAUSE).contains(&now) {
            it.wrote = now;
        }
    }
}
