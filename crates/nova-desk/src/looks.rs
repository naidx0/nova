//! Who of those that help a session is looked at below the list of all of them. The person chooses, and nobody else: who
//! asks, ends or begins meanwhile changes its line and not the choice.

use crate::{Desk, Need, View, notice::About};
use nova_model::{Body, ThingId, tools::What};
use std::collections::HashMap;

impl Desk {
    /// The one whose talk stands below the list. None: the list stands alone.
    pub fn looked_at(&self, of: ThingId) -> Option<ThingId> {
        self.looks.get(&of).copied().filter(|it| self.thing(*it).is_some_and(|t| t.from == Some(of)))
    }

    pub fn looks_at_helper(&mut self, of: ThingId, helper: Option<ThingId>) {
        self.stale = true;
        match helper {
            Some(it) => self.looks.insert(of, it),
            None => self.looks.remove(&of),
        };
    }

    /// The list opens: the first that needs the person, else the first at work. When all are done the list says what came of
    /// them, and stands alone.
    pub(crate) fn begins_to_look(&mut self, of: ThingId) {
        let mut all = self.helpers_of(of);
        crate::Helper::in_order(&mut all, self.now());
        let first = all.iter().find(|it| it.asks).or_else(|| all.iter().find(|it| it.took.is_none()));
        self.looks_at_helper(of, first.and_then(|it| it.thing));
    }

    /// What a helper asks the person, short enough for a line. A helper within a program asks through its session.
    pub fn question_of_helper(&self, id: ThingId) -> Option<String> {
        let it = self.thing(id)?;
        if it.inside {
            let of = it.from?;
            let all = self.questions(of);
            return all.iter().find(|q| self.asker(of, q.id) == Some(id)).map(|q| q.text.to_owned());
        }
        // Until its question is here nobody guesses at it from what it did last.
        self.questions(id).first()?;
        let it = self.notice(About::Need(Need::Asks(id)))?;
        Some(if it.runs { format!("{} {}", it.what, it.more) } else { it.what })
    }

    /// What each of them was asked, in the first line of it, as far as the talk of the session has it.
    pub fn asked_of_helpers(&self, of: ThingId) -> HashMap<ThingId, &str> {
        let mut all = HashMap::new();
        for it in self.chat(of).into_iter().flat_map(|it| it.items()) {
            if let Body::Did(did) = &it.body
                && let (What::Helper, Some(who), Some(said)) = (&did.what, did.thing, &did.said)
                && !said.line.is_empty()
            {
                all.entry(who).or_insert(&*said.line);
            }
        }
        all
    }

    /// Whose talk stands there as large as one can read it. The window says it when that changes.
    pub fn draws_helper(&mut self, of: ThingId, helper: Option<ThingId>) {
        if self.draws.get(&of).copied() != helper {
            self.stale = true;
            match helper {
                Some(it) => self.draws.insert(of, it),
                None => self.draws.remove(&of),
            };
        }
    }

    /// Those that are looked at below a list in sight: their talks are here before they are drawn.
    pub(crate) fn helpers_looked_at(&self) -> impl Iterator<Item = ThingId> {
        let of = |view| if let View::Helpers(of) = view { self.looked_at(of) } else { None };
        self.places.in_front().into_iter().filter_map(of)
    }

    /// Those of them that are drawn. They are read as if they stood in a pane.
    pub(crate) fn helpers_drawn(&self) -> impl Iterator<Item = View> {
        self.helpers_read().map(View::Thing)
    }

    pub fn helpers_read(&self) -> impl Iterator<Item = ThingId> {
        self.helpers_looked_at().filter(|it| self.draws.values().any(|drawn| drawn == it))
    }
}
