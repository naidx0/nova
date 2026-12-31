//! What the person makes of Nova, and what Nova made for them. The first is the same on all their computers and goes the
//! way of what is remembered; the second each computer gathers from its own talks.

use crate::{Asked, Desk, Host, Reach};
use nova_model::{Act, Get, ItemId, LIBRARY, Made, MemoryId, Ms, Piece, PieceId, Thing, ThingId};
use std::{
    cmp::Reverse,
    collections::{BTreeSet, HashSet},
    hash::{Hash, Hasher},
};

/// The last one of a part, and when it was made.
pub(crate) type Last = (Ms, PieceId);

/// A program: it is looked at only when somebody asks for it.
pub fn is_code(it: &Piece) -> bool {
    matches!(&it.is, Made::File(url) if crate::words::is_code(url))
}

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

    /// The newest of it, as they are now. The older ones that are here stay, and are looked at once more.
    pub(crate) fn library_came(&mut self, h: usize, all: Vec<Piece>) {
        let host = &mut self.hosts[h];
        let last = all.get(LIBRARY - 1).map(|it| (it.at, it.id));
        let newest = host.library.as_ref().and_then(|it| it.first()).map(|it| it.at);
        match last {
            // It goes on where those begin that are here.
            Some((at, _)) if newest.is_some_and(|it| it >= at) => host.library_again = last,
            _ => (host.library_to, host.library_again) = (last, None),
        }
        host.library_short &= last.is_some();
        self.library_between(h, Ms::MAX, last, all);
    }

    /// Of what was made between these two there is this and nothing else.
    fn library_between(&mut self, h: usize, from: Ms, last: Option<Last>, all: Vec<Piece>) {
        let first = self.hosts[h].library.is_none();
        let had = self.hosts[h].library.take().unwrap_or_default();
        let has: HashSet<_> = all.iter().map(|it| it.id).collect();
        let (was, stays): (Vec<_>, Vec<_>) = had
            .into_iter()
            .partition(|it| has.contains(&it.id) || it.at < from && last.is_none_or(|last| it.at > last.0));
        self.library_rev += u64::from(first || was != all);
        let (mut now, older): (Vec<_>, Vec<_>) = stays.into_iter().partition(|it| it.at >= from);
        now.extend(all);
        now.extend(older);
        now.sort_by_key(|it| Reverse(it.at));
        self.hosts[h].library = Some(now);
    }

    /// Some of the older ones are not here, or were not looked at since the newest came.
    pub fn library_goes_on(&self) -> bool {
        self.own_here().into_iter().any(|h| self.library_next(h).is_some())
    }

    fn library_next(&self, h: usize) -> Option<Last> {
        let asked = |it: &(usize, Asked)| it.0 == h && matches!(it.1, Asked::Library | Asked::LibraryAfter(_));
        let next = self.hosts[h].library_to.or(self.hosts[h].library_again);
        next.filter(|_| !self.asked.values().any(asked))
    }

    /// The next ones after what is here.
    pub fn ask_older_library(&mut self) {
        for h in self.own_here() {
            if let Some(after) = self.library_next(h) {
                self.ask(h, Asked::LibraryAfter(after), Get::LibraryAfter(after.0, after.1));
            }
        }
    }

    /// Nothing: that computer cannot say more, and it is done without.
    pub(crate) fn older_library_came(&mut self, h: usize, after: Last, all: Option<Vec<Piece>>) {
        let host = &mut self.hosts[h];
        let last = all.iter().flatten().last().filter(|_| all.iter().flatten().count() >= LIBRARY);
        let last = last.map(|it| (it.at, it.id));
        if host.library_to == Some(after) {
            host.library_to = last;
            self.library_rev += 1;
        } else if host.library_again == Some(after) {
            host.library_again = last;
        } else {
            // Meanwhile the list began anew.
            return;
        }
        if let Some(all) = all {
            self.library_between(h, after.0, last, all);
        }
    }

    /// Of what is older than this, some computer has more than is here. Nothing: all of it is here.
    pub fn library_from(&self) -> Option<Ms> {
        self.own_here().into_iter().filter_map(|h| self.hosts[h].library_to).map(|it| it.0).max()
    }

    /// The newest first, of all computers of the person, with which one it lies on. Of one that is away what another one
    /// knows of it. Code is left out.
    pub fn library(&self) -> Vec<(usize, &Piece)> {
        let mut all = self.library_with_code();
        all.retain(|it| !is_code(it.1));
        all
    }

    /// The same with the programs, for who asks for these.
    pub fn library_with_code(&self) -> Vec<(usize, &Piece)> {
        self.gathers(|host| host.library.as_deref().unwrap_or_default())
    }

    /// Another number when any of it can be different. To look for something in thousands takes a while.
    pub fn library_state(&self) -> u64 {
        let mut hash = std::hash::DefaultHasher::new();
        self.library_rev.hash(&mut hash);
        for host in &self.hosts {
            (host.id, host.room(), host.over, host.listed(), host.library_of.is_some()).hash(&mut hash);
        }
        self.projects().iter().for_each(|it| (it.id, it.name).hash(&mut hash));
        hash.finish()
    }

    /// Every computer that is here has said what was made there. Before that nobody can say that it is nothing.
    pub fn knows_library(&self) -> bool {
        self.library_waits().is_none()
    }

    /// The first one that has not said yet what was made there, by its name.
    pub fn library_waits(&self) -> Option<&str> {
        let waits = self.own_here().into_iter().find(|h| self.hosts[*h].library.is_none());
        waits.map(|h| &*self.hosts[h].name)
    }

    /// The first one that has more than its older Nova can say, by its name.
    pub fn library_short(&self) -> Option<&str> {
        self.own_here().into_iter().find(|h| self.hosts[*h].library_short).map(|h| &*self.hosts[h].name)
    }

    /// Those that are away while the person looks for something: of their files only the names are known here.
    pub fn find_misses(&self) -> Vec<&str> {
        if !self.finds_made() {
            return vec![];
        }
        let away = |(h, it): (usize, &'_ Piece)| match &it.on {
            Some((on, _)) => !self.hosts.iter().any(|host| host.id == Some(*on) && host.reach == Reach::Here),
            None => self.hosts[h].reach != Reach::Here,
        };
        let all = self.library_with_code().into_iter().filter(|it| away(*it));
        let names: BTreeSet<_> = all.map(|(h, it)| it.on.as_ref().map_or(&*self.hosts[h].name, |on| &on.1)).collect();
        names.into_iter().collect()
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

    /// The person typed this to find something. Only its computer knows the words in a file.
    pub fn find_made(&mut self, words: &str) {
        self.seeks_made = words.into();
        for h in self.own_here().into_iter().filter(|h| self.finds_lack(*h)).collect::<Vec<_>>() {
            self.ask(h, Asked::Made(words.into()), Get::Made(words.into()));
        }
    }

    /// Something is looked for.
    pub fn finds_made(&self) -> bool {
        !self.seeks_made.trim().is_empty()
    }

    fn finds_lack(&self, h: usize) -> bool {
        let asked = |it: &(usize, Asked)| it.0 == h && matches!(&it.1, Asked::Made(words) if *words == self.seeks_made);
        self.finds_made() && self.hosts[h].found.0 != self.seeks_made && !self.asked.values().any(asked)
    }

    /// Some computer has not said yet what it finds, and nobody asked it since its line was made anew.
    pub fn find_due(&self) -> bool {
        self.own_here().into_iter().any(|h| self.finds_lack(h))
    }

    /// Asks them once more.
    pub fn find_again(&mut self) {
        let words = self.seeks_made.clone();
        self.find_made(&words);
    }

    /// Something that an agent only showed in its talk, for its small picture.
    pub fn showed(&self, item: ItemId) -> Option<&str> {
        self.showed.iter().find(|it| it.0 == item).map(|it| it.1.as_str())
    }

    /// It came in sight. A computer that does not know it, or is away, is not asked for ever.
    pub fn ask_showed(&mut self, thing: ThingId, id: ItemId) {
        if let Some(h) = self.host_of(thing.0).filter(|_| self.showed(id).is_none() && self.asks_showed.insert(id)) {
            self.ask(h, Asked::Showed(id), Get::Showed { thing, id });
        }
    }

    /// All of it that holds each of these words, programs too. Without a word all but the programs.
    pub fn found_made(&self, words: &str) -> Vec<(usize, &Piece)> {
        if words.trim().is_empty() {
            return self.library();
        }
        let mut all = self.library_with_code();
        let low = words.to_lowercase();
        all.retain(|(_, it)| {
            let text = format!("{}\n{}\n{}\n{}", it.name, it.line, it.topics.join(" "), it.from).to_lowercase();
            low.split_whitespace().all(|word| text.contains(word))
        });
        let has: HashSet<_> = all.iter().map(|it| it.1.id).collect();
        all.extend(
            self.gathers(|host| if host.found.0 == words { &host.found.1 } else { &[] })
                .into_iter()
                .filter(|it| !has.contains(&it.1.id)),
        );
        all.sort_by_key(|it| Reverse(it.1.at));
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
