//! What came in from everywhere, as far as a window shows it. It lies on the computers of the person, on each what came in
//! there (`nova-brain`), and is asked for while somebody looks. Here all of it is one list: what is done with a talk goes to
//! the computer that has it. A guest's computer and a room have no part in it.

use crate::models::models;
use crate::notice::About;
use crate::table::{Line, SPANS};
use crate::{Asked, Desk, HERE, Need, Reach, Show, weighs, words, wrote};
use nova_model::{
    Decided, DecisionId, Get, Got, HostId, Ms, No, Pick, Server, ThingId,
    brain::{
        AskBrain, DoFeed, DoTalk, Entry, Fact, Feed, GotBrain, Habit, How, Kind, Look, MailWay, Moved, Pull, Rest,
        Same, Sift, Sifts, Stand, Stream, Talk, Which,
    },
};
use serde::{Deserialize, Serialize};
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::Deref;
use std::str::FromStr;
use uuid::Uuid;

/// So often it is asked for again while it shows, and after one that gave nothing.
const AGAIN: Ms = 5_000;
const LATER: Ms = 60_000;
/// So long after its card a letter can take to stand in the list.
const SOON: Ms = 10_000;
/// How long it says what was done, with the way back.
pub(crate) const JUST: Ms = 6_000;
/// So often it is looked whether what is kept of another computer is still what that one has.
const COPIES: Ms = 60_000;
/// What is done with talks while their computer is away, under this name on the disk.
pub(crate) const HELD: &str = "came-held";
const PASSED: &str = "came-passed";
pub const FIRST: u32 = 60;
/// No computer gives more of them than this (`nova_brain::MOST`).
pub const MOST: u32 = 10_000;

pub(crate) enum Of {
    Look,
    Talk,
    /// The rest of the conversation that is open.
    Whole,
    /// Where it is on the web.
    Place(crate::notice::About),
    /// It goes to an agent, whole.
    Sends,
    /// What it says when it is done. Empty: it needs no word.
    Do(String),
    Rest,
    Facts,
    Pull(DecisionId),
    Now,
    Copy,
    Tells,
    Moved,
    /// What is attached to this letter, and one of it.
    Files(i64),
    /// The same of the letter that this card is about.
    CardFiles(DecisionId),
    Attached(Id, String),
    /// A letter that the person writes, and what was asked for it.
    Letter(Uuid, wrote::Did),
    Names(String),
}

/// A talk, or something that was learned: its number counts only on the computer that gave it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Id {
    pub on: HostId,
    pub n: i64,
}

impl fmt::Display for Id {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}-{}", self.n, self.on)
    }
}

impl FromStr for Id {
    type Err = ();
    fn from_str(s: &str) -> Result<Self, ()> {
        let (n, on) = s.split_once('-').ok_or(())?;
        Ok(Self { on: on.parse().map_err(|_| ())?, n: n.parse().map_err(|_| ())? })
    }
}

/// A talk in the list of all computers.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct One {
    pub id: Id,
    /// The same on every computer that has the same mailbox or service. 0: it is only there.
    same: u64,
    talk: Talk,
}

/// What the sources of a computer are called everywhere: the address of each mailbox by its key there. The key of any other
/// is the same on all of them.
type Names = HashMap<String, String>;

fn source_of<'a>(names: &'a Names, feed: &'a str) -> &'a str {
    names.get(feed).map_or(feed, |it| it)
}

fn alike(source: &str, talk: &str) -> u64 {
    let mut key = DefaultHasher::new();
    (source, talk).hash(&mut key);
    key.finish().max(1)
}

fn alike_of(names: &Names, it: &Talk) -> u64 {
    if it.same.is_empty() { 0 } else { alike(source_of(names, &it.feed), &it.same) }
}

impl One {
    fn all(on: HostId, talks: Vec<Talk>, names: &Names) -> Vec<Self> {
        let one = |talk: Talk| Self { id: Id { on, n: talk.id }, same: alike_of(names, &talk), talk };
        talks.into_iter().map(one).collect()
    }
}

impl Deref for One {
    type Target = Talk;
    fn deref(&self) -> &Talk {
        &self.talk
    }
}

/// Something that was learned on one of the computers.
#[derive(Clone, Debug, PartialEq)]
pub struct Known {
    pub id: Id,
    /// Where it was said.
    pub talk: Id,
    fact: Fact,
}

impl Deref for Known {
    type Target = Fact;
    fn deref(&self) -> &Fact {
        &self.fact
    }
}

/// How something done is taken back.
#[derive(Clone)]
enum Back {
    Batches(Vec<Id>),
    /// These were worth the person's time before, each on every computer that has it.
    Worth(Vec<Id>),
}

pub struct Just {
    back: Back,
    /// When the person did it.
    at: Ms,
    pub words: String,
    pub until: Ms,
}

/// So it begins when it is said for the first time.
const HERE_ONLY: &str = "Cleared here.";

/// `first`: it is said once what that does not do.
fn cleared(many: usize, first: bool) -> String {
    let all = crate::words::many(many, "thing", "things");
    if first {
        format!("{all} cleared. They are still in your mailbox.")
    } else {
        format!("{all} that needed no reply")
    }
}

/// What was done last, as long as a computer owes the number with which it is taken back.
struct Doing {
    owe: HashSet<Uuid>,
    did: Vec<Id>,
    since: Ms,
    /// How many it were here, of a whole list. What more there was each computer says for its sources, and two of them can
    /// have the same one.
    all: Option<(usize, HashMap<String, u32>)>,
}

/// Something that was done here and that its computer has not confirmed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Held {
    key: Uuid,
    on: HostId,
    talks: Vec<i64>,
    does: DoTalk,
    /// Up to when the person knew each of the talks.
    #[serde(default)]
    at: Vec<Ms>,
    /// The same letters, of which another computer has the number.
    #[serde(default)]
    same: Vec<Same>,
    /// It goes out this moment, so it is about what stands there now. An agent that writes makes its talk newer all the time.
    #[serde(skip)]
    live: bool,
    /// It was taken back meanwhile. So it is taken back there with the answer.
    #[serde(default)]
    back: bool,
    /// An agent did it on another computer, then.
    #[serde(default)]
    sorted: Option<Ms>,
    /// And there it was taken back, so what this key did is undone.
    #[serde(default)]
    undoes: bool,
    /// The question that is on its way with it.
    #[serde(skip)]
    ask: Option<u64>,
    /// And all that its computer finds beside them.
    #[serde(default)]
    rest: Option<Box<Rest>>,
    /// The cards of the letters that were put away with it. An answer can still come to one before its computer hears of that.
    #[serde(skip)]
    cards: Vec<DecisionId>,
}

/// What another computer of the person had last, for when it is away. `turn`: which of them it is.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct Copied {
    on: HostId,
    turn: u64,
    stream: Stream,
    said: Vec<(i64, Vec<Entry>)>,
}

/// Under this name on the disk.
pub(crate) fn copied(on: HostId) -> String {
    format!("came-of-{on}")
}

impl Copied {
    /// All of it but the talks.
    fn beside(&self) -> Stream {
        // Its numbers were for another look.
        Stream { talks: vec![], more: false, sifts: None, ..self.stream.clone() }
    }

    /// What that one would give for this look, as far as it is known here.
    fn finds(&self, look: &Look, names: &Names, now: Ms) -> Vec<One> {
        if look.way.is_some() && !self.stream.ways {
            return vec![];
        }
        let words = look.words.trim().to_lowercase();
        let hit = |it: &Talk| {
            let fits = |mine: bool| match look.way {
                Some(MailWay::Received) => !mine,
                Some(MailWay::Sent) => mine,
                _ => true,
            };
            let matches = |body: &str, who: &str| {
                let text = format!("{} {who} {body}", it.title).to_lowercase();
                words.split_whitespace().all(|word| text.contains(word))
            };
            let said = self.said.iter().find(|said| said.0 == it.id);
            said.into_iter()
                .flat_map(|it| &it.1)
                .filter(|e| fits(e.mine) && matches(&e.text, &e.who))
                .max_by_key(|e| (e.at, e.id))
                .map(|e| (e.mine, e.who.clone()))
                .or_else(|| (fits(it.mine) && matches(&it.line, &it.who)).then(|| (it.mine, it.who.clone())))
        };
        let is = |it: &&Talk| {
            look.feed.as_ref().is_none_or(|key| *key == it.feed)
                && stays(look, it.stand)
                && (look.way.is_none() || matches!(it.kind, Kind::Mail | Kind::Message))
                && match look.way {
                    Some(MailWay::NoAnswer) => it.mine && it.answer_at.is_some_and(|at| at <= now),
                    Some(way) if words.is_empty() => it.mine == (way == MailWay::Sent),
                    None if words.is_empty() && look.which == Which::Open => {
                        !it.mine || !matches!(it.kind, Kind::Mail | Kind::Message)
                    }
                    _ => true,
                }
                && (!look.worth || !words.is_empty() || look.which != Which::Open || it.worth || it.waits)
                && fits(&look.sift, it, &self.stream.feeds)
        };
        let mut all: Vec<_> = self
            .stream
            .talks
            .iter()
            .filter(is)
            .filter_map(|it| {
                let mut it = it.clone();
                if !words.is_empty() {
                    let (mine, who) = hit(&it)?;
                    it.hit_mine = Some(mine);
                    it.hit_who = Some(who);
                }
                Some(it)
            })
            .collect();
        all.sort_by_key(|it| stands(look, it));
        One::all(self.on, all, names)
    }
}

/// Whether it comes through. `feeds`: what its computer calls its sources.
fn fits(sift: &Sift, it: &Talk, feeds: &[Feed]) -> bool {
    let place = || feeds.iter().find(|feed| feed.key == it.feed).map_or("", |feed| &*feed.name);
    let who = if it.who.is_empty() { place() } else { &*it.who };
    sift.fits(who, &it.feed, it.at, it.stand == Stand::New, it.waits)
}

/// Whether a talk that stands so is in this list.
fn stays(look: &Look, stand: Stand) -> bool {
    !look.words.trim().is_empty()
        || match look.which {
            Which::Open => look.way == Some(MailWay::Sent) || matches!(stand, Stand::New | Stand::Seen),
            Which::Later => stand == Stand::Later,
            Which::Done => stand == Stand::Done,
        }
}

fn stand_of(does: &DoTalk) -> Option<Stand> {
    match does {
        DoTalk::New => Some(Stand::New),
        DoTalk::Seen => Some(Stand::Seen),
        DoTalk::Done => Some(Stand::Done),
        DoTalk::Later(_) => Some(Stand::Later),
        DoTalk::Topic(_) => None,
    }
}

/// What the person sent opens again, and is never new to them.
fn own_stand(to: Stand, mine: bool) -> Stand {
    if mine && to == Stand::New { Stand::Seen } else { to }
}

/// What one computer has of it.
#[derive(Default)]
struct Part {
    on: HostId,
    /// Without its talks.
    stream: Option<Stream>,
    cached: bool,
    talks: Vec<One>,
    /// What that is the answer to.
    look: Look,
    /// The question whose answer counts, and what it asks.
    query: u64,
    asks: Look,
    waits: bool,
    /// Something moved there after that was asked: the answer can be from before it.
    moved: bool,
    next: Ms,
    /// It was asked for what was sent, and its Nova is of a time before that.
    no_ways: bool,
    /// What is kept of it, and when that was asked for last.
    copy: Option<Copied>,
    asked: Option<Ms>,
    /// What is on the disk is not this.
    dirty: bool,
}

impl Held {
    fn empty(key: Uuid, on: HostId) -> Self {
        let (talks, at, same, does) = (vec![], vec![], vec![], DoTalk::Seen);
        Self {
            key,
            on,
            talks,
            does,
            at,
            same,
            live: false,
            back: false,
            sorted: None,
            undoes: false,
            ask: None,
            rest: None,
            cards: vec![],
        }
    }

    fn alike(&self) -> HashMap<u64, &Ms> {
        self.same.iter().map(|it| (alike(&it.source, &it.talk), &it.at)).collect()
    }

    fn over(&self, all: &mut [One]) {
        let Some(stand) = stand_of(&self.does) else { return };
        // There can be thousands of them.
        let these: HashMap<_, _> = self.talks.iter().enumerate().map(|(n, id)| (*id, self.at.get(n))).collect();
        let same = self.alike();
        for it in all.iter_mut().filter(|it| it.id.on == self.on) {
            let known = these.get(&it.id.n).copied().or_else(|| same.get(&it.same).map(|at| Some(*at)));
            // What came since is news to the person.
            if known.is_some_and(|knew| knew.is_none_or(|knew| it.at <= *knew)) {
                it.talk.stand = own_stand(stand, it.talk.mine);
            }
        }
    }
}

/// A talk goes from one list to another, and the numbers beside them go along.
fn moves(stream: &mut Stream, it: &Talk, to: Stand) {
    let is_open = |stand| matches!(stand, Stand::New | Stand::Seen);
    let shifts = |many: &mut u32, was: bool, is: bool| match (was, is) {
        (true, false) => *many = many.saturating_sub(1),
        (false, true) => *many += 1,
        _ => {}
    };
    let (was, is) = (is_open(it.stand), is_open(to));
    shifts(&mut stream.open, was, is);
    shifts(&mut stream.later, it.stand == Stand::Later, to == Stand::Later);
    if it.worth {
        shifts(&mut stream.worth, was, is);
    }
    if let Some(feed) = stream.feeds.iter_mut().find(|feed| feed.key == it.feed) {
        shifts(&mut feed.open, was, is);
        if it.mine && matches!(it.kind, Kind::Mail | Kind::Message) {
            shifts(&mut feed.sent, was, is);
        }
        shifts(&mut feed.later, it.stand == Stand::Later, to == Stand::Later);
        shifts(&mut feed.new, it.stand == Stand::New, to == Stand::New);
        if it.worth {
            shifts(&mut feed.worth, was, is);
        }
    }
}

impl Part {
    /// These stand so from now on, in what shows and in what is kept.
    fn puts(&mut self, it: &Held, to: Stand, names: &Names) {
        let (talks, same): (HashSet<_>, _) = (it.talks.iter().copied().collect(), it.alike());
        // What came since stays.
        let knew = |key: u64, at: Ms| same.get(&key).is_some_and(|knew| at <= **knew);
        for one in self.talks.iter_mut().filter(|one| talks.contains(&one.id.n) || knew(one.same, one.at)) {
            let to = own_stand(to, one.talk.mine);
            if let Some(stream) = &mut self.stream {
                moves(stream, &one.talk, to);
            }
            one.talk.stand = to;
        }
        if let Some(copy) = &mut self.copy {
            let mut all = std::mem::take(&mut copy.stream.talks);
            let is = |one: &Talk| talks.contains(&one.id) || !same.is_empty() && knew(alike_of(names, one), one.at);
            for one in all.iter_mut().filter(|one| is(one)) {
                let to = own_stand(to, one.mine);
                moves(&mut copy.stream, one, to);
                one.stand = to;
                self.dirty = true;
            }
            copy.stream.talks = all;
        }
    }

    /// An answer that is on its way counts no more.
    fn asks_anew(&mut self) {
        (self.query, self.waits, self.moved) = (0, false, false);
    }
}

#[derive(Default)]
pub struct Came {
    /// The computers whose list it is, each with its short name and whether it is away.
    own: Vec<(HostId, String, bool)>,
    parts: Vec<Part>,
    /// The list of all of them: whose, and which there. Where each talk stands in it, and another number after every
    /// change of it.
    order: Vec<(u32, u32)>,
    places: HashMap<Id, usize>,
    turn: u64,
    /// All that is said beside the talks, and of each source what it is called on the computers that have it.
    whole: Option<Stream>,
    /// Its `letters`, to look one up.
    letters: HashSet<DecisionId>,
    /// Only what came to this computer shows.
    only: Option<HostId>,
    sources: Vec<Vec<(HostId, String)>>,
    /// How many talks were gone through so far.
    seen: Cell<u64>,
    pub look: Look,
    /// The numbers of the filters are asked for in the archive, too.
    counts: bool,
    /// The one that is open, whole.
    pub talk: Option<(Id, Vec<Entry>, Vec<Fact>)>,
    pub just: Option<Just>,
    doing: Option<Doing>,
    /// All that its computer has not confirmed yet, the oldest first, and whether that is on the disk.
    held: Vec<Held>,
    written: bool,
    /// Of the letters that wait on two computers one stands for both, always the one that was known first. The others.
    first: HashMap<u64, Id>,
    twins: HashSet<Id>,
    /// Meetings that stand in the list already from another computer. Each computer counts its own, so these are too many.
    doubles: Vec<Talk>,
    /// Whether this computer is the one to say it. Else the number of the question that nobody has answered yet.
    tells: HashMap<(About, Ms), Result<bool, u64>>,
    /// Up to where what agents did on each computer was passed on to the others, and what of theirs was taken back.
    passed: HashMap<HostId, (i64, i64)>,
    /// These are asked for that now, and whether more came meanwhile. And these are too old for the question.
    moving: HashMap<HostId, bool>,
    still: HashSet<HostId>,
    /// What was learned, and the pull request that was looked at last. None of it yet: it is on its way, or cannot be had.
    pub facts: Vec<Known>,
    pub pull: Option<(DecisionId, Option<Box<Pull>>)>,
    /// Everything is being looked at.
    pub busy: bool,
}

/// How a list is ordered, as `nova_brain` does it.
fn stands(look: &Look, it: &Talk) -> (bool, bool, Ms) {
    if let Some(way) = look.way {
        return (false, false, if way == MailWay::NoAnswer { it.at } else { -it.at });
    }
    match look.which {
        // Everything goes by time, also what went to many.
        Which::Open if look.words.trim().is_empty() => (!it.waits, look.worth && it.bulk, -it.at),
        Which::Later if look.words.trim().is_empty() => (false, false, it.until.unwrap_or(Ms::MAX)),
        _ => (false, false, -it.at),
    }
}

/// The same is looked for, however much of it.
fn is_alike(a: &Look, b: &Look) -> bool {
    (a.way, &a.words, &a.feed, a.which, a.pile, a.worth, &a.sift)
        == (b.way, &b.words, &b.feed, b.which, b.pile, b.worth, &b.sift)
}

impl Came {
    /// How many letters and other talks of what came in are here, and how large they are with what belongs to them.
    pub(crate) fn weighs(&self) -> (usize, usize) {
        let all = || self.parts.iter().flat_map(|it| &it.talks);
        let talks: usize = all().map(|it| weighs::room::<One>(1) + weighs::written(&it.talk)).sum();
        let open = self.talk.as_ref().map_or(0, |(_, all, facts)| weighs::written(all) + weighs::written(facts));
        let places =
            weighs::room::<(Id, usize)>(self.places.capacity()) + weighs::room::<(u32, u32)>(self.order.capacity());
        (all().count(), talks + open + places)
    }

    /// What stands there is what is looked for now, and not what was looked for before. More of it can be on its way.
    pub fn shows_looked(&self) -> bool {
        let is_on = |it: &&Part| self.only.is_none_or(|on| on == it.on);
        self.parts.iter().filter(is_on).any(|it| it.stream.is_some() && is_alike(&it.look, &self.look))
    }

    /// All that is said beside the talks, of all computers together.
    pub fn stream(&self) -> Option<&Stream> {
        self.whole.as_ref()
    }

    /// Whether this card is that of a letter in it. There can be thousands of both.
    pub fn has_letter(&self, card: DecisionId) -> bool {
        self.letters.contains(&card)
    }

    /// Every single one. Not for anything that is asked in a picture: there can be thousands (`many`, `nth` and `of`).
    pub fn talks(&self) -> impl Iterator<Item = &One> {
        self.seen.set(self.seen.get() + self.order.len() as u64);
        self.order.iter().map(|(part, n)| &self.parts[*part as usize].talks[*n as usize])
    }

    pub fn many(&self) -> usize {
        self.order.len()
    }

    pub fn nth(&self, n: usize) -> Option<&One> {
        let (part, n) = *self.order.get(n)?;
        self.parts.get(part as usize)?.talks.get(n as usize)
    }

    /// The parts of the person's computers, in their order, are one list from now on.
    fn joins(&mut self) {
        let own = &self.own;
        self.parts.retain(|it| own.iter().any(|(on, ..)| *on == it.on));
        self.parts.sort_by_key(|it| own.iter().position(|(on, ..)| *on == it.on));
        self.turn += 1;
        // Who has not answered yet what one looks for now is not among those who have.
        let now = |it: &Part| it.stream.is_some() && is_alike(&it.look, &self.look);
        let is_on = |it: &Part| self.only.is_none_or(|on| on == it.on);
        let some = self.shows_looked();
        let shown: Vec<_> =
            (0..self.parts.len()).filter(|n| is_on(&self.parts[*n]) && (!some || now(&self.parts[*n]))).collect();
        let mut at = vec![0; self.parts.len()];
        let away = |n: usize| own.iter().any(|(on, _, away)| *away && *on == self.parts[n].on);
        // An answered search can be empty because the other person has already replied.
        let live: Vec<_> = shown
            .iter()
            .copied()
            .filter(|&n| self.look.way.is_some() && !away(n) && !self.parts[n].cached && now(&self.parts[n]))
            .filter_map(|n| self.parts[n].stream.as_ref())
            .flat_map(|it| &it.feeds)
            .filter(|feed| feed.wrong.is_empty())
            .collect();
        let covered = |n: usize, key: &str| {
            let part = &self.parts[n];
            (part.cached || away(n))
                && live.iter().any(|feed| {
                    feed.key == key
                        || part.stream.as_ref().is_some_and(|it| {
                            it.feeds.iter().any(|old| {
                                old.key == key
                                    && old.kind == feed.kind
                                    && !old.name.is_empty()
                                    && old.name.eq_ignore_ascii_case(&feed.name)
                            })
                        })
                })
        };
        let (mut order, mut places) = (vec![], HashMap::new());
        let mut had: HashMap<u64, usize> = HashMap::new();
        let mut doubles = vec![];
        loop {
            let next = |n: usize| Some((stands(&self.parts[n].look, self.parts[n].talks.get(at[n])?), n));
            let Some((_, n)) = shown.iter().filter_map(|n| next(*n)).min() else { break };
            let (one, this) = (&self.parts[n].talks[at[n]], (n as u32, at[n] as u32));
            if !live.is_empty() && covered(n, &one.feed) {
                at[n] += 1;
                continue;
            }
            // The same letter of the same mailbox is one line, and a computer that is there answers for it.
            let line = match had.get(&one.same).filter(|_| one.same != 0) {
                Some(line) => {
                    let first: &mut (u32, u32) = &mut order[*line];
                    if away(first.0 as usize) && !away(n) {
                        *first = this;
                    }
                    if one.kind == Kind::Meeting {
                        doubles.push(one.talk.clone());
                    }
                    *line
                }
                None => {
                    order.push(this);
                    had.insert(one.same, order.len() - 1);
                    order.len() - 1
                }
            };
            places.insert(one.id, line);
            at[n] += 1;
            // What comes after its last one there nobody knows, so nothing older of another computer stands under it.
            if at[n] == self.parts[n].talks.len() && self.parts[n].stream.as_ref().is_some_and(|it| it.more) {
                break;
            }
        }
        (self.order, self.places) = (order, places);
        self.doubles = doubles;
        self.seen.set(self.seen.get() + self.places.len() as u64);
        self.sums();
    }

    /// Sources that are called the same are one.
    fn sums(&mut self) {
        let own = &self.own;
        let (mut whole, mut sources): (Option<Stream>, Vec<Vec<(HostId, String)>>) = (None, vec![]);
        for part in &self.parts {
            let Some(it) = &part.stream else { continue };
            let sum = whole.get_or_insert_with(Stream::default);
            let mut twice = vec![];
            for feed in &it.feeds {
                let is = |one: &Feed| one.kind == feed.kind && one.name.to_lowercase() == feed.name.to_lowercase();
                let mut feed = feed.clone();
                if own.len() > 1
                    && !feed.wrong.is_empty()
                    && let Some((_, nick, _)) = own.iter().find(|(on, ..)| *on == part.on)
                {
                    feed.wrong = format!("{nick}: {}", feed.wrong);
                }
                let called = (part.on, feed.key.clone());
                match sum.feeds.iter().position(|one| one.key == feed.key || is(one)) {
                    Some(n) => {
                        let one = &mut sum.feeds[n];
                        if matches!(one.kind, Kind::Agent | Kind::Meeting) {
                            (one.open, one.worth) = (one.open + feed.open, one.worth + feed.worth);
                            (one.later, one.new) = (one.later + feed.later, one.new + feed.new);
                            one.sent += feed.sent;
                        } else {
                            twice.push((one.open.min(feed.open), one.worth.min(feed.worth), one.later.min(feed.later)));
                            (one.open, one.worth) = (one.open.max(feed.open), one.worth.max(feed.worth));
                            (one.later, one.new) = (one.later.max(feed.later), one.new.max(feed.new));
                            one.sent = one.sent.max(feed.sent);
                        }
                        (one.agents, one.asks) = (one.agents && feed.agents, one.asks && feed.asks);
                        one.looked = one.looked.min(feed.looked);
                        one.parts.iter_mut().zip(&feed.parts).for_each(|(a, b)| *a += b);
                        if one.wrong.is_empty() {
                            one.wrong = feed.wrong;
                        }
                        sources[n].push(called);
                    }
                    None => {
                        sum.feeds.push(feed);
                        sources.push(vec![called]);
                    }
                }
            }
            sum.more |= it.more;
            twice.into_iter().for_each(|(open, worth, later)| {
                // What both have is counted once. Of one of them it can be a little more.
                sum.open = sum.open.saturating_sub(open);
                sum.worth = sum.worth.saturating_sub(worth);
                sum.later = sum.later.saturating_sub(later);
            });
            (sum.open, sum.waits, sum.worth) = (sum.open + it.open, sum.waits + it.waits, sum.worth + it.worth);
            (sum.later, sum.learned) = (sum.later + it.later, sum.learned + it.learned);
            sum.piles.iter_mut().zip(it.piles).for_each(|(a, b)| *a += b);
            sum.letters.extend(&it.letters);
            sum.sorted.extend(it.sorted.iter().cloned());
            let new = |one: &&Habit| !sum.habits.iter().any(|it| it.handle == one.handle);
            let more: Vec<_> = it.habits.iter().filter(new).cloned().collect();
            sum.habits.extend(more);
            sum.dream = sum.dream.take().or_else(|| it.dream.clone());
            sum.reader = sum.reader.take().or_else(|| it.reader.clone());
            for one in &it.readers {
                if !sum.readers.contains(one) {
                    sum.readers.push(one.clone());
                }
            }
            sum.now = sum.now.max(it.now);
        }
        if let Some(it) = &mut whole {
            it.sorted.sort_by_key(|it| -it.at);
            // As if it were gone from the other one.
            self.doubles.iter().for_each(|one| moves(it, one, Stand::Done));
        }
        self.letters = whole.iter().flat_map(|it| it.letters.iter().copied()).collect();
        (self.whole, self.sources) = (whole, sources);
        let sifts = self.sums_sifts();
        if let Some(it) = &mut self.whole {
            it.sifts = sifts;
        }
    }

    /// The numbers of the filters, of all computers together. What two of them have is counted once: of one of them it can
    /// be a little more.
    fn sums_sifts(&self) -> Option<Sifts> {
        let one = |it: &Feed| matches!(it.kind, Kind::Agent | Kind::Meeting);
        let here = |key: &str| self.feed_at(key).map_or(key, |n| &*self.feeds()[n].key).to_owned();
        let shares = self.sources.iter().zip(self.feeds()).any(|(on, it)| on.len() > 1 && !one(it));
        let adds = |a: &mut u32, b: u32, twice: bool| *a = if twice { (*a).max(b) } else { *a + b };
        let named = |all: &mut Vec<(String, u32)>, name: String, many: u32, twice: bool| match all
            .iter_mut()
            .find(|it| it.0 == name)
        {
            Some(it) => adds(&mut it.1, many, twice),
            None => all.push((name, many)),
        };
        let mut sum: Option<Sifts> = None;
        for part in self.parts.iter().filter(|it| self.only.is_none_or(|on| on == it.on)) {
            let Some(it) = part.stream.as_ref().and_then(|it| it.sifts.as_ref()) else { continue };
            let sum = sum.get_or_insert_with(Sifts::default);
            it.who.iter().for_each(|(name, many)| named(&mut sum.who, name.clone(), *many, shares));
            it.not_who.iter().for_each(|(name, many)| named(&mut sum.not_who, name.clone(), *many, shares));
            for (from, to) in [(&it.feeds, &mut sum.feeds), (&it.not_feeds, &mut sum.not_feeds)] {
                for (key, many) in from {
                    let key = self.key_on(part.on, key).unwrap_or_else(|| here(key));
                    let twice = self.feed(&key).is_some_and(|it| !one(it));
                    named(to, key, *many, twice);
                }
            }
            sum.days.resize(it.days.len().max(sum.days.len()), 0);
            sum.days.iter_mut().zip(&it.days).for_each(|(a, b)| adds(a, *b, shares));
            adds(&mut sum.unread, it.unread, shares);
        }
        let mut sum = sum?;
        for it in &self.doubles {
            let less = |all: &mut Vec<(String, u32)>, name: &str| {
                all.iter_mut().filter(|one| one.0 == name).for_each(|one| one.1 = one.1.saturating_sub(1));
            };
            less(&mut sum.who, &it.who);
            less(&mut sum.feeds, &here(&it.feed));
            sum.unread = sum.unread.saturating_sub(u32::from(it.stand == Stand::New));
            let since = sum.days.iter_mut().zip(&self.look.days).filter(|day| it.at >= *day.1);
            since.for_each(|day| *day.0 = day.0.saturating_sub(1));
        }
        let most = |a: &(String, u32), b: &(String, u32)| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0));
        sum.who.sort_by(most);
        sum.feeds.sort_by(most);
        let feeds = &self.look.sift.feeds;
        let is = |key: &String| feeds.is_empty() || feeds.iter().any(|it| self.feed_at(it) == self.feed_at(key));
        sum.all = sum.feeds.iter().filter(|it| is(&it.0)).map(|it| it.1).sum();
        Some(sum)
    }

    /// What a source of that computer is called here.
    fn key_on(&self, on: HostId, key: &str) -> Option<String> {
        let is = |it: &Vec<(HostId, String)>| it.iter().any(|it| it.0 == on && it.1 == key);
        Some(self.feeds().get(self.sources.iter().position(is)?)?.key.clone())
    }

    fn part(&mut self, on: HostId) -> Option<&mut Part> {
        self.parts.iter_mut().find(|it| it.on == on)
    }

    fn new_part(&mut self, on: HostId) -> &mut Part {
        let n = self.parts.iter().position(|it| it.on == on).unwrap_or_else(|| {
            // It stands behind the others until it has said something, so what is shown stays as it is.
            self.parts.push(Part { on, ..Part::default() });
            self.parts.len() - 1
        });
        &mut self.parts[n]
    }

    pub fn feeds(&self) -> &[Feed] {
        self.whole.as_ref().map_or(&[], |it| &it.feeds)
    }

    pub fn of(&self, id: Id) -> Option<&One> {
        self.nth(*self.places.get(&id)?)
    }

    /// The one of the same letters that stands in the list now.
    pub fn shown(&self, id: Id) -> Id {
        self.of(id).map_or(id, |it| it.id)
    }

    fn feed_at(&self, key: &str) -> Option<usize> {
        self.sources.iter().position(|all| all.iter().any(|(_, it)| it == key))
    }

    /// The source with this key, whichever computer calls it so.
    pub fn feed(&self, key: &str) -> Option<&Feed> {
        self.feeds().get(self.feed_at(key)?)
    }

    /// What this source is called on each computer that has it.
    pub fn sources(&self, key: &str) -> &[(HostId, String)] {
        self.feed_at(key).map_or(&[], |n| &self.sources[n])
    }

    /// What of this list is not here yet, on this computer. Nothing: all of it is here.
    fn rest_on(&self, on: HostId, talks: &[Id]) -> Option<Rest> {
        let part = self.parts.iter().find(|it| it.on == on)?;
        part.stream.as_ref().filter(|it| it.more)?;
        let goes: HashSet<_> = talks.iter().filter(|it| it.on == on).map(|it| it.n).collect();
        let but = part.talks.iter().map(|it| it.id.n).filter(|n| !goes.contains(n)).collect();
        // Who waits stands on top, however old it is. All else goes by time, and in Important what went to many comes last.
        let of = |bulk: bool| part.talks.iter().filter(move |it| !it.waits && it.bulk == bulk).map(|it| it.at);
        let (plain, bulk) = (of(false).min(), of(true).min());
        let newest = of(false).chain(of(true)).max()?;
        let oldest = plain.into_iter().chain(bulk).min()?;
        let upto = if self.look.worth && self.look.which == Which::Open {
            [plain.unwrap_or(newest), bulk.unwrap_or(newest)]
        } else {
            [oldest; 2]
        };
        Some(Rest { look: self.look_on(on, &part.look), but, upto })
    }

    /// The same look in the words of this computer.
    fn look_on(&self, on: HostId, look: &Look) -> Look {
        let called = |key: &String| {
            let its = self.sources(key).iter().find(|it| it.0 == on);
            its.map_or_else(|| key.clone(), |it| it.1.clone())
        };
        let all = |keys: &[String]| keys.iter().map(called).collect();
        let sift = Sift { feeds: all(&look.sift.feeds), not_feeds: all(&look.sift.not_feeds), ..look.sift.clone() };
        Look { feed: look.feed.as_ref().map(called), sift, ..look.clone() }
    }
}

/// What waits for the person on one computer, as that says it.
#[derive(Default)]
pub(crate) struct Asking {
    all: Vec<One>,
    by: HashMap<i64, usize>,
    cards: HashMap<DecisionId, Vec<usize>>,
}

impl From<Vec<One>> for Asking {
    fn from(all: Vec<One>) -> Self {
        let by = all.iter().enumerate().map(|(n, it)| (it.id.n, n)).collect();
        let mut cards: HashMap<_, Vec<_>> = HashMap::new();
        for (n, it) in all.iter().enumerate() {
            if let Some(card) = it.card {
                cards.entry(card).or_default().push(n);
            }
        }
        Self { all, by, cards }
    }
}

impl Desk {
    pub fn came(&self) -> &Came {
        &self.came
    }

    /// How many talks were gone through since this window began. Only for tests.
    #[doc(hidden)]
    pub fn came_seen(&self) -> u64 {
        self.came.seen.get()
    }

    /// Another number when what came in, or what its lines say of it, is another one: a letter, its card, or whether the
    /// agent of a talk works. What only the time changes is not in it.
    pub fn came_stands(&self) -> u64 {
        let mut turn = DefaultHasher::new();
        let rows = self.rows.turns();
        (self.came.turn, rows.decided, rows.works, self.given_turn(), self.put_away_just_now().count()).hash(&mut turn);
        (0..self.hosts.len()).for_each(|h| self.away(h).hash(&mut turn));
        turn.finish()
    }

    /// The computers whose Inbox is that of the person, the one that this window is at first.
    pub(crate) fn own_came(&self) -> Vec<(usize, HostId)> {
        let own = (0..self.hosts.len()).filter(|h| self.counts(*h));
        let mut own: Vec<_> = own.filter_map(|h| Some((h, self.hosts[h].id?))).collect();
        own.sort_by_key(|(h, _)| self.hosts[*h].road.as_deref() != Some(HERE));
        own
    }

    pub(crate) fn came_at(&self, on: HostId) -> Option<usize> {
        self.own_came().into_iter().find(|it| it.1 == on).map(|it| it.0)
    }

    /// The person can write letters there, from every mailbox that it has.
    pub(crate) fn takes_letters(&self, on: HostId) -> bool {
        self.came.parts.iter().any(|it| it.on == on && it.stream.as_ref().is_some_and(|it| it.writes))
    }

    /// The parts of the list changed, so it is made anew.
    fn joins_came(&mut self) {
        self.came.own = self.own_named();
        self.came.joins();
    }

    fn own_named(&self) -> Vec<(HostId, String, bool)> {
        self.own_came().into_iter().map(|(h, on)| (on, self.nick(h), self.away(h))).collect()
    }

    /// A computer came or went, so another one may answer for a letter that both have.
    fn came_or_went(&mut self) {
        if !self.came.parts.is_empty() && self.own_named() != self.came.own {
            self.joins_came();
        }
    }

    fn names_on(&self, on: HostId) -> Names {
        let Some(at) = self.came_at(on) else { return Names::new() };
        let boxes = self.all::<Server>().filter(|(_, h)| *h == at);
        boxes.filter_map(|(it, _)| Some((format!("mail:{}", it.id), it.reach.mailbox()?.to_lowercase()))).collect()
    }

    /// What it said of its letters last, and what is kept of that.
    fn said_by(&self, on: HostId) -> impl Iterator<Item = &Stream> {
        let part = self.came.parts.iter().find(move |it| it.on == on);
        part.into_iter().flat_map(|it| [it.stream.as_ref(), it.copy.as_ref().map(|it| &it.stream)]).flatten()
    }

    /// Whether this computer has the mailbox or the service, as far as it is known.
    fn has_source(&self, h: usize, on: HostId, source: &str) -> bool {
        let mailbox = |it: &Server| it.reach.mailbox().is_some_and(|it| it.to_lowercase() == source);
        self.all::<Server>().any(|(it, at)| at == h && mailbox(it))
            || self.said_by(on).any(|it| it.feeds.iter().any(|it| it.key == source))
            || self.hosts[h].asking.all.iter().any(|it| it.feed == source)
    }

    /// Of a letter that waits on two computers only one stands for it.
    fn pairs_came(&mut self) {
        let own: Vec<_> = (0..self.hosts.len()).filter(|h| self.counts(*h)).collect();
        let mut same: HashMap<u64, Vec<Id>> = HashMap::new();
        for it in own.into_iter().flat_map(|h| &self.hosts[h].asking.all).filter(|it| it.same != 0) {
            same.entry(it.same).or_default().push(it.id);
        }
        let came = &mut self.came;
        came.twins.clear();
        came.first.retain(|key, id| same.get(key).is_some_and(|all| all.contains(id)));
        for (key, all) in same {
            let first = *came.first.entry(key).or_insert(all[0]);
            came.twins.extend(all.into_iter().filter(|it| *it != first));
        }
    }

    /// The one of the same letters that waits here for both.
    pub fn stands_for(&self, id: Id) -> Id {
        let first = |id: Id| {
            let asking = &self.hosts[self.came_at(id.on)?].asking;
            self.came.first.get(&asking.all.get(*asking.by.get(&id.n)?)?.same).copied()
        };
        first(id).unwrap_or(id)
    }

    /// What could come over what the person does, while they have more than one computer: only one of these says it.
    fn calls_once(&self) -> Vec<(About, Ms)> {
        let mut all = if self.own_here().len() > 1 { self.tells() } else { vec![] };
        all.retain(|it| self.comes_over(it.0));
        all
    }

    /// Whether this computer is the one to say it. Nothing: that is not known yet.
    pub fn tells_here(&self, it: (About, Ms)) -> Option<bool> {
        if self.own_here().len() < 2 || !self.comes_over(it.0) {
            return Some(true);
        }
        self.came.tells.get(&it).and_then(|it| it.ok())
    }

    /// Something came, there is more than one computer, and nobody has asked yet where the person is.
    pub fn came_unasked(&self) -> bool {
        self.calls_once().iter().any(|it| !self.came.tells.contains_key(it))
    }

    /// Asks which of the computers the person is at: where Nova is in front, else where somebody touched something last. All
    /// windows ask the same one. `idle`: how long nobody touched this one. Gives the number of the question.
    pub fn asks_who_tells(&mut self, idle: Ms, front: bool) -> Option<u64> {
        let all = self.calls_once();
        self.came.tells.retain(|it, _| all.contains(it));
        let new: Vec<_> = all.into_iter().filter(|it| !self.came.tells.contains_key(it)).collect();
        if new.is_empty() {
            return None;
        }
        let here = self.hosts.iter().find(|it| it.road.as_deref() == Some(HERE)).and_then(|it| it.id);
        let ask = self.own_here().into_iter().min_by_key(|h| self.hosts[*h].id);
        // Whoever has nobody to ask says it.
        let asked = here
            .zip(ask)
            .map(|(on, h)| self.ask(h, Asked::Came(Of::Tells), Get::Inbox(AskBrain::Tells { on, idle, front })));
        self.came.tells.extend(new.into_iter().map(|it| (it, asked.map_or(Ok(true), Err))));
        asked
    }

    /// Nobody answered this question in time, so it is said here.
    pub fn nobody_told(&mut self, asked: u64) {
        if self.came.tells.values().any(|it| it.is_err_and(|open| open <= asked)) {
            self.told_who(true, asked);
        }
    }

    /// `last`: the questions up to this one have their answer.
    fn told_who(&mut self, here: bool, last: u64) {
        let open = self.came.tells.values_mut().filter(|it| it.is_err_and(|asked| asked <= last));
        open.for_each(|it| *it = Ok(here));
        self.show(Show::Control);
    }

    /// The computer that a talk is on, when that is away. What it had last is still to be read.
    pub fn is_of(&self, id: Id) -> Option<String> {
        self.came_at(id.on).filter(|h| self.away(*h)).map(|h| self.nick(h))
    }

    /// The same for its sign.
    pub fn absent_of(&self, id: Id) -> Option<crate::Absent> {
        self.absent(self.came_at(id.on)?)
    }

    /// Not all of its words are here, and that computer is away: this one.
    pub fn is_rest_of(&self, id: Id) -> Option<crate::Absent> {
        let had = self.came.talk.as_ref().filter(|it| it.0 == id).map_or(0, |it| it.1.len());
        self.absent_of(id).filter(|_| self.came.of(id).is_some_and(|it| it.many as usize > had || had == 0))
    }

    /// The main agent of the computer that has this talk: only that one finds it by its number.
    pub fn nova_with(&self, id: Id) -> Option<ThingId> {
        let nova = self.hosts[self.came_at(id.on)?].nova?;
        self.thing(nova).map(|it| it.id)
    }

    pub(crate) fn heard_asking(&mut self, h: usize, all: Vec<Talk>) {
        let Some(on) = self.hosts[h].id else { return };
        let mut all = One::all(on, all, &self.names_on(on));
        // What is not confirmed yet it does not know.
        self.came.held.iter().filter(|it| it.on == on && !it.back).for_each(|it| it.over(&mut all));
        if self.hosts[h].asking.all != all {
            self.hosts[h].asking = all.into();
            self.came.turn += 1;
            self.pairs_came();
            self.show(Show::Control);
        }
        // It says so after everything that was done there, also when nobody waits with it. An open list asks by its clock.
        self.came_stirs(h);
    }

    /// The list there is another one now. Who looks at it asks for it at once.
    pub(crate) fn came_stirs(&mut self, h: usize) {
        if let Some(part) = self.hosts[h].id.and_then(|on| self.came.part(on)) {
            (part.moved, part.next) = (part.waits, 0);
        }
    }

    /// The line keeps the question for one that is away until it is back.
    pub(crate) fn ask_came(&mut self, on: HostId, of: Of, ask: AskBrain) -> Option<u64> {
        let h = self.came_at(on)?;
        Some(self.ask(h, Asked::Came(of), Get::Inbox(ask)))
    }

    /// All that waits for a word of the person of what came in, known also while no window shows the Inbox.
    pub fn waiting(&self) -> impl Iterator<Item = &One> {
        let own = (0..self.hosts.len()).filter(|h| self.counts(*h));
        let all = own.flat_map(|h| &self.hosts[h].asking.all);
        all.filter(|it| !self.came.twins.contains(&it.id) && self.is_waiting(it))
    }

    /// This one of them.
    pub fn waiting_one(&self, id: Id) -> Option<&One> {
        let asking = &self.hosts[self.came_at(id.on)?].asking;
        asking.all.get(*asking.by.get(&id.n)?).filter(|it| self.is_waiting(it))
    }

    /// Whether somebody waits with this card.
    pub(crate) fn waits_with(&self, card: DecisionId) -> bool {
        let own = (0..self.hosts.len()).filter(|h| self.counts(*h)).map(|h| &self.hosts[h].asking);
        let mut all = own.flat_map(|it| it.cards.get(&card).into_iter().flatten().map(|n| &it.all[*n]));
        all.any(|it| self.is_waiting(it))
    }

    /// It waits for a word of the person, and they neither answered its card nor put it away a moment ago.
    pub fn is_waiting(&self, it: &One) -> bool {
        self.is_asking(it) && !self.is_with_agent(it.id)
    }

    /// Somebody asks something in it and has no answer yet, also when an agent is at it.
    pub fn is_asking(&self, it: &Talk) -> bool {
        let card = it.card.and_then(|id| self.decision(id));
        it.waits
            && matches!(it.stand, Stand::New | Stand::Seen)
            && card.is_none_or(|it| it.state == Decided::Open && it.later.is_none_or(|until| until <= self.now))
    }

    /// An agent is at this talk now. When it was done with it once, is at its limit, or nobody knows whether it works, the
    /// person has the next word.
    fn is_with_agent(&self, id: Id) -> bool {
        self.is_at_it(About::Talk(id))
    }

    /// How many things need the person: what holds up work, and who waits for a word of theirs. It is the one number for
    /// that, in the Inbox, at its tile and on the phone.
    pub fn needs_me(&self) -> usize {
        self.needs().len() + self.waiting().count()
    }

    /// Cards of letters that a list of talks shows as talks, also when somebody asks something in them. Not one with an
    /// answer that is ready or did not go out: that one is a question to the person, unless they put its letter away.
    pub fn letters_as_talks(&self) -> Vec<DecisionId> {
        let plain = |id: &DecisionId| self.decision(*id).is_some_and(nova_model::Decision::is_plain);
        let all = self.came.stream().into_iter().flat_map(|it| &it.letters);
        all.copied().filter(plain).chain(self.put_away_just_now()).collect()
    }

    /// The cards of the letters that the person put away here, until their computer has done it.
    fn put_away_just_now(&self) -> impl Iterator<Item = DecisionId> {
        self.came.held.iter().filter(|it| !it.back).flat_map(|it| it.cards.iter().copied())
    }

    /// Whether this card is no line of its own in a list of talks: its letter stands there, or comes there in a moment.
    pub fn is_a_letter(&self, card: DecisionId) -> bool {
        let Some(it) = self.decision(card).filter(|it| it.is_plain()) else { return false };
        let new = it.source == nova_model::MAIL && !it.same.is_empty() && (0..SOON).contains(&(self.now - it.made));
        new || self.came.has_letter(card)
    }

    /// Who can read what the rules leave open: the agents that are signed in on one of the computers and can read without
    /// their tools, each with its models.
    pub fn readers(&self) -> Vec<(String, Vec<(String, Pick)>)> {
        let mut all: Vec<(String, Vec<(String, Pick)>)> = vec![];
        for (h, on) in self.own_came() {
            let part = self.came.parts.iter().find(|it| it.on == on);
            let Some(stream) = part.and_then(|it| it.stream.as_ref()) else { continue };
            for it in models(&self.hosts[h].agents) {
                if !it.signed_in || !stream.readers.iter().any(|one| one.0 == it.agent) {
                    continue;
                }
                let one = (it.name, Pick { agent: it.agent, model: it.id, effort: None });
                match all.iter_mut().find(|had| had.0 == it.program) {
                    Some(had) if had.1.iter().any(|it| it.1 == one.1) => {}
                    Some(had) => had.1.push(one),
                    None => all.push((it.program, vec![one])),
                }
            }
        }
        all
    }

    /// Who gets the words when this agent reads. Empty when nobody can say.
    pub fn reads_at(&self, agent: &str) -> &str {
        let mut all = self.came.stream().into_iter().flat_map(|it| &it.readers);
        all.find(|it| it.0 == agent).map_or("", |it| &it.1)
    }

    pub fn reader(&self) -> Option<&Pick> {
        self.came.stream()?.reader.as_ref()
    }

    /// It counts at once, also for a question that is on its way. Nothing: only the rules. A computer that has not this
    /// agent goes by its rules.
    pub fn read_by(&mut self, reader: Option<Pick>) {
        let mut asks = vec![];
        for part in &mut self.came.parts {
            let Some(stream) = &mut part.stream else { continue };
            let its = reader.clone().filter(|pick| stream.readers.iter().any(|it| it.0 == pick.agent));
            if its.is_some() || reader.is_none() {
                stream.reader.clone_from(&its);
                part.asks_anew();
                asks.push((part.on, its));
            }
        }
        self.joins_came();
        for (on, its) in asks {
            self.ask_came(on, Of::Rest, AskBrain::Reads(its));
        }
        self.show(Show::Control);
    }

    /// Whether this is worth the person's time. `always`: all that comes from who wrote it. It counts from now on, whatever
    /// a rule or a model says.
    pub fn say_worth(&mut self, id: Id, worth: bool, always: bool) {
        self.say_worths(&[id], worth, always);
    }

    /// Gives back all that were asked, with the same ones on other computers.
    fn say_worths(&mut self, ids: &[Id], worth: bool, always: bool) -> Vec<Id> {
        let look = &self.came.look;
        let only = look.worth && look.which == Which::Open && look.words.trim().is_empty();
        let from = |came: &Came, it: &Talk| (came.feed_at(&it.feed), it.who.clone());
        let of = |id: &Id| self.came.of(*id).filter(|_| always).map(|it| from(&self.came, it));
        let senders: HashSet<_> = ids.iter().filter_map(of).collect();
        let these: HashSet<_> = ids.iter().copied().collect();
        let twins: HashSet<_> =
            ids.iter().filter_map(|id| Some(self.came.of(*id)?.same)).filter(|it| *it != 0).collect();
        let mut asks = ids.to_vec();
        let others = self.came.parts.iter().flat_map(|it| &it.talks);
        asks.extend(others.filter(|it| twins.contains(&it.same) && !these.contains(&it.id)).map(|it| it.id));
        let these: HashSet<_> = asks.iter().copied().collect();
        let mut same = HashSet::new();
        for part in self.came.parts.iter().filter(|_| !senders.is_empty()) {
            let all = part.talks.iter().filter(|it| senders.contains(&from(&self.came, it)));
            // Who wrote it is somebody of their own on each computer, and each hears it with one of their letters there.
            let mut had: HashSet<_> = ids
                .iter()
                .filter(|id| id.on == part.on)
                .filter_map(|id| Some(self.came.of(*id)?.who.clone()))
                .collect();
            for it in all {
                if had.insert(it.who.clone()) {
                    asks.push(it.id);
                }
                same.insert(it.id);
            }
        }
        for part in &mut self.came.parts {
            let is = |it: &One| these.contains(&it.id) || same.contains(&it.id);
            part.talks.iter_mut().filter(|it| is(it)).for_each(|it| it.talk.worth = worth);
            part.talks.retain(|it| worth || !only || !is(it));
            // An answer that was on its way does not know of it.
            part.asks_anew();
        }
        self.joins_came();
        for id in &asks {
            self.ask_came(id.on, Of::Rest, AskBrain::Worth { talk: id.n, worth, always });
        }
        self.show(Show::Control);
        asks
    }

    /// None of these is worth the person's time, and one press takes that back.
    pub fn not_worth(&mut self, talks: &[Id], says: &str) {
        let worth = |id: &Id| self.came.of(*id).is_some_and(|it| it.worth);
        let all: Vec<_> = talks.iter().copied().filter(worth).collect();
        if !all.is_empty() {
            let back = Back::Worth(self.say_worths(&all, false, false));
            // What was done before it can still wait for its answer, and is not what Undo takes back now.
            self.came.doing = None;
            self.came.just = Some(Just { back, at: self.now, words: says.into(), until: self.now + JUST });
        }
    }

    /// Nobody waits for an answer of this computer now.
    pub(crate) fn came_lost(&mut self, h: usize) {
        self.sends_lost(h);
        let Some(on) = self.hosts[h].id else { return };
        self.attached_lost(on);
        self.letters_lost(on);
        if let Some(part) = self.came.part(on) {
            if part.waits {
                part.asks_anew();
                part.next = 0;
            }
            part.asked = None;
        }
        // Nobody says any more who tells.
        self.told_who(true, u64::MAX);
        self.came_or_went();
        self.writes_came();
        // It is not known whether that one did it. This window can end before it says so.
        if self.came.held.iter().any(|it| it.on == on) {
            self.keep_held(true);
        }
        let now = |it: &Asked| matches!(it, Asked::Came(Of::Now));
        if self.asked.values().any(|(at, it)| *at == h && now(it)) {
            self.came.busy = self.asked.values().any(|(at, it)| *at != h && now(it));
            self.show(Show::Control);
        }
    }

    /// What was done with the talks of others is in what is kept of them.
    pub(crate) fn writes_came(&mut self) {
        let mut all = vec![];
        for part in &mut self.came.parts {
            if std::mem::take(&mut part.dirty) {
                all.extend(part.copy.clone());
            }
        }
        all.iter().for_each(|it| self.keep(copied(it.on), Some(it), false));
    }

    /// A new link takes what the last one had no answer to.
    pub(crate) fn came_unlinked(&mut self, h: usize) {
        let Some(on) = self.hosts[h].id else { return };
        self.came.held.iter_mut().filter(|it| it.on == on).for_each(|it| it.ask = None);
        self.came.moving.remove(&on);
        self.came.still.remove(&on);
    }

    /// A mailbox came, went or changed, whoever did that: the sources are asked for at once and not with the next look.
    pub(crate) fn came_changed(&mut self) {
        for part in &mut self.came.parts {
            // An answer that is on its way does not know of it.
            part.asks_anew();
            part.next = 0;
        }
    }

    /// When it is asked for again, by the clock of the wall. Nothing: the questions are on their way, or nobody could
    /// answer.
    pub fn came_due(&self) -> Option<Ms> {
        let next = |h: usize| {
            let part = self.came.parts.iter().find(|it| Some(it.on) == self.hosts[h].id);
            part.map_or(Some(0), |it| (!it.waits).then_some(it.next))
        };
        self.own_here().into_iter().filter_map(next).min()
    }

    /// Whether what is looked for now was looked for on this computer. One that is away has no more to say.
    pub fn is_looked(&self, on: HostId) -> bool {
        let Some(h) = (0..self.hosts.len()).find(|h| self.hosts[*h].id == Some(on) && self.counts(*h)) else {
            return true;
        };
        let part = self.came.parts.iter().find(|it| it.on == on);
        match self.hosts[h].reach {
            Reach::Here => part.is_some_and(|it| !it.waits && it.asks.words == self.came.look.words),
            Reach::Coming => false,
            Reach::Away => true,
        }
    }

    /// The same for all of the person's computers.
    pub fn is_all_looked(&self) -> bool {
        self.own_came().into_iter().all(|(_, on)| self.is_looked(on))
    }

    /// How many each filter lets through is known, as far as anybody can say it.
    pub fn is_counted(&self) -> bool {
        let sifts = self.came.stream().and_then(|it| it.sifts.as_ref());
        (self.came.look.which != Which::Done && self.came.look.way.is_none())
            || self.came.counts && sifts.is_none_or(|it| !it.days.is_empty())
    }

    /// Why something is not in the list of what was sent, in one line: older mail is still being sorted, or the Nova of a
    /// computer is too old. Nothing: all of it is there, or nobody looks for it.
    pub fn says_of_sent(&self) -> Option<String> {
        self.came.look.way.filter(|it| *it != MailWay::Received)?;
        let (mut sorting, mut old) = (false, vec![]);
        for (h, on) in self.own_came() {
            let Some(part) = self.came.parts.iter().find(|it| it.on == on) else { continue };
            if self.away(h) {
                if part.copy.as_ref().is_some_and(|it| !it.stream.ways) {
                    old.push(self.nick(h));
                }
            } else {
                sorting |= part.stream.as_ref().is_some_and(|it| it.sorting);
                if part.no_ways {
                    old.push(self.nick(h));
                }
            }
        }
        words::of_sent(sorting, old)
    }

    /// The person wrote last, it is time for an answer, and they did not say that none is needed.
    pub fn is_unanswered(&self, it: &Talk) -> bool {
        it.mine && matches!(it.stand, Stand::New | Stand::Seen) && it.answer_at.is_some_and(|at| at <= self.now)
    }

    /// Somebody wants to choose from the archive.
    pub fn count_came(&mut self) {
        self.came.counts = true;
        self.look_at_came();
    }

    /// Each computer is asked by itself, so that one that is slow holds up no other.
    pub fn look_at_came(&mut self) {
        // What is worth the person's time comes first.
        if self.came.look.count == 0 {
            (self.came.look.count, self.came.look.worth) = (FIRST, true);
        }
        self.sifts_now();
        let mut look = self.came.look.clone();
        if !self.taste.table.is_by_time() {
            // The first by name can be the oldest of all.
            look.count = MOST;
        }
        for (h, on) in self.own_came() {
            // The very same is on its way.
            if self.hosts[h].reach != Reach::Here || self.came.part(on).is_some_and(|it| it.waits && it.asks == look) {
                continue;
            }
            let mut its = self.came.look_on(on, &look);
            // The page of a phone shows none of the letters that the person writes.
            its.bare = self.less;
            its.keep = self.came.talk.as_ref().filter(|it| it.0.on == on).map(|it| it.0.n);
            // One that is older knows no filters. It gives all that it has, and what fits is looked for here.
            let known = self.came.part(on).and_then(|it| it.stream.as_ref()).is_none_or(|it| it.sifts.is_some());
            if !known && !its.sift.is_empty() {
                (its.sift, its.count) = (Sift::default(), MOST);
            }
            let query = self.ask(h, Asked::Came(Of::Look), Get::Inbox(AskBrain::Look(its)));
            let part = self.came.new_part(on);
            (part.query, part.waits, part.moved, part.asks) = (query, true, false, look.clone());
        }
    }

    /// The person's computers, each with its short name and how much of it comes through.
    pub fn came_from(&self) -> Vec<(HostId, String, u32)> {
        let one = |(on, name, _): &(HostId, String, bool)| {
            let part = self.came.parts.iter().find(|it| it.on == *on);
            let many = part.and_then(|it| it.stream.as_ref()?.sifts.as_ref()).map_or(0, |it| it.all);
            (*on, name.clone(), many)
        };
        self.came.own.iter().map(one).collect()
    }

    /// Whether something that an agent or a card asks fits what the person lets through. That it is hidden counts for
    /// nothing: it needs them.
    pub fn comes_through<T>(&self, it: &Line<T>, need: Option<Need>) -> bool {
        let sift = &self.taste.table.sift;
        let place = |key: &String| self.came.feed(key).is_some_and(|feed| *feed.name == *it.source);
        let on = || {
            let about = match need? {
                Need::Decision(id) => id.0,
                Need::Asks(id) | Need::Typed(id) | Need::Waits(id) => id.0,
                Need::Errand(id) => id.0,
            };
            self.host_of(about).and_then(|h| self.hosts[h].id)
        };
        (sift.who.is_empty() || sift.who.iter().any(|name| **name == *it.who))
            && (sift.feeds.is_empty() || sift.feeds.iter().any(place))
            && self.came.look.sift.since.is_none_or(|since| it.at >= since)
            && (!sift.unread || it.unseen)
            && sift.on.is_none_or(|one| on() == Some(one))
    }

    /// What the person lets through, by the days that it is now.
    fn sifts_now(&mut self) {
        let (it, today) = (self.taste.table.sift.clone(), self.today());
        let since = |days: Ms| today - days * 24 * 3_600_000;
        // The archive has years in it: it is counted for whoever wants to choose, and not for everybody who looks into it.
        let counts = self.came.counts || self.came.look.which != Which::Done && self.came.look.way.is_none();
        self.came.look.days = if counts { SPANS.map(|it| since(it.2)).into() } else { vec![] };
        self.came.only = it.on;
        self.came.look.sift = Sift {
            since: SPANS.iter().find(|one| Some(one.0) == it.since).map(|one| since(one.2)),
            who: it.who,
            feeds: it.feeds,
            unread: it.unread,
            not_who: it.not_who,
            not_feeds: it.not_feeds,
        };
    }

    /// Something else comes through from now on.
    pub(crate) fn sifts_came(&mut self) {
        self.sifts_now();
        self.fills_came();
        self.joins_came();
        self.look_at_came();
    }

    /// Of those that have not answered this look what is kept of them shows, as far as it fits.
    fn fills_came(&mut self) {
        let look = self.came.look.clone();
        let mut filled = false;
        for part in 0..self.came.parts.len() {
            let on = self.came.parts[part].on;
            let (its, names) = (self.came.look_on(on, &look), self.names_on(on));
            let it = &mut self.came.parts[part];
            if it.stream.is_some() && is_alike(&it.look, &look) {
                continue;
            }
            let Some(copy) = &it.copy else { continue };
            it.talks = copy.finds(&its, &names, self.now);
            it.cached = true;
            it.stream = Some(copy.beside());
            it.look = look.clone();
            filled = true;
        }
        if filled {
            self.joins_came();
        }
    }

    /// Read from the disk. True when it could be read.
    pub(crate) fn read_came(&mut self, name: &str, bytes: &[u8]) -> bool {
        if name == HELD {
            self.came.written = true;
            return serde_json::from_slice(bytes).map(|all| self.came.held = all).is_ok();
        }
        if name == PASSED {
            return serde_json::from_slice(bytes).map(|all| self.came.passed = all).is_ok();
        }
        let Ok(copy) = serde_json::from_slice::<Copied>(bytes) else { return false };
        let on = copy.on;
        self.came.new_part(on).copy = Some(copy);
        true
    }

    /// After everything was read: what was done is in what is kept, whoever knows it.
    pub(crate) fn opens_came(&mut self) {
        if self.came.look.count == 0 {
            (self.came.look.count, self.came.look.worth) = (FIRST, true);
        }
        // Who is no computer of the person any more has nothing here.
        let own: HashSet<_> = self.own_came().into_iter().map(|it| it.1).collect();
        for on in self.came.parts.iter().map(|it| it.on).collect::<Vec<_>>() {
            if !own.contains(&on) {
                self.forgets_came(on);
            }
        }
        for n in 0..self.came.parts.len() {
            let on = self.came.parts[n].on;
            let Some(copy) = &self.came.parts[n].copy else { continue };
            let waits: Vec<_> = copy.stream.talks.iter().filter(|it| it.waits).cloned().collect();
            let Some(h) = self.came_at(on) else { continue };
            self.heard_asking(h, waits);
        }
        self.fills_came();
    }

    /// Nothing that came in there is kept here any longer.
    pub(crate) fn forgets_came(&mut self, on: HostId) {
        self.came.parts.retain(|it| it.on != on);
        self.came.held.retain(|it| it.on != on);
        self.came.passed.remove(&on);
        self.keep::<Copied>(copied(on), None, false);
        self.keep_held(false);
        self.came.own.clear();
    }

    /// `now`: it must be on the disk before anything else goes on.
    fn keep_held(&mut self, now: bool) {
        // What goes out at once and is answered at once was never there.
        if now || self.came.written {
            let all = (!self.came.held.is_empty()).then(|| self.came.held.clone());
            self.came.written = all.is_some();
            self.keep(HELD.into(), all.as_ref(), now);
        }
    }

    /// The computer is there. It hears what was done while it was away, and nothing twice.
    pub(crate) fn hands_came(&mut self, h: usize) {
        let Some(on) = self.hosts[h].id else { return };
        self.came_or_went();
        for n in 0..self.came.held.len() {
            let it = &self.came.held[n];
            if it.on == on && it.ask.is_none() {
                let mut same = it.same.clone();
                if it.live {
                    same.iter_mut().for_each(|it| it.at = Ms::MAX);
                }
                let at = if it.live { vec![] } else { it.at.clone() };
                let how = How { key: Some(it.key), at, same, sorted: it.sorted, rest: it.rest.clone() };
                let ask = if it.undoes {
                    AskBrain::Back(it.key)
                } else {
                    AskBrain::Do { talks: it.talks.clone(), does: it.does.clone(), how }
                };
                let id = self.ask(h, Asked::Came(Of::Do(String::new())), Get::Inbox(ask));
                (self.came.held[n].ask, self.came.held[n].live) = (Some(id), false);
            }
        }
    }

    /// Both have the same mailbox or service, as far as that is known without a question.
    fn both_have(&self, h: usize, g: usize) -> bool {
        let of = |h: usize| self.all::<Server>().filter(move |(it, at)| *at == h && it.on).map(|it| it.0);
        let mailbox = |it: &Server| it.reach.mailbox().map(str::to_lowercase);
        let is = |a: &Server, b: &Server| a.reach == b.reach || mailbox(a).is_some() && mailbox(a) == mailbox(b);
        if of(h).any(|a| of(g).any(|b| is(a, b))) {
            return true;
        }
        let (Some(on), Some(other)) = (self.hosts[h].id, self.hosts[g].id) else { return false };
        // Each source once, and not letter by letter: this is asked each time somebody waits there. A talk with
        // an agent and a card are of one computer alone.
        let shared = |it: &&Feed| it.kind != Kind::Agent && it.key != nova_model::MAIL;
        let feeds = self.said_by(on).flat_map(|it| &it.feeds).filter(shared).map(|it| &*it.key);
        let asks = self.hosts[h].asking.all.iter().filter(|it| it.same != 0).map(|it| &*it.feed);
        let mut seen = HashSet::new();
        feeds.chain(asks).any(|it| seen.insert(it) && self.has_source(g, other, it))
    }

    /// Something was done there, perhaps by an agent, and that knows only its own computer. A window sees all of them, so it
    /// passes it on. Several windows do, and each computer does it once.
    pub(crate) fn asks_moved(&mut self, h: usize) {
        let Some(on) = self.hosts[h].id.filter(|it| self.counts(h) && !self.came.still.contains(it)) else { return };
        if !(0..self.hosts.len()).any(|g| g != h && self.counts(g) && self.both_have(h, g)) {
            return;
        }
        if let Some(more) = self.came.moving.get_mut(&on) {
            *more = true;
            return;
        }
        self.came.moving.insert(on, false);
        // A number is the time when it was given.
        let (since, back) = self.came.passed.get(&on).copied().unwrap_or((self.now - 24 * 3_600_000, 0));
        self.ask(h, Asked::Came(Of::Moved), Get::Inbox(AskBrain::Moved { since, back }));
    }

    /// The same key in every window.
    fn key_of(on: HostId, batch: i64) -> Uuid {
        Uuid::from_u128(on.0.as_u128() ^ batch as u128)
    }

    fn passes_on(&mut self, h: usize, on: HostId, sorted: Vec<Moved>, back: Vec<(i64, i64)>) {
        let more = self.came.moving.remove(&on) == Some(true);
        if !sorted.is_empty() || !back.is_empty() {
            let mut upto = self.came.passed.get(&on).copied().unwrap_or_default();
            let others: Vec<_> = self.own_came().into_iter().filter(|it| it.1 != on).collect();
            for Moved { batch, at, does, same } in sorted {
                upto.0 = upto.0.max(batch);
                let key = Self::key_of(on, batch);
                for (g, other) in &others {
                    let has = |it: &&Same| self.has_source(*g, *other, &it.source);
                    let same: Vec<_> = same.iter().filter(has).cloned().collect();
                    if same.is_empty() || self.came.held.iter().any(|it| it.key == key && it.on == *other) {
                        continue;
                    }
                    let it = Held { same, does: does.clone(), sorted: Some(at), ..Held::empty(key, *other) };
                    self.over_came(&it);
                    self.came.held.push(it);
                }
            }
            for (n, batch) in back {
                upto.1 = upto.1.max(n);
                self.takes_back_beside(on, batch);
            }
            // First what is still to do, so that nothing is lost between the two.
            self.keep_held(true);
            self.came.passed.insert(on, upto);
            let passed = self.came.passed.clone();
            self.keep(PASSED.into(), Some(&passed), true);
            for g in self.own_here() {
                self.hands_came(g);
            }
            self.joins_came();
            self.show(Show::Control);
        }
        if more {
            self.asks_moved(h);
        }
    }

    /// What an agent did on this computer is taken back on the others.
    fn takes_back_beside(&mut self, on: HostId, batch: i64) {
        let key = Self::key_of(on, batch);
        let Some(h) = self.came_at(on) else { return };
        for (g, other) in self.own_came() {
            if other == on || !self.both_have(h, g) {
                continue;
            }
            match self.came.held.iter().position(|it| it.key == key && it.on == other) {
                Some(n) if self.came.held[n].undoes => {}
                Some(n) if self.came.held[n].ask.is_some() => self.came.held[n].back = true,
                Some(n) => {
                    // This window may not have been the only one, so it says it all the same.
                    let gone = self.came.held.remove(n);
                    self.not_held(vec![gone]);
                    self.came.held.push(Held { undoes: true, ..Held::empty(key, other) });
                }
                None => self.came.held.push(Held { undoes: true, ..Held::empty(key, other) }),
            }
        }
    }

    /// Other words, another place, or more of the same.
    pub fn look_for(&mut self, change: impl FnOnce(&mut Look)) {
        let was = self.came.look.clone();
        change(&mut self.came.look);
        if self.came.look != was {
            self.came.counts &= self.came.look.which == was.which && self.came.look.way == was.way;
            self.fills_came();
            self.look_at_came();
            self.show(Show::Control);
        }
    }

    /// It is opened: whoever sees it has seen it.
    pub fn open_talk(&mut self, id: Id) {
        if self.came.talk.as_ref().is_some_and(|it| it.0 == id) {
            return;
        }
        // What is kept of it shows at once, and is all there is while its computer is away.
        self.came.talk = Some((id, self.copied_of(id), vec![]));
        self.ask_came(id.on, Of::Talk, AskBrain::Talk(id.n));
        self.completes(id);
        if self.came.of(id).is_some_and(|it| it.stand == Stand::New) {
            self.do_talks(vec![id], DoTalk::Seen, "");
        }
    }

    /// What is kept here of what was said in it.
    pub(crate) fn copied_of(&self, id: Id) -> Vec<Entry> {
        let copy = self.came.parts.iter().find(|it| it.on == id.on).and_then(|it| it.copy.as_ref());
        let said = copy.and_then(|it| it.said.iter().find(|it| it.0 == id.n));
        said.map(|it| it.1.clone()).unwrap_or_default()
    }

    pub fn shut_talk(&mut self) {
        self.came.talk = None;
    }

    /// The first time that letters are cleared it is said what that does not do.
    fn says_clear(&mut self, talks: &[Id]) -> Option<&'static str> {
        let mail = |id: &&Id| self.came.of(**id).is_some_and(|it| it.kind == Kind::Mail && it.feed != nova_model::MAIL);
        let many = talks.iter().filter(mail).take(2).count();
        if many == 0 || self.taste.table.knows_clear {
            return None;
        }
        self.make_table(|it| it.knows_clear = true);
        Some(if many == 1 {
            "Cleared here. It's still in your mailbox."
        } else {
            "Cleared here. They are still in your mailbox."
        })
    }

    pub fn do_talks(&mut self, talks: Vec<Id>, does: DoTalk, says: &str) {
        self.does_with(talks, does, says, &HashMap::new());
    }

    /// All of this list that needs nobody is done, also what of it is not here yet. `talks`: those that the person has seen.
    /// `asks`: so many questions went with the same press.
    pub fn clear_list(&mut self, talks: Vec<Id>, asks: usize) {
        let mut rests = HashMap::new();
        for (h, on) in self.own_came() {
            if self.hosts[h].reach == Reach::Here
                && let Some(rest) = self.came.rest_on(on, &talks)
            {
                rests.insert(on, rest);
            }
        }
        if talks.is_empty() && rests.is_empty() {
            return;
        }
        let own = talks.len() + asks;
        self.does_with(talks, DoTalk::Done, &cleared(own, false), &rests);
        if let Some(doing) = &mut self.came.doing {
            doing.all = Some((own, HashMap::new()));
        }
    }

    fn does_with(&mut self, talks: Vec<Id>, does: DoTalk, says: &str, rests: &HashMap<HostId, Rest>) {
        let first = if does == DoTalk::Done && !says.is_empty() { self.says_clear(&talks) } else { None };
        let says = first.unwrap_or(says);
        let own = self.own_came();
        let names: HashMap<_, _> = own.iter().map(|(_, on)| (*on, self.names_on(*on))).collect();
        let mut of: Vec<(HostId, Vec<i64>, Vec<Same>)> = own.iter().map(|it| (it.1, vec![], vec![])).collect();
        let mut has: HashMap<(HostId, String), bool> = HashMap::new();
        for id in talks {
            let open = |one: &One| one.mine && matches!(one.stand, Stand::New | Stand::Seen);
            if does == DoTalk::New && self.came.of(id).is_some_and(open) {
                continue;
            }
            for (on, numbers, same) in &mut of {
                if *on == id.on {
                    numbers.push(id.n);
                } else if let Some(one) = self.came.of(id).or_else(|| self.waiting_one(id)).filter(|it| it.same != 0) {
                    // Another computer with the same mailbox hears it by name, also when this window does not see it there.
                    let source = names.get(&one.id.on).map_or(&*one.feed, |names| source_of(names, &one.feed));
                    let h = own.iter().find(|it| it.1 == *on).map(|it| it.0);
                    let has = has.entry((*on, source.to_owned()));
                    if *has.or_insert_with(|| h.is_some_and(|h| self.has_source(h, *on, source))) {
                        // A meeting is called by its words, so nothing was said there since. When its file was written each
                        // computer says itself.
                        let at = if one.kind == Kind::Meeting { Ms::MAX } else { one.at };
                        same.push(Same { source: source.to_owned(), talk: one.talk.same.clone(), at });
                    }
                }
            }
        }
        of.retain(|it| !it.1.is_empty() || !it.2.is_empty() || rests.contains_key(&it.0));
        let (mut owe, mut away) = (HashSet::new(), false);
        for (on, talks, same) in of {
            let Some(h) = self.came_at(on) else { continue };
            let here = self.hosts[h].reach == Reach::Here;
            // One that is away can get something new before it hears of this, and that nobody has seen.
            let one = |n: &i64| {
                let id = Id { on, n: *n };
                self.came.of(id).or_else(|| self.waiting_one(id))
            };
            let at = talks.iter().map(|n| one(n).map_or(self.now, |it| it.at)).collect();
            let cards = talks.iter().filter(|_| does == DoTalk::Done).filter_map(|n| one(n)?.card).collect();
            let key = self.luck.id(self.now);
            let rest = rests.get(&on).cloned().map(Box::new);
            let it = Held { talks, does: does.clone(), at, same, live: here, rest, cards, ..Held::empty(key, on) };
            // It is there at once. What the computer says later is what counts.
            self.over_came(&it);
            self.came.held.push(it);
            owe.insert(key);
            away |= !here;
            if here {
                self.hands_came(h);
                self.says_done(key, says);
            }
        }
        if away {
            self.keep_held(true);
        }
        self.joins_came();
        if !says.is_empty() {
            // Nobody waits for one that is away to say that it is done.
            if away {
                let back = Back::Batches(vec![]);
                self.came.just = Some(Just { back, at: self.now, words: says.into(), until: self.now + JUST });
            }
            self.came.doing = (!owe.is_empty()).then(|| Doing { owe, did: vec![], since: self.now, all: None });
        }
        self.show(Show::Control);
    }

    /// The words for when it is done.
    fn says_done(&mut self, key: Uuid, says: &str) {
        let id = self.came.held.iter().find(|it| it.key == key).and_then(|it| it.ask);
        if let Some((_, Asked::Came(Of::Do(words)))) = id.and_then(|id| self.asked.get_mut(&id)) {
            *words = says.into();
        }
    }

    /// What was done with these shows everywhere here.
    fn over_came(&mut self, it: &Held) {
        let names = self.names_on(it.on);
        if let Some(part) = self.came.part(it.on) {
            // An answer that was on its way does not know of it.
            part.asks_anew();
            if let Some(stream) = part.stream.as_mut().filter(|_| it.rest.is_some()) {
                stream.more = false;
            }
            if let Some(stand) = stand_of(&it.does) {
                part.puts(it, stand, &names);
            }
            let look = part.look.clone();
            part.talks.retain(|one| stays(&look, one.stand));
        }
        if let Some(h) = self.came_at(it.on) {
            it.over(&mut self.hosts[h].asking.all);
        }
    }

    pub fn look_at_facts(&mut self) {
        for (_, on) in self.own_came() {
            self.ask_came(on, Of::Facts, AskBrain::Facts);
        }
    }

    pub fn forget_fact(&mut self, id: Id) {
        self.came.facts.retain(|it| it.id != id);
        self.ask_came(id.on, Of::Rest, AskBrain::Forget(id.n));
        self.show(Show::Control);
    }

    /// The computer that has the card asks for it.
    pub fn open_pull(&mut self, id: DecisionId) {
        self.came.pull = Some((id, None));
        let on = self.host_of(id.0).and_then(|h| self.hosts[h].id);
        if let Some(on) = on.or_else(|| self.own_came().first().map(|it| it.1)) {
            self.ask_came(on, Of::Pull(id), AskBrain::Pull(id));
        }
    }

    pub fn may_undo_came(&self) -> bool {
        self.undoes_came().is_some()
    }

    /// When that was done which can be taken back.
    pub fn undoes_came(&self) -> Option<Ms> {
        let doing = self.came.doing.as_ref().map(|it| it.since);
        doing.or_else(|| self.came.just.as_ref().map(|it| it.at))
    }

    pub fn undo_came(&mut self) {
        let just = self.came.just.take();
        let back = match self.came.doing.take() {
            Some(doing) => {
                // What did not go out yet never does. The rest can only be named when its answer is there, and is taken
                // back then.
                let owes = |it: &Held| doing.owe.contains(&it.key);
                let (gone, held) =
                    std::mem::take(&mut self.came.held).into_iter().partition(|it| owes(it) && it.ask.is_none());
                self.came.held = held;
                self.came.held.iter_mut().filter(|it| doing.owe.contains(&it.key)).for_each(|it| it.back = true);
                self.keep_held(false);
                self.not_held(gone);
                Some(Back::Batches(doing.did))
            }
            None => just.map(|it| it.back),
        };
        match back {
            Some(Back::Batches(all)) => {
                for it in all {
                    self.ask_came(it.on, Of::Rest, AskBrain::Undo(it.n));
                }
            }
            Some(Back::Worth(all)) => _ = self.say_worths(&all, true, false),
            None => return,
        }
        self.show(Show::Control);
    }

    /// These were done only here, and are not done any more.
    fn not_held(&mut self, gone: Vec<Held>) {
        for it in gone {
            let look = self.came.look.clone();
            let (its, names) = (self.came.look_on(it.on, &look), self.names_on(it.on));
            if let Some(part) = self.came.part(it.on) {
                // How it stood before nobody has to know: it was read by who put it away.
                part.puts(&it, Stand::Seen, &names);
                if let Some(copy) = &part.copy {
                    (part.talks, part.look) = (copy.finds(&its, &names, self.now), look);
                    part.cached = true;
                    part.stream = Some(copy.beside());
                }
            }
            if let Some(h) = self.came_at(it.on) {
                let (all, same) = (&mut self.hosts[h].asking.all, it.alike());
                let is = |one: &One| it.talks.contains(&one.id.n) || same.contains_key(&one.same);
                all.iter_mut().filter(|one| is(one)).for_each(|one| one.talk.stand = Stand::Seen);
            }
        }
        self.joins_came();
    }

    /// What an agent did there, by the line that tells of it.
    pub fn undo_sorted(&mut self, by: ThingId, batch: i64) {
        // The Inbox is that of the computer on which the agent is.
        let Some(on) = self.host_of(by.0).and_then(|h| self.hosts[h].id) else { return };
        if let Some(stream) = self.came.part(on).and_then(|it| it.stream.as_mut()) {
            stream.sorted.retain(|it| it.batch != batch);
        }
        self.ask_came(on, Of::Rest, AskBrain::Undo(batch));
        self.takes_back_beside(on, batch);
        self.keep_held(true);
        for g in self.own_here() {
            self.hands_came(g);
        }
        self.joins_came();
        self.show(Show::Control);
    }

    /// What was learned of somebody is taken back on every computer that has learned it.
    pub fn unlearns(&mut self, handle: &str) {
        let mut asks = vec![];
        for part in &mut self.came.parts {
            let Some(stream) = &mut part.stream else { continue };
            asks.extend(stream.habits.iter().filter(|it| it.handle == handle).map(|it| (part.on, it.person)));
            stream.habits.retain(|it| it.handle != handle);
        }
        for (on, person) in asks {
            self.ask_came(on, Of::Rest, AskBrain::Unlearn(person));
        }
        self.joins_came();
        self.show(Show::Control);
    }

    /// Whether the Inbox that this agent sorts is the person's own.
    pub fn may_undo_sorted(&self, by: ThingId) -> bool {
        self.host_of(by.0).is_some_and(|h| self.own_here().contains(&h))
    }

    /// On every computer that has this source. A new one begins on the computer that this window is at.
    pub fn do_feed(&mut self, key: &str, does: DoFeed) {
        let mut on = self.came.sources(key).to_vec();
        if on.is_empty() || matches!(does, DoFeed::Meetings(_) | DoFeed::Messages) {
            on = self.own_came().first().map(|it| (it.1, key.to_owned())).into_iter().collect();
        }
        if does == DoFeed::On(false) && self.came.look.feed.as_deref() == Some(key) {
            self.came.look.feed = None;
        }
        for (on, key) in on {
            self.ask_came(on, Of::Rest, AskBrain::Feed { key, does: does.clone() });
        }
    }

    /// Everywhere, now, and all of it put in order.
    pub fn bring_all(&mut self) {
        if !self.came.busy {
            for h in self.own_here() {
                self.ask(h, Asked::Came(Of::Now), Get::Inbox(AskBrain::Now));
                self.came.busy = true;
            }
            self.show(Show::Control);
        }
    }

    /// What was done is said long enough.
    pub fn came_turn(&mut self) {
        if self.came.just.as_ref().is_some_and(|it| it.until <= self.now) {
            self.came.just = None;
            // Of what waits for a computer that is away nobody says for hours that it can be taken back.
            let waits = |key: &Uuid| self.came.held.iter().any(|it| it.key == *key && it.ask.is_none());
            if self.came.doing.as_ref().is_some_and(|it| it.owe.iter().all(waits)) {
                self.came.doing = None;
            }
            self.show(Show::Control);
        }
    }

    /// The list of one computer, as it is there now.
    fn came_look(&mut self, on: HostId, mut it: Stream) {
        let mut talks = One::all(on, std::mem::take(&mut it.talks), &self.names_on(on));
        // What is not confirmed yet it does not know.
        for held in self.came.held.iter().filter(|it| it.on == on && !it.back) {
            held.over(&mut talks);
        }
        if let Some(part) = self.came.part(on) {
            let look = part.asks.clone();
            talks.retain(|it| stays(&look, it.stand));
            if it.sifts.is_none() && !look.sift.is_empty() {
                let its = self.came.look_on(on, &look).sift;
                let open = self.came.talk.as_ref().map(|it| it.0);
                talks.retain(|one| fits(&its, one, &it.feeds) || open == Some(one.id));
            }
        }
        // One more word in the talk that is open.
        if let Some((open, had, _)) = &self.came.talk {
            let (open, had) = (*open, had.len());
            if had > 0 && had < 200 && talks.iter().any(|it| it.id == open && it.many as usize != had) {
                self.ask_came(on, Of::Talk, AskBrain::Talk(open.n));
            }
        }
        let own = self.own_named();
        let others = own != self.came.own;
        let Some(part) = self.came.part(on) else { return };
        // Every few seconds it is the same as before, but for its clock.
        let same = |was: &Stream| {
            let (now, looked) = (it.now, it.feeds.iter().map(|it| it.looked));
            let mut was = Stream { now, ..was.clone() };
            was.feeds.iter_mut().zip(looked).for_each(|(feed, at)| feed.looked = at);
            was == it
        };
        let news = part.cached
            || others
            || part.talks != talks
            || part.look != part.asks
            || !part.stream.as_ref().is_some_and(same);
        part.cached = false;
        if !news {
            part.stream = Some(it);
            return;
        }
        (part.stream, part.talks, part.look) = (Some(it), talks, part.asks.clone());
        self.joins_came();
        // The source that one looks at was taken away, here or in another window. Who has not said yet what it has may
        // have it.
        let all = self.came.parts.iter().all(|it| it.stream.is_some());
        if all && self.came.look.feed.as_ref().is_some_and(|key| self.came.feed_at(key).is_none()) {
            self.look_for(|look| (look.feed, look.worth) = (None, true));
        } else {
            self.show(Show::Control);
        }
    }

    /// This question had an answer, so what it was about is held no longer.
    fn confirmed(&mut self, ask: u64) -> Option<Held> {
        let n = self.came.held.iter().position(|it| it.ask == Some(ask))?;
        let held = self.came.held.remove(n);
        self.keep_held(false);
        // The computer looks beside what it does, so a list that is on its way can be from before it.
        if let Some(part) = self.came.part(held.on).filter(|it| it.waits) {
            part.asks_anew();
            part.next = 0;
        }
        Some(held)
    }

    /// While somebody looks, what another computer has is kept here now and then. That of this one is always there.
    fn copies_came(&mut self, h: usize, on: HostId) {
        let now = self.now;
        let here = self.hosts[h].road.as_deref() == Some(HERE);
        let Some(part) = self.came.part(on).filter(|it| !here && it.asked.is_none_or(|at| now - at >= COPIES)) else {
            return;
        };
        part.asked = Some(now);
        let had = part.copy.as_ref().map_or(0, |it| it.turn);
        self.ask(h, Asked::Came(Of::Copy), Get::Inbox(AskBrain::Copy { had }));
    }

    pub(crate) fn came_came(&mut self, h: usize, id: u64, of: Of, got: Result<Got, No>) {
        let got = got.map(|it| if let Got::Inbox(it) = it { it } else { GotBrain::Well });
        if let Of::Sends = of {
            let entries = if let Ok(GotBrain::Talk { entries, .. }) = &got { &entries[..] } else { &[] };
            if !self.letter_came(id, entries, got.is_err()) {
                self.came_whole(id, entries, got.is_err());
            }
            return;
        }
        // It is no computer of the person any more.
        let Some(on) = self.hosts[h].id.filter(|_| self.counts(h)) else { return };
        match (of, got) {
            (Of::Look, got) => {
                let next = self.now + if got.is_ok() { AGAIN } else { LATER };
                let Some(part) = self.came.part(on).filter(|it| it.query == id) else { return };
                let moved = std::mem::take(&mut part.moved) && got.is_ok();
                (part.waits, part.next) = (false, if moved { 0 } else { next });
                let mut written = None;
                if let Ok(GotBrain::Stream(mut it)) = got {
                    written = Some((std::mem::take(&mut it.wrote), it.now));
                    let supported = part.asks.way.is_none() || it.ways;
                    part.no_ways = !supported;
                    self.came_look(on, if supported { it } else { Stream::default() });
                    self.copies_came(h, on);
                }
                if let Some((all, clock)) = written {
                    self.letters_look(on, id, all, clock);
                }
            }
            (Of::Talk | Of::Whole, Ok(GotBrain::Talk { id, entries, facts })) => {
                let id = Id { on, n: id };
                if self.came.talk.as_ref().is_some_and(|it| it.0 == id) {
                    let newest = entries.last().map(|it| it.id);
                    self.came.talk = Some((id, entries, facts));
                    newest.into_iter().for_each(|it| self.asks_attached(id, it));
                    self.show(Show::Control);
                }
            }
            (Of::Do(words), Ok(got @ (GotBrain::Did(_) | GotBrain::DidAll { .. }))) => {
                let (n, rest) = match got {
                    GotBrain::DidAll { batch, rest } => (batch, rest),
                    GotBrain::Did(n) => (n, vec![]),
                    _ => return,
                };
                let names = self.names_on(on);
                let Some(held) = self.confirmed(id) else { return };
                if held.back {
                    self.ask_came(on, Of::Rest, AskBrain::Undo(n));
                } else if held.sorted.is_some() {
                    // The computer says it to all windows, and those that look ask for the list.
                    return;
                } else if let Some(doing) = self.came.doing.as_mut().filter(|it| it.owe.contains(&held.key)) {
                    doing.owe.remove(&held.key);
                    doing.did.push(Id { on, n });
                    let words = match &mut doing.all {
                        Some((own, more)) if !words.is_empty() => {
                            for (feed, many) in rest {
                                let had = more.entry(source_of(&names, &feed).to_owned()).or_default();
                                *had = many.max(*had);
                            }
                            match *own + more.values().sum::<u32>() as usize {
                                1 => words,
                                many => cleared(many, words.starts_with(HERE_ONLY)),
                            }
                        }
                        _ => words,
                    };
                    let (back, over) = (Back::Batches(doing.did.clone()), doing.owe.is_empty());
                    let at = doing.since;
                    let long = self.now - at >= LATER;
                    if over {
                        self.came.doing = None;
                    }
                    // One that was away for long says it to nobody any more, and one that shows stays as it is.
                    match &mut self.came.just {
                        Some(just) if words.is_empty() => just.back = back,
                        _ if long || words.is_empty() => {}
                        just => *just = Some(Just { back, at, words, until: self.now + JUST }),
                    }
                    self.show(Show::Control);
                }
                self.look_at_came();
            }
            (Of::Copy, Ok(GotBrain::Copy { turn, stream, said })) => {
                let (mut copy, names) = (Copied { on, turn, stream: *stream, said }, self.names_on(on));
                for held in self.came.held.iter().filter(|it| it.on == on && !it.back) {
                    if let Some(stand) = stand_of(&held.does) {
                        let same = held.alike();
                        let is = |it: &Talk| held.talks.contains(&it.id) || same.contains_key(&alike_of(&names, it));
                        copy.stream.talks.iter_mut().filter(|it| is(it)).for_each(|it| it.stand = stand);
                    }
                }
                self.keep(copied(on), Some(&copy), false);
                if let Some(part) = self.came.part(on) {
                    (part.copy, part.dirty) = (Some(copy), false);
                }
            }
            (Of::Tells, Ok(GotBrain::Tells(who))) => {
                let here = self.hosts.iter().find(|it| it.road.as_deref() == Some(HERE)).and_then(|it| it.id);
                self.told_who(here == Some(who), u64::MAX);
            }
            (Of::Files(letter), got) => {
                self.attached_came(
                    on,
                    letter,
                    if let Ok(GotBrain::Files { files, .. }) = got { Some(files) } else { None },
                );
            }
            (Of::CardFiles(card), Ok(GotBrain::Files { letter, files })) => {
                self.files_of_card(card, Id { on, n: letter }, files);
            }
            (Of::CardFiles(_), _) => {}
            (Of::Attached(id, part), got) => {
                let got = got.map(|it| if let GotBrain::Attached(path) = it { path } else { String::new() });
                self.wanted_came((id, part), got);
            }
            (Of::Letter(it, did), got) => self.letter_did(on, id, it, did, got),
            (Of::Names(words), got) => {
                self.names_came(&words, if let Ok(GotBrain::Names(all)) = got { all } else { vec![] });
            }
            // An older engine does not know it, and gave what it has already.
            (Of::Whole, _) => {}
            (Of::Place(of), got) => {
                self.place_came(of, if let Ok(GotBrain::Place(url)) = got { url } else { None });
            }
            // An older engine does not know it, and each computer says it as before.
            (Of::Tells, _) => self.told_who(true, u64::MAX),
            (Of::Moved, Ok(GotBrain::Moved { sorted, back })) => self.passes_on(h, on, sorted, back),
            // An older one says nothing of its agents. It is asked again when it comes back, perhaps as a newer one.
            (Of::Moved, _) => {
                self.came.moving.remove(&on);
                self.came.still.insert(on);
            }
            // It is what is here, or the engine there is too old for it.
            (Of::Copy, _) => {}
            (Of::Facts, Ok(GotBrain::Facts(all))) => {
                self.came.facts.retain(|it| it.id.on != on);
                let all = all.into_iter();
                self.came.facts.extend(all.map(|fact| Known {
                    id: Id { on, n: fact.id },
                    talk: Id { on, n: fact.talk },
                    fact,
                }));
                self.came.facts.sort_by_key(|it| -it.at);
                self.show(Show::Control);
            }
            (Of::Pull(id), Ok(GotBrain::Pull(it))) => {
                if self.came.pull.as_ref().is_some_and(|it| it.0 == id) {
                    self.came.pull = Some((id, Some(it)));
                    self.show(Show::Control);
                }
            }
            // Its card says what is known without GitHub.
            (Of::Pull(_), _) => {}
            (Of::Now, got) => {
                // This question is answered, and is none of those that are still asked.
                self.came.busy = self.asked.values().any(|(_, it)| matches!(it, Asked::Came(Of::Now)));
                if let Err(no) = got {
                    self.say_note(&no.words);
                }
                self.look_at_came();
                self.show(Show::Control);
            }
            (_, got) => {
                if let Some(held) = self.confirmed(id) {
                    if held.sorted.is_some() || held.undoes {
                        return;
                    }
                    self.came.doing.take_if(|it| it.owe.contains(&held.key));
                }
                if let Err(no) = got {
                    self.say_note(&no.words);
                }
                self.look_at_came();
            }
        }
    }
}
