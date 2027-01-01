//! How large what the window knows is, by owner: kinds, how many and how large, and never a word of a person. Whoever wants to
//! know why Nova takes so much reads this first. It goes through everything, so nobody asks for it in a picture.

use crate::{Desk, chat::Chat, held::Held};
use nova_model::{Body, Item, Row, Thing};
use serde::Serialize;
use std::{collections::HashMap, fmt, io};

/// Something that takes memory: what it is, how many of them, and how large they are together.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Weight {
    pub what: &'static str,
    pub many: usize,
    pub bytes: usize,
}

/// Counts and keeps nothing.
struct Count(usize);

impl io::Write for Count {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0 += bytes.len();
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// So long it is when it is written down. Nearly all of what is large here is words, and those are as long in memory.
pub fn written(it: &impl Serialize) -> usize {
    let mut count = Count(0);
    // What cannot be written has counted until there.
    _ = serde_json::to_writer(&mut count, it);
    count.0
}

/// The same of what is never written down, by the words in which a test shows it.
pub(crate) fn shown(it: &impl fmt::Debug) -> usize {
    let mut count = Count(0);
    _ = fmt::write(&mut count, format_args!("{it:?}"));
    count.0
}

/// The room of so many of these beside what they point to.
pub(crate) const fn room<T>(many: usize) -> usize {
    many * size_of::<T>()
}

impl fmt::Write for Count {
    fn write_str(&mut self, words: &str) -> fmt::Result {
        self.0 += words.len();
        Ok(())
    }
}

#[derive(Default)]
struct Sums(HashMap<&'static str, (usize, usize)>);

impl Sums {
    fn add(&mut self, what: &'static str, many: usize, bytes: usize) {
        let of = self.0.entry(what).or_default();
        (of.0, of.1) = (of.0 + many, of.1 + bytes);
    }

    fn all(self) -> Vec<Weight> {
        let all = self.0.into_iter().filter(|(_, (many, _))| *many > 0);
        let mut all: Vec<_> = all.map(|(what, (many, bytes))| Weight { what, many, bytes }).collect();
        all.sort_unstable_by_key(|it| (std::cmp::Reverse(it.bytes), it.what));
        all
    }
}

fn kind(it: &Item) -> &'static str {
    match it.body {
        Body::Said(_) => "messages in talks",
        Body::Words { .. } => "words of agents",
        Body::Thought { .. } => "thoughts",
        Body::Call(_) | Body::Did(_) => "steps in talks",
        _ => "all else in talks",
    }
}

fn row(it: &Row) -> &'static str {
    match it {
        Row::Thing(Thing { from: Some(_), .. }) => "helpers in the list",
        Row::Thing(_) => "sessions and pages in the list",
        Row::Decision(_) => "cards",
        Row::Draft(_) => "drafts",
        _ => "all else that computers list",
    }
}

fn chat(it: &Chat, to: &mut Sums) {
    it.items().for_each(|item| to.add(kind(item), 1, room::<Item>(1) + written(item)));
    let (rows, bytes) = it.rows_weigh();
    to.add("rows of talks", rows, bytes);
}

impl Desk {
    /// All of it, the largest first.
    pub fn weighs(&self) -> Vec<Weight> {
        let mut to = Sums::default();
        self.chats.iter().for_each(|it| chat(it, &mut to));
        to.add("talks", self.chats.len(), room::<Chat>(self.chats.capacity()));
        self.rows.values().for_each(|it| to.add(row(&it.row), 1, room::<Held>(1) + written(&it.row)));
        let (places, bytes) = self.rows.places();
        to.add("places in the list", places, bytes);
        let under = self.under.values().flatten();
        under.for_each(|it| to.add("rows under what is on its way", 1, room::<Row>(1) + written(it)));
        self.slips
            .values()
            .for_each(|it| to.add("what is typed", 1, written(it) + it.hand.capacity() + it.by_hand.weighs()));
        for (_, files) in self.names.values() {
            to.add("names of files", files.paths.len(), files.bytes());
        }
        let slashes = self.slashes.values().map(|(_, it)| (it.len(), written(it)));
        slashes.for_each(|(many, bytes)| to.add("what agents do behind a slash", many, bytes));
        let (mail, bytes) = self.came.weighs();
        to.add("letters", mail, bytes);
        for host in &self.hosts {
            to.add("computers", 1, written(&host.agents) + written(&host.spent) + written(&host.library));
        }
        self.gifts.values().for_each(|it| to.add("files on their way", 1, it.bytes()));
        to.all()
    }
}
