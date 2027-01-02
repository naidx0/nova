//! A sentence of Memory that is changed where it stands. Whoever typed nothing changes nothing, and what somebody typed goes
//! nowhere without them: it is written when they go on elsewhere, and what cannot be written is there when they come back.

use nova_desk::Desk;
use nova_model::MemoryId;
use nova_model::tools::{SENTENCE_LETTERS as MOST, sentence_letters as letters};
use stencil_ui::{Document, NodeId};

use super::{At, Field, List, Mine, Only, Page, change};
use crate::nova::Nova;

/// So long before the end the field says how many letters there are.
const NEAR: usize = 50;
/// The field in which one says what to remember.
pub const NEW: &str = "remember";

/// The one whose field is there.
pub struct Writing {
    id: MemoryId,
    /// As it was when the field came. It can have other words since, from another computer.
    was: String,
    now: String,
    /// These words went nowhere: they are too long, or the engine does not take them. Only Enter tries it again.
    stays: Option<String>,
}

/// What one began for it, among all that one began.
fn key(id: MemoryId) -> String {
    format!("sentence-{id}")
}

/// "301 of 300 letters", when that is near.
pub fn counts(text: &str) -> Option<String> {
    let many = letters(text);
    (many + NEAR >= MOST).then(|| format!("{many} of {MOST} characters"))
}

pub fn too_long(text: &str) -> bool {
    letters(text) > MOST
}

pub fn says_too_long(nova: &mut Nova) {
    nova.tell(format!("{MOST} characters at most."));
}

impl Page {
    /// After each change here. One goes from one sentence to the next, or away, and the field says only that it is another one.
    pub(super) fn keeps_words(&mut self, d: &mut Desk) {
        let field = self.field.and_then(|it| if let Field::Sentence(id) = it { Some(id) } else { None });
        if let Some(it) = self.writing.take_if(|it| Some(it.id) != field) {
            self.puts_down(d, it);
        }
        if let Some(id) = field.filter(|_| self.writing.is_none())
            && let Some(was) = d.memory_of(id).map(|it| it.text.clone())
        {
            let stays = self.begun.remove(&key(id));
            let now = stays.clone().unwrap_or_else(|| was.clone());
            self.writing = Some(Writing { id, was, now, stays });
        }
    }

    fn puts_down(&mut self, d: &mut Desk, it: Writing) {
        let Writing { id, was, now, stays } = it;
        let text = now.trim();
        // Words that are gone are no wish to forget it.
        if text.is_empty() || text == was || d.memory_of(id).is_none() {
            return;
        }
        if too_long(text) || stays.as_deref() == Some(text) {
            self.begun.insert(key(id), text.into());
        } else {
            d.reword(id, text);
        }
    }

    /// What stands in its field, when that is there.
    pub(super) fn writes(&self, id: MemoryId) -> Option<&str> {
        self.writing.as_ref().filter(|it| it.id == id).map(|it| &*it.now)
    }

    /// What an engine did not take is in its field again. Gives what the one for a new sentence has now.
    pub(super) fn gets_back(&mut self, d: &mut Desk) -> Option<String> {
        let shows = self.list == List::Inbox && self.only == Some(Only::Memory) && self.find.trim().is_empty();
        let mut new = false;
        for (id, text) in d.takes_not_known() {
            if d.memory_of(id).is_none() {
                self.returned.push(text);
                new = true;
                continue;
            }
            if let Some(it) = self.writing.as_mut().filter(|it| it.id == id) {
                it.stays = Some(text);
                continue;
            }
            self.begun.insert(key(id), text);
            // Whoever is at something else by now finds it there later.
            let row = Some(At::Sentence(id));
            if shows && self.field.is_none() && (self.open.is_none() || self.open == row) {
                (self.open, self.field) = (row, Some(Field::Sentence(id)));
            }
        }
        if !(new && shows) {
            return None;
        }
        self.find = self.returned.last().cloned().unwrap_or_default();
        Some(self.find.clone())
    }

    /// Other words stand in the field for a new one.
    pub(super) fn finds(&mut self, text: &str) {
        self.returned.pop_if(|it| *it == self.find && it != text);
        self.find = text.into();
    }
}

/// Each letter. The page is drawn anew only when it says another number.
pub fn types(nova: &mut Nova, id: MemoryId, text: String) {
    let page = nova.quiet::<Mine>().0.get_mut();
    let Some(it) = page.writing.as_mut().filter(|it| it.id == id) else { return };
    let was = std::mem::replace(&mut it.now, text);
    if counts(&was) != counts(&it.now) {
        change(nova, |_, _| ());
    }
}

/// Enter in its field.
pub fn enters(nova: &mut Nova, id: MemoryId, text: &str) {
    if too_long(text) {
        return says_too_long(nova);
    }
    change(nova, |page, d| {
        let Some(it) = page.writing.take_if(|it| it.id == id) else { return };
        if text.is_empty() {
            return page.forget(d, id);
        }
        // One that waits is agreed to with that, also with the words that it has.
        let waits = d.sentence_of(id).is_some_and(|it| !it.counts());
        if text != it.was || waits {
            d.reword(id, text);
        }
        page.unwrite();
        page.open = None;
    });
}

/// Escape: as if nothing had been typed.
pub fn drops(page: &mut Page) {
    page.writing = None;
    page.unwrite();
    page.open = None;
}

/// This stands in the field for a new one.
pub fn puts_back(nova: &mut Nova, words: String) {
    nova.later(move |doc, _| {
        if let Some(field) = doc.get_element_by_id(NEW) {
            doc.set_input_value(field, &words);
            if !elsewhere(doc) {
                doc.focus(field);
            }
        }
    });
}

/// Somebody writes in another field.
pub fn elsewhere(doc: &Document) -> bool {
    let is = |it: &NodeId| doc.is_attached(*it) && doc.matches(*it, "textarea, input");
    doc.focused().filter(is).is_some_and(|it| !doc.matches(it, &format!("#{}", super::row::WORDS)))
}
