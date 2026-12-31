//! When something came into what is remembered, or changed there: of the folders that somebody looks at, the newest first.

use crate::{Asked, Desk};
use nova_model::{Act, AskMoments, Get, Memory, MemoryId, Moment, MomentBy, MomentChange, MomentLine, Ms, Rev};
use std::{
    borrow::Cow,
    cmp::Reverse,
    collections::HashMap,
    mem::{Discriminant, discriminant},
};

/// So many come at once.
const PART: u32 = 30;

/// Of one computer and one folder.
pub(crate) struct Heard {
    /// How it stood with what is remembered there when they were asked for.
    of: (usize, Rev),
    all: Vec<Moment>,
    /// There are older ones.
    more: bool,
}

type Folder = Option<String>;

/// What was asked for: of this folder, how it stood then, and whether older ones than those that are here.
pub(crate) struct Of {
    folder: Folder,
    of: (usize, Rev),
    older: bool,
    count: u32,
}

/// What a line says, for finding the same one on another computer. One of a newer Nova is like no other.
fn what(it: &MomentChange) -> Option<(Discriminant<MomentChange>, MemoryId, &str)> {
    it.about().map(|(id, text)| (discriminant(it), id, text))
}

impl Desk {
    /// These folders as the engine there writes them (`key` in its tools.rs), each once. A sentence that it has not answered
    /// yet still has its folder as somebody typed it.
    fn folders_at(&self, h: usize, folders: &[Folder]) -> Vec<Folder> {
        let windows = self.hosts[h].system == "windows";
        let plain = |it: &String| {
            let it = if windows { it.replace('/', "\\").to_lowercase() } else { it.clone() };
            match it.trim_end_matches(['/', '\\'][usize::from(windows)]) {
                "" => it,
                cut if cut.ends_with(':') => it,
                cut => cut.to_owned(),
            }
        };
        let mut all: Vec<_> = folders.iter().map(|it| it.as_ref().map(plain)).collect();
        all.sort();
        all.dedup();
        all
    }

    fn moments_lack(&self, h: usize, folder: &Folder) -> Option<(usize, Rev)> {
        let its = self.all::<Memory>().filter(|(_, at)| *at == h);
        let now = its.fold((0, 0), |(n, last), (it, _)| (n + 1, last.max(it.rev)));
        let asked =
            || self.asked.values().any(|(at, it)| *at == h && matches!(it, Asked::Moments(it) if it.folder == *folder));
        let had = self.moments.get(&(h, folder.clone())).map(|it| it.of);
        (had != Some(now) && !asked()).then_some(now)
    }

    /// Something changed there since they were asked for.
    pub fn moments_due(&self, folders: &[Folder]) -> bool {
        let lacks = |h: usize| self.folders_at(h, folders).iter().any(|it| self.moments_lack(h, it).is_some());
        self.own_here().into_iter().any(lacks)
    }

    pub fn ask_moments(&mut self, folders: &[Folder]) {
        for h in self.own_here() {
            for folder in &self.folders_at(h, folders) {
                if let Some(now) = self.moments_lack(h, folder) {
                    // As many as are here already: one can stand deep in them.
                    let had = self.moments.get(&(h, folder.clone())).map_or(0, |it| it.all.len() as u32);
                    self.asks_moments(h, folder.clone(), now, None, had.max(PART));
                }
            }
        }
    }

    /// For who comes near the end of those that are here.
    pub fn ask_older_moments(&mut self, folders: &[Folder]) {
        for h in self.own_here() {
            for folder in &self.folders_at(h, folders) {
                let asked =
                    |it: &(usize, Asked)| it.0 == h && matches!(&it.1, Asked::Moments(it) if it.folder == *folder);
                let had = self.moments.get(&(h, folder.clone())).filter(|it| it.more);
                let last = had.and_then(|it| Some((it.of, it.all.last().map(|it| (it.at, it.id))?)));
                if let Some((of, last)) = last.filter(|_| !self.asked.values().any(asked)) {
                    self.asks_moments(h, folder.clone(), of, Some(last), PART);
                }
            }
        }
    }

    fn asks_moments(
        &mut self,
        h: usize,
        folder: Folder,
        of: (usize, Rev),
        before: Option<(Ms, nova_model::MomentId)>,
        count: u32,
    ) {
        let get = Get::Moments(AskMoments { folder: folder.clone(), before, count });
        self.ask(h, Asked::Moments(Of { folder, of, older: before.is_some(), count }), get);
    }

    pub(crate) fn moments_came(&mut self, h: usize, Of { folder, of, older, count }: Of, new: Vec<Moment>) {
        let more = new.len() >= count as usize;
        let heard = self.moments.entry((h, folder)).or_insert(Heard { of, all: vec![], more });
        if older {
            heard.all.extend(new);
        } else {
            heard.all = new;
        }
        (heard.of, heard.more) = (of, more);
    }

    /// Every computer that is here has said what it knows of these.
    pub fn moments_heard(&self, folders: &[Folder]) -> bool {
        let all = |h: usize| self.folders_at(h, folders).into_iter().all(|it| self.moments.contains_key(&(h, it)));
        self.own_here().into_iter().all(all)
    }

    /// Of all computers of the person, each with which one it is of. What is about everything is on each of them, and each
    /// can have noted the same of it: that stands here once, from the computer where it was said when that is known.
    pub fn moments(&self, folders: &[Folder]) -> Vec<(usize, Cow<'_, Moment>)> {
        let heard = self
            .moments
            .iter()
            .filter(|((h, folder), _)| self.counts(*h) && self.folders_at(*h, folders).contains(folder));
        let mut all: Vec<_> = heard.flat_map(|((h, _), it)| it.all.iter().map(|it| (*h, it))).collect();
        let here = |h: usize, it: &Moment| match it.by {
            MomentBy::Session(id) => self.host_of(id.0) == Some(h),
            _ => false,
        };
        all.sort_by_key(|(h, it)| (!here(*h, it), self.away(*h), *h));
        // From which computer each line of what is about everything is.
        let mut from = HashMap::new();
        for (h, it) in all.iter().filter(|(_, it)| it.folder.is_none()) {
            for what in it.did.iter().filter_map(|line| what(&line.change)) {
                from.entry(what).or_insert(*h);
            }
        }
        let twice =
            |h: usize, it: &MomentLine| what(&it.change).and_then(|it| from.get(&it)).is_some_and(|at| *at != h);
        let mut all: Vec<_> = all
            .into_iter()
            .filter_map(|(h, it)| {
                if it.folder.is_some() || !it.did.iter().any(|line| twice(h, line)) {
                    return Some((h, Cow::Borrowed(it)));
                }
                let did: Vec<_> = it.did.iter().filter(|line| !twice(h, line)).cloned().collect();
                (!did.is_empty()).then(|| (h, Cow::Owned(Moment { did, ..it.clone() })))
            })
            .collect();
        all.sort_by_key(|(_, it)| Reverse((it.at, it.id)));
        all
    }

    /// All of that moment is undone, or only the line with this number. `again`: it is done once more.
    pub fn take_back_moment(&mut self, h: usize, moment: nova_model::MomentId, line: Option<i64>, again: bool) {
        self.act_on(h, moment.0, Act::TakeBackMoment { moment, line, again });
    }
}
