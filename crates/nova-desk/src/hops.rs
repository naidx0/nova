//! What agents say to each other: one kind of line in the talk of either, and all of one piece of work in the order of time.

use crate::{
    Asked, Desk, Show,
    chat::{Helper, RowId},
    places::View,
    row::Is,
    words::Ends,
};
use nova_model::{
    Body, Did, Fares, Get, Got, Hop, Item, ItemId, LINE, Ms, No, Said, Sending, Sent, Thing, ThingId, Who, clip,
    plain_line,
};
use std::{
    borrow::Cow,
    collections::{BTreeMap, HashSet},
    hash::{DefaultHasher, Hash, Hasher},
};

#[derive(Clone, Debug, PartialEq)]
pub struct Passed<'a> {
    /// The message. Its answer has the same id.
    pub id: ItemId,
    pub answer: bool,
    pub from: ThingId,
    pub to: ThingId,
    /// What the other one was called then, for when it is gone. Empty: that is not known.
    pub name: &'a str,
    pub line: Cow<'a, str>,
    pub at: Ms,
    pub is: Arrived,
    /// Where it was said, in the talk of `from`, or where it is heard when that is not known.
    pub place: (ThingId, Option<ItemId>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arrived {
    There,
    /// It is not delivered yet.
    Late,
    /// It never comes.
    Never,
    /// Its answer is still to come.
    Waits,
    /// The person cancelled it before it was heard.
    Cancelled,
}

impl<'a> Passed<'a> {
    pub fn of(hop: &'a Hop) -> Self {
        let is = match hop.sent {
            _ if hop.answer => Arrived::There,
            Sent::Waiting => Arrived::Late,
            Sent::Unsure | Sent::NotSent => Arrived::Never,
            Sent::TakenBack => Arrived::Cancelled,
            Sent::Starting | Sent::Taken if hop.waits => Arrived::Waits,
            Sent::Starting | Sent::Taken => Arrived::There,
        };
        // The one who hears it has a message under its own id.
        let place = match hop.item {
            None if !hop.answer => (hop.to, Some(hop.id)),
            item => (hop.from, item),
        };
        Self {
            id: hop.id,
            answer: hop.answer,
            from: hop.from,
            to: hop.to,
            name: "",
            line: (&*hop.line).into(),
            at: hop.at,
            is,
            place,
        }
    }

    /// Nobody heard it yet, so the person can still cancel it: `take_back` in the talk of `to`.
    pub fn cancels(&self) -> bool {
        self.is == Arrived::Late && !self.answer
    }

    /// How it stands, when it did not simply arrive.
    pub fn stands(&self) -> &'static str {
        match self.is {
            Arrived::There | Arrived::Waits => "",
            Arrived::Late => "Not delivered yet",
            Arrived::Never => "Never delivered",
            Arrived::Cancelled => "Cancelled",
        }
    }
}

/// The messages that this item of a talk is, for the lines in it. Nothing: it is something else, or of a time when nobody
/// wrote down whose they are.
pub(crate) fn told<'a>(item: &'a Item, open: bool) -> Option<Is<'a>> {
    let me = item.thing;
    let one = |letter| Some(Is::Passed { all: vec![letter], whole: "", open: false });
    match &item.body {
        Body::Did(Did { said: Some(Sending { id, line, waits }), thing: Some(to), name, no: None, .. }) => {
            one(Passed {
                id: *id,
                answer: false,
                from: me,
                to: *to,
                name,
                line: line.into(),
                at: item.at,
                is: if *waits { Arrived::Waits } else { Arrived::There },
                place: (*to, Some(*id)),
            })
        }
        Body::Said(Said { by: Who::Agent(by), answers, .. }) if *by == me && !answers.is_empty() => {
            let all = answers.iter().map(|it| Passed {
                id: it.to,
                answer: true,
                from: it.from,
                to: me,
                name: "",
                line: (&*it.line).into(),
                at: item.at,
                is: Arrived::There,
                place: (it.from, it.last),
            });
            Some(Is::Passed { all: all.collect(), whole: "", open: false })
        }
        // What a helper was told first is its order and stands there in full, and so does one that can be sent again.
        Body::Said(Said { by: Who::Agent(by), text, sent, .. })
            if *by != me && item.n > 1 && !matches!(sent, Sent::Unsure | Sent::NotSent) =>
        {
            let is = match sent {
                Sent::Waiting => Arrived::Late,
                Sent::TakenBack => Arrived::Cancelled,
                _ => Arrived::There,
            };
            let letter = Passed {
                id: item.id,
                answer: false,
                from: *by,
                to: me,
                name: "",
                line: clip(&plain_line(text), LINE).into(),
                at: item.at,
                is,
                place: (me, Some(item.id)),
            };
            Some(Is::Passed { all: vec![letter], whole: text, open })
        }
        _ => None,
    }
}

/// So many signs lie beside each other at most in the head of a block.
const SIGNS: usize = 5;

/// Those that one turn put on some work, as their block in the talk says it.
#[derive(Debug, Default)]
pub struct Job {
    /// "2 helpers" or the part of the work that all of them do, and when it is over how many are done.
    pub name: String,
    pub ends: Ends,
    pub asks: usize,
    at_work: usize,
    took: Ms,
    /// The signs of the first of them, by their places.
    pub signs: Vec<usize>,
    /// It shows who helps: while one is at work, or when a person opened it.
    pub open: bool,
    /// In the order in which they were sent. None when it is only its head.
    pub crew: Vec<Helper>,
    /// The last message of this talk came in the same turn, so a way to theirs stands here: "12 messages".
    pub messages: Option<String>,
    pub among: Among,
}

/// Whose messages stand beside a session: between it and those that one block of its talk put on some work.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Among {
    pub session: ThingId,
    pub who: Vec<ThingId>,
    /// None of theirs is older.
    began: Ms,
}

impl Among {
    pub fn has(&self, it: &Passed) -> bool {
        let with = |me, other| me == self.session && self.who.contains(&other);
        with(it.from, it.to) || with(it.to, it.from)
    }
}

impl Job {
    /// All of them did what they should, and nobody is asked anything.
    pub fn is_well(&self) -> bool {
        self.asks == 0 && self.ends.done() == self.ends.all
    }

    /// They are at it, so nobody has to open it.
    pub fn works(&self) -> bool {
        self.ends.over < self.ends.all
    }

    /// Behind the name: "2 at work, 3 done", and when it is over "1 failed, 14 min".
    pub fn says(&self) -> String {
        let count = |n: usize, what| (n > 0).then(|| format!("{n} {what}"));
        let goes = self.works();
        let begins =
            [count(self.at_work, "at work"), count(self.ends.done(), "done")].into_iter().flatten().filter(|_| goes);
        let took = crate::words::took_them(self.took).filter(|_| !goes);
        begins.chain(self.ends.rest()).chain(took).collect::<Vec<_>>().join(", ")
    }
}

/// The part of the work, when it was given a name. The folder of a copy is none.
pub(crate) fn part_of(it: &Thing) -> Option<&str> {
    it.part.as_deref().filter(|it| {
        !it.trim().is_empty() && !it.starts_with(['/', '~', '.']) && !it.contains(":\\") && !it.contains(":/")
    })
}

/// All that was said in one piece of work, as far as it is here.
#[derive(Debug, Default)]
pub struct Trace {
    /// By their place. Two of one moment can have the same.
    hops: BTreeMap<(u64, ItemId, bool), Hop>,
    /// There are some before these.
    pub older: bool,
    pub loaded: bool,
    /// Why there are none, in words.
    pub no: Option<String>,
    /// When something happened last in this work, as this was asked for.
    asked: Option<Ms>,
}

impl Trace {
    /// The oldest first.
    pub fn letters(&self) -> impl DoubleEndedIterator<Item = Passed<'_>> {
        self.hops.values().map(Passed::of)
    }

    pub fn many(&self) -> usize {
        self.hops.len()
    }

    /// How many are between those, and whether there may be some before what is here.
    pub fn many_among(&self, of: &Among) -> (usize, bool) {
        let older = self.older && self.hops.values().next().is_none_or(|it| it.at >= of.began);
        (self.letters().filter(|it| of.has(it)).count(), older)
    }
}

impl Desk {
    /// What this session is called in such a line. `was`: its name then, if that is known.
    pub fn name_then<'a>(&'a self, id: ThingId, was: &'a str) -> &'a str {
        match self.thing(id) {
            Some(it) => &it.name,
            None if was.is_empty() => "a session that is gone",
            None => was,
        }
    }

    /// "Till to Prices", and in the talk of one of them, `me`, only the other one: "To Prices", "From Till".
    pub fn between(&self, it: &Passed, me: Option<ThingId>) -> String {
        match me {
            Some(me) if me == it.from => format!("To {}", self.name_then(it.to, it.name)),
            Some(me) if me == it.to => format!("From {}", self.name_then(it.from, it.name)),
            _ => crate::words::capital(&format!(
                "{} to {}",
                self.name_then(it.from, it.name),
                self.name_then(it.to, it.name)
            )),
        }
    }

    /// "All 25 messages", as far as one knows how many there are.
    pub fn follows(&self, thing: ThingId) -> String {
        let many = self.trace(self.work_of(thing)).filter(|it| it.many() > 0);
        many.map_or("All messages".into(), |it| {
            format!("All {}{} messages", it.many(), if it.older { "+" } else { "" })
        })
    }

    /// The session in which the work began that this one is a part of.
    pub fn work_of(&self, thing: ThingId) -> ThingId {
        let mut at = thing;
        // Two that name each other are no reason to go round for ever.
        for _ in 0..64 {
            let Some(from) = self.thing(at).and_then(|it| it.from) else { break };
            if from == at || self.nova() == Some(from) || self.thing(from).is_none_or(|it| !it.is_thread()) {
                break;
            }
            at = from;
        }
        at
    }

    /// All messages of the work of this session, beside it.
    pub fn follow_all(&mut self, thing: ThingId) {
        self.among.remove(&self.work_of(thing));
        self.shows_trace(thing);
    }

    /// Only those of one block of its talk, all of them, however long ago that was.
    pub fn follow_job(&mut self, of: Among) {
        let (thing, work) = (of.session, self.work_of(of.session));
        self.among.insert(work, of);
        self.shows_trace(thing);
        self.all_among(work);
    }

    /// Whose messages the page of this work shows. None: everybody's.
    pub fn among(&self, work: ThingId) -> Option<&Among> {
        self.among.get(&work)
    }

    fn all_among(&mut self, work: ThingId) {
        let (of, trace) = (self.among.get(&work), self.traces.get(&work));
        if of.zip(trace).is_some_and(|(of, trace)| trace.many_among(of).1) {
            self.older_letters(work);
        }
    }

    fn shows_trace(&mut self, thing: ThingId) {
        let view = View::Trace(self.work_of(thing));
        self.show(Show::Trace(self.work_of(thing)));
        // It stands beside the one that one is in, and nowhere twice.
        let (there, here) =
            (self.places.tab_of(view).map(|it| it.id), self.places.tab_of(View::Thing(thing)).map(|it| it.id));
        if let Some(tab) = there.filter(|_| there != here) {
            self.places.shut(tab, view);
        }
        self.view_beside(thing, view);
    }

    pub fn trace(&self, work: ThingId) -> Option<&Trace> {
        self.traces.get(&work)
    }

    /// Goes to where this was said. `None` as an item: only to that session.
    pub fn go_to_letter(&mut self, work: ThingId, (thing, item): (ThingId, Option<ItemId>)) {
        if self.thing(thing).is_none() {
            return self.say_note(crate::words::GONE_LINK);
        }
        self.go_to(thing, item);
        self.came_by = Some((thing, work));
    }

    /// The last thing in this talk that one agent said to another.
    pub fn last_letter(&self, thing: ThingId) -> Option<ItemId> {
        let chat = self.chat(thing).filter(|it| !it.nova)?;
        chat.newest().find(|it| told(it, false).is_some()).map(|it| it.id)
    }

    /// Where a way to all messages stands, when no block of its turn has one. There is none to a single message, and none
    /// beside "Cancel".
    pub fn follows_at(&self, thing: ThingId) -> Option<ItemId> {
        let (chat, last) = (self.chat(thing)?, self.last_letter(thing)?);
        let item = chat.item(last)?;
        let cancels = matches!(told(item, false), Some(Is::Passed { all, .. }) if all.iter().any(Passed::cancels));
        let single = self.trace(self.work_of(thing)).is_some_and(|it| it.many() == 1 && !it.older);
        (!cancels && !single && chat.job(item.n).is_empty()).then_some(last)
    }

    /// What this block of those that help shows. While one of them is at work it says of each what it does, and when all are
    /// over it is one line, until one opens it. One alone is that line in any case.
    pub fn job(&self, thing: ThingId, row: RowId, open: bool) -> Job {
        let Some(chat) = self.chat(thing) else { return Job::default() };
        let Some(n) = chat.item(row.item).map(|it| it.n) else { return Job::default() };
        let who: Vec<ThingId> = chat
            .job(n)
            .into_iter()
            .filter_map(|it| if let Body::Did(did) = &it.body { did.thing } else { None })
            .collect();
        let things: Vec<&Thing> = who.iter().filter_map(|it| self.thing(*it)).collect();
        // One that is gone is over.
        let works = things.iter().filter(|it| it.busy()).count();
        let asking = self.helpers_asking(thing);
        let needs = |it: &&&Thing| it.fares(self.now) == Fares::Needs || it.busy() && asking.contains(&it.id);
        let at_work = things.iter().filter(|it| it.busy() && !needs(it)).count();
        let signs = things.iter().take(SIGNS).map(|it| self.who(it)).collect();
        let asks = things.iter().filter(needs).count();
        // In the order in which they were sent: they stand in the middle of a talk, and nobody changes place there.
        let open = open || works > 0 || asks > 0 || who.len() == 1;
        let crew: Vec<Helper> = if open { who.iter().filter_map(|it| self.helper(*it)).collect() } else { vec![] };
        let part =
            things.first().and_then(|it| part_of(it)).filter(|part| things.iter().all(|it| part_of(it) == Some(part)));
        let ends = Ends {
            all: who.len(),
            over: who.len() - works,
            ..Ends::of(things.iter().map(|it| (it.fares(self.now), !it.busy())))
        };
        let took = things
            .iter()
            .map(|it| it.touched)
            .max()
            .zip(things.iter().map(|it| it.made).min())
            .map_or(0, |(end, from)| end - from);
        let name = if works == 0 {
            part.into_iter().map(Into::into).chain([ends.helped()]).collect::<Vec<String>>().join(", ")
        } else {
            part.map_or_else(|| crate::words::many(who.len(), "helper", "helpers"), Into::into)
        };
        let block = |n| chat.job(n).first().map(|it| it.id);
        let last = self.last_letter(thing).and_then(|it| chat.item(it));
        let began = chat.job(n).iter().map(|it| it.at).chain(things.iter().map(|it| it.made)).min().unwrap_or(0);
        let among = Among { session: thing, who, began };
        let messages = last.filter(|it| block(it.n) == block(n)).map(|_| {
            let known = self.trace(self.work_of(thing)).map(|it| it.many_among(&among));
            match known.unwrap_or_default() {
                (0, _) => crate::words::THEIR_MESSAGES.into(),
                (1, false) => "1 message".into(),
                (many, older) => format!("{many}{} messages", if older { "+" } else { "" }),
            }
        });
        Job { name, ends, asks, at_work, took, signs, open, crew, messages, among }
    }

    /// The blocks in sight are drawn again when something in them changed.
    fn look_at_jobs(&mut self) {
        self.sees_blocks();
        for view in self.in_sight() {
            let View::Thing(thing) = view else { continue };
            let Some(rows) = self.chat(thing).map(|it| it.jobs()).filter(|it| !it.is_empty()) else { continue };
            let mut now = DefaultHasher::new();
            for row in &rows {
                let open = self.is_block_open(thing, *row);
                let job = self.job(thing, *row, open);
                (open, &job.name, job.ends, job.asks, &job.messages).hash(&mut now);
                job.crew
                    .iter()
                    .for_each(|it| (it.thing, &it.does, &it.line, it.took, it.asks, it.steps).hash(&mut now));
            }
            let now = now.finish();
            if let Some(chat) = self.chats.iter_mut().find(|it| it.thing == thing).filter(|it| it.shown_jobs != now) {
                chat.shown_jobs = now;
                rows.iter().for_each(|it| chat.touch(it.item));
            }
        }
    }

    /// The messages that one came from to this session, while one is still there.
    pub fn came_by(&self, thing: ThingId) -> Option<ThingId> {
        self.came_by.filter(|it| it.0 == thing).map(|it| it.1)
    }

    pub fn back_to_letters(&mut self) {
        if let Some((_, work)) = self.came_by.take() {
            self.go(View::Trace(work));
        }
    }

    pub fn older_letters(&mut self, work: ThingId) {
        let first = self.traces.get(&work).filter(|it| it.older).and_then(|it| it.hops.keys().next().map(|it| it.0));
        if first.is_some() {
            self.ask_letters(work, first);
        }
    }

    fn ask_letters(&mut self, work: ThingId, before: Option<u64>) {
        let waits = self.asked.values().any(|(_, it)| matches!(it, Asked::Hops(is, _) if *is == work));
        if let Some(h) = self.host_of(work.0).filter(|h| !waits && self.hosts[*h].reach == crate::Reach::Here) {
            self.ask(h, Asked::Hops(work, before), Get::Hops { thing: work, before });
        }
    }

    /// Those that one sees are asked for again when something happened in their work. Of others nothing is kept.
    pub(crate) fn look_at_letters(&mut self) {
        // Words that stream change none of it, and it would cost a quarter of a millisecond each time.
        if !std::mem::take(&mut self.told) && !self.sight_changed() {
            return;
        }
        if self.came_by.is_some_and(|(thing, _)| self.front() != View::Thing(thing)) {
            self.came_by = None;
        }
        self.look_at_jobs();
        // A talk with such a line says how many there are.
        let work = |it| match it {
            View::Trace(work) => Some(work),
            View::Thing(id) => self.last_letter(id).map(|_| self.work_of(id)),
            _ => None,
        };
        let mut seen: Vec<ThingId> = self.in_sight().into_iter().filter_map(work).collect();
        seen.sort_unstable();
        seen.dedup();
        self.traces.retain(|work, _| seen.contains(work) || self.places.tab_of(View::Trace(*work)).is_some());
        self.among.retain(|work, _| self.places.tab_of(View::Trace(*work)).is_some());
        for work in seen {
            let last = self.all_of_work(work).into_iter().map(|it| it.touched).max();
            let trace = self.traces.entry(work).or_default();
            let waits = self.asked.values().any(|(_, it)| matches!(it, Asked::Hops(is, _) if *is == work));
            if !waits && (!trace.loaded || trace.asked != last) {
                trace.asked = last;
                self.ask_letters(work, None);
            }
        }
    }

    /// The session that began it, and all that helped it or helped one of those.
    fn all_of_work(&self, work: ThingId) -> Vec<&Thing> {
        let (mut all, mut seen) = (vec![], HashSet::from([work]));
        let mut next = vec![work];
        while let Some(id) = next.pop() {
            all.extend(self.thing(id).filter(|it| it.id == work || self.work_of(it.id) == work));
            next.extend(
                self.rows.kin(id).filter(|it| it.from == Some(id)).map(|it| it.id).filter(|it| seen.insert(*it)),
            );
        }
        all
    }

    pub(crate) fn letters_came(&mut self, work: ThingId, before: Option<u64>, got: Result<Got, No>) {
        let Some(trace) = self.traces.get_mut(&work) else { return };
        let was = (trace.many(), trace.older);
        match got {
            Ok(Got::Hops { hops, older }) => {
                // Between these and what was here before may lie more than came: then only these count.
                let first = hops.iter().map(|it| it.n).min().unwrap_or(u64::MAX);
                let joins = before.is_some() || trace.hops.keys().next_back().is_some_and(|last| last.0 >= first);
                if !joins {
                    trace.hops.clear();
                }
                if before.is_some() || trace.hops.keys().next().is_none_or(|it| it.0 >= first) {
                    trace.older = older;
                }
                trace.hops.extend(hops.into_iter().map(|it| ((it.n, it.id, it.answer), it)));
                (trace.loaded, trace.no) = (true, None);
            }
            Ok(_) => {}
            Err(why) => (trace.loaded, trace.no) = (true, Some(why.words)),
        }
        if was != (trace.many(), trace.older) {
            self.all_among(work);
            let last: Vec<_> = self
                .chats
                .iter()
                .map(|it| it.thing)
                .filter(|it| self.work_of(*it) == work)
                .filter_map(|it| Some((it, self.last_letter(it)?)))
                .collect();
            for (thing, item) in last {
                self.chats.iter_mut().filter(|it| it.thing == thing).for_each(|it| it.touch(item));
            }
        }
        self.told = true;
        self.show(Show::Trace(work));
    }
}
