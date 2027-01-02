//! What agents say to each other: one kind of line in the talk of either, and all of one piece of work in the order of time.

use crate::{
    Asked, Desk, Show,
    chat::{Chat, Helper, RowId, by_call, given_to},
    places::View,
    words::{Ends, Stand},
};
use nova_model::{
    Body, Did, Fares, Get, Got, Hop, Item, ItemId, LINE, Ms, No, Said, Sending, Sent, Thing, ThingId, Who, Why, clip,
    plain_line,
};
use std::{
    borrow::Cow,
    collections::{BTreeMap, HashMap, HashSet},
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
            Arrived::Cancelled => "Canceled",
        }
    }
}

/// The other session of each message that this item of a talk is. None: it is something else, or of a time when nobody wrote
/// down whose they are. What a helper was told first is its order and stands there in full, and so does one that can be sent
/// again.
pub(crate) fn others(item: &Item) -> Vec<ThingId> {
    let me = item.thing;
    match &item.body {
        Body::Did(Did { said: Some(_), thing: Some(to), no: None, .. }) => vec![*to],
        Body::Said(Said { by: Who::Agent(by), answers, .. }) if *by == me => answers.iter().map(|it| it.from).collect(),
        Body::Said(Said { by: Who::Agent(by), sent, .. })
            if item.n > 1 && !matches!(sent, Sent::Unsure | Sent::NotSent) =>
        {
            vec![*by]
        }
        _ => vec![],
    }
}

/// Each message that the item is, with the other session of it. An answer has the name of what it answers.
pub(crate) fn names_of(item: &Item) -> Vec<(ThingId, ItemId)> {
    let others = others(item);
    match &item.body {
        Body::Did(Did { said: Some(it), .. }) => others.into_iter().map(|other| (other, it.id)).collect(),
        Body::Said(said) if said.by == Who::Agent(item.thing) => {
            others.into_iter().zip(&said.answers).map(|(other, it)| (other, it.to)).collect()
        }
        _ => others.into_iter().map(|other| (other, item.id)).collect(),
    }
}

/// The questions that this item brings the answers to.
pub(crate) fn answers(item: &Item) -> impl Iterator<Item = ItemId> {
    let all = if let Body::Said(said) = &item.body { &said.answers[..] } else { &[] };
    all.iter().map(|it| it.to)
}

/// The messages with this other one that the item is, each with all of its words, as far as they are here.
fn letters<'a>(item: &'a Item, other: ThingId) -> Vec<(Passed<'a>, &'a str)> {
    let me = item.thing;
    match &item.body {
        Body::Did(Did { said: Some(Sending { id, line, waits }), name, .. }) => {
            let is = if *waits { Arrived::Waits } else { Arrived::There };
            let (line, place) = (Cow::from(line), (other, Some(*id)));
            vec![(Passed { id: *id, answer: false, from: me, to: other, name, line, at: item.at, is, place }, "")]
        }
        Body::Said(Said { by: Who::Agent(by), answers, .. }) if *by == me => {
            let its = answers.iter().filter(|it| it.from == other);
            let one = |it: &'a nova_model::Answered| Passed {
                id: it.to,
                answer: true,
                from: other,
                to: me,
                name: "",
                line: (&*it.line).into(),
                at: item.at,
                is: Arrived::There,
                place: (other, it.last),
            };
            its.map(|it| (one(it), words_of(item, it))).collect()
        }
        Body::Said(Said { text, sent, .. }) => {
            let is = match sent {
                Sent::Waiting => Arrived::Late,
                Sent::TakenBack => Arrived::Cancelled,
                _ => Arrived::There,
            };
            let line = clip(&plain_line(text), LINE).into();
            let place = (me, Some(item.id));
            vec![(
                Passed { id: item.id, answer: false, from: other, to: me, name: "", line, at: item.at, is, place },
                text,
            )]
        }
        _ => vec![],
    }
}

/// All that came back with this answer. The engine puts those that come together into one message, each behind the name of
/// its session: `49f265 "Till" is done. It says:`.
fn words_of<'a>(item: &'a Item, of: &nova_model::Answered) -> &'a str {
    let Body::Said(Said { text, answers, .. }) = &item.body else { return "" };
    // One of a time when they had no names in front is seen whole, and of several their first lines.
    let whole = if answers.len() == 1 { text } else { "" };
    let (mut from, mut begins) = (0, vec![]);
    for it in answers {
        let name = format!("{} \"", nova_model::tools::short(it.from.0));
        let is = |at: &usize| *at == 0 || text[..*at].ends_with('\n');
        let at = text[from..].match_indices(&name).map(|it| from + it.0).find(is);
        let Some(at) = at else { return whole };
        begins.push((it.to, at));
        from = at + name.len();
    }
    let Some(at) = begins.iter().position(|it| it.0 == of.to) else { return whole };
    let its = text[begins[at].1..begins.get(at + 1).map_or(text.len(), |it| it.1)].trim_end();
    let its = its.strip_suffix(nova_model::IN_COPIES).unwrap_or(its);
    // Without its name, which stands beside it. That it did not simply end well is a part of what came back.
    let its = its.splitn(3, '"').nth(2).unwrap_or(its).trim_start_matches(':').trim();
    its.strip_prefix("is done. It says:").map_or(its, str::trim)
}

/// One row of what this talk and another session said to each other: what was sent with the answers to it, or what came, and what
/// came right behind that.
#[derive(Clone, Debug, PartialEq)]
pub struct Talk<'a> {
    pub other: ThingId,
    /// What this session said, when the row is about that. What came back stands under it.
    pub asked: Option<Passed<'a>>,
    pub newest: Passed<'a>,
    pub many: usize,
    /// Since when an answer of the other one is waited for.
    pub waits: Option<Ms>,
    /// Those that nobody heard yet, the oldest first: the person can still cancel each of them.
    pub late: Vec<Passed<'a>>,
    /// All of them with all their words, the oldest first, once the row is open.
    pub all: Vec<(Passed<'a>, &'a str)>,
}

impl<'a> Talk<'a> {
    /// `items`: the messages of the row with what they are in, the oldest first.
    /// `called`: what the other one was called, for when these do not say it.
    /// `answered`: whether the answer to a question is in the talk already, also in a later turn.
    pub(crate) fn of(
        other: ThingId,
        items: &[(&'a Item, ItemId)],
        called: &'a str,
        open: bool,
        answered: impl Fn(ItemId) -> bool,
    ) -> Option<Self> {
        let mut all: Vec<_> =
            items.iter().flat_map(|(it, id)| letters(it, other).into_iter().filter(move |it| it.0.id == *id)).collect();
        // An answer does not say what the one was called that is gone since, and a question before it does.
        let name = all.iter().rev().map(|it| it.0.name).find(|it| !it.is_empty()).unwrap_or(called);
        for (it, _) in &mut all {
            it.name = Some(it.name).filter(|it| !it.is_empty()).unwrap_or(name);
        }
        let newest = all.last()?.0.clone();
        let waits = all.iter().map(|it| &it.0).rfind(|it| it.is == Arrived::Waits && !answered(it.id)).map(|it| it.at);
        Some(Self {
            other,
            asked: all.first().map(|it| &it.0).filter(|it| !it.answer && it.to == other).cloned(),
            newest,
            many: all.len(),
            waits,
            late: all.iter().map(|it| &it.0).filter(|it| it.cancels()).cloned().collect(),
            all: if open { all } else { vec![] },
        })
    }

    /// What came back to what was sent, the newest.
    pub fn answer(&self) -> Option<&Passed<'a>> {
        self.asked.as_ref().and(Some(&self.newest)).filter(|it| it.answer)
    }

    /// Where a press on it goes: into the talk of the other one, to the message that is the newest here.
    pub fn place(&self) -> (ThingId, Option<ItemId>) {
        (self.other, if self.newest.answer { self.newest.place.1 } else { Some(self.newest.id) })
    }
}

/// The messages of a row, each with its place and its name.
pub(crate) type Letters = Vec<(u64, ItemId)>;

/// Which row of a talk says what sessions said to each other, by the places of these items.
#[derive(Default)]
pub(crate) struct Talks {
    /// The first of each row stands for all of it.
    pub rows: BTreeMap<u64, Vec<(ThingId, Letters)>>,
    /// Those that have no row, with the place that has it. Nothing: whoever helps in this turn has a row already.
    pub told: BTreeMap<u64, Option<u64>>,
    /// What the others were called when something was said to them, for those that are gone since.
    pub called: HashMap<ThingId, String>,
}

impl Talks {
    /// Reads one turn again. Each message has its row where it came, so that it is seen. An answer stands under what it answers,
    /// and what comes from one right behind another one, with nothing `apart` but steps, is counted in the row of that.
    /// `helps`: those that were put on something in it. Their row says what they said, but for what nobody heard yet: the person
    /// can cancel that, so it stands there.
    pub fn read<'a>(
        &mut self,
        turn: impl Iterator<Item = &'a Item>,
        helps: &HashSet<ThingId>,
        apart: impl Fn(u64, u64) -> bool,
    ) {
        let mut asked: HashMap<ItemId, u64> = HashMap::new();
        let mut came: HashMap<ThingId, (u64, u64)> = HashMap::new();
        for item in turn {
            let (n, all) = (item.n, names_of(item));
            let late = matches!(&item.body, Body::Said(it) if it.sent == Sent::Waiting);
            let comes = matches!(&item.body, Body::Said(it) if it.by != Who::Agent(item.thing));
            if let Body::Did(Did { thing: Some(to), name, .. }) = &item.body
                && !name.is_empty()
            {
                self.called.insert(*to, name.clone());
            }
            let mut told = None;
            for (other, id) in &all {
                if !late && helps.contains(other) {
                    continue;
                }
                let first = if comes {
                    let first = came.get(other).filter(|it| !apart(it.1, n)).map_or(n, |it| it.0);
                    came.insert(*other, (first, n));
                    first
                } else {
                    *asked.entry(*id).or_insert(n)
                };
                told = told.or(Some(first));
                let row = self.rows.entry(first).or_default();
                match row.iter_mut().find(|it| it.0 == *other) {
                    Some(it) => it.1.push((n, *id)),
                    None => row.push((*other, vec![(n, *id)])),
                }
            }
            if !all.is_empty() && !self.rows.contains_key(&n) {
                self.told.insert(n, told);
            }
        }
    }

    pub fn forget(&mut self, from: u64, to: u64) {
        self.rows.retain(|n, _| !(from..=to).contains(n));
        self.told.retain(|n, _| !(from..=to).contains(n));
    }

    pub fn has(&self, n: u64) -> bool {
        self.rows.contains_key(&n) || self.told.contains_key(&n)
    }
}

/// So many signs stand beside each other at most in the head of a block.
const SIGNS: usize = 3;

/// Each once, in the order in which they come.
fn signs(all: impl Iterator<Item = String>) -> Vec<String> {
    let mut signs = vec![];
    for it in all {
        if signs.len() < SIGNS && !signs.contains(&it) {
            signs.push(it);
        }
    }
    signs
}

/// Those that one turn put on some work, as their block in the talk says it.
#[derive(Debug, Default)]
pub struct Job {
    /// "2 helpers" or the part of the work that all of them do, and when it is over how many are done.
    pub name: String,
    pub ends: Ends,
    pub asks: usize,
    stand: Stand,
    took: Ms,
    /// The agents that they run in, each once. How many they are its name says.
    pub signs: Vec<String>,
    /// Agent, helper name and model, also while the finished block is folded.
    pub models: Vec<(String, String, String)>,
    /// It shows who helps: while one is at work, or when a person opened it.
    pub open: bool,
    /// In the order in which they were sent. None when it is only its head.
    pub crew: Vec<Helper>,
    /// Who of them has a line in the talk.
    pub lines: Vec<ThingId>,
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

    /// Behind the name: "1 needs you".
    pub fn needs_you(&self) -> Option<String> {
        self.stand.asks()
    }

    /// And then "2 at work, 3 done", and when it is over "1 failed, 14 min".
    pub fn says(&self) -> String {
        self.stand.rest(self.took)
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
            None if was.is_empty() => "a deleted session",
            None => was,
        }
    }

    /// What was sent, in the talk of the one who hears it, when that talk is here: all its words, and how it stands.
    pub fn heard_there(&self, it: &Passed) -> Option<&Said> {
        let said = self.chat(it.to).filter(|_| !it.answer)?.item(it.id)?;
        if let Body::Said(said) = &said.body { Some(said) } else { None }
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
        many.map_or("All messages".into(), |it| match it.many() {
            1 if !it.older => crate::words::messages(1),
            many => format!("All {many}{} messages", if it.older { "+" } else { "" }),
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
        self.go_to_open(thing, item);
        self.came_by = Some((thing, work));
    }

    /// From the row of a talk with another session to the same message over there.
    pub fn go_to_talk(&mut self, (thing, item): (ThingId, Option<ItemId>)) {
        if self.thing(thing).is_none() {
            return self.say_note(crate::words::GONE_LINK);
        }
        self.go_to_said(thing, item);
    }

    /// The last thing in this talk that one agent said to another.
    pub fn last_letter(&self, thing: ThingId) -> Option<ItemId> {
        let chat = self.chat(thing).filter(|it| !it.nova)?;
        chat.newest().find(|it| !others(it).is_empty()).map(|it| it.id)
    }

    /// Where a way to all messages stands, when no block of its turn has one. There is none to a single message, and none
    /// beside "Cancel".
    pub fn follows_at(&self, thing: ThingId) -> Option<ItemId> {
        let (chat, last) = (self.chat(thing)?, self.last_letter(thing)?);
        let item = chat.item(last)?;
        let cancels = matches!(&item.body, Body::Said(it) if it.sent == Sent::Waiting);
        let single = self.trace(self.work_of(thing)).is_some_and(|it| it.many() == 1 && !it.older);
        (!cancels && !single && chat.job(item.n).is_empty()).then(|| chat.told_at(item))
    }

    /// What this block of those that help shows. While one of them is at work it says of each what it does, and when all are
    /// over it is one line, until one opens it. One alone is that line in any case.
    pub fn job(&self, thing: ThingId, row: RowId, open: bool) -> Job {
        let Some(chat) = self.chat(thing) else { return Job::default() };
        let Some(n) = chat.item(row.item).map(|it| it.n) else { return Job::default() };
        if chat.nova {
            return self.tasks(chat, n, open);
        }
        let who: Vec<ThingId> = chat.job(n).into_iter().filter_map(given_to).collect();
        let things: Vec<&Thing> = who.iter().filter_map(|it| self.thing(*it)).collect();
        let asking = self.helpers_asking(thing);
        let fares = |it: &&Thing| if it.busy() && asking.contains(&it.id) { Fares::Needs } else { it.stands(self.now) };
        // One that is gone is over.
        let gone = std::iter::repeat_n((Fares::Done, true), who.len() - things.len());
        let stand = Stand::of(things.iter().map(|it| (fares(it), !it.busy() && fares(it) != Fares::Waits)).chain(gone));
        let (asks, ends) = (stand.needs, stand.ends);
        let works = ends.all - ends.over;
        let signs = signs(things.iter().map(|it| self.provider(it.id).to_owned()));
        let mut for_models = things.clone();
        for_models.sort_by_key(|it| !it.busy());
        let models = for_models
            .iter()
            .map(|it| (self.provider(it.id).to_owned(), it.name.clone(), self.runs_as(it.id)))
            .collect();
        // In the order in which they were sent: they stand in the middle of a talk, and nobody changes place there.
        let open = open || works > 0 || asks > 0 || who.len() == 1;
        let crew: Vec<Helper> = if open { who.iter().filter_map(|it| self.helper(*it)).collect() } else { vec![] };
        let part =
            things.first().and_then(|it| part_of(it)).filter(|part| things.iter().all(|it| part_of(it) == Some(part)));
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
        let lines = open.then(|| self.of_block(thing, row)).flatten().map(|all| self.lines_of(thing, row, &all));
        let lines = lines.unwrap_or_default();
        Job { name, ends, asks, stand, took, signs, models, open, crew, lines, messages, among }
    }

    /// The same in Nova's own talk, where each is a task: it stays what it was when its session is at something else by now.
    fn tasks(&self, chat: &Chat, n: u64, open: bool) -> Job {
        let given = chat.job(n);
        let crew: Vec<Helper> = given.iter().filter_map(|it| self.task(chat, it)).collect();
        let stand = Stand::helpers(&crew, self.now);
        let began = given.iter().map(|it| it.at).min().unwrap_or(0);
        let end = crew.iter().map(|it| it.since + it.took.unwrap_or(0)).max().unwrap_or(began);
        let name = if stand.over() { stand.ends.tasks() } else { crate::words::many(crew.len(), "task", "tasks") };
        let who = given.iter().filter_map(|it| given_to(it)).collect();
        let lines = given.first().and_then(|it| {
            let row = RowId { item: it.id, part: crate::chat::Part::Job };
            Some(self.lines_of(chat.thing, row, &self.of_block(chat.thing, row)?))
        });
        let signs = signs(crew.iter().map(|it| it.agent.clone()));
        let mut for_models: Vec<_> = crew.iter().collect();
        for_models.sort_by_key(|it| it.took.is_some());
        let models = for_models.iter().map(|it| (it.agent.clone(), it.does.clone(), it.model.clone())).collect();
        let open = open || crew.len() == 1;
        Job {
            name,
            ends: stand.ends,
            asks: stand.needs,
            stand,
            took: end - began,
            signs,
            models,
            open,
            crew: if open { crew } else { vec![] },
            lines: lines.unwrap_or_default(),
            messages: None,
            among: Among { session: chat.thing, who, began },
        }
    }

    /// Who works on what this item of Nova's talk gave away, or what came of it.
    fn task(&self, chat: &Chat, item: &Item) -> Option<Helper> {
        let did = match &item.body {
            // Its program says how it stands, and its page what it does.
            Body::Call(call) => {
                let page = call.helper.and_then(|id| self.helper(id));
                // One without a page runs within the program of this session.
                let agent = || self.provider(chat.thing).to_owned();
                let model = || self.runs_as(chat.thing);
                return Some(page.unwrap_or_else(|| Helper { agent: agent(), model: model(), ..by_call(item, call) }));
            }
            Body::Did(did) => did,
            _ => return None,
        };
        let (to, came) = (did.thing?, chat.came_of(item));
        let what = |why: &Option<Why>| match why {
            Some(Why::Failed(_) | Why::Limit { .. }) => Fares::Stopped { failed: true },
            Some(Why::Stopped) => Fares::Stopped { failed: false },
            _ => Fares::Done,
        };
        let took = came.map(|it| (it.0.at - item.at).max(0));
        let as_it_was = |it: Helper| {
            let fares = came.map_or(Fares::Done, |it| what(&it.1.why));
            Helper {
                since: item.at,
                took: took.or(Some(0)),
                line: came.map(|it| it.1.line.clone()).unwrap_or_default(),
                failed: fares == Fares::Stopped { failed: true },
                stands: Some((fares, None)),
                ..it
            }
        };
        let Some(t) = self.thing(to) else {
            // It is gone, and who did it stands here all the same.
            return Some(as_it_was(Helper { asked: Some(item.id.0), does: did.name.clone(), ..Helper::default() }));
        };
        let mut it = self.helper(to)?;
        it.alone = t.from != Some(chat.thing);
        // It is at something else since then, or was told to do it once more.
        let other = came.filter(|it| {
            let later = || chat.gives_again(to, it.0.n);
            if what(&it.1.why) == Fares::Done { t.busy() || later() } else { later() }
        });
        if let Some(other) = other {
            let end = other.0.at;
            let ran = t.ran.iter().filter(|ran| ran.at > 0 && ran.at <= end).max_by_key(|ran| ran.at);
            let (agent, model) = ran.map_or_else(
                || (String::new(), String::new()),
                |ran| {
                    let agent = nova_model::of_account(&ran.pick.agent).0.to_owned();
                    let model = ran
                        .model
                        .as_ref()
                        .or(ran.pick.model.as_ref())
                        .map(|model| self.model_called(to, model))
                        .unwrap_or_default();
                    (agent, model)
                },
            );
            let Helper { thing, does, role, alone, .. } = it;
            return Some(as_it_was(Helper {
                thing,
                does,
                role,
                by: model.clone(),
                model,
                agent,
                alone,
                ..Helper::default()
            }));
        }
        it.since = item.at;
        // Of one that nobody waits for it is not known when it was through with this.
        it.took = it.took.map(|_| match &did.said {
            Some(said) if said.waits => took.unwrap_or((t.touched - item.at).max(0)),
            _ => 0,
        });
        if let Some((_, came)) = came.filter(|it| what(&it.1.why) == Fares::Done && !it.1.line.is_empty()) {
            it.line.clone_from(&came.line);
        }
        Some(it)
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
                (open, &job.name, job.stand, &job.messages, &job.models).hash(&mut now);
                for it in &job.crew {
                    let waits = it.stands.is_some_and(|it| it.0 == Fares::Waits);
                    (it.thing, it.asked, it.failed, &it.does, &it.line, it.took, it.asks, waits, it.steps)
                        .hash(&mut now);
                    it.fresh.hash(&mut now);
                    (it.starts, &it.elsewhere).hash(&mut now);
                }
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
