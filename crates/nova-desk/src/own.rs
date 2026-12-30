//! What the person makes of Nova, and what Nova made for them. The first is the same on all their computers and goes the
//! way of what is remembered; the second each computer gathers from its own talks.

use crate::{Asked, Desk, Host};
use nova_model::{Act, Get, LIBRARY, MemoryId, Ms, Piece, Thing};
use std::{cmp::Reverse, collections::HashSet};

impl Desk {
    /// Nova's role, or what the person always wants of it. Empty when there is none.
    pub fn own_words(&self, id: MemoryId) -> &str {
        self.memory_of(id).map_or("", |it| &it.text)
    }

    pub fn write_own(&mut self, id: MemoryId, text: &str) {
        let old = self.sentences().get(&id).map(|(_, it)| *it);
        if old.is_some_and(|it| !it.gone()) {
            return self.reword(id, text);
        }
        if let Some(h) = self.own_computers().first().map(|it| it.0).filter(|_| !text.trim().is_empty()) {
            let at = Some(old.map_or(self.now, |it| it.next_change(self.now)));
            self.act_on_sentence(h, id, Act::Remember { id, text: text.trim().into(), folder: None, at });
        }
    }

    /// How it stands with all sessions there, as long as that was not asked for.
    fn library_lacks(&self, h: usize) -> Option<(usize, Ms)> {
        let rests = self.all::<Thing>().filter(|(it, at)| *at == h && it.is_thread() && !it.busy());
        let now = rests.fold((0, 0), |(n, last), (it, _)| (n + 1, last.max(it.touched)));
        let asked = || self.asked.values().any(|(at, asked)| *at == h && matches!(asked, Asked::Library));
        (self.hosts[h].library_of != Some(now) && !asked()).then_some(now)
    }

    /// A session has come to an end since the library was asked for.
    pub fn library_due(&self) -> bool {
        self.own_here().into_iter().any(|h| self.library_lacks(h).is_some())
    }

    /// The person looks at it.
    pub fn ask_library(&mut self) {
        for h in self.own_here() {
            if let Some(now) = self.library_lacks(h) {
                self.hosts[h].library_of = Some(now);
                self.ask(h, Asked::Library, Get::Library);
            }
        }
    }

    /// The newest first, of all computers of the person, with which one it lies on. Of one that is away what another one
    /// knows of it.
    pub fn library(&self) -> Vec<(usize, &Piece)> {
        self.gathers(|host| host.library.as_deref().unwrap_or_default())
    }

    /// Every computer that is here has said what was made there. Before that nobody can say that it is nothing.
    pub fn knows_library(&self) -> bool {
        self.own_here().into_iter().all(|h| self.hosts[h].library.is_some())
    }

    fn gathers<'a>(&'a self, of: impl Fn(&'a Host) -> &'a [Piece]) -> Vec<(usize, &'a Piece)> {
        let own = || self.hosts.iter().enumerate().filter(|(_, host)| !host.room() && !host.over);
        let there: HashSet<_> = own()
            .filter(|(_, host)| host.listed() && host.library_of.is_some())
            .filter_map(|(_, host)| host.id)
            .collect();
        let mut all = vec![];
        for (h, host) in own() {
            for it in of(host) {
                match &it.on {
                    None => all.push((h, it)),
                    Some((on, _)) if there.contains(on) => {}
                    Some((on, _)) => all.push((own().find(|(_, host)| host.id == Some(*on)).map_or(h, |it| it.0), it)),
                }
            }
        }
        all.sort_by_key(|(_, it)| (Reverse(it.at), it.id, it.on.is_some()));
        all.dedup_by_key(|it| it.1.id);
        all
    }

    /// The person typed this to find something. What a window has is only the newest of it.
    pub fn find_made(&mut self, words: &str) {
        for h in self.own_here() {
            let all = self.hosts[h].library.as_ref().map_or(0, Vec::len);
            if !words.trim().is_empty() && all >= LIBRARY && self.hosts[h].found.0 != words {
                self.ask(h, Asked::Made(words.into()), Get::Made(words.into()));
            }
        }
    }

    /// All of it that holds each of these words.
    pub fn found_made(&self, words: &str) -> Vec<(usize, &Piece)> {
        let mut all = self.library();
        let low = words.to_lowercase();
        all.retain(|(_, it)| {
            let text = format!("{}\n{}\n{}\n{}", it.name, it.line, it.topics.join(" "), it.from).to_lowercase();
            low.split_whitespace().all(|word| text.contains(word))
        });
        if !low.trim().is_empty() {
            let has: HashSet<_> = all.iter().map(|it| it.1.id).collect();
            all.extend(
                self.gathers(|host| if host.found.0 == words { &host.found.1 } else { &[] })
                    .into_iter()
                    .filter(|it| !has.contains(&it.1.id)),
            );
            all.sort_by_key(|it| Reverse(it.1.at));
        }
        all
    }

    /// Agents find what was made on the other computers of the person, too. As with what is remembered, the window sees all
    /// of them and carries it: how far each knows the others stands there, and only what changed since goes over.
    pub(crate) fn carry_library(&mut self) {
        let own = |h: &usize| self.counts(*h) && self.hosts[*h].listed() && self.hosts[*h].id.is_some();
        let own: Vec<usize> = (0..self.hosts.len()).filter(own).collect();
        let makes: Vec<usize> = own.iter().copied().filter(|h| self.hosts[*h].makes).collect();
        self.hosts.iter_mut().for_each(|it| it.makes = false);
        for from in makes {
            own.iter().filter(|to| **to != from).for_each(|to| self.shelve_at(from, *to, None, vec![]));
        }
    }

    fn shelve_at(&mut self, from: usize, to: usize, last: Option<Ms>, pieces: Vec<Piece>) {
        let Some(on) = self.hosts[from].id.filter(|_| self.hosts[to].listed()) else { return };
        let name = self.hosts[from].name.clone();
        self.ask(to, Asked::Shelve(from, last), Get::Shelve { on, name, pieces });
    }

    pub(crate) fn knows_until(&mut self, to: usize, from: usize, last: Option<Ms>, knows: Ms) {
        // One that did not take the last of it is not told for ever.
        if self.hosts[from].listed() && last.is_none_or(|last| knows >= last) {
            self.ask(from, Asked::MadeSince(to), Get::MadeSince(knows));
        }
    }

    pub(crate) fn shelve(&mut self, from: usize, to: usize, all: Vec<Piece>) {
        if let Some(last) = all.last().map(|it| it.changed) {
            self.shelve_at(from, to, Some(last), all);
        }
    }
}
