//! What came with a letter. Its mailbox names it when the letter opens, and brings it when the person presses it.

use nova_model::{
    DecisionId, MAIL, No,
    brain::{AskBrain, Attached},
};

use super::{
    came::{Id, Of},
    *,
};

#[derive(Default)]
pub(crate) struct Files {
    /// By the letter, and not by its talk.
    named: HashMap<Id, Vec<Attached>>,
    asked: HashSet<Id>,
    /// The letters of the questions that were read, and the question that is read now.
    cards: HashMap<DecisionId, Id>,
    reads: Option<DecisionId>,
    /// These are on their way.
    wanted: HashSet<(Id, String)>,
    /// One is here and is to be opened: beside which talk, and where it lies.
    here: Option<(ThingId, String)>,
}

impl Desk {
    pub fn attached(&self, on: HostId, letter: i64) -> &[Attached] {
        self.files.named.get(&Id { on, n: letter }).map_or(&[], |it| it)
    }

    /// Only a letter that Nova itself brought has them.
    pub fn asks_attached(&mut self, talk: Id, letter: i64) {
        let key = Id { on: talk.on, n: letter };
        let mail = self.came().of(talk).is_some_and(|it| it.feed.starts_with("mail:"));
        if mail && self.is_of(talk).is_none() && !self.files.named.contains_key(&key) && self.files.asked.insert(key) {
            self.ask_came(talk.on, Of::Files(letter), AskBrain::Files(letter));
        }
    }

    /// The question of a letter that is read, if one is.
    pub fn card_read(&self) -> Option<DecisionId> {
        self.files.reads
    }

    /// This one is read now. It was fetched elsewhere than its talk, which this window may not even have.
    pub fn reads_card(&mut self, card: Option<DecisionId>) {
        self.files.reads = card;
        let Some(card) = card.filter(|id| self.decision(*id).is_some_and(|it| it.source == MAIL)) else { return };
        let h = self.host_of(card.0);
        let on = self.own_came().into_iter().find(|it| Some(it.0) == h && !self.away(it.0)).map(|it| it.1);
        if let Some(on) = on.filter(|_| !self.files.cards.contains_key(&card)) {
            self.ask_came(on, Of::CardFiles(card), AskBrain::CardFiles(card));
        }
    }

    pub(crate) fn files_of_card(&mut self, card: DecisionId, letter: Id, all: Vec<Attached>) {
        self.files.cards.insert(card, letter);
        self.attached_came(letter.on, letter.n, Some(all));
    }

    /// The letter that this question is about, as soon as its files are known.
    pub fn letter_asked(&self, card: DecisionId) -> Option<Id> {
        self.files.cards.get(&card).copied()
    }

    pub(crate) fn attached_came(&mut self, on: HostId, letter: i64, all: Option<Vec<Attached>>) {
        let key = Id { on, n: letter };
        self.files.asked.remove(&key);
        // What cannot be said now is asked for when the letter opens again.
        if let Some(all) = all {
            self.files.named.insert(key, all);
            self.show(Show::Control);
        }
    }

    /// The person wants to see this one.
    pub fn wants_attached(&mut self, letter: Id, file: Attached) {
        if let Some(away) = self.is_of(letter) {
            return self.say_note(&format!("{away} is away"));
        }
        let key = (letter, file.part.clone());
        if self.files.wanted.insert(key.clone()) {
            self.ask_came(letter.on, Of::Attached(key.0, key.1), AskBrain::Attached { letter: letter.n, file });
            self.show(Show::Control);
        }
    }

    pub fn is_wanted(&self, on: HostId, letter: i64, part: &str) -> bool {
        self.files.wanted.contains(&(Id { on, n: letter }, part.into()))
    }

    pub(crate) fn wanted_came(&mut self, of: (Id, String), got: Result<String, No>) {
        // Whoever opened another one since then wants that.
        self.files.wanted.remove(&of);
        match got {
            Ok(path) => self.files.here = self.nova_with(of.0).map(|nova| (nova, path)),
            Err(no) => self.say_note(&no.words),
        }
        self.show(Show::Control);
    }

    pub fn has_attached_here(&self) -> bool {
        self.files.here.is_some()
    }

    pub fn takes_attached(&mut self) -> Option<(ThingId, String)> {
        self.files.here.take()
    }

    /// This computer went away and answers none of it.
    pub(crate) fn attached_lost(&mut self, on: HostId) {
        self.files.asked.retain(|it| it.on != on);
        self.files.wanted.retain(|it| it.0.on != on);
        // What was not answered is asked once more.
        self.files.reads = self.files.reads.filter(|it| self.files.cards.contains_key(it));
    }
}
