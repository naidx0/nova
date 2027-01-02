//! One open thread: its items without holes up to the newest, and the rows they make.
//!
//! A slot is a row without its words. While a turn runs each step that is over is one; what goes on now is said above the
//! box. What it does again, before it says something, is said where it stands already. When the turn ended well, all it did
//! before its last words is put away under one slot, which opens into them.
//! `refresh` makes the slots around a change again and tells the smallest stretch that differs.
//!
//! In Nova's own talk no step has a row while a turn runs: one line says what it does now. After it all of them are under
//! one slot behind its words, and come behind that when it opens.

mod entries;

use crate::proof::Proof;
use crate::{
    hops::{self, Talk, Talks},
    row::{Close, Is},
    story::{ITEM, Told},
    weighs,
    words::{self, Ends},
};
use entries::Entries;
pub use nova_model::Wrote as File;
use nova_model::files::{self, FileKind, one_thing};
use nova_model::{
    Ask, AskKind, AskState, Body, Call, CallState, Can, Changes, Copied, Ended, Fares, Fill, Item, ItemId, Ms,
    NOT_ENDED, Plan, Rev, Sent, Since, Tail, ThingId, Tool, What, Who, Why, parts, plain_line, sources::Read,
};
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::atomic::{AtomicU32, Ordering};

/// How much stays here of a talk that nobody looks at.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Keeps {
    #[default]
    All,
    /// Its last page.
    End,
    /// And of that no more than one sees.
    Seen,
}

/// What of an item a row shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Part {
    /// What a turn did before its last words, in one line. Its item is the first of that.
    Fold,
    /// The steps behind the first few that stand together, in one line. Its item is the first of them.
    Rest,
    /// The newest steps of the work that goes on. Its item is the first of all of them.
    Live,
    /// What was said before a chapter began, over what was done in it, by the item of those words.
    Chapter,
    /// What its agent was not allowed to do.
    Kind,
    /// The steps of a chapter that are done, but for the last few while it goes on. Its item is the first of the chapter's.
    Past,
    /// Several of a kind in a row, in a part that somebody opened. Its item is the first of them.
    Bunch,
    Item,
    /// The pages of the web behind an answer, under all else of it, and what is no page of that list. The second has no row: it
    /// is only open or shut.
    Read,
    Unread,
    /// What came out of a turn to be looked at, right under its last words.
    Made,
    /// The pictures that its agent looked at since it changed something last, while its steps are put away.
    Saw,
    /// The files a turn changed, under its end.
    Files,
    /// Whether what proves its work stands open there: the tests, what was measured, the lines. No row is called so.
    Tests,
    Numbers,
    Lines,
    /// Several that one turn put on the same work, by the first of them.
    Job,
}

/// Where somebody is in a talk, with the pointer or the keys, or with what they chose there. Nothing folds under a hand.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hand {
    Away,
    At(RowId),
    /// They read further up, and nothing moves for that.
    Above,
    /// A finger is on it, or words in it are chosen, wherever that is. Nothing folds then either.
    Holds,
}

/// Stays the same for as long as the row means the same.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RowId {
    pub item: ItemId,
    pub part: Part,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Slot {
    /// The place it stands at. What is not on the host yet stands behind everything, and a message between sessions before the
    /// work that it came into.
    pub n: u64,
    order: u32,
    pub id: RowId,
    pub version: u32,
    /// How deep it stands in a turn that was opened.
    pub inside: u8,
    /// It stands under a head: what its agent said before it began.
    pub headed: bool,
}

impl Slot {
    fn key(&self) -> (u64, u32) {
        (self.n, self.order)
    }

    fn same(&self, other: &Self) -> bool {
        (self.id, self.version, self.inside, self.headed) == (other.id, other.version, other.inside, other.headed)
    }
}

/// From `at` on, `gone` rows are not there any more and `new` ones are. A row that only changed is one of each.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Splice {
    pub at: usize,
    pub gone: usize,
    pub new: usize,
}

/// Somebody who helps with the job in front.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Helper {
    /// A thread of its own, which can be looked at.
    pub thing: Option<ThingId>,
    /// The call or the errand that it was asked with: the same from before it has a page until after its end.
    pub asked: Option<uuid::Uuid>,
    pub does: String,
    /// All that it is for, when `does` may be a shortened name of it.
    pub whole: String,
    pub since: Ms,
    /// Nothing while it is at it.
    pub took: Option<Ms>,
    /// It waits for the person.
    pub asks: bool,
    /// What it asks, where a list says so in its line.
    pub question: String,
    /// A command that runs on behind, by the call that ends it, and whether that was told to stop.
    pub runs: Option<(ItemId, bool)>,
    /// It works in a copy of the project that is its own.
    pub copy: Option<Box<Copied>>,
    /// What it has in hand, or what came of it.
    pub line: String,
    /// The kind that its program calls it, and how many steps it took.
    pub role: String,
    pub steps: u32,
    /// When something last came of it, as far as that is known, and whether a step of it goes on since then.
    pub heard: Option<Ms>,
    pub busy: bool,
    /// Its model and effort, and how full its memory is, as far as its program says so.
    pub by: String,
    /// The same for who points at it, and as long as nobody has said a model yet the name of its program.
    pub model: String,
    pub full: Option<f32>,
    pub failed: bool,
    /// The limit of its plan is reached, which is no fault.
    pub limit: bool,
    /// How its own row stands, and from when on it is quiet.
    pub stands: Option<(Fares, Option<Ms>)>,
    /// It failed or asks, and the reason may be the `.env` that its copy does not have.
    pub no_env: bool,
    /// The part of the work that it does, when whoever started it named one.
    pub part: String,
    /// The agent that it runs in, whose icon is its sign. Empty while nobody knows it.
    pub agent: String,
    /// It is done, and the person has not seen that yet.
    pub fresh: bool,
    /// It works on another computer than whoever sent it: what that is, for its sign, and its name.
    pub on: Option<(nova_model::computer::Kind, String)>,
    /// Its computer is away.
    pub away: Option<crate::Absent>,
    /// A session of its own that Nova told something: it helps nobody, and what to do with it is decided there.
    pub alone: bool,
    /// Another one can go on with its work on another computer: what the press says, and which one when there is only one.
    pub elsewhere: Option<(String, Option<nova_model::HostId>)>,
    /// It waits for room, and a person can have it begin at once: what that means for the computer, where that is something.
    pub starts: Option<&'static str>,
}

/// A command that runs in the turn, with what it has printed until now.
#[derive(Clone, Debug, PartialEq)]
pub struct Command<'a> {
    pub id: ItemId,
    pub is: &'a str,
    pub out: &'a str,
    /// When it printed last.
    pub said: Option<Ms>,
    pub since: Ms,
    /// It was told to end.
    pub stops: bool,
    /// It was, and nobody could say for sure which process it is.
    pub stays: bool,
}

/// So many steps are looked at for the one that ended last.
const SIDE_BY_SIDE: usize = 12;
/// A page with fewer letters than this is light.
const FEW: usize = 40_000;
/// So many steps lie together.
const TOGETHER: u64 = 8;
/// So many items before a turn of Nova are looked through for a helper that came to its end since.
const LONG_AGO: usize = 400;
/// So many items of the newest turn are asked for by themselves. A line says that there are more.
const AHEAD: usize = 1_500;

impl Helper {
    /// What it is known by in a list, whatever that is made from.
    pub fn key(&self) -> String {
        self.asked.or(self.thing.map(|it| it.0)).map_or_else(|| self.does.clone(), |it| it.to_string())
    }

    /// The one order in which they stand beside each other: by what matters most, and else as they were started. By their
    /// newest step they would change places all the time.
    pub fn in_order(all: &mut [Self], now: Ms) {
        all.sort_by_key(|it| (it.fares(now), !it.asks, it.since, it.thing));
    }

    pub fn fares(&self, now: Ms) -> Fares {
        match (self.took, self.stands) {
            _ if self.asks || self.waits() => Fares::Needs,
            (None, Some((_, Some(from)))) if self.heard.is_some() && now >= from => Fares::Quiet,
            (None, Some((stands, _))) => stands,
            (Some(_), Some((stands @ (Fares::Stopped { .. } | Fares::Aside), _))) => stands,
            (Some(_), _) if self.failed => Fares::Stopped { failed: true },
            (Some(_), _) => Fares::Done,
            // No session of its own: only its call is known.
            (None, None) => Fares::Works,
        }
    }

    /// What it changed in its own copy waits for the person.
    pub fn waits(&self) -> bool {
        self.took.is_some() && self.copy.as_ref().is_some_and(|it| it.waits())
    }

    /// It went into the project just now, and one press takes it out again.
    pub fn undoes(&self) -> bool {
        self.took.is_some() && self.copy.as_ref().is_some_and(|it| it.undoes())
    }

    /// It failed or was stopped, and the person can say what now.
    pub fn rests(&self) -> bool {
        self.took.is_some() && self.thing.is_some() && matches!(self.fares(0), Fares::Stopped { .. })
    }

    /// What one can press for it in the card that `thing` has of it: it goes on, or one goes on without it. What it changed
    /// in its own copy is asked first.
    pub fn next(&self, thing: ThingId) -> &'static [&'static str] {
        match self.fares(0) {
            _ if self.alone => &[],
            Fares::Stopped { failed } if self.rests() && !self.undoes() && self.thing != Some(thing) => {
                if failed {
                    &[AGAIN, WITHOUT]
                } else {
                    &[LET_GO_ON]
                }
            }
            _ => &[],
        }
    }

    /// Over the box of `thing`, also when the others are done. Nobody stands there who is done and wants nothing (decided 118).
    pub fn stays(&self, thing: ThingId) -> bool {
        self.took.is_none() || self.rests() || self.asks || self.waits() || self.thing == Some(thing)
    }
}

pub const AGAIN: &str = "Restart";
const WITHOUT: &str = "Skip";
const LET_GO_ON: &str = "Resume";

/// What happens when one of `Helper::next` is pressed, for who points at it.
pub fn then(press: &str) -> &'static str {
    match press {
        AGAIN => "Starts the same task from the beginning.",
        WITHOUT => "The others continue. This task is skipped.",
        _ => "Continues where it stopped.",
    }
}

/// What a slot shows that is more than one item, made once.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Made {
    Fold {
        took: Ms,
        about: String,
        /// What failed in it and nothing put right: "1 failed", or nothing.
        failed: String,
        open: bool,
    },
    /// The places of the steps that saw them.
    Saw(Vec<u64>),
    /// And what proves the work, where some of them are code.
    Files(Vec<File>, Option<Box<Proof>>),
    /// So many steps, the first place of each kind of them, and what they came to.
    Rest {
        steps: usize,
        kinds: Vec<u64>,
        /// The places of pictures that were read.
        reads: Vec<u64>,
        about: String,
        open: bool,
    },
    /// A step, in its own line.
    Live(crate::deeds::Now),
    /// The places of steps that say the same. The first of them has the slot. Pictures in a turn that is over have the time
    /// at which that began: it stands behind those with one name.
    Again(Vec<u64>, Option<Ms>),
    /// What it said before it began, over what it does then.
    Head { says: String, works: bool, wrong: bool, figure: String, changes: Option<Changes>, open: bool },
    /// So much of what it said stands over its last sentence, which is a head.
    Before(usize),
    /// What it thought or thinks where that was: its words are read from the item, so that more of them make only its row anew.
    Thought { open: bool, live: bool },
    /// All else, in words. Open its steps stand under it in one block.
    Quiet { says: String, figure: String, wrong: bool, reads: Vec<u64>, open: bool },
    /// Those that help. `away`: under the line that holds the
    /// steps of the turn, and that is closed.
    Job { who: Vec<ThingId>, away: bool, open: bool },
    /// What the agent showed last, in a turn that goes on.
    Shows(Box<Ended>),
    /// How the turn ended that did not end well, and whether anything was done in it: an older page can tell more of that.
    Ends(Option<Close>, bool),
}

/// A message that the host has not taken yet.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Typed {
    pub item: Item,
    pub state: State,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum State {
    Going,
    /// It waits for a line that is being made, and there is nothing to say of that yet.
    Comes,
    /// The name of the computer it waits for.
    Away(String),
    /// It was on its way when the line to this computer broke, so nobody here knows whether it came there.
    Lost(String, &'static str),
    Refused(String),
}

/// How what is said to one that works gets to it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Hears {
    /// The host has assigned a turn to an agent, beyond marking a new send busy.
    pub claimed: bool,
    /// What the program can do that is at work there. Nothing: none is, or nobody has said so yet.
    pub can: Option<Can>,
    /// The command that has not made way for it.
    pub after: Option<ItemId>,
}

/// Nobody ever read it, and it is in the box again, joined with another one, or removed.
fn was_taken_back(item: &Item) -> bool {
    let mine = |it: &nova_model::Said| it.by == Who::Me && nova_model::to_helpers(&it.text).is_none();
    matches!(&item.body, Body::Said(it) if it.sent == Sent::TakenBack && mine(it))
}

/// The same of what the person said to this one.
fn is_mine_unread(item: &Item) -> bool {
    matches!(&item.body, Body::Said(it) if it.by == Who::Me && nova_model::to_helpers(&it.text).is_none())
        && is_unread(item)
}

/// Its agent has not read it, as far as anybody knows.
fn is_unread(item: &Item) -> bool {
    matches!(&item.body, Body::Said(it) if it.sent == Sent::Waiting) || crate::acts::is_there(item)
}

#[derive(Default)]
pub(crate) struct Chat {
    pub thing: ThingId,
    /// It is with Nova itself: whatever Nova says there is said to the person and stays.
    pub(crate) nova: bool,
    /// The turns that end from this place on did so under somebody's eyes: their steps stand until those are out of sight.
    /// `u64::MAX`: nobody looks.
    stands: u64,
    /// The link was told to keep it open.
    pub open: bool,
    /// The question behind the last time it was asked for: its answer means that all of the thread's is here.
    pub asked: u64,
    /// Up to where it is known. Nothing until an answer has come.
    pub since: Option<Since>,
    /// Words did not fit, and the thread was asked for again.
    pub gap: bool,
    /// An older page is on its way.
    pub paging: bool,
    /// Before which item a page was last asked for because the newest turn began there.
    pub(crate) sought: u64,
    /// The last older page said little.
    pub(crate) light: bool,
    /// All of these steps is on its way, and no other is asked for until then.
    fetches: Vec<ItemId>,
    /// And of these it could not be had. They are asked for when somebody opens them once more.
    refused: HashSet<ItemId>,
    /// A turn begins with this item, since it let go of all before it.
    begins: u64,
    pub trouble: Option<String>,
    /// Nobody looks at it since then, by the clock of this window.
    pub left: Option<Ms>,
    /// What it has let go of since then.
    pub(crate) keeps: Keeps,
    /// It has let go of what steps said that nobody has open.
    pub(crate) is_cut: bool,
    items: Entries,
    /// Items below a place that is not loaded, kept up to date until the person gets there.
    below: BTreeMap<u64, Item>,
    /// The person reads further up, and not at the end.
    reads: bool,
    /// What they have on top then, and its place.
    top: Cell<Option<(ItemId, u64)>>,
    /// The newest items while there is a hole between them and those that the person reads. They come in as it is filled.
    above: BTreeMap<u64, Item>,
    /// A page of that hole is on its way.
    pub filling: bool,
    /// What each turn wrote, by the place of its end, of those that it let go of.
    wrote: BTreeMap<u64, Vec<File>>,
    /// It let go of its very first turn, too, so with those it is all that the talk wrote.
    whole: bool,
    slots: Vec<Slot>,
    /// Messages that came while it worked: behind which end each stands, and its place. `u64::MAX`: behind everything.
    late: Vec<(u64, u64)>,
    /// Below this place each of them stands where it stays as long as nothing below it changes.
    sure: u64,
    typed: Vec<Typed>,
    /// When the last of them was said, and up to where the list has to be heard: its computer has it, and says a moment later
    /// that the session works.
    pub(crate) taken: Option<(Ms, Rev)>,
    /// Stop takes back the same follow-ups that the queue shows behind a running turn.
    runs: bool,
    /// The message that goes out now. All others that wait do so for something before them.
    pub goes: Option<ItemId>,
    /// The command that runs in the turn, which those that wait do so for.
    pub holds: Option<ItemId>,
    /// How its agent hears what is said to it now.
    pub hears: Hears,
    /// What its program said of the calls whose helpers are set aside.
    aside: HashMap<ItemId, (CallState, String)>,
    /// How the person put what waits, and what is being changed of it.
    waiting: nova_model::Waiting,
    /// The places of all that the person said and nobody has read, also behind a turn that is over.
    unread: BTreeSet<u64>,
    /// What stands at the box and not among the rows, in the order in which it goes.
    listed: Vec<ItemId>,
    /// They or what they say are others than when somebody asked last.
    relisted: bool,
    /// The command that keeps it from reading what was said, and since when by the clock of this window.
    pub held: Option<(ItemId, Ms)>,
    /// The look that its agent has in front of it. Its row is another once it is not that any more.
    looks: Option<ItemId>,
    /// The first and last place of the work that goes on, and that nothing was said behind.
    run: Option<(u64, u64)>,
    /// Where its agent showed the person something last, while it works.
    shows: Option<u64>,
    /// From here on somebody is at it. The very first place: nothing folds at all.
    hand: Option<u64>,
    /// They read further up, where the step that runs is out of sight.
    reads_above: bool,
    /// Where the open chapter of the turn that goes on begins. Those before it are folded.
    pub(crate) chapter: u64,
    /// Of each plan that is through the place of its first message and of its last end.
    pub(crate) throughs: Vec<(u64, u64)>,
    /// Which lines of each chapter stand in sight, by its first place.
    in_sight: RefCell<BTreeMap<u64, InSight>>,
    /// When a place in sight is free for a step that came faster than one can read.
    folds_at: Cell<Option<Ms>>,
    /// The time, as the desk said it last.
    clock: Ms,
    /// The line that was pressed last, and the step that it gave its place to.
    gave_place: Option<(RowId, RowId)>,
    /// The lines that count with one step alone, and that step.
    lines_of_one: RefCell<HashMap<RowId, RowId>>,
    /// The steps in each line of several of a kind.
    bunched: RefCell<HashMap<RowId, Vec<ItemId>>>,
    /// The steps that somebody shut, and whose hand is still there. They go into the line over them when that is gone. Several
    /// only for who reads further up, where nothing folds.
    shut_at: BTreeSet<u64>,
    /// Steps that stood open over the line that counts when that was pressed. They stay over it, or it would go up from under the
    /// pointer.
    beside: BTreeSet<ItemId>,
    /// The ends of turns before `stands` in which something was open by hand. They fold when that is shut.
    read_turns: BTreeSet<u64>,
    /// The place where the last turn that is over ended.
    ended: Option<u64>,
    /// How much has gone into the lines "9 steps before", so that a window sees when more of it did.
    lines_went: Cell<u64>,
    /// Something would have folded, and somebody was at it.
    holds_up: Cell<bool>,
    /// How all that stands in blocks of helpers looked last.
    pub(crate) shown_jobs: u64,
    made: HashMap<RowId, Made>,
    /// What other sessions and this one said to each other.
    talks: Talks,
    /// What the person opened: a step, or what was put away, by any item of it.
    unfolded: HashSet<RowId>,
    /// The chapters that they shut, which would stand open by themselves.
    shut: HashSet<RowId>,
    /// What is known of each step, read once.
    pub(crate) kept: crate::kept::Kept,
    /// What failed, and nothing in its turn put right.
    pub(crate) wrong: HashSet<ItemId>,
    /// The lines that name the hour at which a plan opens, until then.
    hours: Vec<(Ms, ItemId)>,
    /// The commands that are over and whose last words stand a moment longer, and until when.
    says_until: HashMap<ItemId, Ms>,
    tick: u32,
    /// Another one for each talk that was ever opened here, also for the same one.
    pub(crate) born: u32,
    splices: Vec<Splice>,
    says_more: bool,
}

/// A thought that is the newest thing in a turn that goes on. `live`: more of it comes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Thinks<'a> {
    pub id: ItemId,
    pub text: &'a str,
    pub live: bool,
    /// When it began.
    pub since: Ms,
    /// The person wants to see all of it.
    pub open: bool,
}

/// So many of the last steps of the part that goes on stay in sight, and all before them is one line over them.
const LAST: usize = 3;

/// An end that comes later than this is one of a computer with another time.
const A_DAY: Ms = 24 * 60 * 60 * 1_000;
/// So many of a kind in a row are one line in a part that somebody opened.
const BUNCH: usize = 3;
/// So long a step stands there at least. What comes faster than that goes into the line at once.
pub const STANDS: Ms = 1_000;

/// What of a chapter stands in sight, each in a line of its own.
#[derive(Default)]
struct InSight {
    /// The last steps, by their places, and since when each of them stands there.
    last: Vec<(u64, Ms)>,
    /// The last that failed of those that wait for a place.
    failed: Option<u64>,
    /// All of it, also what stays because somebody is at it.
    all: BTreeSet<u64>,
}

/// A line of what was done, and all the items that say the same, the newest last.
type Step<'a> = (Slot, Vec<&'a Item>);

/// From here on in order come the heads of what stands at one place. Before them stand the rows of talks with other sessions.
const HEAD: u32 = 1 << 16;
/// From here on in order comes what stands behind the rows of a turn.
const END: u32 = 1 << 31;

/// The places of a turn between which its steps are put away, and before which its words are too.
#[derive(Clone, Copy)]
pub(crate) struct Away {
    pub first: u64,
    pub last: u64,
    words: u64,
}

fn is_work(item: &Item) -> bool {
    matches!(item.body, Body::Call(_) | Body::Thought { .. })
}

/// What was looked up for this answer, when it says under itself where it comes from.
pub(crate) fn read_for(ended: &Ended) -> Option<&Read> {
    ended.read.as_deref().filter(|it| it.stands)
}

pub(crate) fn is_end(item: &Item) -> bool {
    matches!(item.body, Body::Ended(_))
}

/// It put another one on something, and hears what comes of it.
fn starts(item: &Item) -> bool {
    matches!(&item.body, Body::Did(did) if did.what == What::Helper && did.said.is_some() && did.thing.is_some() && did.no.is_none())
}

/// The session whose work Nova answers with.
fn answers_with(item: &Item) -> Option<ThingId> {
    let Body::Did(did) = &item.body else { return None };
    did.thing.filter(|_| did.what == What::Answers && did.no.is_none())
}

/// Nova gave something away with it: to a session that it started or told, or to a helper within its agent's program.
fn gives_away(item: &Item) -> bool {
    match &item.body {
        Body::Did(did) => {
            let gives = matches!(did.what, What::Helper | What::Started | What::Told | What::Asked);
            gives && did.thing.is_some() && did.no.is_none()
        }
        Body::Call(call) => call.tool == Tool::Agent && !call.is_refused(),
        _ => false,
    }
}

/// Who works on what this item gave away. None: a helper of which its program says no more than the call.
pub(crate) fn given_to(item: &Item) -> Option<ThingId> {
    match &item.body {
        Body::Did(did) => did.thing,
        Body::Call(call) => call.helper,
        _ => None,
    }
}

/// Whether these words have a link to it.
fn names(text: &str, thing: ThingId) -> bool {
    let is = |id: &str| nova_model::tools::is(thing.0, id).then(|| (String::new(), ""));
    matches!(words::helpers_by_name(text, is), std::borrow::Cow::Owned(_))
}

/// An agent made, changed or removed a routine.
fn of_routine(item: &Item) -> Option<(ThingId, &nova_model::tools::Set)> {
    let Body::Did(did) = &item.body else { return None };
    let set = did.set.as_ref().filter(|it| did.what == What::Routine && it.key.is_empty())?;
    Some((did.thing?, set))
}

/// Who was sent with this call, as far as the call says it.
pub(crate) fn by_call(i: &Item, call: &Call) -> Helper {
    let runs = call.state == CallState::Running;
    let took = (!runs).then(|| call.took.unwrap_or(0));
    let line = if call.result == NOT_ENDED {
        NOT_ENDED.into()
    } else if runs {
        words::AT_WORK.into()
    } else {
        plain_line(&call.out)
    };
    Helper {
        thing: call.helper,
        asked: Some(i.id.0),
        does: words::short(&call.tool, &call.target),
        whole: if call.tool == Tool::Agent { call.target.clone() } else { String::new() },
        since: i.at,
        took,
        runs: (runs && call.tool == Tool::Run).then(|| (i.id, call.result == words::STOPPING)),
        line,
        role: call.kind.clone(),
        heard: call.said,
        failed: went_wrong(i),
        ..Helper::default()
    }
}

/// A helper that the person stopped or goes on without: nothing went wrong, and it is not done.
pub(crate) fn was_stopped(call: &Call) -> bool {
    call.state == CallState::CutOff
        && [nova_model::STOPPED, nova_model::LEFT_OFF, words::ASIDE].contains(&&*call.result)
}

/// The agent wrote a plan. That is said at the box, and here only among the steps that one opens.
fn is_plan(item: &Item) -> bool {
    matches!(&item.body, Body::Did(did) if did.what == What::Plan && did.no.is_none())
}

fn went_wrong(item: &Item) -> bool {
    match &item.body {
        Body::Call(call) => matches!(call.state, CallState::Failed | CallState::CutOff) && !was_stopped(call),
        Body::Did(did) => did.no.is_some() && !did.found_nothing(),
        _ => false,
    }
}

/// What an agent looked at on a page or in a program, once its picture is here.
pub(crate) fn has_picture(item: &Item) -> bool {
    match &item.body {
        Body::Did(did) => did.no.is_none() && did.picture.as_deref().is_some_and(|p| !p.is_empty()),
        Body::Call(call) => call.picture.is_some() && call.tool.is_outside(),
        _ => false,
    }
}

/// It looks, and the picture of it is not here yet.
pub(crate) fn is_looking(item: &Item) -> bool {
    matches!(&item.body, Body::Did(did) if did.no.is_none() && did.picture.as_deref() == Some(""))
}

/// The picture that this step read, or that a tool gave it. Its line is as that of any step, and the picture belongs to it.
pub(crate) fn read_picture(item: &Item) -> Option<&str> {
    match &item.body {
        Body::Call(call) if !call.tool.is_outside() => call.picture.as_deref(),
        _ => None,
    }
}

/// What a step says when it is over. A thought and what it heard are said each time.
pub(crate) fn says(item: &Item) -> Option<String> {
    match &item.body {
        // Without a word about what, two of them can be about two things.
        Body::Call(Call { tool: Tool::Other(_), target, .. }) if target.is_empty() => None,
        Body::Call(it) => Some(format!("{:?} {:?} {:?} {}", it.tool, it.state, it.helper, it.target)),
        Body::Did(it) if it.picture.is_some() && it.no.is_none() => Some("seen".into()),
        // Each message says something else.
        Body::Did(it) if it.said.is_some() => None,
        Body::Did(it) => Some(format!("{} {} {}", it.verb(), it.no.is_some(), words::named(it))),
        _ => None,
    }
}

/// Words that have not come yet, or never did, and what is said elsewhere.
pub(crate) fn is_blank(item: &Item) -> bool {
    match &item.body {
        Body::Words { text, done } => nova_model::signals::is_silent(text, !done),
        // Of a thought there may be marks alone, "**" or a line, and no word that one can read.
        Body::Thought { text, .. } => !text.contains(char::is_alphanumeric),
        // How its step of a plan went, which stands there.
        Body::Did(did) => did.what == What::Plan && did.name.is_empty() && did.no.is_none(),
        _ => false,
    }
}

/// A person says something, and what is done from here on is for that.
fn is_said_by_a_person(item: &Item) -> bool {
    matches!(&item.body, Body::Said(it) if !matches!(it.by, Who::Agent(_)))
}

/// It goes on, and the line above the box says so.
fn is_live(item: &Item) -> bool {
    match &item.body {
        Body::Call(call) => call.state == CallState::Running,
        Body::Thought { took, .. } => took.is_none(),
        _ => false,
    }
}

fn still_helps(item: &Item) -> bool {
    is_live(item) && tool_of(item) == Some(&Tool::Agent)
}

fn tool_of(item: &Item) -> Option<&Tool> {
    if let Body::Call(call) = &item.body { Some(&call.tool) } else { None }
}

fn runs_behind(item: &Item) -> bool {
    matches!(&item.body, Body::Call(call) if call.behind && call.tool == Tool::Run) && is_live(item)
}

/// What this step showed the person, as the end of its turn will say it.
fn shown_in(item: &Item) -> Option<(RowId, Ended)> {
    let Body::Did(did) = &item.body else { return None };
    let url = did.url.as_ref().filter(|_| did.shown && did.no.is_none())?;
    let sites = nova_model::files::door(url).map(|port| nova_model::Site { port, name: did.name.clone() });
    let ended = Ended { shown: Some(url.clone()), sites: sites.into_iter().collect(), ..Ended::default() };
    Some((RowId { item: item.id, part: Part::Made }, ended))
}

fn words_of(body: &mut Body) -> Option<&mut String> {
    match body {
        Body::Words { text, .. } | Body::Thought { text, .. } => Some(text),
        _ => None,
    }
}

/// So many lines of what it said are not here.
fn is_cut_by(item: &Item) -> usize {
    if let Body::Call(it) = &item.body { it.cut as usize } else { 0 }
}

/// The letters in it that can be many.
fn says_much(item: &Item) -> usize {
    if let Body::Call(it) = &item.body { it.out.len() + it.target.len() } else { length(item) }
}

fn length(item: &Item) -> usize {
    match &item.body {
        Body::Words { text, .. } | Body::Thought { text, .. } => text.len(),
        _ => 0,
    }
}

/// Adds words at `at` when they fit: they go on where the text ends, or are there already.
fn add(item: &mut Item, at: u64, more: &str) -> bool {
    let Some(text) = words_of(&mut item.body) else { return false };
    let Some(there) = usize::try_from(at).ok().and_then(|at| text.get(at..)) else { return false };
    if let Some(rest) = more.strip_prefix(there) {
        text.push_str(rest);
        return true;
    }
    there.starts_with(more)
}

/// What Nova does in less than this has no line in its own talk: there one reads what it says.
const MOMENT: Ms = 10_000;

impl Chat {
    pub fn new(thing: ThingId, nova: bool) -> Self {
        static BORN: AtomicU32 = AtomicU32::new(1);
        Self { thing, nova, stands: u64::MAX, born: BORN.fetch_add(1, Ordering::Relaxed), ..Self::default() }
    }

    pub fn loaded(&self) -> bool {
        self.since.is_some()
    }

    /// What another window needs to show it at once. The engine says there only what came after it. Nothing while a part of it
    /// is not loaded, for that would be a hole nobody knows of.
    pub fn gives(&self) -> Option<(Option<Since>, Vec<Item>)> {
        let some = self.loaded() && !self.items.is_empty() && self.below.is_empty() && !self.has_hole() && !self.gap;
        // Of an answer that is still coming only its end says where it is whole.
        some.then(|| (self.since.filter(|_| !self.coming()), self.items.iter().cloned().collect()))
    }

    /// The link holds it no more.
    pub fn let_go(&mut self) {
        if self.coming() {
            self.since = None;
        }
        self.fetches.clear();
        self.refused.clear();
        (self.open, self.asked, self.paging, self.gap, self.sought) = (false, 0, false, false, 0);
        self.filling = false;
    }

    /// It holds more than so many items.
    pub fn is_long(&self, keeps: usize) -> bool {
        self.items.len() > keeps
    }

    /// Nobody has looked at it for a while, so what is far above its end goes, and only the last `keeps` items stay. The rest
    /// comes when somebody goes up to it, as in any talk, and at once for who read there when they left it.
    ///
    /// It goes up to the end of a turn, for what is said of a turn is counted from all of it. And nothing goes from where on
    /// something waits or goes on, also a helper that `works` or a message that has begun no work yet, or that the list and the
    /// box still speak of: the last wish of the person, the last answer, list and plan, and how full the memory was.
    pub fn lets_go(&mut self, keeps: usize, works: impl Fn(ThingId) -> bool) {
        let sure = self.sure.saturating_sub(self.from()) as usize;
        let most = self.items.len().saturating_sub(keeps).min(sure);
        let waits = |i: &Item| {
            let helper = match &i.body {
                Body::Call(call) => call.helper,
                Body::Did(did) if starts(i) => did.thing,
                _ => None,
            };
            is_unread(i)
                || is_live(i)
                || matches!(&i.body, Body::Ask(ask) if ask.state == AskState::Open)
                || helper.is_some_and(&works)
        };
        let most = self.items.iter().take(most).position(waits).unwrap_or(most);
        let last = |is: fn(&Item) -> bool| self.items.iter().rposition(is);
        let spoken_of = [
            self.wish().and_then(|it| self.place(it.id)),
            // Who left further up comes back to that row, with some of what stands over it.
            self.reads_where().flatten().and_then(|(id, _)| self.place(id)).map(|it| it.saturating_sub(20)),
            last(|i| matches!(&i.body, Body::Said(it) if it.by == Who::Me)),
            last(|i| matches!(i.body, Body::Words { done: true, .. })),
            last(|i| matches!(i.body, Body::Plan(_))),
            last(is_plan),
            last(is_end),
            last(|i| matches!(&i.body, Body::Ended(it) if it.spent.is_some_and(|it| it.memory.is_some()))),
        ];
        let most = spoken_of.into_iter().flatten().min().unwrap_or(0).min(most);
        let Some(goes) = (1..=most).rev().find(|at| is_end(&self.items[at - 1])) else { return };

        self.whole |= !self.older();
        let gone: HashSet<ItemId> = self.items.iter().take(goes).map(|i| i.id).collect();
        let files = |i: &Item| match self.made.get(&RowId { item: i.id, part: Part::Files }) {
            Some(Made::Files(files, _)) => Some((i.n, files.clone())),
            _ => None,
        };
        let wrote: Vec<_> = self.items.iter().take(goes).filter_map(files).collect();
        self.wrote.extend(wrote);
        self.items.lets_go(..goes);
        self.begins = self.from();
        self.below.retain(|_, i| waits(i));
        self.made.retain(|id, _| !gone.contains(&id.item));
        self.kept.lets_go(&gone);
        self.wrong.retain(|id| !gone.contains(id));
        self.sure = 0;
        self.refresh(0, u64::MAX, &[], &[]);
        self.slots.shrink_to_fit();
        self.made.shrink_to_fit();
    }

    /// Nobody has looked at it for long: of steps that are over only what their rows say stays, and all of those that somebody
    /// has open. The engine sends the last page whole when one is back, and what lies further up once it is opened.
    pub(crate) fn lies_still(&mut self) {
        let open: HashSet<u64> = self.opened().chain(self.stands_open()).collect();
        let mut cut = vec![];
        for item in self.items.iter_mut().filter(|it| !open.contains(&it.n)) {
            let was = is_cut_by(item);
            item.cut();
            if is_cut_by(item) != was {
                cut.push(item.n);
            }
        }
        self.is_cut |= !cut.is_empty();
        self.changed(&cut, false);
        // A table that had many rows for a moment keeps their room, on a Mac twice as much as anywhere else.
        self.slots.shrink_to_fit();
        self.made.shrink_to_fit();
        let over = self.items.iter().rev().find(|i| is_end(i)).map_or(0, |end| end.n).min(self.stands);
        self.kept.rests(self.items.iter().take_while(|i| i.n < over));
        // A map on a Mac keeps twice the room after a few of its rows were made anew.
        self.slots.shrink_to_fit();
        self.made.shrink_to_fit();
    }

    /// What it let go of was not all that lies before its first item.
    fn forgets(&mut self) {
        self.wrote.clear();
        self.whole = false;
    }

    /// The first place that is loaded; what is before it can be asked for.
    pub fn from(&self) -> u64 {
        self.items.front().map_or(0, |i| i.n)
    }

    /// One more than the last place.
    fn end(&self) -> u64 {
        self.items.back().map_or(0, |i| i.n + 1)
    }

    /// Of a thread in which nothing was said since its row says so. That of another program is not this one's.
    pub fn memory(&self, agent: Option<&str>) -> Option<Fill> {
        let same = |of: &str| of.is_empty() || agent.is_none_or(|agent| agent == of);
        let of = |i: &Item| {
            if let Body::Ended(e) = &i.body { e.spent.as_ref()?.memory.filter(|_| same(&e.agent)) } else { None }
        };
        let (used, all) = self.newest().find_map(of)?;
        Some(Fill { used, all, ..Fill::default() })
    }

    pub fn older(&self) -> bool {
        self.from() > 1
    }

    /// The page before what is here belongs to the newest turn, is not one too many, and did not fail to come.
    pub(crate) fn misses(&self) -> bool {
        self.older()
            && !self.nova
            && self.items.len() < AHEAD
            && self.sought != self.from()
            && !self.items.iter().rev().skip(1).any(is_end)
    }

    /// It is the first step that is here of a turn of which there is more than one asks for.
    pub(crate) fn is_cut(&self, n: u64) -> bool {
        self.older()
            && self.begins != self.from()
            && !(self.from()..n).rev().filter_map(|n| self.at(n)).any(|i| is_end(i) || self.is_step(i))
            && self.items.len() >= AHEAD
            && !self.items.iter().take(AHEAD - 1).any(is_end)
    }

    /// Far enough for any turn, and never a walk through a very long thread.
    pub fn newest(&self) -> impl Iterator<Item = &Item> {
        self.items.last(2_000)
    }

    /// The newest card with questions, when its agent went on with work behind it and the person has begun nothing else since:
    /// in which answer it is, which card of that, and the words of that. Or the one that they answered last, when that came back
    /// before its agent heard it: nothing leads there. It is read from the talk alone, so every window and every new start sees
    /// the same. A thought is no work: who only waits for the answer thinks first.
    pub(crate) fn loose(&self) -> Option<(ItemId, usize, &str)> {
        let (mut works, mut spoke, mut waits, mut back) = (false, false, false, None);
        for item in self.newest() {
            match &item.body {
                Body::Said(_) if back.is_none() && !spoke && !waits && was_taken_back(item) => {
                    back = self.card_of(item)
                }
                Body::Said(said) if said.left_out || said.sent == Sent::TakenBack => {}
                Body::Said(said) if matches!(said.by, Who::Me | Who::Person(_)) => {
                    if is_unread(item) {
                        waits = true
                    } else {
                        spoke = true
                    }
                }
                // What was said into a turn begins none, and at a limit it waits for hours before it does.
                Body::Ended(it) if spoke || waits && !matches!(it.why, Why::Limit { .. }) => return back,
                Body::Words { text, done: true } => {
                    if let Some(nth) = parts::forms(text).count().checked_sub(1) {
                        // As the last word there it is in sight.
                        return works.then_some((item.id, nth, &**text)).or(back.filter(|it| it.0 != item.id));
                    }
                }
                Body::Call(_) => works = true,
                Body::Did(did) => works |= did.what != What::Showed && self.is_step(item),
                _ => {}
            }
        }
        back
    }

    /// The card that this message of the person answers, as `loose` tells of it.
    fn card_of(&self, item: &Item) -> Option<(ItemId, usize, &str)> {
        let Body::Said(said) = &item.body else { return None };
        let (back, last) = (parts::Back::read(&said.text)?, self.stands_under(item.id));
        self.newest().filter(|it| it.n <= last).find_map(|it| {
            let Body::Words { text, done: true } = &it.body else { return None };
            Some((it.id, parts::forms(text).position(|form| form.hears(&back))?, &**text))
        })
    }

    /// Everything that stands under this one, also what is beyond a hole or on its way to its computer. What was said into the
    /// work stands where its agent read it, and under everything as long as it waits.
    pub fn after(&self, id: ItemId) -> impl Iterator<Item = &Item> {
        let at = self.place(id);
        let from = at.map_or(self.items.len(), |at| at + 1);
        let late = at.map(|at| self.items[at].n).into_iter().flat_map(|n| {
            let under = self.late.iter().filter(move |it| it.1 < n && n <= it.0);
            under.filter_map(|it| self.at(it.1))
        });
        let typed = self.typed.iter().map(|it| &it.item);
        self.items.range(from..).chain(late).chain(self.above.values()).chain(typed).filter(move |it| it.id != id)
    }

    /// The place of the last that stands above this message. What nobody has read stands under everything, whenever it was
    /// said, and so it did when it was taken back.
    pub(crate) fn stands_under(&self, id: ItemId) -> u64 {
        let Some(item) = self.item(id) else { return u64::MAX };
        if is_unread(item) || matches!(&item.body, Body::Said(it) if it.sent == Sent::TakenBack) {
            return u64::MAX;
        }
        self.late.iter().find(|it| it.1 == item.n).map_or(item.n, |it| it.0)
    }

    pub fn at(&self, n: u64) -> Option<&Item> {
        #[cfg(test)]
        tests::LOOKED.set(tests::LOOKED.get() + 1);
        self.items.get(usize::try_from(n.checked_sub(self.from())?).ok()?)
    }

    /// The person said this into the work, and its agent has read it there: between two steps, or the turn was cut for it.
    pub fn steered(&self, id: ItemId) -> bool {
        let Some(item) = self.item(id) else { return false };
        let read = matches!(&item.body, Body::Said(it) if it.sent == Sent::Taken && !matches!(it.by, Who::Agent(_)));
        // One that began its own turn has that right behind it, so nothing is gone through for it.
        let cut = || {
            let after = |n: &u64| self.at(*n);
            let mut behind = (item.n + 1..).map_while(|n| after(&n)).skip_while(|it| it.run.is_none());
            behind.next().filter(|it| it.run != item.run).is_some_and(|first| {
                let end = (first.n..).map_while(|n| self.at(n)).find(|it| is_end(it));
                end.is_some_and(|it| matches!(&it.body, Body::Ended(end) if end.steered == Some(id)))
            })
        };
        read && (item.stands.is_some() || cut())
    }

    fn place(&self, id: ItemId) -> Option<usize> {
        self.items.place(id)
    }

    pub fn item(&self, id: ItemId) -> Option<&Item> {
        self.place(id).map(|at| &self.items[at])
    }

    /// The one of a row. A message can stand at another place than its own, and only then it is looked for by its name.
    fn of(&self, slot: &Slot) -> Option<&Item> {
        self.at(slot.n).filter(|i| i.id == slot.id.item).or_else(|| self.item(slot.id.item))
    }

    /// News or an answer, oldest first. What the host says last is so.
    pub fn take(&mut self, items: Vec<Item>) {
        let (dirty, whole) = self.put(items);
        self.came(&dirty, whole);
    }

    /// These places are new or others now.
    fn came(&mut self, dirty: &[u64], whole: bool) {
        self.changed(dirty, whole);
        // The question above an answer does not say it any more.
        let above: Vec<_> = dirty.iter().flat_map(|n| self.asked_above(*n)).collect();
        above.into_iter().for_each(|id| self.touch(id));
        // Nor does the row of a question to another session say that it waits, when the answer begins a later turn.
        let answered: HashSet<ItemId> = dirty.iter().filter_map(|n| self.at(*n)).flat_map(hops::answers).collect();
        if !answered.is_empty() {
            let asks = |i: &&Item| matches!(&i.body, Body::Did(did) if did.said.as_ref().is_some_and(|it| answered.contains(&it.id)));
            let rows: HashSet<ItemId> = self.items.iter().filter(asks).map(|i| self.told_at(i)).collect();
            rows.into_iter().for_each(|id| self.touch(id));
        }
    }

    /// Which places changed, and whether work became something else there.
    fn put(&mut self, mut items: Vec<Item>) -> (Vec<u64>, bool) {
        // One write can name an old item after a new one.
        items.sort_by_key(|i| i.n);
        let (mut dirty, mut whole) = (vec![], false);
        for item in items {
            let n = item.n;
            if !self.items.is_empty() && n < self.from() {
                self.below.insert(n, item);
                continue;
            }
            if !self.items.is_empty() && n > self.end() {
                if self.reads {
                    // A hole. What one reads stays, and the newest waits until all before it is here.
                    self.above.insert(n, item);
                    continue;
                }
                // A hole. The newest counts; the rest is there when someone scrolls up to it.
                self.below.extend(self.items.take_all().into_iter().map(|i| (i.n, i)));
                self.forgets();
            }
            if let Body::Ended(Ended { why: Why::Limit { until: Some(until) }, .. }) = &item.body
                && !self.hours.contains(&(*until, item.id))
            {
                self.hours.push((*until, item.id));
            }
            if n == self.end() || self.items.is_empty() {
                self.items.push_back(item);
            } else {
                let at = (n - self.from()) as usize;
                if self.items[at] == item {
                    continue;
                }
                whole |= is_work(&self.items[at]) != is_work(&item);
                if is_live(&self.items[at]) && !is_live(&item) {
                    self.says_on(&item);
                }
                self.items.set(at, item);
            }
            dirty.push(n);
            self.joins(&mut dirty);
        }
        // The place for what a command says goes on to the next of them.
        dirty.extend(self.says_until.keys().filter_map(|id| Some(self.item(*id)?.n)));
        dirty.sort_unstable();
        dirty.dedup();
        (dirty, whole)
    }

    /// A command that ran on had its place for what it says, and that stands a second after its end, or it would open and go at once.
    fn says_on(&mut self, item: &Item) {
        let ran = tool_of(item) == Some(&Tool::Run) && self.clock - item.at >= crate::story::CARD;
        if !ran || self.clock - item.at > A_DAY {
            return;
        }
        let until = self.clock + STANDS;
        self.hours.push((until, item.id));
        let last = self.in_sight.get_mut().values_mut().flat_map(|it| &mut it.last);
        last.filter(|it| it.0 == item.n).for_each(|it| it.1 = self.clock);
        self.says_until.insert(item.id, until);
    }

    /// What a command said stands under it still, though it is over. There is one such place, so it goes on to the next of these that has
    /// something to say for so long.
    pub(crate) fn says_still(&self, item: &Item, all: &[&Item]) -> bool {
        let says = |i: &Item| matches!(&i.body, Body::Call(it) if it.tool == Tool::Run && it.state == CallState::Running && !it.out.trim().is_empty());
        let next = || all.iter().any(|i| i.n > item.n && self.clock - i.at >= crate::story::CARD && says(i));
        self.says_until.get(&item.id).is_some_and(|until| *until > self.clock) && !next()
    }

    /// What waits right behind the last item is no longer behind a hole.
    fn joins(&mut self, dirty: &mut Vec<u64>) {
        while let Some(item) = self.above.remove(&self.end()) {
            dirty.push(item.n);
            self.items.push_back(item);
        }
    }

    pub fn has_hole(&self) -> bool {
        !self.above.is_empty()
    }

    /// Before which place the next page of the hole ends, when it has so many items.
    pub fn hole(&self, count: u32) -> Option<u64> {
        Some((*self.above.first_key_value()?.0).min(self.end() + u64::from(count)))
    }

    /// The page before this place, which can be older than the news that overtook it. False when it is one of this hole and
    /// nothing in it is of use.
    pub fn fill(&mut self, before: u64, items: Vec<Item>) -> bool {
        // They went to the end meanwhile, and what is missing now came after that.
        if !self.has_hole() || before <= self.end() {
            return true;
        }
        let (end, had) = (self.end(), self.above.len());
        for item in items.into_iter().filter(|it| it.n >= end) {
            let newer = |mine: &Item| (mine.rev, length(mine)) >= (item.rev, length(&item));
            if !self.above.get(&item.n).is_some_and(newer) {
                self.above.insert(item.n, item);
            }
        }
        let more = self.above.len() > had;
        let mut dirty = vec![];
        self.joins(&mut dirty);
        self.came(&dirty, false);
        more
    }

    pub fn on_top(&self, row: usize) -> Option<RowId> {
        let row = self.slots.get(row);
        self.top.set(row.map(|it| (it.id.item, it.n)));
        row.map(|it| it.id)
    }

    /// Where the person reads when that is further up. Nothing: at the end. `Some(None)`: nobody has said it yet.
    pub fn reads_where(&self) -> Option<Option<(ItemId, u64)>> {
        self.reads.then(|| self.top.get())
    }

    /// Whether the person reads further up. True when the newest came into sight by this, because they are at the end.
    pub fn reads(&mut self, above: bool) -> bool {
        self.reads = above;
        !above && self.skips()
    }

    /// The newest counts now, and what is before the hole is there when someone scrolls up to it.
    pub fn skips(&mut self) -> bool {
        let newest: Vec<_> = std::mem::take(&mut self.above).into_values().collect();
        let reads = std::mem::take(&mut self.reads);
        let (dirty, whole) = self.put(newest);
        self.reads = reads;
        self.came(&dirty, whole);
        !dirty.is_empty()
    }

    /// The page before the first item, newest first. A page can be older than the news that overtook it.
    pub fn take_older(&mut self, items: Vec<Item>) {
        self.paging = false;
        let first = self.from();
        self.light = items.iter().map(says_much).sum::<usize>() < FEW;
        for item in items {
            if item.n + 1 == self.from() {
                let newer = |mine: &Item| (mine.rev, length(mine)) >= (item.rev, length(&item));
                let item = self.below.remove(&item.n).filter(newer).unwrap_or(item);
                self.items.push_front(item);
            }
        }
        while let Some(item) = self.from().checked_sub(1).and_then(|n| self.below.remove(&n)) {
            self.items.push_front(item);
        }
        self.changed(&(self.from()..first).collect::<Vec<_>>(), false);
    }

    /// The places of the steps whose words stand in this row once it is open.
    fn told_in(&self, id: RowId) -> Vec<u64> {
        match self.made(id) {
            Some(Made::Again(places, _)) => places.clone(),
            _ if matches!(id.part, Part::Tests | Part::Lines) => self.proof_of(id),
            _ if matches!(id.part, Part::Item | Part::Live) => self.item(id.item).map(|i| i.n).into_iter().collect(),
            _ => vec![],
        }
    }

    /// The same of all that somebody opened.
    fn opened(&self) -> impl Iterator<Item = u64> {
        self.unfolded.iter().flat_map(|id| self.told_in(*id))
    }

    /// And of what shows its lines without a press: the files that changed most in a chapter, and the newest step of a turn.
    fn stands_open(&self) -> impl Iterator<Item = u64> {
        self.made.values().flat_map(|made| match made {
            Made::Live(it) if !it.last.is_empty() => vec![it.n],
            _ => vec![],
        })
    }

    /// So many lines of what this row tells are not here, and whether some of them could not be had.
    pub(crate) fn lines_to_come(&self, id: RowId) -> (usize, bool) {
        let cut = self.told_in(id).into_iter().filter_map(|n| self.at(n)).filter(|i| is_cut_by(i) > 0);
        cut.fold((0, false), |(lines, no), i| (lines + is_cut_by(i), no || self.refused.contains(&i.id)))
    }

    /// The steps that somebody has open and of which only the end is here: those before this place, and how many. The newest
    /// come first, and a few that lie together in one question. `less`: only what somebody pressed.
    pub(crate) fn wants_whole(&mut self, less: bool) -> Option<(u64, u32)> {
        if !self.fetches.is_empty() || !self.loaded() {
            return None;
        }
        let wants = |n: &u64| self.at(*n).is_some_and(|i| is_cut_by(i) > 0 && !self.refused.contains(&i.id));
        let all = self.opened().chain(self.stands_open().filter(|_| !less));
        let mut all: Vec<_> = all.filter(wants).collect();
        all.sort_unstable();
        let last = *all.last()?;
        all.retain(|n| n + TOGETHER > last);
        self.fetches = all.iter().filter_map(|n| self.at(*n)).map(|i| i.id).collect();
        Some((last + 1, (last + 1 - all[0]) as u32))
    }

    /// Only what was asked for. What lies between is shut, and stays the row that it was. An answer can end before all of it,
    /// so the rest is asked for again, as long as something came.
    pub(crate) fn take_whole(&mut self, items: Vec<Item>) {
        let asked = std::mem::take(&mut self.fetches);
        let mut new = vec![];
        for item in items.into_iter().filter(|it| asked.contains(&it.id)) {
            if let Some(place) = self.place(item.id)
                && is_cut_by(&self.items[place]) > is_cut_by(&item)
                && item.rev >= self.items[place].rev
            {
                new.push(item.n);
                self.items.set(place, item);
            }
        }
        if new.is_empty() {
            new.extend(asked.iter().filter_map(|id| Some(self.item(*id)?.n)));
            self.refused.extend(asked);
        }
        new.sort_unstable();
        self.changed(&new, false);
    }

    /// More words for an item. False when they do not fit, so that the thread has to be asked for again.
    pub fn grow(&mut self, id: ItemId, at: u64, more: &str) -> bool {
        let Some(place) = self.place(id) else {
            let mut apart = self.below.values_mut().chain(self.above.values_mut());
            return apart.find(|i| i.id == id).is_some_and(|i| add(i, at, more));
        };
        let item = self.items.change(place);
        let before = length(item);
        if !add(item, at, more) {
            return false;
        }
        if length(item) > before {
            self.touch(id);
        }
        true
    }

    /// Something else about this item's row is different now.
    pub fn touch(&mut self, id: ItemId) {
        let Some(n) = self.item(id).map(|i| i.n) else { return };
        let line = RowId { item: id, part: Part::Item };
        // More of a thought is only its own line, and that stands with the steps around it.
        if matches!(self.made(line), Some(Made::Thought { live: true, .. }))
            && let Some(at) = self.slots.iter().rposition(|s| s.id == line)
        {
            self.tick += 1;
            self.slots[at].version = self.tick;
            self.splices.push(Splice { at, gone: 1, new: 1 });
            return;
        }
        let from = self.slots.partition_point(|s| s.key() < (n, ITEM));
        let to = self.slots.partition_point(|s| s.n <= n);
        // It is put away, or goes on, or did until now.
        if self.is_late(n) || !self.slots[from..to].iter().any(|s| s.id == (RowId { item: id, part: Part::Item })) {
            return self.refresh(n, n, &[n], &[]);
        }
        for at in from..to {
            if self.slots[at].id == (RowId { item: id, part: Part::Item }) {
                self.tick += 1;
                self.slots[at].version = self.tick;
                self.splices.push(Splice { at, gone: 1, new: 1 });
            }
        }
    }

    /// Whether the person pressed here that this helper is to go on. Its session sends another one then.
    pub fn told_to_start(&self, helper: &str) -> bool {
        self.items.iter().chain(self.typed.iter().map(|it| &it.item)).any(|it| {
            matches!(&it.body, Body::Said(said) if said.sent != Sent::TakenBack
                && said.files.iter().any(|it| it == helper) && nova_model::own_words(&said.text).is_empty())
        })
    }

    /// What was typed here and is not on the host yet.
    pub fn typed(&mut self, typed: Vec<Typed>) {
        let old = std::mem::replace(&mut self.typed, typed);
        self.arrived();
        if self.typed != old {
            let fresh: Vec<_> = self.typed.iter().filter(|t| !old.contains(t)).map(|t| t.item.id).collect();
            self.refresh(u64::MAX, u64::MAX, &[], &fresh);
        }
    }

    pub fn is_above(&self) -> bool {
        self.reads_above
    }

    pub fn unfold(&mut self, id: RowId) {
        // What has not arrived has no place in the talk yet. It keeps its name when it has, and so stays open.
        if self.typed.iter().any(|it| it.item.id == id.item) {
            if !self.unfolded.remove(&id) {
                self.unfolded.insert(id);
            }
            return self.refresh(u64::MAX, u64::MAX, &[], &[id.item]);
        }
        let Some(n) = self.item(id.item).map(|i| i.n) else { return };
        if let Some(Made::Head { open, .. }) = self.made(id) {
            // It opens and folds by itself, too, and what a hand did there counts more.
            let (to, from) =
                if *open { (&mut self.shut, &mut self.unfolded) } else { (&mut self.unfolded, &mut self.shut) };
            from.remove(&id);
            to.insert(id);
            return self.refresh(n, n, &[], &[]);
        }
        if id.part == Part::Bunch && matches!(self.made(id), Some(Made::Quiet { open: true, .. })) {
            // It is open for one of its steps, too, and shut it has none of them.
            let its = self.bunched.borrow().get(&id).cloned().unwrap_or_default();
            self.unfolded.remove(&id);
            self.unfolded.retain(|it| it.part != Part::Live || !its.contains(&it.item));
            return self.refresh(n, n, &[], &[]);
        }
        // A line with one step alone says what that one says, and opens it where it stands.
        let one = self.lines_of_one.borrow().get(&id).copied().filter(|_| !self.is_open(id));
        if let Some(one) = one {
            self.unfold(one);
            return self.gave_place = Some((id, one));
        }
        self.gave_place = None;
        let (first, last) = match id.part {
            Part::Fold => self.away(n).map_or((n, n), |it| (it.first, it.last)),
            Part::Rest
                if matches!(self.made(id), Some(Made::Rest { open: true, .. } | Made::Quiet { open: true, .. })) =>
            {
                self.stretch(n)
            }
            Part::Rest
            | Part::Live
            | Part::Chapter
            | Part::Kind
            | Part::Past
            | Part::Bunch
            | Part::Item
            | Part::Read
            | Part::Unread
            | Part::Made
            | Part::Saw
            | Part::Files
            | Part::Tests
            | Part::Numbers
            | Part::Lines
            | Part::Job => (n, n),
        };
        let ids = (first..=last).filter_map(|n| Some(RowId { item: self.at(n)?.id, part: id.part }));
        let open: Vec<_> = ids.filter(|id| self.unfolded.contains(id)).collect();
        // One of the three is open at a time.
        const THREE: [Part; 3] = [Part::Tests, Part::Numbers, Part::Lines];
        if THREE.contains(&id.part) {
            THREE.iter().for_each(|part| _ = self.unfolded.remove(&RowId { part: *part, ..id }));
        }
        if id.part == Part::Past
            && let Some(at) = self.slots.iter().position(|it| it.id == id)
        {
            let over = self.slots[..at].iter().rev().take_while(|it| it.inside >= 2).map(|it| it.id.item);
            let over: Vec<_> = over.collect();
            over.iter().for_each(|it| _ = self.beside.remove(it));
            if open.is_empty() {
                self.beside.extend(over);
            }
        }
        if open.is_empty() {
            self.unfolded.insert(id);
            for id in self.told_in(id).into_iter().filter_map(|n| Some(self.at(n)?.id)).collect::<Vec<_>>() {
                self.refused.remove(&id);
            }
        }
        open.iter().for_each(|id| _ = self.unfolded.remove(id));
        let step = matches!(id.part, Part::Live | Part::Item) && !self.talks.has(n);
        if step && !open.is_empty() {
            self.shut_at.insert(n);
        } else {
            // Who presses what holds several steps means all of them.
            let its = |at: &u64| match id.part {
                Part::Past => self.chapter_of(*at) == self.chapter_of(n),
                _ => (first..=last).contains(at),
            };
            self.shut_at = self.shut_at.iter().copied().filter(|at| !its(at)).collect();
        }
        // So does a kind, and what is open in it does not stay behind.
        if let (Part::Kind, false, Some(one)) = (id.part, open.is_empty(), self.item(id.item).cloned()) {
            let (first, last) = self.stretch(n);
            let of: Vec<_> = (first..=last)
                .filter_map(|n| self.at(n))
                .filter(|i| tool_of(i) == tool_of(&one))
                .map(|i| i.id)
                .collect();
            of.into_iter().for_each(|item| _ = self.unfolded.remove(&RowId { item, part: Part::Item }));
        }
        if matches!(id.part, Part::Fold | Part::Rest) && !open.is_empty() {
            // Its head closes all that was opened in it.
            let carried = if id.part == Part::Fold { vec![] } else { self.carried(first) };
            for item in (first..=last).chain(carried).filter_map(|n| self.at(n)).map(|i| i.id).collect::<Vec<_>>() {
                for part in [Part::Chapter, Part::Kind, Part::Rest, Part::Item, Part::Past, Part::Bunch, Part::Live] {
                    self.unfolded.remove(&RowId { item, part });
                }
            }
        }
        if matches!(id.part, Part::Fold | Part::Rest | Part::Chapter | Part::Kind | Part::Past | Part::Bunch)
            || THREE.contains(&id.part)
        {
            self.refresh(n, n, &[], &[])
        } else if id.part == Part::Item && self.at(n).is_some_and(crate::story::is_thought) {
            // Closed again it goes to its work.
            self.refresh(n, n, &[n], &[])
        } else if id.part == Part::Read
            && let Some((from, ..)) = self.turn_of(n)
        {
            // The line that is pressed stands under the last words.
            let words = |n: &u64| self.at(*n).is_some_and(|it| matches!(it.body, Body::Words { .. }));
            let all: Vec<_> = (from..n).rev().find(words).into_iter().chain([n]).collect();
            self.refresh(all[0], n, &all, &[])
        } else {
            self.touch(id.item)
        }
    }

    /// The thread from the beginning: what was here before is void. Rows that are the same stay as they are.
    pub fn begin(&mut self, items: Vec<Item>) {
        let old: HashMap<u64, Item> = self.items.take_all().into_iter().map(|i| (i.n, i)).collect();
        self.below.clear();
        self.above.clear();
        self.forgets();
        self.sure = 0;
        // Where one read is void too.
        let reads = std::mem::take(&mut self.reads);
        self.put(items);
        self.reads = reads;
        // What put a failure right can be gone with the rest, and leaves no place that changed.
        self.kept = Default::default();
        self.items.iter().for_each(|i| _ = self.kept.read(i, &self.wrong));
        self.is_cut = self.items.iter().any(|i| is_cut_by(i) > 0);
        let turns = self.items.as_slice().split(is_end);
        let wrong = turns.flat_map(|turn| self.kept.still_wrong(turn.iter())).collect();
        let was = std::mem::replace(&mut self.wrong, wrong);
        let other = |i: &Item| old.get(&i.n) != Some(i) || was.contains(&i.id) != self.wrong.contains(&i.id);
        let dirty: Vec<u64> = self.items.iter().filter(|i| other(i)).map(|i| i.n).collect();
        self.arrived();
        self.refresh(0, u64::MAX, &dirty, &[]);
    }

    /// What it wrote, turn by turn. Nothing while a part of it was never here: that would be a wrong number.
    pub fn wrote(&self) -> Option<impl Iterator<Item = &File> + Clone> {
        if !self.loaded() || self.older() && !self.whole {
            return None;
        }
        let here = self.made.values().flat_map(|made| if let Made::Files(files, _) = made { &files[..] } else { &[] });
        Some(self.wrote_above().flatten().chain(here))
    }

    /// The same of the turns that are not loaded any more, the last one first.
    fn wrote_above(&self) -> impl Iterator<Item = &Vec<File>> + Clone {
        self.wrote.range(..self.from()).rev().map(|it| it.1)
    }

    /// The same by their paths, those of the last answer first.
    pub fn wrote_last(&self) -> Vec<&str> {
        let mut all: Vec<_> = self
            .made
            .iter()
            .filter_map(|(id, made)| if let Made::Files(files, _) = made { Some((id, files)) } else { None })
            .collect();
        all.sort_unstable_by_key(|(id, _)| std::cmp::Reverse(self.row_of(id.item)));
        all.into_iter().map(|it| it.1).chain(self.wrote_above()).flatten().map(|it| &*it.path).collect()
    }

    /// It was asked for and not all of the answer is here.
    pub fn coming(&self) -> bool {
        self.open && self.asked != 0
    }

    pub fn rows(&self) -> &[Slot] {
        &self.slots
    }

    pub fn slot_item(&self, at: usize) -> Option<(&Slot, &Item, Option<&Typed>)> {
        let slot = self.slots.get(at)?;
        let typed = || self.typed.iter().find(|t| t.item.id == slot.id.item);
        if let Some(typed) = (slot.n == u64::MAX).then(typed).flatten() {
            return Some((slot, &typed.item, Some(typed)));
        }
        // Steps of Nova stand at the end of their turn, and what came late behind it.
        Some((slot, self.of(slot)?, None))
    }

    /// Whether this row is a step or a question that was answered among them, and then whether no other stands before it and none behind it.
    pub fn step(&self, at: usize) -> Option<[bool; 2]> {
        let is = |at: usize| {
            let (slot, item, _) = self.slot_item(at)?;
            (slot.inside > 0
                || slot.id.part == Part::Rest
                || slot.id.part == Part::Item && (self.is_step(item) || self.is_answered(item.n)))
            .then_some(())
        };
        is(at)?;
        Some([at.checked_sub(1).and_then(is).is_none(), is(at + 1).is_none()])
    }

    /// The last thing here is what the person said, and it is on its way or, when it `works`, being looked at.
    pub fn said_last(&self, works: bool) -> bool {
        let mine = |item: &Item| matches!(&item.body, Body::Said(said) if said.by == Who::Me);
        match self.typed.last() {
            Some(typed) => typed.state == State::Going,
            None => {
                (works || self.taken.is_some())
                    && (self.items.back().is_some_and(mine)
                        || self.late.iter().any(|it| Some(it.0) == self.items.back().map(|i| i.n)))
            }
        }
    }

    /// When the last thing the person said was sent, while its engine has not answered.
    pub fn sent(&self) -> Option<Ms> {
        let taken = || self.taken.filter(|_| self.said_last(false)).map(|it| it.0);
        self.typed.last().filter(|it| it.state == State::Going).map(|it| it.item.at).or_else(taken)
    }

    pub fn made(&self, id: RowId) -> Option<&Made> {
        self.made.get(&id)
    }

    /// The row of this item, or the one that says it or that it is folded into.
    pub fn row_of(&self, id: ItemId) -> Option<usize> {
        let n = self.item(id)?.n;
        if self.is_late(n) {
            return self.slots.iter().rposition(|s| s.id.item == id);
        }
        if self.talks.has(n) {
            let own = |id: ItemId, part| self.slots.iter().rposition(|s| s.id == RowId { item: id, part });
            let helps = || own(self.job(n).first()?.id, Part::Job);
            return own(id, Part::Item).or_else(|| own(self.told_at(self.at(n)?), Part::Item)).or_else(helps);
        }
        let first = |it: &Made| if let Made::Again(all, _) = it { all.contains(&n).then(|| all[0]) } else { None };
        let n = self.made.values().find_map(first).unwrap_or(n);
        let away = self.nova && self.away(n).is_some_and(|it| self.is_away(n, &it));
        let n = self.turn_of(n).filter(|_| away).map_or(n, |it| it.1);
        let at = self.slots.partition_point(|s| s.n <= n).checked_sub(1)?;
        // One that is in the line of what was done has none of its own, or stands further down in it.
        let (first, own) = (self.stretch(n).0, |at: &usize| self.slots[*at].id.item == id);
        let near = || (0..=at).rev().take_while(|at| self.slots[*at].n >= first);
        Some(if own(&at) {
            at
        } else {
            near().find(own).or_else(|| near().find(|at| self.slots[*at].id.part == Part::Rest)).unwrap_or(at)
        })
    }

    /// The turns that something came out of, in order.
    fn makers(&self) -> impl DoubleEndedIterator<Item = (&Item, &Ended)> {
        self.items.iter().filter_map(|it| {
            if let Body::Ended(ended) = &it.body { ended.came().next().map(|_| (it, ended)) } else { None }
        })
    }

    /// How many turns before and after this one made the same thing.
    pub fn made_around(&self, item: ItemId, url: &str) -> (usize, usize) {
        let Some(n) = self.item(item).map(|it| it.n) else { return (0, 0) };
        let same = self.makers().filter(|(it, ended)| it.n != n && ended.came().any(|it| one_thing(it, url)));
        same.fold((0, 0), |(before, after), (it, _)| if it.n < n { (before + 1, after) } else { (before, after + 1) })
    }

    /// The turns that made last, until these ones ended, what these ones made again.
    fn made_before(&self, dirty: &[u64]) -> Vec<u64> {
        let mut all = vec![];
        for url in dirty
            .iter()
            .filter_map(|n| self.at(*n))
            .filter_map(|it| if let Body::Ended(it) = &it.body { Some(it.came()) } else { None })
            .flatten()
        {
            let mut its =
                self.makers().rev().filter(|(_, ended)| ended.came().any(|it| one_thing(it, url))).map(|(it, _)| it.n);
            let last = its.next().filter(|n| dirty.binary_search(n).is_ok());
            all.extend(last.and_then(|_| its.next()).filter(|n| dirty.binary_search(n).is_err()));
        }
        all.sort_unstable();
        all.dedup();
        all
    }

    /// It was asked for, or a hole in it is being filled.
    pub fn lacks(&self) -> bool {
        self.coming() || self.open && self.has_hole()
    }

    /// Up to where it is known, for the engine that is asked for the rest.
    pub fn asks_from(&self, last: u32) -> Option<Since> {
        let n = self.above.last_key_value().map(|it| *it.0).or(self.items.back().map(|it| it.n));
        self.since.map(|it| Since { tail: n.map(|n| Tail { n, last }), ..it })
    }

    /// All that is known of it, in order, also from far above what is loaded.
    /// How many rows were made of its items, and how large they are with all that is known of each step.
    pub(crate) fn rows_weigh(&self) -> (usize, usize) {
        let made: usize = self.made.values().map(weighs::shown).sum();
        let room = weighs::room::<Slot>(self.slots.capacity()) + weighs::room::<(RowId, Made)>(self.made.capacity());
        let wrote: usize = self.wrote.values().map(weighs::shown).sum();
        (self.slots.len(), made + room + wrote + self.kept.weighs())
    }

    pub fn items(&self) -> impl Iterator<Item = &nova_model::Item> {
        self.below.values().chain(self.items.iter()).chain(self.above.values())
    }

    /// No row is another one since they were asked for.
    pub fn rows_stand(&self) -> bool {
        self.splices.is_empty()
    }

    /// A step that runs said more since this was asked last, and nothing else of its row is another.
    pub fn says_more(&mut self) -> bool {
        std::mem::take(&mut self.says_more)
    }

    pub fn splices(&mut self) -> Vec<Splice> {
        #[cfg(debug_assertions)]
        assert_eq!(self.twice(), None, "a row stands in the talk twice");
        std::mem::take(&mut self.splices)
    }

    /// A list knows its rows by these, and two of one name end it.
    #[cfg(debug_assertions)]
    fn twice(&self) -> Option<RowId> {
        let mut seen = HashSet::new();
        self.slots.iter().map(|it| it.id).find(|id| !seen.insert(*id))
    }

    pub fn drop_rows(&mut self) {
        let gone = self.slots.len();
        self.slots.clear();
        self.made.retain(|id, _| id.part != Part::Item);
        self.splices.push(Splice { at: 0, gone, new: 0 });
    }

    /// Makes the rows of what changed again. `dirty` is in order.
    fn changed(&mut self, dirty: &[u64], whole: bool) {
        let (Some(first), Some(last)) = (dirty.first(), dirty.last()) else { return };
        // After a hole there are slots of items that went below.
        let whole = whole || self.slots.first().is_some_and(|s| s.n < self.from());
        let arrived = self.arrived();
        self.refresh(if whole { 0 } else { *first }, if whole || arrived { u64::MAX } else { *last }, dirty, &[]);
    }

    /// What its computer wrote with the message is in the list now, or nothing was.
    pub(crate) fn list_heard(&mut self, since: Option<Since>) {
        self.taken.take_if(|it| since.is_some_and(|since| since.rev >= it.1));
    }

    /// Takes messages out of those that wait here when they are in the thread.
    fn arrived(&mut self) -> bool {
        let typed = std::mem::take(&mut self.typed);
        let (here, still): (Vec<_>, Vec<_>) = typed.into_iter().partition(|t| self.place(t.item.id).is_some());
        self.typed = still;
        let Some(last) = here.last() else { return false };
        self.taken = self.item(last.item.id).map(|it| (last.item.at, it.rev));
        true
    }

    /// The line that was pressed last, when it had one step alone, and that step.
    pub fn gave_place(&self) -> Option<(RowId, RowId)> {
        self.gave_place
    }

    /// A step stands closed until it is pressed.
    pub fn is_open(&self, id: RowId) -> bool {
        self.unfolded.contains(&id)
    }

    /// Whether this step stands under an open line of its kind, "Read 4 files" has the pictures of all four, or under the
    /// head of the work that goes on, where they stand as well.
    pub(crate) fn is_under(&self, at: usize) -> bool {
        let inside = self.slots[at].inside;
        self.slots[..at].iter().rev().find(|it| it.inside < inside).is_some_and(|it| it.id.part == Part::Kind)
    }

    /// All pictures of the turn in which it saw this one, oldest first: read, given by a tool, or a look at a page.
    pub(crate) fn seen_with(&self, kept: &str) -> Vec<crate::Shot<'_>> {
        // A page knows it by its address, and Windows writes a path in another way than that.
        let kept = files::written(kept);
        let is = |i: &&Item| crate::row::seen(i).is_some_and(|it| files::written(it.kept) == kept);
        let Some(n) = self.items.iter().rev().find(is).map(|it| it.n) else { return vec![] };
        let (first, last) =
            self.turn_of(n).map_or_else(|| (self.before(n).last().map_or(n, |it| it.n), u64::MAX), |it| (it.0, it.1));
        (first..=last).map_while(|n| self.at(n)).filter_map(crate::row::seen).collect()
    }

    /// The talk itself says what it does, right where its words come.
    pub fn is_at_now(&self) -> bool {
        self.slots.iter().rev().take(8).any(|it| it.id.part == Part::Live)
    }

    /// From where on the steps stand when the newest turn that is over is put away. Not as long as something in it is open by hand.
    pub fn ends_from(&self) -> Option<u64> {
        if self.nova || !self.loaded() || self.coming() || self.stands == u64::MAX {
            return None;
        }
        let over = self.items.iter().rev().take_while(|i| i.n >= self.stands).filter(|i| is_end(i));
        let mut over = over.filter_map(|end| self.turn_of(end.n));
        let newest = over.find(|(first, end)| self.steps(*first, *end).is_some());
        // What was open in a turn before can be shut by now.
        let shut = || self.read_turns.iter().any(|end| !self.reads_turn(*end)).then_some(self.stands);
        newest.filter(|(_, end)| !self.reads_turn(*end)).map(|(_, end)| end + 1).or_else(shut)
    }

    /// Whether something that the turn which ends here did is open by hand.
    fn reads_turn(&self, end: u64) -> bool {
        self.turn_of(end).is_some_and(|(first, end)| self.is_read(first, end, true))
    }

    /// Whether this row is in the turn whose end stands before `from`.
    pub fn is_of_turn(&self, from: u64, item: ItemId) -> bool {
        let turn = from.checked_sub(1).and_then(|end| self.turn_of(end));
        turn.zip(self.item(item)).is_some_and(|((first, end), i)| (first..=end).contains(&i.n))
    }

    /// Whether something that was done there is open by hand. `lines`: also what holds several of them.
    fn is_read(&self, first: u64, end: u64, lines: bool) -> bool {
        self.unfolded.iter().any(|id| {
            let its = lines && matches!(id.part, Part::Chapter | Part::Past | Part::Bunch);
            let step = |i: &Item| self.is_step(i) || has_picture(i) || starts(i);
            let work = matches!(id.part, Part::Kind | Part::Live | Part::Item | Part::Rest | Part::Job);
            (its || work) && self.item(id.item).is_some_and(|i| (first..end).contains(&i.n) && (its || step(i)))
        })
    }

    /// It is another when something that is done went into the line over it: a chapter, or lines of the open one.
    pub fn went_in(&self) -> [u64; 2] {
        [self.chapter, self.lines_went.get()]
    }

    /// Where somebody is now. What waited for them to go folds when they do. Whether they went up from what runs, or came back to it.
    pub fn hand(&mut self, hand: Hand) -> bool {
        let above = hand == Hand::Above;
        let went = std::mem::replace(&mut self.reads_above, above) != above && self.began().is_some();
        let at = match hand {
            Hand::Away => None,
            Hand::At(id) => self.item(id.item).map(|i| i.n),
            Hand::Above | Hand::Holds => Some(0),
        };
        if std::mem::replace(&mut self.hand, at) != at && self.holds_up.take() && self.end() > self.from() {
            self.refresh(self.chapter, self.end() - 1, &[], &[]);
        }
        // Who reads further up has all of it stand, and the pointer can still be at the one that was shut.
        if !matches!(hand, Hand::Above | Hand::Holds) && !self.shut_at.is_empty() {
            let gone: Vec<_> = self.shut_at.iter().copied().filter(|n| at != Some(*n)).collect();
            self.shut_at.retain(|n| at == Some(*n));
            let lines = gone.into_iter().map(|n| {
                self.refresh(n, n, &[], &[]);
                self.lines_went.get()
            });
            // Each says what went in around it. The last one alone can say what stood there before.
            if let Some(all) = lines.reduce(u64::wrapping_add) {
                self.lines_went.set(all);
            }
        }
        went
    }

    /// From this place on it stands, where it stood from `was` on until now: all of the way, or as far as nobody is there.
    fn folds_to(&self, was: u64, to: u64) -> u64 {
        let Some(hand) = self.hand else { return to };
        let goes = was.max(to.min(hand));
        self.holds_up.set(self.holds_up.get() || goes < to);
        goes
    }

    /// The first place of the chapter that `n` is in.
    fn chapter_of(&self, n: u64) -> u64 {
        let (mut first, mut all) = (n, (self.from()..n).rev().map_while(|n| self.at(n)));
        while let Some(item) = all.next().filter(|i| !self.parts_heads(i)) {
            first = item.n;
        }
        first
    }

    /// The first place of the chapter in which something was done last.
    fn newest_chapter(&self) -> Option<u64> {
        let does = |i: &&Item| !is_blank(i) && (self.is_step(i) || has_picture(i) || starts(i));
        let last = self.items.iter().rev().find(does).filter(|_| !self.nova)?;
        Some(self.chapter_of(last.n))
    }

    /// The first and last place of the turn that `n` is in, when that is over.
    pub(crate) fn turn_of(&self, n: u64) -> Option<(u64, u64)> {
        let end = (n..self.end()).find(|n| self.at(*n).is_some_and(is_end))?;
        let first = self.before(n).last().map_or(n, |i| i.n);
        Some((first, end))
    }

    /// Something the agent did, and not what was said, by itself or by the person.
    fn is_step(&self, item: &Item) -> bool {
        match &item.body {
            _ if self.is_letter(item) => false,
            Body::Did(_) if is_blank(item) => false,
            // Whom Nova put on something, what it does by itself and what it sees is told to the person, with a press that goes there.
            // The person sees it where it was said, and can take it back.
            Body::Did(did) if did.set.is_some() || did.sorted.is_some() || did.what == What::Removed => false,
            Body::Did(did) if did.drew.as_ref().is_some_and(|it| it.went.is_some()) => false,
            _ if self.nova && gives_away(item) => false,
            // Several that help are one block, which stays when the steps are put away.
            Body::Did(_) if starts(item) && self.job(item.n).len() > 1 => false,
            Body::Did(did) => {
                let told = matches!(did.what, What::Started | What::Helper | What::Routine | What::Answers)
                    || did.shown
                    || has_picture(item);
                !self.nova || did.no.is_some() || !told
            }
            // What it heard from others while it was at it. When a turn begins with that, it is why there is one. In Nova's
            // talk the wish that it answers stands there.
            Body::Said(said) => {
                said.by == Who::Agent(self.thing) && (self.nova || self.before(item.n).next().is_some())
            }
            // Between two turns it stands alone, also where there is more than one, or one that failed.
            Body::Compacted(_) => self
                .before(item.n)
                .any(|i| !matches!(i.body, Body::Note(_) | Body::Compacted(_) | Body::Shared(_) | Body::Speaks(_))),
            _ => is_work(item),
        }
    }

    /// What is put away of the turn that `n` is in, when that is over: all up to its last step,
    /// but its last words and, in Nova's talk, none of its words.
    pub(crate) fn away(&self, n: u64) -> Option<Away> {
        let (first, end) = self.turn_of(n).filter(|it| it.1 < self.stands && !self.read_turns.contains(&it.1))?;
        self.steps(first, end)
    }

    /// The turn that `n` is in is over, and somebody opened its line: then it stands as it stood while it went on.
    fn is_opened(&self, n: u64) -> bool {
        let mut folds = self.lines_opened().peekable();
        folds.peek().is_some() && self.away(n).is_some_and(|it| folds.any(|n| (it.first..=it.last).contains(&n)))
    }

    /// The places in the turns whose line somebody opened.
    fn lines_opened(&self) -> impl Iterator<Item = u64> {
        let folds = self.unfolded.iter().filter(|id| !self.nova && id.part == Part::Fold);
        folds.filter_map(|id| Some(self.item(id.item)?.n))
    }

    /// The same for one part after the other, with the end of that turn. It is worked out once for all of a turn, as in `aways`.
    fn turns_opened(&self) -> impl Fn(u64) -> Option<u64> {
        let (any, last) = (self.lines_opened().next().is_some(), Cell::new(None));
        move |n| match last.get() {
            _ if !any => None,
            Some((first, end, opened)) if (first..=end).contains(&n) => opened,
            _ => {
                let (first, end) = self.turn_of(n).unwrap_or((n, u64::MAX));
                let opened = Some(end).filter(|_| self.is_opened(n));
                last.set(Some((first, end, opened)));
                opened
            }
        }
    }

    /// The turn of this place is over.
    pub(crate) fn is_over(&self, n: u64) -> bool {
        self.ended.is_some_and(|end| n <= end)
    }

    /// What is out of sight of one row after the other. It is worked out once for all of a turn, which can have thousands.
    fn aways(&self) -> impl Fn(u64) -> Option<Away> {
        let last = Cell::new(None);
        move |n| match last.get() {
            Some((first, end, away)) if (first..=end).contains(&n) => away,
            _ => {
                let (first, end) = self.turn_of(n).unwrap_or((n, u64::MAX));
                let away = self.away(n).filter(|_| !self.is_opened(n));
                last.set(Some((first, end, away)));
                away
            }
        }
    }

    /// From where on the steps stand when this row is the first in sight, if that is further on than now. A turn of which one
    /// step can be seen keeps them all.
    pub fn stands_from(&self, row: usize) -> Option<u64> {
        if self.nova || !self.loaded() || self.coming() {
            return None;
        }
        if self.stands == u64::MAX {
            return Some(self.end());
        }
        let n = self.slots.get(row).map(|it| it.n.min(self.end())).filter(|n| *n >= self.stands)?;
        let over = self.turn_of(n).filter(|(first, end)| self.steps(*first, *end).is_none_or(|it| it.last < n));
        // What it did for the last message of the person stays as it stood, also where nobody sees it.
        let next = self.wish().map_or(0, |i| i.n);
        Some(over.map_or(n, |it| it.1 + 1).min(next)).filter(|from| *from > self.stands)
    }

    pub fn steps_from(&self) -> u64 {
        self.stands
    }

    /// Nobody sees this talk any more. Who comes back finds all that is over in its line.
    pub fn left(&mut self) {
        self.stands_or_stays(u64::MAX, false);
    }

    /// Steps that stand only from here on. Those before it are put away, and stay so: `from` was asked for a moment ago, and
    /// a turn that nobody looked at may have ended since.
    pub fn stand(&mut self, from: u64) {
        self.stands_or_stays(from, true);
    }

    fn stands_or_stays(&mut self, from: u64, seen: bool) {
        let away = if self.stands == u64::MAX {
            self.items.iter().rev().find(|i| is_end(i)).map_or(0, |end| end.n + 1)
        } else {
            self.stands
        };
        let from = from.max(away);
        let was = std::mem::replace(&mut self.stands, from);
        // "What one opened by hand stays open" (99, #743), also over the turns that come.
        let ends = self.items.iter().map(|i| (i.n, is_end(i))).filter(|it| it.1 && (was..from).contains(&it.0));
        let reads = |end: &u64| seen && self.reads_turn(*end);
        let ends: Vec<_> = ends.map(|it| it.0).filter(reads).collect();
        let shut: Vec<_> = self.read_turns.iter().copied().filter(|end| !reads(end)).collect();
        self.read_turns.extend(ends);
        for end in shut {
            self.read_turns.remove(&end);
            if let Some((first, end)) = self.turn_of(end) {
                self.refresh(first, end, &[], &[]);
            }
        }
        if was < from && was < self.end() {
            self.refresh(was, from.min(self.end()) - 1, &[], &[]);
        }
    }

    /// Whether what the turn did that ends here has a line of its own, or gets one: "Worked for 27 s". Not as long as something in it is
    /// open by hand.
    pub(crate) fn folds_away(&self, end: u64) -> bool {
        let open = if end < self.stands { self.read_turns.contains(&end) } else { self.reads_turn(end) };
        !self.nova && !open && self.turn_of(end).is_some_and(|(first, end)| self.steps(first, end).is_some())
    }

    fn steps(&self, first: u64, end: u64) -> Option<Away> {
        let step = |n: &u64| self.at(*n).is_some_and(|i| self.is_step(i)) && !self.is_put_right(*n);
        let words = |n: &u64| !self.nova && matches!(self.at(*n).map(|i| &i.body), Some(Body::Words { .. }));
        let words = (first..end).rev().find(words).and_then(|words| (first..words).rev().find(step)).unwrap_or(first);
        // A question that was answered goes with the steps, also behind the last of them. Alone it is no work.
        let last = (first..end).find(step).and((first..end).rev().find(|n| step(n) || self.is_answered(*n)))?;
        let all = Away { first, last, words };
        let first = (first..=all.last).find(|n| self.is_away(*n, &all) && !self.is_put_right(*n))?;
        Some(Away { first, ..all })
    }

    pub(crate) fn is_away(&self, n: u64, away: &Away) -> bool {
        let Some(item) = self.at(n).filter(|_| (away.first..=away.last).contains(&n)) else { return false };
        match &item.body {
            Body::Words { text, .. } => n < away.words && !words::is_part(text),
            Body::Ask(_) => self.is_answered(n),
            Body::Plan(_) => true,
            // Who still helps stands by themselves until they are done, and then goes in with the rest.
            _ if still_helps(item) => false,
            _ => self.is_step(item),
        }
    }

    fn is_answered(&self, n: u64) -> bool {
        !self.nova && matches!(self.at(n).map(|i| &i.body), Some(Body::Ask(ask)) if ask.state != AskState::Open)
    }

    /// A message further down answers the question at `n`, and not the same one asked again.
    pub(crate) fn is_said_below(&self, n: u64, question: &str) -> bool {
        let says = |i: &Item| match &i.body {
            Body::Ask(ask) if ask.text == question => Some(false),
            Body::Said(said) => words::answered(&said.text).contains(&question).then_some(true),
            _ => None,
        };
        (n + 1..self.end()).filter_map(|n| self.at(n)).find_map(says).unwrap_or(false)
    }

    /// The questions that the message at `n` answers.
    fn asked_above(&self, n: u64) -> Vec<ItemId> {
        let Some(Body::Said(said)) = self.at(n).map(|it| &it.body) else { return vec![] };
        let above = |question: &str| {
            let asks = |i: &&Item| matches!(&i.body, Body::Ask(ask) if ask.text == question);
            (self.from()..n).rev().filter_map(|n| self.at(n)).find(asks).map(|i| i.id)
        };
        words::answered(&said.text).into_iter().filter_map(above).collect()
    }

    /// A step of Nova that went wrong, and a later one did not: it got there another way.
    fn is_put_right(&self, n: u64) -> bool {
        let later = || (n + 1..self.end()).map_while(|n| self.at(n)).take_while(|i| !is_end(i));
        self.nova && self.at(n).is_some_and(went_wrong) && later().any(|i| self.is_step(i) && !went_wrong(i))
    }

    /// This session and another one said something to each other. It stands in a row of its own, and the work goes on around it
    /// as one. In Nova's own talk people read such things as they come.
    pub(crate) fn is_letter(&self, item: &Item) -> bool {
        !self.nova && !starts(item) && !hops::others(item).is_empty()
    }

    /// Whose row says this message: its own, or that of the first one in its turn.
    pub(crate) fn told_at(&self, item: &Item) -> ItemId {
        let at = self.talks.told.get(&item.n).copied().flatten();
        at.and_then(|n| self.at(n)).map_or(item.id, |it| it.id)
    }

    /// What is to be opened, so that all words of this message are seen.
    pub(crate) fn opens(&self, id: ItemId) -> Option<RowId> {
        let item = self.item(id).filter(|it| self.talks.has(it.n))?;
        Some(RowId { item: self.told_at(item), part: Part::Item }).filter(|it| !self.is_open(*it))
    }

    /// The item with the message that has this name, here or in the talk of the one who said it.
    pub(crate) fn said_as(&self, id: ItemId) -> Option<ItemId> {
        let is = |i: &&Item| {
            i.id == id || matches!(&i.body, Body::Did(did) if did.said.as_ref().is_some_and(|it| it.id == id))
        };
        self.items.iter().rev().find(is).map(|i| i.id)
    }

    /// The rows of the talks with other sessions that begin here. One that has none is seen whole once it was gone to.
    pub(crate) fn talks_at(&self, item: &Item, open: bool) -> Option<Is<'_>> {
        let one = |other: ThingId, letters: &[(u64, ItemId)]| {
            let items: Vec<_> = letters.iter().filter_map(|(n, id)| Some((self.at(*n)?, *id))).collect();
            let called = self.talks.called.get(&other).map_or("", |it| it);
            Talk::of(other, &items, called, open, |it| {
                self.items.iter().rev().any(|i| hops::answers(i).any(|to| to == it))
            })
        };
        let all: Vec<_> = match self.talks.rows.get(&item.n) {
            Some(all) => all.iter().filter_map(|(other, letters)| one(*other, letters)).collect(),
            None if self.talks.told.contains_key(&item.n) => {
                let (names, mut had) = (hops::names_of(item), HashSet::new());
                let of = |other| names.iter().filter(|it| it.0 == other).map(|it| (item.n, it.1)).collect::<Vec<_>>();
                names.iter().filter(|it| had.insert(it.0)).filter_map(|it| one(it.0, &of(it.0))).collect()
            }
            None => return None,
        };
        Some(Is::Passed { all, open })
    }

    /// Reads again who said what to whom in the turns that changed. Which places are to be made again, and which rows look
    /// another way.
    fn reads_talks(&mut self, whole: bool, dirty: &[u64]) -> Option<(u64, u64, Vec<u64>)> {
        if self.nova {
            return None;
        }
        let is = |n: &&u64| {
            self.talks.has(**n) || self.at(**n).is_some_and(|i| starts(i) || self.is_letter(i)) || self.parts_talks(**n)
        };
        let (first, last) = if whole {
            (self.from(), self.end().checked_sub(1)?)
        } else {
            let (first, last) = (*dirty.iter().find(is)?, *dirty.iter().rev().find(is)?);
            let first = self.before(first).last().map_or(first, |i| i.n);
            (first, self.turn_of(last).map_or(self.end().checked_sub(1)?, |it| it.1))
        };
        let mut talks = std::mem::take(&mut self.talks);
        if whole {
            talks = Talks::default();
        }
        talks.forget(first, last);
        let mut n = first;
        while n <= last {
            let end = (n..=last).find(|n| self.at(*n).is_some_and(is_end)).unwrap_or(last);
            let turn = || (n..=end).filter_map(|n| self.at(n)).filter(|i| self.is_letter(i));
            if turn().next().is_some() {
                let helps = (n..=end).filter_map(|n| self.at(n)).filter(|i| starts(i));
                let helps = helps.filter_map(|i| if let Body::Did(did) = &i.body { did.thing } else { None }).collect();
                let apart = |a: u64, b: u64| (a + 1..b).filter_map(|n| self.at(n)).any(|i| !self.goes_along(i));
                talks.read(turn(), &helps, apart);
            }
            n = end + 1;
        }
        self.talks = talks;
        let is = |n: &u64| dirty.binary_search(n).is_ok();
        let rows = self.talks.rows.range(first..=last);
        let other =
            rows.filter(|(_, all)| all.iter().any(|it| it.1.iter().any(|it| is(&it.0)))).map(|it| *it.0).collect();
        Some((first, last, other))
    }

    /// What was nothing but a step until now parts the steps at `n`, and a message behind it is still counted in a row before that.
    /// An answer stays where it is.
    fn parts_talks(&self, n: u64) -> bool {
        if self.at(n).is_none_or(|i| self.goes_along(i)) {
            return false;
        }
        let behind = (n + 1..self.end()).map_while(|n| self.at(n)).take_while(|i| self.goes_along(i));
        let came = |i: &&Item| matches!(&i.body, Body::Said(said) if said.answers.is_empty());
        behind.filter(came).any(|i| self.talks.told.get(&i.n).is_some_and(|at| at.is_some_and(|at| at < n)))
    }

    /// From `first` to `last`, with the messages that are in there or have their rows there, and the places of those rows.
    fn with_talks(&self, first: u64, last: u64) -> (u64, u64) {
        let from = self.slots.partition_point(|it| it.n < first);
        let stood = self.slots[from..].iter().take_while(|it| it.n <= last).filter_map(|it| self.of(it)).map(|i| i.n);
        let all = self.talks.rows.range(first..=last).map(|it| *it.0).chain(stood.filter(|n| self.talks.has(*n)));
        all.fold((first, last), |(first, last), n| (first.min(self.talk_place(n)), last.max(n)))
    }

    /// Where the row of the messages that begin at `n` stands: before the work that they came into, open or put away.
    fn talk_place(&self, n: u64) -> u64 {
        let first = self.stretch(n).0;
        match self.away(n) {
            Some(it) if first <= it.last && n >= it.first => it.first.min(first),
            _ => first,
        }
    }

    /// The first and last place around `n` with nothing but steps up to there. A row between steps that stays one parts them
    /// as before.
    fn stretch(&self, n: u64) -> (u64, u64) {
        if let Some(run) = self.run.filter(|_| self.is_running(n)) {
            return run;
        }
        let step = |i: &Item| self.goes_along(i);
        let stays = self.slots.binary_search_by_key(&(n, ITEM), Slot::key).is_ok();
        if self.at(n).is_none_or(|i| stays && !step(i)) {
            return (n, n);
        }
        let step = |n: &u64| self.at(*n).is_some_and(step);
        let first = (self.from()..n).rev().take_while(step).last();
        (first.unwrap_or(n), (n + 1..self.end()).take_while(step).last().unwrap_or(n))
    }

    /// It does not part the steps around it.
    fn goes_along(&self, i: &Item) -> bool {
        !is_end(i) && (self.is_step(i) || has_picture(i) || self.hides(i))
    }

    /// It has no row where it stands.
    fn hides(&self, i: &Item) -> bool {
        // One of several that were put to work is in the row of the first.
        let joins = || self.puts_to_work(i) && self.job(i.n).first().is_some_and(|it| it.n != i.n);
        is_blank(i) || self.is_told(i) || self.is_letter(i) || self.is_late(i.n) || self.is_at_the_box(i) || joins()
    }

    /// `n` is in the work that goes on.
    fn is_running(&self, n: u64) -> bool {
        self.run.is_some_and(|it| (it.0..=it.1).contains(&n))
    }

    /// The first and last place of the steps that nothing was said behind, in a turn that goes on. A question or a message
    /// that comes last leaves them as they are until there is more. A look that waits for its picture begins nothing, and
    /// neither does what ran on behind and comes to its end after its turn.
    fn at_it(&self) -> Option<(u64, u64)> {
        let along = |i: &Item| self.goes_along(i) || starts(i);
        let ends = |i: &Item| is_end(i) || matches!(i.body, Body::Words { .. });
        let back = || (self.from()..self.end()).rev().map_while(|n| self.at(n));
        let mut talk = back().filter(|i| !self.is_at_the_box(i));
        let last = talk.find(|i| along(i) || ends(i)).filter(|i| !self.nova && along(i))?.n;
        let first = back().skip_while(|i| i.n > last).take_while(|i| along(i)).filter(|i| !is_looking(i)).last()?;
        let over = back().find(|i| is_end(i)).filter(|end| end.run.is_some() && end.run == first.run);
        over.is_none().then_some((first.n, last))
    }

    /// Where the agent showed the person something last, in the turn that goes on. Nova's own talk has that at its end.
    fn shows_now(&self) -> Option<u64> {
        let mut turn = self.items.iter().rev().take_while(|i| !is_end(i));
        turn.find(|i| i.run.is_some() && shown_in(i).is_some()).filter(|_| !self.nova).map(|i| i.n)
    }

    /// The step with which the agent showed what this end of a turn has as its result. That step itself is its own.
    pub(crate) fn shown_by(&self, id: ItemId) -> Option<ItemId> {
        let item = self.item(id)?;
        if shown_in(item).is_some() {
            return Some(id);
        }
        let Body::Ended(Ended { shown: Some(url), .. }) = &item.body else { return None };
        let same = |it: &Ended| it.shown.as_deref().is_some_and(|it| nova_model::files::one_thing(it, url));
        self.before(item.n).find(|i| shown_in(i).is_some_and(|it| same(&it.1))).map(|i| i.id)
    }

    /// It goes into the line of the steps around it. What agents say to each other is read, and not counted.
    fn folds(&self, i: &Item) -> bool {
        let own = match &i.body {
            Body::Call(call) => call.tool == Tool::Agent,
            Body::Did(did) => did.said.is_some(),
            it => matches!(it, Body::Said(_)),
        };
        self.is_step(i) && !has_picture(i) && !own
    }

    /// It shows in a line of work where it stands. What only runs yet and what it planned are said at the box, and what it did
    /// before in the same stretch is said there.
    fn has_line(&self, i: &Item) -> bool {
        let before = || {
            let is = says(i);
            let mut all = (self.stretch(i.n).0..i.n).filter_map(|n| self.at(n));
            is.is_some() && all.any(|it| says(it) == is)
        };
        self.folds(i) && !crate::story::is_thought(i) && !is_live(i) && !is_plan(i) && !before()
    }

    /// No thought before it belongs to the work behind it.
    fn parts(&self, i: &Item) -> bool {
        !matches!(i.body, Body::Words { .. }) && !self.goes_along(i)
    }

    /// The thoughts before `first` which belong to the steps there: words or a helper stand between, and no work of their own.
    /// The last one first.
    fn carried(&self, first: u64) -> Vec<u64> {
        let (mut all, mut run) = (vec![], vec![]);
        // The row of a message that was read behind it parts them as well.
        for item in self.before(first).take_while(|i| !self.parts(i) && self.read_behind(i.n).next().is_none()) {
            match &item.body {
                _ if self.hides(item) => {}
                Body::Thought { .. } => run.push(item.n),
                // Those have a line that they are in.
                _ if self.has_line(item) => return all,
                // It shows nowhere here.
                _ if self.folds(item) => {}
                _ => all.append(&mut run),
            }
        }
        all.append(&mut run);
        all
    }

    /// The stretch around `n`, and all of the work that goes on when it cuts that: this is one piece, also with those that were
    /// put to work in it and with the looks right before it that wait for their pictures.
    fn whole(&self, n: u64) -> (u64, u64) {
        let (first, last) = self.stretch(n);
        let Some(run) = self.run.filter(|it| it.0 <= last && first <= it.1) else { return (first, last) };
        let before = self.before(run.0).next().filter(|i| self.goes_along(i));
        (before.map_or(run.0, |i| self.stretch(i.n).0).min(first), last.max(run.1))
    }

    /// The stretch around `n`, with those before and after it whose lines can change with it.
    fn reach(&self, n: u64) -> (u64, u64) {
        let (mut first, mut last) = self.whole(n);
        // The line that this begins with has its thoughts further up, too.
        while let Some(more) = self.carried(first).last().map(|n| self.whole(*n).0).filter(|n| *n < first) {
            first = more;
        }
        let mut near = true;
        while last < self.end() {
            let behind = (last + 1..self.end()).map_while(|n| self.at(n)).take_while(|i| !self.parts(i));
            // The work that goes on stands together also when it is all done by helpers, who have no such line.
            let runs = |i: &Item| self.is_running(i.n) && self.is_step(i) && !crate::story::is_thought(i);
            let Some(line) = { behind }.find(|i| self.has_line(i) || runs(i)).map(|i| i.n) else { break };
            if !near && self.carried(line).iter().all(|n| *n > last) {
                break;
            }
            (near, last) = (false, self.whole(line).1);
        }
        (first, last)
    }

    /// The turn before this place, its newest first.
    pub(crate) fn before(&self, n: u64) -> impl Iterator<Item = &Item> {
        (self.from()..n).rev().map_while(|n| self.at(n)).take_while(|i| !is_end(i))
    }

    /// How many helpers were sent in one go with this one.
    fn sent_with(&self, n: u64) -> usize {
        let helps = |i: &Item| matches!(&i.body, Body::Call(call) if call.tool == Tool::Agent);
        let back = (self.from()..n).rev().map_while(|n| self.at(n)).take_while(|i| helps(i));
        let on = (n..self.end()).map_while(|n| self.at(n)).take_while(|i| helps(i));
        back.count() + on.count()
    }

    /// It has its place in the block of those who work for this turn.
    fn puts_to_work(&self, item: &Item) -> bool {
        if self.nova { gives_away(item) } else { starts(item) }
    }

    /// All that the turn around `n` put on some work. In Nova's talk a session that it told twice stands there once.
    pub(crate) fn job(&self, n: u64) -> Vec<&Item> {
        let mut all: Vec<&Item> = self.turn_around(n).filter(|i| self.puts_to_work(i)).collect();
        if self.nova {
            let mut seen = HashSet::new();
            all.retain(|i| given_to(i).is_none_or(|it| seen.insert(it)));
        }
        all
    }

    /// What came of the task that `item` gave away, and the item that says so: the first answer of that session after it. One that was told
    /// more before its end gives one answer for all of it.
    pub(crate) fn came_of(&self, item: &Item) -> Option<(&Item, &nova_model::Answered)> {
        let Body::Did(nova_model::Did { thing: Some(to), said: Some(said), .. }) = &item.body else { return None };
        if !said.waits {
            return None;
        }
        let all = (item.n + 1..self.end()).filter_map(|n| self.at(n));
        let of = |i: &'_ Item| match &i.body {
            Body::Said(it) if it.by == Who::Agent(self.thing) => it.answers.iter().position(|it| it.from == *to),
            _ => None,
        };
        let (i, at) = all.filter_map(|i| Some((i, of(i)?))).next()?;
        let Body::Said(said) = &i.body else { return None };
        Some((i, &said.answers[at]))
    }

    /// Nova gave this session something once more, behind this place.
    pub(crate) fn gives_again(&self, to: ThingId, n: u64) -> bool {
        (n..self.end()).filter_map(|n| self.at(n)).any(|i| gives_away(i) && given_to(i) == Some(to))
    }

    fn turn_around(&self, n: u64) -> impl Iterator<Item = &Item> {
        let first = self.before(n).last().map_or(n, |i| i.n);
        (first..self.end()).map_while(|n| self.at(n)).take_while(|i| !is_end(i))
    }

    /// Whose work these last words of a turn of Nova tell of, when the turn is over and none of its words names them. Who was
    /// put to work in the same turn has a line there.
    pub(crate) fn unnamed(&self, words: u64) -> Vec<ThingId> {
        if !self.nova || self.turn_of(words).is_none() {
            return vec![];
        }
        let is_words = |i: &&Item| matches!(i.body, Body::Words { .. }) && !is_blank(i);
        let said: Vec<_> = self.turn_around(words).filter(is_words).collect();
        if said.last().is_none_or(|i| i.n != words) {
            return vec![];
        }
        let here: Vec<_> = self.job(words).into_iter().filter_map(given_to).collect();
        let mut all: Vec<ThingId> = vec![];
        for to in self.turn_around(words).filter(|i| i.n < words).filter_map(answers_with).chain(self.ended_by(words)) {
            let is_named = said.iter().any(|i| matches!(&i.body, Body::Words { text, .. } if names(text, to)));
            if !is_named && !here.contains(&to) && !all.contains(&to) {
                all.push(to);
            }
        }
        all
    }

    /// What these words of Nova link to, when they are the last ones of its newest turn and that is over.
    pub(crate) fn links_last(&self, words: u64) -> Option<Vec<&str>> {
        let (_, end) = self.turn_of(words).filter(|_| self.nova)?;
        let later = |i: &&Item| is_end(i) || matches!(i.body, Body::Words { .. }) && !is_blank(i);
        if self.items.iter().rev().take_while(|i| i.n > words).filter(later).any(|i| i.n != end) {
            return None;
        }
        let Body::Words { text, .. } = &self.at(words)?.body else { return None };
        Some(nova_model::tools::links_at(text).map(|at| &text[at]).collect())
    }

    /// Helpers within its agent's program that an earlier turn sent, and that came to their end after the words before these
    /// last ones of a turn: the program tells its agent by itself, and here is no item that says so.
    fn ended_by(&self, words: u64) -> Vec<ThingId> {
        let Some(until) = self.at(words).map(|i| i.at) else { return vec![] };
        let first = self.before(words).last().map_or(words, |i| i.n);
        let before = || (self.from()..first).rev().take(LONG_AGO).filter_map(|n| self.at(n));
        let since = before().find(|i| matches!(i.body, Body::Words { .. }) && !is_blank(i)).map_or(0, |i| i.at);
        let ended = |i: &Item| match &i.body {
            Body::Call(Call { tool: Tool::Agent, state, took: Some(took), helper, .. }) => {
                let at = i.at + took;
                helper.filter(|_| *state != CallState::Running && at > since && at <= until)
            }
            _ => None,
        };
        let mut all: Vec<_> = before().filter_map(ended).collect();
        all.reverse();
        all
    }

    /// The message of the person that Nova's next words are about, by the line that quotes it, and where its work was done.
    pub(crate) fn quoted(&self, quote: ItemId) -> Option<(Option<ItemId>, Option<ThingId>)> {
        let item = self.item(quote)?;
        let Body::Did(did) = &item.body else { return None };
        let words = did.name.trim_end_matches(['.', '\u{2026}']);
        let is = |i: &&Item| matches!(&i.body, Body::Said(it) if it.by == Who::Me && nova_model::plain_line(&it.text).starts_with(words));
        let mut before = (self.from()..item.n).rev().map_while(|n| self.at(n));
        Some((before.find(is).filter(|_| !words.is_empty()).map(|i| i.id), did.thing))
    }

    /// All that the turn around `n` did with routines. It is one piece, where the first of it stands.
    pub(crate) fn routines(&self, n: u64) -> Vec<(ThingId, &nova_model::tools::Set)> {
        let first = self.before(n).last().map_or(n, |i| i.n);
        let all = (first..self.end()).map_while(|n| self.at(n)).take_while(|i| !is_end(i));
        all.filter_map(of_routine).collect()
    }

    /// The rows of all such work, by its first item.
    pub(crate) fn jobs(&self) -> Vec<RowId> {
        self.slots.iter().filter(|it| it.id.part == Part::Job).map(|it| it.id).collect()
    }

    /// It is an answered question about a step, and the step says what came of it.
    pub(crate) fn is_told(&self, item: &Item) -> bool {
        if of_routine(item).is_some() {
            return self.before(item.n).any(|i| of_routine(i).is_some());
        }
        // Nobody said it, and who goes on says so.
        if matches!(&item.body, Body::Said(it) if it.takes_over(self.thing)) {
            return true;
        }
        // Nobody could do anything with it. The engine says it no more, and older talks still hold it.
        if matches!(&item.body, Body::Note(it) if it.contains(words::RESTED)) {
            return true;
        }
        // The row of the first one says it, or that of the helper, unless one went to this one to read it.
        if let Some(at) = self.talks.told.get(&item.n) {
            return at.is_some() || !self.is_open(RowId { item: item.id, part: Part::Item });
        }
        let Body::Ask(Ask { kind, state: AskState::Answered(_), .. }) = &item.body else { return false };
        let AskKind::Permission { tool, target, .. } = kind else { return false };
        let is = |i: &Item| matches!(&i.body, Body::Call(call) if (&call.tool, &call.target) == (tool, target));
        self.before(item.n).any(is)
    }

    /// The turn ended here right with a no, so nobody pressed Stop.
    fn a_no_ended(&self, end: u64) -> bool {
        let last = self.before(end).find(|i| !self.is_told(i));
        last.is_some_and(|i| matches!(&i.body, Body::Call(call) if call.is_refused()))
    }

    /// What was said while it worked is read after all of that, so there it stands: right before the work that it began, and
    /// at the end until there is some.
    ///
    /// Only from `from` on. Also up to where all of that stays so: behind a turn that is over, when nothing in it waits and the
    /// work of each message in it has begun there.
    fn latecomers(&self, from: u64) -> (Vec<(u64, u64)>, u64, bool) {
        // Whatever comes before the agent has read it is no answer to it.
        let waits = |i: &Item| match &i.body {
            Body::Said(it) => it.sent == Sent::Waiting || it.sent == Sent::Starting && i.stands.is_some(),
            _ => false,
        };
        let items = || {
            (from.max(self.from())..self.end()).filter_map(|n| self.at(n)).inspect(|_| {
                #[cfg(test)]
                tests::SEEN.set(tests::SEEN.get() + 1);
            })
        };
        // One that waits has something behind it, so it is not the next.
        let wait = items().skip_while(|i| !waits(i)).any(|i| !waits(i));
        let mut starting = HashSet::new();
        let (mut late, mut sure, mut stays, mut needs) = (vec![], from, true, 0);
        for i in items() {
            // A resend or a reordered message can start before an older turn in the
            // transcript. Only work or an end of its own run closes that gap.
            if let Some(run) = i.run {
                if let Body::Said(it) = &i.body {
                    if i.stands.is_none() && matches!(it.sent, Sent::Starting | Sent::Taken) {
                        starting.insert(run);
                    }
                } else {
                    starting.remove(&run);
                }
            }
            // What sessions say to each other stays where it came.
            if matches!(i.body, Body::Said(_)) && !self.is_told(i) && !self.is_letter(i) {
                let after = || (i.n + 1..self.end()).filter_map(|n| self.at(n));
                let first = i.run.and_then(|_| after().find(|it| it.run == i.run));
                let begins = first.map(|it| it.n);
                let not_sent = matches!(&i.body, Body::Said(it) if it.sent == Sent::NotSent);
                // A try of its own that was refused. What was done in it stays below the message that asked for it.
                let tried = |end: &Item| matches!(&end.body, Body::Ended(it) if it.goes_on == Some(i.id) && it.reason.is_some());
                // Where it was read. A message that came meanwhile stands behind it.
                let read = |place: u64| {
                    let works = |n: &u64| self.at(*n).is_some_and(|it| !matches!(it.body, Body::Said(_)));
                    (i.n + 1..=place.min(self.end())).rev().find(works)
                };
                let behind = match i.run {
                    _ if waits(i) && !after().any(tried) => wait.then_some(u64::MAX),
                    _ if i.stands.is_some() => i.stands.and_then(read),
                    // It began nothing, so it stays before what was written behind it.
                    _ if not_sent && first.is_some_and(is_end) => None,
                    Some(_) => {
                        let end = after().take_while(|it| it.run != i.run).filter(|it| is_end(it) && !tried(it)).last();
                        let end = end.map(|it| it.n);
                        end.filter(|end| end + 1 == self.end() || begins.is_some())
                    }
                    None => None,
                };
                late.extend(behind.map(|behind| (behind, i.n)));
                stays &= !waits(i) && (i.run.is_none() || begins.is_some() || i.stands.is_some());
                needs = needs.max(begins.unwrap_or(0)).max(i.stands.unwrap_or(0));
            }
            if is_end(i) && starting.is_empty() && stays && needs <= i.n {
                sure = i.n + 1;
            }
        }
        (late, sure, !starting.is_empty())
    }

    fn is_late(&self, n: u64) -> bool {
        self.late.iter().any(|it| it.1 == n)
    }

    /// Reads what is new, and looks what in those turns is still wrong. The places where that is another now: a step can put
    /// right what stands far above it.
    fn judges(&mut self, dirty: &[u64]) -> Vec<u64> {
        let (Some(first), Some(last)) = (dirty.first(), dirty.last()) else { return vec![] };
        let mut stays = true;
        for n in dirty {
            if let Some(at) = n.checked_sub(self.from()).filter(|at| *at < self.items.len() as u64) {
                stays &= self.kept.read(&self.items[at as usize], &self.wrong);
            }
        }
        if stays {
            return vec![];
        }
        let mut other = vec![];
        let mut n = self.before(*first).last().map_or(*first, |i| i.n);
        while n <= *last && n < self.end() {
            let turn: Vec<_> = (n..self.end()).map_while(|n| self.at(n)).take_while(|i| !is_end(i)).collect();
            let wrong = self.kept.still_wrong(turn.iter().copied());
            let changed = turn.iter().filter(|i| self.wrong.contains(&i.id) != wrong.contains(&i.id));
            let changed: Vec<_> = changed.map(|i| (i.n, i.id)).collect();
            n += turn.len() as u64 + 1;
            for (n, id) in changed {
                if !self.wrong.remove(&id) {
                    self.wrong.insert(id);
                }
                other.push(n);
            }
        }
        other
    }

    /// The messages that came late and have their rows behind `n`.
    fn read_behind(&self, n: u64) -> impl Iterator<Item = &Item> {
        let all = self.late.iter().filter(move |it| it.0 == n).filter_map(|it| self.at(it.1));
        all.filter(|it| !self.is_at_the_box(it))
    }

    /// Makes the slots from place `first` to `last` again and notes the smallest stretch that differs. `dirty` are the
    /// places whose item is another one now, `fresh` the messages typed here that are.
    fn refresh(&mut self, mut first: u64, mut last: u64, dirty: &[u64], fresh: &[ItemId]) {
        self.ended = (self.from()..self.end()).rev().find(|n| self.at(*n).is_some_and(is_end));
        let mut all = dirty.to_vec();
        if let Some((from, to, rows)) = self.reads_talks(first == 0 && last == u64::MAX, dirty) {
            (first, last) = (first.min(from), last.max(to));
            all.extend(rows);
            all.sort_unstable();
            all.dedup();
        }
        let dirty = &all[..];
        self.unread.extend(dirty);
        let mut unread = std::mem::take(&mut self.unread);
        // The turn before it went wrong while it was being changed: it stays until that is done.
        let kept = |i: &Item| self.waiting.holds(i.id) && matches!(&i.body, Body::Said(it) if it.sent == Sent::NotSent);
        unread.retain(|n| self.at(*n).is_some_and(|i| is_mine_unread(i) || kept(i)));
        self.unread = unread;
        if dirty.iter().any(|n| *n < self.sure) {
            self.sure = 0;
        }
        let mut late: Vec<_> =
            self.late.iter().copied().filter(|it| (self.from()..self.sure).contains(&it.1)).collect();
        let (more, sure, starting) = self.latecomers(self.sure);
        late.extend(more);
        self.sure = sure;
        #[cfg(debug_assertions)]
        {
            let (whole, _, runs) = self.latecomers(0);
            debug_assert_eq!((&late, starting), (&whole, runs), "who came late");
        }
        // On reopening, the message that started this turn can be on an older page.
        let runs = starting
            || (self.older() && self.hears.claimed)
            || self.turn().any(|i| i.run.is_some() && !is_mine_unread(i));
        self.runs = runs;
        let goes = if runs { None } else { self.goes_out() };
        let listed = self.lists(runs, goes);
        self.relisted |= !listed.is_empty() || !self.listed.is_empty();
        let was = std::mem::replace(&mut self.listed, listed);
        let other = |a: &[ItemId], b: &[ItemId]| a.iter().filter(|id| !b.contains(id)).copied().collect::<Vec<_>>();
        let moved = [other(&was, &self.listed), other(&self.listed, &was)].concat();
        if late != self.late || dirty.iter().any(|n| self.is_late(*n)) {
            (self.late, first, last) = (late, 0, u64::MAX);
        }
        // A plan that is through is told under its last step, and no longer under each of them.
        let all_of_them: Vec<u64> =
            if first == 0 && last == u64::MAX { (self.from()..self.end()).collect() } else { vec![] };
        for n in dirty.iter().chain(&all_of_them).copied() {
            let Some(from) = self.at(n).and_then(crate::proof::through).map(|it| it.from) else { continue };
            if !self.throughs.contains(&(from, n)) {
                self.throughs.push((from, n));
                first = first.min(from);
            }
        }
        let other = self.judges(dirty);
        let mut all = vec![];
        let dirty = if other.is_empty() {
            dirty
        } else {
            (first, last) = (first.min(other[0]), last.max(other[other.len() - 1]));
            all.extend(dirty.iter().chain(&other));
            all.sort_unstable();
            all.dedup();
            &all
        };
        // What it showed before makes room for what it shows now.
        let shows = self.shows_now();
        let was = std::mem::replace(&mut self.shows, shows);
        if was != shows {
            (first, last) = was.into_iter().chain(shows).fold((first, last), |it, n| (it.0.min(n), it.1.max(n)));
        }
        let run = self.at_it();
        let was = std::mem::replace(&mut self.run, run);
        // It is one piece, and once it is over or another it looks another way.
        let begins = |it: Option<(u64, u64)>| it.map(|it| it.0);
        for it in was.into_iter().chain(run) {
            if begins(was) != begins(run) || it.0 <= last && first <= it.1 {
                (first, last) = (first.min(it.0), last.max(it.1));
            }
        }
        // The chapter before folds with the first step of the next one.
        if let Some(newest) = self.newest_chapter() {
            let now = self.folds_to(self.chapter, newest);
            let was = std::mem::replace(&mut self.chapter, now);
            if was != now {
                (first, last) = (first.min(was).min(now), last.max(was).max(now));
            }
        }
        // One more that helps changes the block of all of them.
        if dirty.iter().any(|n| self.at(*n).is_some_and(|i| self.puts_to_work(i))) {
            first = self.job(first).first().map_or(first, |i| i.n.min(first));
        }
        // Of a turn that is over any part can change what is put away, and of the steps around it what is said again.
        let (from, to) = (self.turn_of(first), self.turn_of(last));
        let first = from.map_or_else(|| self.reach(first).0, |it| it.0);
        let last = to.map_or_else(|| self.reach(last).1, |it| it.1.max(last));
        // What it said before it began says what came of all that stands under it.
        let (mut first, mut last) = self.under_head(first, last);
        // A message stands before the work that it came into. Where that begins at another place now, its row goes there.
        loop {
            let (begins, ends) = self.with_talks(first, last);
            if (begins, ends) == (first, last) {
                break;
            }
            (first, last) = self.under_head(begins, ends);
        }

        let from = self.slots.partition_point(|s| s.n < first);
        let to = self.slots.partition_point(|s| s.n <= last);
        let old = self.slots[from..to].to_vec();
        let mut made = HashMap::new();
        for slot in &old {
            made.extend(self.made.remove_entry(&slot.id));
        }
        // Steps that are folded away have no slot, and what was said of them is as old.
        let folded: Vec<_> = (first.max(self.from())..=last).map_while(|n| Some(self.at(n)?.id)).collect();
        if self.made.keys().any(|id| id.part == Part::Item) {
            for item in folded {
                made.extend(self.made.remove_entry(&RowId { item, part: Part::Item }));
            }
        }
        self.tick += 1;
        let version = self.tick;
        let mut new: Vec<Slot> = vec![];
        let slot = |n: u64, order: u32, item: ItemId, part: Part, same: bool| {
            let id = RowId { item, part };
            let was = if n == u64::MAX {
                old.iter().rev().take_while(|s| s.n == n).find(|s| s.id == id)
            } else {
                old.binary_search_by_key(&(n, order), Slot::key).ok().map(|at| &old[at]).filter(|s| s.id == id)
            };
            let version = was.filter(|_| same).map_or(version, |s| s.version);
            Slot { n, order, id, version, inside: 0, headed: false }
        };
        let same = |n: u64| dirty.binary_search(&n).is_err();
        let mut now_made = vec![];
        // The slot of what a step says and all the places where it does, by the stretch they are in.
        let (mut again, mut stretch) = (HashMap::<_, (usize, Vec<u64>)>::new(), 0);
        let mut row = |new: &mut Vec<Slot>, item: &Item, stretch: u32, n: u64, order: u32, thinks: Option<u64>| {
            // All of the work that goes on is one line, whatever in it says the same.
            if self.is_running(n)
                && matches!(&item.body, Body::Call(call) if call.tool != Tool::Agent && call.picture.is_none())
            {
                new.push(slot(n, order, item.id, Part::Item, same(n)));
                return;
            }
            let says = self
                .kept
                .get(item)
                .says
                .map(Ok)
                .or(thinks.map(Err))
                .filter(|_| self.is_step(item) || has_picture(item));
            let all = says.map(|says| &mut again.entry((stretch, says)).or_insert((new.len(), vec![])).1);
            if all.is_none_or(|all| (all.push(item.n), all.len()).1 == 1) {
                new.push(slot(n, order, item.id, Part::Item, same(item.n)));
            }
        };
        let come = |new: &mut Vec<Slot>, behind: u64| {
            let before = new.len();
            new.extend(
                (END + 5..).zip(self.read_behind(behind)).map(|(at, i)| slot(behind, at, i.id, Part::Item, same(i.n))),
            );
            new.len() > before
        };
        let mut n = first.max(self.from());
        // Whether the turn is over that `n` is in, where the next one begins, and what of it is put away.
        let (mut over, mut until, mut away) = (false, 0, None);
        let mut closed = false;
        // The first of the thoughts with nothing between them.
        let mut thinks = None;
        // The rows of talks with other sessions, by the place at which they stand.
        let mut talks: BTreeMap<u64, Vec<&Item>> = BTreeMap::new();
        let opened = self
            .talks
            .told
            .range(n..=last.max(n))
            .map(|it| it.0)
            .filter(|n| self.at(**n).is_some_and(|i| !self.is_told(i)));
        let mut begin: Vec<_> = self.talks.rows.range(n..=last.max(n)).map(|it| it.0).chain(opened).copied().collect();
        begin.sort_unstable();
        for item in begin.into_iter().filter_map(|n| self.at(n)) {
            talks.entry(self.talk_place(item.n)).or_default().push(item);
        }
        while n <= last
            && let Some(item) = self.at(n)
        {
            let begin = talks.remove(&n).unwrap_or_default();
            new.extend((0..).zip(begin).map(|(at, i)| slot(n, at, i.id, Part::Item, same(i.n))));
            if n >= until {
                let turn = self.turn_of(n);
                (over, until) = (turn.is_some(), turn.map_or(u64::MAX, |it| it.1 + 1));
                (away, closed) = (self.away(n), false);
                stretch += 1;
            }
            if self.is_late(n) {
                n += 1;
                continue;
            }
            let ends = is_end(item);
            if let Some(it) = away.filter(|it| if self.nova { ends } else { it.first == n }) {
                let it = &it;
                let steps = || (it.first..=it.last).filter(|n| self.is_away(*n, it) && !self.is_put_right(*n));
                let of = |n: u64| Some(RowId { item: self.at(n)?.id, part: Part::Fold });
                let open = (it.first..=it.last).filter_map(of).any(|id| self.unfolded.contains(&id));
                let took = self.at(until - 1).map_or(0, |end| self.took(end));
                if let Some(id) = of(it.first).filter(|_| !self.nova || took >= MOMENT) {
                    closed = !open;
                    let about = if self.nova {
                        words::many(steps().count(), "step", "steps")
                    } else {
                        let more = if self.is_cut(it.first) { words::MORE_BEFORE } else { "" };
                        self.sums_up(it) + more
                    };
                    // Open, what failed says it itself, or the line over that.
                    let failed = if self.nova || open {
                        String::new()
                    } else {
                        self.failed(it.first..it.last + 1, |i| self.is_away(i.n, it))
                    };
                    let fold = Made::Fold { took, about, failed, open };
                    new.push(slot(n, HEAD, id.item, Part::Fold, made.get(&id) == Some(&fold)));
                    now_made.push((id, fold));
                    let below = steps().filter(|_| self.nova && open).filter_map(|n| self.at(n));
                    (HEAD + 1..).zip(below).for_each(|(at, item)| row(&mut new, item, stretch, n, at, None));
                    // "Who opens it finds what stood there" (#755, number 182): all of it comes the way it came while that went on.
                    away = away.filter(|_| self.nova || !open);
                }
            }
            if let Body::Ended(ended) = &item.body {
                let files = self.files(item);
                let proof = self.proof(item, &files).map(Box::new);
                let is_work = proof.is_some();
                if ended.came().next().is_some() {
                    new.push(slot(n, END, item.id, Part::Made, same(n)));
                }
                if (ended.why != Why::Done || ended.gave_up.is_some())
                    && ended.goes_on.is_none()
                    && ended.steered.is_none()
                    && !(ended.why == Why::Stopped && self.a_no_ended(n))
                {
                    let id = RowId { item: item.id, part: Part::Item };
                    let mut how = self.outcome(item);
                    // The line of its work says it.
                    if let Some(how) = how.as_mut().filter(|_| proof.is_some()) {
                        how.tests.clear();
                    }
                    let ends = Made::Ends(how, self.worked(item));
                    new.push(slot(n, END + 1, item.id, Part::Item, same(n) && made.get(&id) == Some(&ends)));
                    now_made.push((id, ends));
                }
                let saw = if closed { self.saw(item) } else { vec![] };
                if !saw.is_empty() {
                    let (id, clean) = (RowId { item: item.id, part: Part::Saw }, saw.iter().all(|n| same(*n)));
                    let saw = Made::Saw(saw);
                    new.push(slot(n, END + 2, item.id, Part::Saw, clean && made.get(&id) == Some(&saw)));
                    now_made.push((id, saw));
                }
                if !files.is_empty() && !self.is_told_later(n) {
                    let (id, files) = (RowId { item: item.id, part: Part::Files }, Made::Files(files, proof));
                    new.push(slot(n, END + 3, item.id, Part::Files, made.get(&id) == Some(&files)));
                    now_made.push((id, files));
                }
                if read_for(ended).is_some() && !is_work {
                    new.push(slot(n, END + 4, item.id, Part::Read, same(n)));
                }
            } else if self.puts_to_work(item)
                && let all = self.job(n)
                && let [one, ..] = all[..]
            {
                stretch += u32::from(!self.is_running(n));
                thinks = None;
                if one.n == n {
                    let id = RowId { item: item.id, part: Part::Job };
                    let who = all.iter().filter_map(|i| given_to(i)).collect();
                    let job = Made::Job { who, away: closed, open: self.is_open(id) };
                    new.push(slot(n, ITEM, item.id, Part::Job, same(n) && made.get(&id) == Some(&job)));
                    now_made.push((id, job));
                }
            } else {
                let away = away.as_ref().is_some_and(|it| self.is_away(n, it));
                let hides = if over {
                    // Until it ends it stands over the box.
                    away || runs_behind(item) || is_plan(item)
                } else {
                    // What runs on behind is said over the box.
                    is_live(item) && (self.nova || runs_behind(item) && !self.is_running(n))
                        || self.nova && (self.is_step(item) || matches!(item.body, Body::Plan(_)))
                        || is_plan(item)
                };
                // What the agent shows now is the card in its place.
                let hides = hides || self.is_at_the_box(item) || shows == Some(n);
                // What is done again after a picture is said behind it.
                stretch += u32::from(self.run.is_some_and(|it| it.0 == n));
                if !hides && !is_blank(item) && !self.is_told(item) && !self.is_letter(item) && !self.is_put_right(n) {
                    stretch += u32::from(!self.is_step(item) && !has_picture(item));
                    thinks = crate::story::is_thought(item).then(|| thinks.unwrap_or(n));
                    row(&mut new, item, stretch, n, ITEM, thinks);
                }
            }
            // What is the same before and after it is not said as one.
            stretch += u32::from(come(&mut new, n));
            n += 1;
        }
        let mut repeats = HashMap::new();
        for (at, all) in again.into_values() {
            let (id, same) = (new[at].id, all.iter().all(|n| same(*n)));
            let all = (all.len() > 1).then_some(Made::Again(all, None));
            if !same || made.get(&id) != all.as_ref() {
                new[at].version = version;
            }
            if let Some(Made::Again(all, _)) = &all {
                repeats.insert(id, all.clone());
            }
            now_made.extend(all.map(|all| (id, all)));
        }
        let again = repeats;
        // A line that stands elsewhere now, but says the same, is no new one.
        let before: HashMap<RowId, u32> = old.iter().map(|s| (s.id, s.version)).collect();
        let clean = |id: RowId| match (made.get(&id), again.get(&id)) {
            (Some(Made::Again(was, _)), Some(all)) => was == all && all.iter().all(|n| same(*n)),
            (None, None) => self.item(id.item).is_some_and(|i| same(i.n)),
            _ => false,
        };
        let says_more = std::cell::Cell::new(false);
        let rests = self.rests(&mut new, &again, |id, is| {
            // What is said of several is another as soon as one of them is.
            let as_before = |is: &Made| match is {
                Made::Again(all, _) => all.iter().all(|n| same(*n)),
                Made::Thought { .. } => self.item(id.item).is_some_and(|i| same(i.n)),
                _ => true,
            };
            let stays = is.map_or_else(|| clean(id), |is| made.get(&id) == Some(is) && as_before(is));
            // It is the same row, and whoever shows it is told so by itself.
            let more = match (made.get(&id), is) {
                (Some(Made::Live(was)), Some(Made::Live(now))) => !stays && was.only_says_more(now),
                _ => false,
            };
            says_more.set(says_more.get() || more);
            let stays = stays || more;
            before.get(&id).filter(|_| stays).copied().unwrap_or(version)
        });
        now_made.extend(rests);
        let past = self.folds_lines(&mut new, |id, is| {
            before.get(&id).filter(|_| made.get(&id) == Some(is)).copied().unwrap_or(version)
        });
        now_made.extend(past);
        let heads = self.heads(&mut new, |id, is| {
            let stays = made.get(&id) == Some(is) && self.item(id.item).is_some_and(|i| same(i.n));
            before.get(&id).filter(|_| stays).copied().unwrap_or(version)
        });
        // Its last sentence is no head any more, and stands with the others again.
        let cut = |id: &RowId| matches!(made.get(id), Some(Made::Before(_))) && heads.iter().all(|it| it.0 != *id);
        new.iter_mut().filter(|it| cut(&it.id)).for_each(|it| it.version = version);
        now_made.extend(heads);
        // It stands where its step would, whatever those around it are in.
        if let Some(n) = shows.filter(|n| (first..=last).contains(n))
            && let Some((id, is)) = self.at(n).and_then(shown_in)
        {
            let is = Made::Shows(Box::new(is));
            let stays = before.get(&id).filter(|_| made.get(&id) == Some(&is)).copied();
            // The steps of a part that goes on have one place, and among them it stands behind those that were before it.
            let end = new.partition_point(|it| it.n <= n);
            let later = |it: &&Slot| it.inside > 0 && self.of(it).is_some_and(|i| i.n > n);
            let at = end - new[..end].iter().rev().take_while(later).count();
            let (place, order) = if at < end { new[at].key() } else { (n, u32::MAX) };
            new[at..end].iter_mut().for_each(|it| it.order += 1);
            new.insert(at, Slot { n: place, order, id, version: stays.unwrap_or(version), inside: 0, headed: false });
            now_made.push((id, is));
        }
        // A step that went into a line has no row, and what its row said goes with it. Else it would stay for as long as the talk.
        let shown: HashSet<_> = new.iter().map(|it| it.id).collect();
        now_made.retain(|it| it.0.part == Part::Item || shown.contains(&it.0));
        if last == u64::MAX {
            come(&mut new, last);
            let typed = (END..).zip(self.typed.iter().filter(|it| !self.listed.contains(&it.item.id)));
            new.extend(typed.map(|(at, it)| slot(u64::MAX, at, it.item.id, Part::Item, !fresh.contains(&it.item.id))));
        }
        self.made.extend(now_made);
        // The line of the only file came, went or says something else.
        let ends = old.iter().chain(&new).filter(|s| s.id.part == Part::Files);
        let one = |it: Option<&Made>| matches!(it, Some(Made::Files(all, _)) if all.len() == 1);
        let counts: HashSet<_> = ends
            .filter(|s| {
                let (was, is) = (made.get(&s.id), self.made.get(&s.id));
                was != is && (one(was) || one(is))
            })
            .filter_map(|s| Some(self.of(s)?.n))
            .collect();

        let start = old.iter().zip(&new).take_while(|(a, b)| a.same(b)).count();
        let rest = old[start..].iter().rev().zip(new[start..].iter().rev());
        let end = rest.take_while(|(a, b)| a.same(b)).count();
        let (gone, more) = (old.len() - start - end, new.len() - start - end);
        // Also when nothing differs: the order of what waits may have.
        self.slots.splice(from..to, new);
        self.says_more |= says_more.get();
        if gone + more > 0 {
            self.splices.push(Splice { at: from + start, gone, new: more });
        }
        // One that changed itself has a new row already.
        let was = self.goes;
        if was != goes {
            self.goes = goes;
            let here = |id: &ItemId| self.item(*id).is_some_and(|i| dirty.binary_search(&i.n).is_err());
            let other: Vec<_> = was.into_iter().chain(goes).filter(here).collect();
            other.into_iter().for_each(|id| self.touch(id));
        }
        let looks = if dirty.is_empty() { self.looks } else { self.last_look() };
        if self.looks != looks {
            let was = std::mem::replace(&mut self.looks, looks);
            let old = |id: &ItemId| self.item(*id).is_some_and(|i| dirty.binary_search(&i.n).is_err());
            let other: Vec<_> = was.into_iter().chain(looks).filter(old).collect();
            other.into_iter().for_each(|id| self.touch(id));
        }
        for (n, id) in self.wrote_in(&counts) {
            if dirty.binary_search(&n).is_err() {
                self.touch(id);
            }
        }
        // What a turn made again is only a name where it stood before. One that is told so is not the last, so this ends.
        self.made_before(dirty).into_iter().for_each(|n| self.refresh(n, n, &[n], &[]));
        let (there, here): (Vec<_>, Vec<_>) = moved.into_iter().partition(|id| self.item(*id).is_some());
        for n in there.into_iter().filter_map(|id| self.item(id)).map(|i| i.n).collect::<Vec<_>>() {
            // The row of one that came late stands behind an end, and not at its own place.
            if !(first..=last).contains(&n) || self.is_late(n) {
                self.refresh(n, n, &[n], &[]);
            }
        }
        if !here.is_empty() && last != u64::MAX {
            self.refresh(u64::MAX, u64::MAX, &[], &here);
        }
        let holds = self.commands().last().map(|it| it.id);
        if self.holds != holds {
            self.holds = holds;
            self.touch_names();
        }
    }

    /// What it opened is called by its address until the page says its title.
    pub(crate) fn called(&mut self, name: impl Fn(ThingId) -> Option<String>) {
        let mut dirty = vec![];
        for item in self.items.iter_mut() {
            if let Body::Did(did) = &mut item.body
                && did.what == nova_model::tools::What::Opened
                && let Some(name) = did.thing.and_then(&name).filter(|it| !it.is_empty() && *it != did.name)
            {
                did.name = name;
                dirty.push(item.n);
            }
        }
        dirty.into_iter().for_each(|n| self.refresh(n, n, &[n], &[]));
    }

    /// When the first of its lines says something else.
    pub(crate) fn next_hour(&self) -> Option<Ms> {
        self.hours.iter().map(|it| it.0).chain(self.folds_at.get()).min()
    }

    /// The time went on, so a line that names an hour that is over is written again.
    pub(crate) fn time(&mut self, now: Ms) {
        self.clock = now;
        if self.folds_at.get().is_some_and(|at| at <= now) {
            self.folds_at.set(None);
            if self.end() > self.from() {
                self.refresh(self.chapter, self.end() - 1, &[], &[]);
            }
        }
        let over: Vec<_> = self.hours.extract_if(.., |it| it.0 <= now).collect();
        self.says_until.retain(|_, until| *until > now);
        over.into_iter().for_each(|(_, id)| self.touch(id));
    }

    /// The one at this place says something that its session knows, and that is another now.
    pub(crate) fn touch_at(&mut self, n: Option<u64>) {
        let it = self.items.iter().find(|it| Some(it.n) == n).map(|it| it.id);
        it.into_iter().for_each(|id| self.touch(id));
    }

    /// What waits says who answers it or what it waits for, and that is another one now.
    pub(crate) fn touch_names(&mut self) {
        let named = |i: &&Item| match &i.body {
            Body::Said(it) => it.sent == Sent::Waiting,
            Body::Speaks(_) => true,
            _ => false,
        };
        let all: Vec<_> = self.items.iter().filter(named).map(|i| i.id).collect();
        all.into_iter().for_each(|id| self.touch(id));
    }

    /// What it has in front of it. Not once it said what it does next, unless the person is asked about it.
    pub(crate) fn last_look(&self) -> Option<ItemId> {
        let looks = |i: &Item| match &i.body {
            Body::Did(did) => did.picture.is_some() && did.no.is_none(),
            Body::Call(call) => call.picture.is_some() && call.tool.is_outside(),
            _ => false,
        };
        let (mut said, mut asks) = (false, false);
        for item in self.newest() {
            match &item.body {
                _ if looks(item) => return (asks || !said).then_some(item.id),
                Body::Ask(ask) => asks |= ask.state == AskState::Open,
                Body::Words { .. } => said |= !is_blank(item),
                _ => {}
            }
        }
        None
    }

    /// How a command ended that ran before: "Done, 12 s".
    pub fn ended_command(&self, id: ItemId) -> Option<String> {
        let Body::Call(it) = &self.item(id)?.body else { return None };
        let how = match it.state {
            // It says after how long.
            _ if it.is_by_the_clock() => return Some(it.result.clone()),
            CallState::Running => return None,
            CallState::Done => "Done",
            CallState::Refused if it.is_in_nova() => words::KEPT,
            CallState::Refused => words::NOT_ALLOWED,
            CallState::CutOff => "Stopped",
            CallState::Failed => "Failed",
        };
        Some(it.took.and_then(words::took).map_or_else(|| how.into(), |took| format!("{how}, {took}")))
    }

    /// Whether what stands over the box is a command of this turn as it is, for the letters of code.
    pub fn is_command(&self, says: &str) -> bool {
        // The first word is enough to leave nearly all of a long turn out.
        let Some(first) = says.split(' ').next().filter(|it| !it.is_empty()) else { return false };
        let is = |it: &Call| {
            it.tool == Tool::Run && it.target.contains(first) && nova_model::shown_command(&it.target) == says
        };
        self.turn().any(|i| matches!(&i.body, Body::Call(it) if is(it)))
    }

    /// The commands that run in the turn, the newest last. What runs on behind it is none of them.
    pub fn commands(&self) -> Vec<Command<'_>> {
        let command = |i: &'_ Item| match &i.body {
            Body::Call(it) if it.tool == Tool::Run && it.state == CallState::Running && !it.behind => Some(i.id),
            _ => None,
        };
        let ids: Vec<_> = self.turn().filter_map(command).collect();
        let of = |id: &ItemId| {
            let item = self.item(*id)?;
            let Body::Call(it) = &item.body else { return None };
            let (stops, stays) = (it.result == words::STOPPING, it.result == NOT_ENDED);
            Some(Command {
                id: item.id,
                is: &it.target,
                out: it.out.trim_end(),
                since: item.at,
                said: it.said,
                stops,
                stays,
            })
        };
        ids.iter().rev().filter_map(of).collect()
    }

    /// Puts steps that stand together under one slot, which opens into them. Whoever helped keeps a line of its own, what is
    /// seen in a picture too, and so do steps that were put away and are opened.
    fn rests(
        &self,
        slots: &mut Vec<Slot>,
        again: &HashMap<RowId, Vec<u64>>,
        version: impl Fn(RowId, Option<&Made>) -> u32,
    ) -> Vec<(RowId, Made)> {
        let away = self.aways();
        let mut rests = vec![];
        let its = |slot: &Slot| self.of(slot).filter(|_| slot.id.part == Part::Item);
        let folds = |slot: &Slot| its(slot).is_some_and(|i| self.folds(i) || has_picture(i) && self.is_step(i));
        // A message that was read behind a helper stands at the same place, and is none.
        let helped = |slot: &Slot| its(slot).is_some_and(|i| tool_of(i) == Some(&Tool::Agent));
        if self.nova {
            return rests;
        }
        // All the items that a line says the same of, the newest last.
        let items = |slot: &Slot| -> Vec<&Item> {
            let one = [slot.n];
            again.get(&slot.id).map_or(&one[..], |all| all).iter().filter_map(|n| self.at(*n)).collect()
        };
        let mut at = 0;
        while at < slots.len() {
            let goes = |it: &Slot| {
                self.is_running(it.n) && (it.id.part == Part::Job || its(it).is_some_and(|i| self.is_step(i)))
            };
            let many = slots[at..].iter().take_while(|it| goes(it)).count();
            if many > 0 && !slots[at + many..].iter().any(goes) {
                // Who still helps has a line of their own, behind it.
                let stays = |it: &Slot| its(it).is_none_or(|i| helped(it) && is_live(i));
                let (kept, all): (Vec<Slot>, Vec<Slot>) = slots[at..at + many].iter().partition(|it| stays(it));
                if all.iter().any(|it| !helped(it)) {
                    let first = Slot { n: slots[at].n, ..all[0] };
                    let steps: Vec<Step> = all.into_iter().map(|it| (it, items(&it))).collect();
                    let (new, mut made) = self.activity(first, &steps, &version);
                    let len = new.len();
                    rests.append(&mut made);
                    slots.splice(at..at + many, new.into_iter().chain(kept));
                    at += len;
                    continue;
                }
            }
            let mut was = slots[at].n;
            // Who is done is a step among the others here too, so nothing moves once it speaks.
            let done = |it: &Slot| helped(it) && !self.at(it.n).is_some_and(is_live);
            let goes_on = |it: &&Slot| {
                (folds(it) || done(it))
                    && !(std::mem::replace(&mut was, it.n)..it.n).any(|n| self.at(n).is_some_and(is_end))
            };
            let mut many = slots[at..].iter().take_while(goes_on).count();
            if slots[at..at + many].iter().all(helped) {
                many = 0;
            }
            let mates = if many > 0 { 0 } else { slots[at..].iter().take_while(|it| helped(it)).count() };
            let live = slots[at..at + mates].iter().filter_map(|it| self.at(it.n)).filter(|i| is_live(i)).count();
            // Who was sent has one line, and so have those that are done: it says how many, and opens into them.
            if (live > 0 || mates > 1) && away(slots[at].n).is_none_or(|it| !self.is_away(slots[at].n, &it)) {
                let all: Vec<&Item> = slots[at..at + mates].iter().filter_map(|it| self.at(it.n)).collect();
                let open =
                    slots[at..at + mates].iter().any(|it| self.unfolded.contains(&RowId { part: Part::Rest, ..it.id }));
                let took = |i: &Item| if let Body::Call(call) = &i.body { call.took.unwrap_or(0) } else { 0 };
                let (began, ended) = (all.iter().map(|i| i.at).min(), all.iter().map(|i| i.at + took(i)).max());
                let ends = Ends::of(all.iter().map(|i| match &i.body {
                    Body::Call(call) if call.result == words::ASIDE => (Fares::Aside, true),
                    Body::Call(call) if was_stopped(call) => (Fares::Stopped { failed: false }, true),
                    _ if went_wrong(i) => (Fares::Stopped { failed: true }, true),
                    _ => (Fares::Done, true),
                }));
                let about = if live > 0 {
                    // Those of them that are done are steps by now, and were sent all the same.
                    let sent = words::were_sent(self.sent_with(slots[at].n).max(mates));
                    // Nobody has to wait for the others to hear that.
                    let failed = all.iter().filter(|i| self.wrong.contains(&i.id)).count();
                    let ends = Ends { failed, ..Ends::default() };
                    ends.broke().map_or(sent.clone(), |it| format!("{sent}, {it}"))
                } else {
                    words::helped(ends, ended.zip(began).map_or(0, |(ended, began)| ended - began))
                };
                let rest = Made::Rest {
                    steps: mates,
                    kinds: vec![all.iter().find(|i| is_live(i)).map_or(slots[at].n, |i| i.n)],
                    reads: vec![],
                    about,
                    open,
                };
                let id = RowId { part: Part::Rest, ..slots[at].id };
                let slot = Slot { order: HEAD, id, version: version(id, Some(&rest)), ..slots[at] };
                slots.splice(at..if open { at } else { at + mates }, [slot]);
                rests.push((id, rest));
                at += 1 + if open { mates } else { 0 };
                continue;
            }
            if away(slots[at].n).is_some_and(|it| slots[at].n <= it.last) {
                at += many.max(1);
                continue;
            }
            if many == 0 {
                at += 1;
                continue;
            }
            let steps: Vec<Step> = slots[at..at + many].iter().map(|slot| (*slot, items(slot))).collect();
            let first = steps[0].0;
            let (new, mut under) = self.activity(first, &steps, &version);
            let len = new.len();
            rests.append(&mut under);
            slots.splice(at..at + many, new);
            at += len;
        }
        rests
    }

    /// From the words before these places up to the next ones: one head, and what stands under it.
    fn under_head(&self, first: u64, last: u64) -> (u64, u64) {
        if self.nova {
            return (first, last);
        }
        let from = (self.from()..first.min(self.end())).rev().map_while(|n| self.at(n));
        // Where nothing was said before them, all of the turn up to there is one piece.
        let (mut whole, mut from) = (first, from.take_while(|i| !is_end(i)));
        let from = from.by_ref().inspect(|i| whole = i.n).find(|i| self.parts_heads(i)).map_or(whole, |i| i.n);
        let to = (last.saturating_add(1)..self.end()).map_while(|n| self.at(n));
        let to = to.take_while(|i| !self.parts_heads(i)).last().map_or(last, |i| i.n);
        (from, to)
    }

    /// What stands under a head ends here, or begins.
    fn parts_heads(&self, i: &Item) -> bool {
        is_end(i) || !self.hides(i) && (matches!(i.body, Body::Words { .. }) || is_said_by_a_person(i))
    }

    /// What the agent says before it begins with something stands over it as its head, and says what came of it. Nova never makes
    /// one up: where nothing was said the steps stand by themselves.
    fn heads(&self, slots: &mut Vec<Slot>, version: impl Fn(RowId, &Made) -> u32) -> Vec<(RowId, Made)> {
        let (away, opened) = (self.aways(), self.turns_opened());
        let mut heads = vec![];
        if self.nova {
            return heads;
        }
        let its = |slot: &Slot| self.at(slot.n).filter(|i| i.id == slot.id.item && slot.id.part == Part::Item);
        let words = |slot: &Slot| {
            let item = its(slot).filter(|_| slot.inside == 0)?;
            if let Body::Words { text, .. } = &item.body { Some((item, &**text)) } else { None }
        };
        // Who helps stands in it, too, as a line of theirs or all of them in one.
        let helps = |slot: &Slot| {
            matches!(slot.id.part, Part::Rest | Part::Job)
                || its(slot).is_some_and(|i| tool_of(i) == Some(&Tool::Agent))
        };
        let mut at = 0;
        while at < slots.len() {
            let Some((item, text)) = words(&slots[at]).filter(|it| away(it.0.n).is_none()) else {
                at += 1;
                continue;
            };
            let mut behind = (item.n + 1..self.end()).map_while(|n| self.at(n));
            let until = behind.find(|i| self.parts_heads(i)).map_or(u64::MAX, |i| i.n);
            let to = slots.iter().skip(at + 1).position(|it| it.n >= until).map_or(slots.len(), |more| at + 1 + more);
            let in_it = |it: &Slot| it.inside > 0 || helps(it);
            let Some(cut) = nova_model::heads_what_comes(text).filter(|_| slots[at + 1..to].iter().any(in_it)) else {
                at = to;
                continue;
            };
            let next = (item.n + 1..until.min(self.end())).filter_map(|n| self.at(n));
            let steps: Vec<_> = next.filter(|i| self.is_step(i) || has_picture(i)).collect();
            let works = steps.iter().any(|i| self.is_running(i.n));
            let id = RowId { item: item.id, part: Part::Chapter };
            // Of the one that runs, unless somebody shut it, and of each that somebody opened or reads something in.
            let goes = until > self.chapter && opened(item.n).is_none() || self.is_read(item.n + 1, until, true);
            let by_hand = self.unfolded.contains(&id);
            let open = by_hand || goes && !self.shut.contains(&id);
            // Who still helps stands there also when it folds by itself, and a block of them has a line of its own for its end.
            let on = |it: &Slot| it.id.part == Part::Job || helps(it) && self.at(it.n).is_some_and(is_live);
            let helps_on = |it: &Slot| !self.shut.contains(&id) && on(it);
            let (wrong, figure, changes) = crate::story::came_of(&steps, &self.wrong);
            // What failed is said once: by what is shut over it, or where it stands. What came of it is said when it is over and
            // folds, for until then each of its steps says so (#755, number 182).
            let says_so = if wrong { !open } else { !works && (!open || by_hand) };
            let (figure, changes) = if says_so { (figure, changes) } else { (String::new(), None) };
            let says = text[cut..].trim_end().to_owned();
            let head = Made::Head { says, works, wrong, figure, changes, open };
            let slot = Slot { order: slots[at].order + 1, id, version: version(id, &head), ..slots[at] };
            heads.push((id, head));
            let mut new = vec![];
            if !text[..cut].trim().is_empty() {
                let made = Made::Before(cut);
                new.push(Slot { version: version(slots[at].id, &made), ..slots[at] });
                heads.push((slots[at].id, made));
            }
            new.push(slot);
            let under = slots[at + 1..to].iter().filter(|it| open || !in_it(it) || helps_on(it));
            // What others wrote meanwhile stands between the steps, at their edge.
            let passed = |it: &Slot| self.of(it).is_some_and(|i| self.talks.has(i.n));
            new.extend(under.map(|it| Slot { headed: in_it(it) || open && passed(it), ..*it }));
            let len = new.len();
            slots.splice(at..to, new);
            at += len;
        }
        heads
    }

    /// What failed among these places and nothing put right: "1 failed", or nothing.
    fn failed(&self, places: std::ops::Range<u64>, is: impl Fn(&Item) -> bool) -> String {
        let steps: Vec<_> = places.filter_map(|n| self.at(n)).filter(|i| is(i)).collect();
        self.failed_of(&steps)
    }

    fn failed_of(&self, steps: &[&Item]) -> String {
        Some(crate::story::came_of(steps, &self.wrong)).filter(|it| it.0).map_or_else(String::new, |it| it.1)
    }

    /// How many lines of the part that goes on stand over this one of them, or over the words that came after them: these can be its
    /// answer, and until they are the head of what it does next nobody knows.
    pub(crate) fn goes_on_under(&self, row: usize) -> Option<(usize, u64)> {
        // Who was sent to help has a line among them.
        let helps = |it: &Slot| self.of(it).is_some_and(|i| starts(i) || tool_of(i) == Some(&Tool::Agent));
        let is = |it: &&Slot| it.inside == 2 || helps(it);
        let last = self.slots.get(row).filter(|_| !self.nova)?;
        // Over, it stands as it stood until all of it goes into its line.
        if self.turn_of(last.n).is_some_and(|(_, end)| end < self.stands) {
            return None;
        }
        let first = self.before(last.n).last().map_or(last.n, |i| i.n);
        let over = self.slots[..row].iter().rev().take_while(is).count();
        let words = || over > 0 && self.item(last.id.item).is_some_and(|it| matches!(it.body, Body::Words { .. }));
        (is(&last) || words()).then_some((over, first))
    }

    /// Which of the steps of the part that goes on stand in sight: the last three, and what still runs over them. `steps`: the place of
    /// each, whether it runs and whether it failed. Each stands for a second at least. So when many come at once the next ones wait until
    /// one of those has had its time, and come by their order, at the bottom. What still runs then, and the last that failed, comes first.
    fn stays_in_sight(&self, InSight { last, failed, .. }: &mut InSight, steps: &[(u64, bool, bool)]) {
        let now = self.clock;
        last.retain(|it| steps.binary_search_by_key(&it.0, |step| step.0).is_ok());
        // Who opens a talk in the middle of a turn finds them there.
        let since = if last.is_empty() && steps.len() > LAST { 0 } else { now };
        let over = steps.len().saturating_sub(LAST);
        // Nobody has seen it, and what came after it does not take its place.
        failed.take_if(|n| !steps.iter().any(|it| it.0 == *n && it.2));
        let runs = steps[..over].iter().filter(|it| it.1 || *failed == Some(it.0));
        let wanted: Vec<u64> = runs.chain(&steps[over..]).map(|it| it.0).collect();
        // A clock that was set back would hold them until it has caught up.
        last.retain(|it| wanted.contains(&it.0) || (0..STANDS).contains(&(now - it.1)));
        for n in &wanted {
            // What runs over the last three has a place beside theirs, once it has stood in one of them.
            let beside = |it: &&(u64, bool, bool)| it.1 && last.iter().any(|last| last.0 == it.0);
            let places = LAST + steps[..over].iter().filter(beside).count();
            if last.len() < places && last.iter().all(|it| it.0 != *n) {
                last.push((*n, since));
            }
        }
        let newest = last.iter().map(|it| it.0).max().unwrap_or(0);
        *failed = steps.iter().filter(|it| it.2 && it.0 > newest).map(|it| it.0).next_back();
        let waits = last.iter().filter(|it| !wanted.contains(&it.0)).map(|it| it.1 + STANDS);
        self.folds_at.set(waits.min());
    }

    /// Of what is done in a chapter of a turn that stands the last few lines stay, and all before them is one line over them. Of one
    /// that is over, and that nothing was said before, all is one line: it has no head to go under.
    fn folds_lines(&self, slots: &mut Vec<Slot>, version: impl Fn(RowId, &Made) -> u32) -> Vec<(RowId, Made)> {
        let (away, opened) = (self.aways(), self.turns_opened());
        let mut made = vec![];
        if self.nova {
            return made;
        }
        // The lines of each chapter: where they are among the slots, and the places of what they say.
        let mut chapters: Vec<(u64, Vec<(usize, u64)>)> = vec![];
        let (mut from, mut parts) = (0, None);
        // Those that were sent together stand under their own line when that is open, also the one of them that is done.
        let mut under = false;
        let helps = |slot: &Slot| self.of(slot).and_then(tool_of) == Some(&Tool::Agent);
        for (at, slot) in slots.iter().enumerate() {
            under = helps(slot) && (under || slot.id.part == Part::Rest);
            if under || slot.inside != 2 {
                continue;
            }
            let Some(n) = self.of(slot).map(|i| i.n) else { continue };
            if chapters.is_empty() || (from..n).any(|n| self.at(n).is_some_and(|i| self.parts_heads(i))) {
                parts = Some(self.chapter_of(n)).filter(|_| away(n).is_none());
                parts.into_iter().for_each(|first| chapters.push((first, vec![])));
            }
            from = n;
            if let (Some(_), Some(chapter)) = (parts, chapters.last_mut()) {
                chapter.1.push((at, n));
            }
        }
        self.lines_went.set(0);
        // Only those of the chapters that are looked at here: nothing is known of the others, and they stand as they stood.
        self.lines_of_one.borrow_mut().retain(|line, _| self.item(line.item).is_some());
        self.bunched.borrow_mut().retain(|line, _| self.item(line.item).is_some());
        let mut in_sight = self.in_sight.borrow_mut();
        // Also in the turns before: a hand that comes there would take lines out of theirs again.
        in_sight.retain(|first, _| *first >= self.from());
        // In a turn without a word before its steps nothing holds them but the line of the turn itself.
        let mut parts_of = HashMap::<u64, usize>::new();
        chapters.iter().filter_map(|it| opened(it.0)).for_each(|end| *parts_of.entry(end).or_default() += 1);
        for (first, lines) in chapters.into_iter().rev() {
            let until = (first..self.end()).find(|n| self.at(*n).is_some_and(|i| self.parts_heads(i)));
            let until = until.unwrap_or(self.end());
            let here = |line: &RowId| self.item(line.item).is_some_and(|i| (first..until).contains(&i.n));
            self.lines_of_one.borrow_mut().retain(|line, _| !here(line));
            // What each line says, and up to where among the slots it stands with what is open under it.
            let ends = lines.iter().skip(1).map(|it| it.1).chain([until]);
            // A helper that was sent has a line of its own, and works on when the step before it is long done.
            let sent = |n: u64, end: u64| (n + 1..end).find(|n| self.at(*n).and_then(tool_of) == Some(&Tool::Agent));
            let lines: Vec<_> =
                lines.iter().zip(ends).map(|((at, n), end)| (*at, *n..sent(*n, end).unwrap_or(end))).collect();
            let is = |places: &std::ops::Range<u64>, is: &dyn Fn(&Item) -> bool| {
                places.clone().filter_map(|n| self.at(n)).any(is)
            };
            let headed = first.checked_sub(1).and_then(|n| self.at(n)).is_some_and(
                |i| matches!(&i.body, Body::Words { text, .. } if nova_model::heads_what_comes(text).is_some()),
            );
            let past = RowId { item: slots[lines[0].0].id.item, part: Part::Past };
            // Where something in it is open the line stays as it was, and only who opens the head has all of them.
            let head = first.checked_sub(1).and_then(|n| self.at(n)).map(|i| RowId { item: i.id, part: Part::Chapter });
            let (by_hand, read) =
                (head.is_some_and(|it| self.unfolded.contains(&it)), self.is_read(first, until, false));
            let opened = opened(first);
            let goes_on = until > self.chapter && opened.is_none();
            // One that was opened later shows all of them.
            // Thoughts alone have no line that counts them.
            let thinks = || opened.is_some() && lines.iter().all(|it| !is(&it.1, &|i| !crate::story::is_thought(i)));
            let whole = !goes_on
                && !self.is_open(past)
                && (opened.is_some_and(|end| parts_of[&end] == 1) || headed && (by_hand || !read) || thinks());
            let sight = in_sight.entry(first).or_default();
            // A thought and what it looks at have the place of the newest line, and the next step takes that. So does who was sent.
            let quiet = |places: &std::ops::Range<u64>| {
                is(&(places.start..places.start + 1), &|i| {
                    crate::story::is_thought(i) || has_picture(i) || is_looking(i)
                })
            };
            if goes_on {
                let steps = lines.iter().filter(|it| !quiet(&it.1)).map(|it| {
                    let bad = |i: &Item| self.wrong.contains(&i.id) || crate::story::failed(i);
                    (it.1.start, is(&it.1, &is_live), is(&it.1, &bad))
                });
                self.stays_in_sight(sight, &steps.collect::<Vec<_>>());
            } else {
                (sight.last, sight.failed) = (vec![], None);
            }
            // What somebody opened stays, also when all around it folds. In the line that is open it stands already.
            let shows = self.is_open(past);
            let beside = |n| self.at(n).is_some_and(|i| self.beside.contains(&i.id));
            // What came after the newest of them waits for its place, and nobody sees it until then: in the line that counts it would stand
            // over those that are older, and come down from there.
            let newest = sight.last.iter().map(|it| it.0).max();
            let waits = |it: &&(usize, std::ops::Range<u64>)| {
                goes_on && !quiet(&it.1) && newest.is_some_and(|n| it.1.start > n)
            };
            let unseen = lines.iter().find(waits).map_or(u64::MAX, |it| it.1.start);
            let mut lines = lines;
            let mut waiting = vec![];
            lines.retain(|(at, places)| {
                let seen = places.start < unseen
                    || is(places, &crate::story::is_not_let)
                    || self.is_read(places.start, places.end, false)
                    || self.shut_at.iter().any(|n| places.contains(n));
                waiting.extend(Some(*at).filter(|_| !seen));
                seen
            });
            for at in waiting.into_iter().rev() {
                let many = 1 + slots[at + 1..].iter().take_while(|it| it.inside > 2).count();
                slots.drain(at..at + many);
                lines.iter_mut().filter(|it| it.0 > at).for_each(|it| it.0 -= many);
            }
            let newest = lines.iter().rfind(|it| it.1.start < unseen);
            let newest = newest.filter(|it| goes_on && it.1.end >= until.min(unseen)).map(|it| it.1.start);
            let stays = |places: &std::ops::Range<u64>| {
                let n = places.start;
                whole
                    || if goes_on && !quiet(places) {
                        sight.last.iter().any(|it| it.0 == n)
                    } else {
                        newest == Some(n) || is(places, &is_live)
                    }
                    || is(places, &crate::story::is_not_let)
                    || if shows {
                        beside(n)
                    } else {
                        self.is_read(n, places.end, false) || self.shut_at.iter().any(|n| places.contains(n))
                    }
                    || {
                        // "Never under a hand", and it does so when that is over.
                        let held = self.hand.is_some_and(|hand| n >= hand) && sight.all.contains(&n);
                        self.holds_up.set(self.holds_up.get() || held);
                        held
                    }
            };
            if whole && (by_hand || opened.is_some()) {
                made.extend(self.bunches(slots, &lines, &version));
                sight.all.clear();
                continue;
            }
            let (stand, gone): (Vec<_>, Vec<_>) = lines.iter().partition(|it| stays(&it.1));
            sight.all = stand.iter().map(|it| it.1.start).collect();
            let its = |i: &&Item| {
                !crate::story::is_thought(i)
                    && self.shows != Some(i.n)
                    && (self.is_step(i) || has_picture(i))
                    && !matches!(&i.body, Body::Call(call) if call.is_in_nova() && !crate::story::failed(i))
            };
            // Each place of them once, also where the line of a message that was read later stands between two others.
            let mut places: Vec<_> = gone.iter().map(|it| it.1.clone()).collect();
            places.sort_unstable_by_key(|it| it.start);
            let mut from = first;
            let places = places.into_iter().flat_map(|it| {
                let it = it.start.max(from)..it.end.min(until);
                from = from.max(it.end);
                it
            });
            let done: Vec<_> = places.filter_map(|n| self.at(n)).filter(its).collect();
            // One line says no less than that of it would.
            if !gone.is_empty() {
                // Also of one that was shut, and goes long after those around it.
                let went = gone.iter().fold(gone.len() as u64, |all, it| all.wrapping_add(it.1.start << 16));
                self.lines_went.set(self.lines_went.get().wrapping_add(went));
            }
            if done.is_empty() {
                // Thoughts alone say nothing of what was done, and they are in the line of the first step.
                for (at, _) in gone.iter().rev() {
                    slots.remove(*at);
                }
                continue;
            }
            let (id, open) = (past, shows);
            let failed = self.failed_of(&done);
            let alone = gone.len() == 1 && done.len() == 1;
            // One alone says what its own line said.
            let one = if let [one] = done[..] { crate::deeds::step(one, &self.kept, false, false) } else { None };
            let says = one.map_or_else(|| words::activity(done.into_iter(), false), |it| it.words().to_owned());
            let (wrong, figure) = (!failed.is_empty(), if open { String::new() } else { failed });
            let line = Made::Quiet { says, wrong, figure, reads: vec![], open };
            if alone {
                self.lines_of_one.borrow_mut().insert(id, slots[gone[0].0].id);
            }
            // When many come at once those before them stand until one could read them. The line has its place over these already.
            let waits = |it: &&(usize, std::ops::Range<u64>)| {
                sight.last.iter().any(|last| last.0 == it.1.start) && !self.is_read(it.1.start, it.1.end, false)
            };
            let at = lines.iter().take_while(|it| it.0 < gone[0].0).find(waits).map_or(gone[0].0, |it| it.0);
            let slot = Slot { id, version: version(id, &line), inside: 2, ..slots[at] };
            made.push((id, line));
            if open {
                // They stand under it, each a place further.
                let same = slots[at..].iter_mut().take_while(|it| it.n == slot.n && it.inside > 0);
                same.for_each(|it| it.order += 1);
            } else {
                for (at, _) in gone.iter().rev() {
                    let under = slots[at + 1..].iter().take_while(|it| it.inside > 2).count();
                    slots.drain(*at..=at + under);
                }
                if at < gone[0].0 {
                    let same = slots[at..].iter_mut().take_while(|it| it.n == slot.n && it.inside > 0);
                    same.for_each(|it| it.order += 1);
                }
            }
            slots.insert(at, slot);
        }
        made
    }

    /// In a part that somebody opened three or more of a kind in a row are one line, "Read 5 files", which opens into them. What failed
    /// and what the tests say stands for itself. `lines`: where each step is among the slots, and its places.
    fn bunches(
        &self,
        slots: &mut Vec<Slot>,
        lines: &[(usize, std::ops::Range<u64>)],
        version: impl Fn(RowId, &Made) -> u32,
    ) -> Vec<(RowId, Made)> {
        let kind = |n: u64| {
            let item = self.at(n).filter(|i| self.is_step(i) && !is_live(i) && !has_picture(i))?;
            let says = crate::deeds::step(item, &self.kept, self.wrong.contains(&item.id), false)?;
            tool_of(item).filter(|_| says.wrong.is_empty() && says.came.is_empty())
        };
        let mut made = vec![];
        let mut end = lines.len();
        while let Some(last) = end.checked_sub(1) {
            let of = kind(lines[last].1.start);
            let same = |n: u64| of.zip(kind(n)).is_some_and(|(a, b)| words::is_same(a, b));
            // What stands between two of them, as a thought or who helps, parts them.
            let next =
                |at: usize| slots[lines[at].0 + 1..].iter().take_while(|it| it.inside > 2).count() + lines[at].0 + 1;
            let many =
                (0..last).rev().take_while(|at| same(lines[*at].1.start) && next(*at) == lines[*at + 1].0).count();
            let from = last - many;
            end = from;
            if many + 1 < BUNCH {
                continue;
            }
            let at = lines[from].0;
            let id = RowId { part: Part::Bunch, ..slots[at].id };
            let all: Vec<&Item> = lines[from..=last].iter().filter_map(|it| self.at(it.1.start)).collect();
            // A step that somebody opened is never out of sight.
            let open = self.is_open(id) || all.iter().any(|i| self.is_open(RowId { item: i.id, part: Part::Live }));
            let says = words::activity(all.iter().copied(), true);
            let reads = crate::story::small(&all, open);
            let line = Made::Quiet { says, wrong: false, figure: String::new(), reads, open };
            self.bunched.borrow_mut().insert(id, all.iter().map(|i| i.id).collect());
            let slot = Slot { id, version: version(id, &line), ..slots[at] };
            if open {
                let same = slots[at..].iter_mut().take_while(|it| it.n == slot.n && it.inside > 0);
                same.for_each(|it| it.order += 1);
                slots.insert(at, slot);
            } else {
                slots.splice(at..next(last), [slot]);
            }
            made.push((id, line));
        }
        made
    }

    /// Steps that stand together, where the `first` of them stood, as they stand in a turn that is over.
    fn activity(
        &self,
        first: Slot,
        steps: &[Step],
        version: &impl Fn(RowId, Option<&Made>) -> u32,
    ) -> (Vec<Slot>, Vec<(RowId, Made)>) {
        let mut all: Vec<_> = steps.iter().flat_map(|it| it.1.iter().copied()).collect();
        all.sort_by_key(|i| i.n);
        let mut told = vec![];
        self.goes(&all, &mut told);
        told.sort_by_key(|it| (it.n, it.order));
        let slot = |(order, it): (u32, &Told)| {
            let version = version(it.id, it.made.as_ref());
            Slot { n: first.n, order, id: it.id, version, inside: it.inside, headed: false }
        };
        let new = (HEAD..).zip(&told).map(slot).collect();
        (new, told.into_iter().filter_map(|it| Some((it.id, it.made?))).collect())
    }

    /// Its words are not in the talk: they are in the list there, or in the box again.
    fn is_at_the_box(&self, item: &Item) -> bool {
        self.listed.contains(&item.id) || !self.nova && was_taken_back(item)
    }

    /// What waits at the box. The first of a turn is no such one: it stands in the talk from the press on.
    fn lists(&self, runs: bool, goes: Option<ItemId>) -> Vec<ItemId> {
        if self.nova {
            return vec![];
        }
        let mut all: Vec<&Item> = self.unread.iter().filter_map(|n| self.at(*n)).collect();
        let held = all.iter().any(|i| self.waiting.holds(i.id));
        let waits = runs || held;
        let goes = goes.filter(|_| !waits);
        all.retain(|i| Some(i.id) != goes);
        // What is in the turn is read first, wherever it was said.
        all.sort_by_key(|i| (!crate::acts::is_there(i), self.waiting.place(i.id)));
        let mut all: Vec<_> = all.into_iter().map(|i| i.id).collect();
        let more = self.typed.iter().filter(|it| !matches!(it.state, State::Refused(_)));
        let more = more.filter(|it| self.item(it.item.id).is_none() && is_mine_unread(&it.item)).map(|it| it.item.id);
        // With nothing before it the first of these begins the turn.
        let begins = !waits && goes.is_none() && all.is_empty();
        all.extend(more.skip(usize::from(begins)));
        all
    }

    /// The command that does not make way for what was said.
    pub(crate) fn keeps_waiting(&self) -> Option<&nova_model::Call> {
        match &self.item(self.hears.after?)?.body {
            Body::Call(call) => Some(call),
            _ => None,
        }
    }

    /// The command that runs before what waits.
    pub(crate) fn holding(&self) -> Option<&nova_model::Call> {
        match &self.item(self.holds?)?.body {
            Body::Call(call) => Some(call),
            _ => None,
        }
    }

    pub(crate) fn listed(&self) -> &[ItemId] {
        &self.listed
    }

    pub(crate) fn typed_here(&self, id: ItemId) -> Option<&Typed> {
        self.typed.iter().find(|it| it.item.id == id)
    }

    /// As its row says. Whether what stands at the box has to be drawn again.
    pub(crate) fn waits(&mut self, waiting: &nova_model::Waiting) -> bool {
        if self.waiting != *waiting {
            self.waiting.clone_from(waiting);
            let held = waiting.held.as_ref().and_then(|it| self.item(it.item)).map(|i| i.n);
            self.unread.extend(held);
            self.refresh(u64::MAX, u64::MAX, &[], &[]);
            self.relisted = true;
        }
        std::mem::take(&mut self.relisted)
    }

    /// A turn has begun, so what the person says now is not what begins it.
    pub(crate) fn has_turn(&self) -> bool {
        self.runs
    }

    /// What the person said into the turn that runs or behind it and nobody has read, the last first.
    pub(crate) fn unread(&self) -> Vec<ItemId> {
        let is = |i: &&Item| match &i.body {
            Body::Said(it) => it.by == Who::Me && is_unread(i),
            _ => false,
        };
        // The message that is to begin the turn is stopped with it.
        if !self.runs {
            return vec![];
        }
        let mut all: BTreeSet<_> = self.turn().filter(is).map(|i| (i.n, i.id)).collect();
        all.extend(self.unread.iter().filter_map(|n| Some((*n, self.at(*n)?.id))));
        all.into_iter().rev().map(|it| it.1).collect()
    }

    /// Since when somebody waits for the command that runs, to be read after it. The clock of its computer can be ahead of
    /// this one, so from the first look on this one counts.
    pub(crate) fn holds_up(&mut self, works: bool, now: Ms) {
        let held = || {
            let command = self.item(self.holds.filter(|_| works)?)?;
            let first = self.turn().filter(|i| is_unread(i)).map(|i| i.at).min()?;
            Some((command.id, first.max(command.at).min(now)))
        };
        let held = held();
        self.held = held.map(|it| self.held.filter(|was| was.0 == it.0).unwrap_or(it));
    }

    /// These did not get to their end, and that is decided: their calls are neither done nor failed from now on, in every line
    /// and every count of this talk. One that works again has back what its program said.
    pub(crate) fn sets_aside(&mut self, who: &BTreeSet<ThingId>) {
        if who.is_empty() && self.aside.is_empty() {
            return;
        }
        let mut dirty = vec![];
        for item in self.items.iter_mut() {
            let Body::Call(call) = &mut item.body else { continue };
            let Some(helper) = call.helper else { continue };
            let is = call.result == words::ASIDE;
            if !who.contains(&helper) {
                if let Some(was) = self.aside.remove(&item.id).filter(|_| is) {
                    (call.state, call.result) = was;
                    dirty.push(item.n);
                }
            } else if !is && call.state != CallState::Running {
                let result = std::mem::replace(&mut call.result, words::ASIDE.into());
                self.aside.insert(item.id, (std::mem::replace(&mut call.state, CallState::CutOff), result));
                dirty.push(item.n);
            }
        }
        dirty.into_iter().for_each(|n| self.refresh(n, n, &[n], &[]));
    }

    /// Every row that says when it is read is another one when that is.
    pub(crate) fn hears(&mut self, hears: Hears) {
        if std::mem::replace(&mut self.hears, hears) == hears {
            return;
        }
        let unread: Vec<_> = self.items.iter().filter(|i| is_unread(i)).map(|i| i.id).collect();
        unread.into_iter().for_each(|id| self.touch(id));
        let typed: Vec<_> = self.typed.iter().map(|it| it.item.id).collect();
        self.refresh(u64::MAX, u64::MAX, &[], &typed);
    }

    /// The first message that waits, when nothing before it is at work.
    fn goes_out(&self) -> Option<ItemId> {
        let waits = |i: &&Item| matches!(&i.body, Body::Said(it) if it.sent == Sent::Waiting);
        // From the last to the first, and of two at one place the older one goes.
        let behind = self.unread.iter().filter_map(|n| self.at(*n));
        let first = self.turn().chain(behind).filter(waits).min_by_key(|i| (self.waiting.place(i.id), i.n))?;
        // One from behind a turn that is over is in the list, and goes from there.
        self.turn().find(|i| i.id == first.id)?;
        self.before(first.n).all(|i| i.run.is_none()).then_some(first.id)
    }

    /// Since when the agent was at the work that begins at `n`: from what stands before it on. Between two turns it was at
    /// nothing.
    /// When the turn began that this is in.
    pub(crate) fn turn_began(&self, n: u64) -> Option<Ms> {
        let first = self.turn_of(n)?.0;
        self.at_it_since(first).or_else(|| Some(self.at(first)?.at))
    }

    /// How long the turn went on that ends here, from its first message on. One clock, wherever that is said.
    pub(crate) fn took(&self, end: &Item) -> Ms {
        let Body::Ended(ended) = &end.body else { return 0 };
        if ended.took > 0 { ended.took } else { self.turn_began(end.n).map_or(0, |began| end.at - began) }
    }

    /// What it did before its last words, as the line says it that counts steps while it works.
    fn sums_up(&self, away: &Away) -> String {
        let all = || (away.first..=away.last).filter_map(|n| self.at(n));
        let steps: Vec<_> =
            all().filter(|i| matches!(i.body, Body::Call(_) | Body::Did(_)) && !still_helps(i)).collect();
        if steps.is_empty() {
            return words::work(all());
        }
        let says = crate::deeds::quiet(&steps, false, &self.kept).0;
        // Where nothing has a name they are not more of anything.
        let alone = says.starts_with(|c: char| c.is_ascii_digit()) && !says.contains(" and ");
        if alone { says.replacen(" more step", " step", 1) } else { says }
    }

    /// It did something in the turn that ends here, and did not only think and speak.
    pub(crate) fn worked(&self, end: &Item) -> bool {
        // Several that help are a block of their own and no steps.
        let helps = |i: &Item| !self.nova && starts(i);
        self.before(end.n).any(|i| !crate::story::is_thought(i) && (self.is_step(i) || has_picture(i) || helps(i)))
    }

    /// How the turn ended that ends here, with what the last run of its tests said.
    pub(crate) fn outcome(&self, end: &Item) -> Option<Close> {
        let Body::Ended(ended) = &end.body else { return None };
        let (fails, tests) = self.last_tests(end).unwrap_or_default();
        // The line of its work says how long it took, or will in a moment.
        let took = Some(self.took(end)).filter(|_| !self.folds_away(end.n));
        let (is, says) = match ended.why {
            Why::Done if ended.gave_up.is_some() => words::gave_up(took),
            _ => words::outcome(&ended.why, took, fails)?,
        };
        Some(Close { is, says, tests })
    }

    fn at_it_since(&self, n: u64) -> Option<Ms> {
        let before = self.at(n.checked_sub(1)?)?;
        (!matches!(before.body, Body::Ended(_))).then_some(before.at)
    }

    /// Since when somebody else is to go on, who has shown nothing yet.
    pub fn handed_on(&self) -> Option<Ms> {
        self.items.back().filter(|i| matches!(&i.body, Body::Ended(it) if it.goes_on.is_some())).map(|i| i.at)
    }

    /// What it does this moment and since when, in the turn that runs: what comes, what runs, or that nothing is said. In
    /// Nova's own talk the last step stands until there is another one, so that the line changes only for something new.
    /// Nothing once its end stands here, unless something that was said meanwhile comes next.
    pub fn now(&self) -> Option<(Ms, String)> {
        let last = self.items.back().filter(|i| !is_end(i) || self.said_last(true))?;
        // What is said meanwhile, or noted by Nova, stands last and is nothing that the agent does.
        let came = self.turn().find(|i| {
            !matches!(i.body, Body::Said(_) | Body::Note(_) | Body::Compacted(_) | Body::Shared(_) | Body::Speaks(_))
        });
        let idle = if came.is_some() { words::AT_WORK_BEFORE } else { words::WAITS };
        if self.nova {
            let words = |i: &&Item| matches!(i.body, Body::Words { .. });
            let step = self.turn().take_while(|i| !words(i)).find_map(|i| Some((i.at, words::small(i)?)));
            return Some(step.unwrap_or_else(|| {
                let writes = matches!(came.map(|i| &i.body), Some(Body::Words { done: false, .. }));
                let since = self.began().filter(|_| writes).unwrap_or(came.unwrap_or(last).at);
                (since, if writes { words::WRITES } else { idle }.into())
            }));
        }
        // What runs on behind it has a line of its own, and it does not wait for that.
        let runs = self.turn().filter_map(|i| match &i.body {
            Body::Call(call) if call.state == CallState::Running && !call.behind => Some(call),
            _ => None,
        });
        let mut runs: Vec<_> = runs.collect();
        runs.reverse();
        // Its line in the talk says what it does. Only who reads further up does not see that one, unless it is open there (#755, number
        // 182).
        let newest = self.turn().find(|i| self.is_step(i));
        let open = newest.is_some_and(|i| self.is_open(RowId { item: i.id, part: Part::Live }));
        let says = |call: &Call| match crate::deeds::says(call).filter(|_| self.reads_above && !open) {
            Some(says) => says,
            None => words::AT_WORK.into(),
        };
        let since = || self.began().unwrap_or(last.at);
        let Some(last) = came else {
            let sent = |i: &&Item| !matches!(&i.body, Body::Said(it) if it.sent == Sent::Waiting);
            return Some((self.turn().find(sent).unwrap_or(last).at, idle.into()));
        };
        Some(match (&last.body, runs.last()) {
            // The time of the turn goes on until its end, and does not begin again with the answer.
            (Body::Words { done: false, .. }, _) => (since(), words::WRITES.into()),
            (Body::Thought { took: None, .. }, _) => (last.at, words::THINKING.into()),
            (_, Some(call)) => (since(), says(call)),
            // Its hand is on a page or in a program.
            (Body::Did(_), None) if is_looking(last) => (since(), words::AT_WORK.into()),
            // What the last step was for stays until something else is said, so the line does not jump between two of them.
            (Body::Call(call), None) if !call.behind && call.tool != Tool::Agent => {
                // Of several that ran side by side it is the one that ended last: its words stood there.
                let mut newest = (last.at + call.took.unwrap_or(0), call);
                for i in self.turn().skip_while(|i| i.id != last.id).take(SIDE_BY_SIDE) {
                    let Body::Call(call) = &i.body else { break };
                    let ended = i.at + call.took.unwrap_or(0);
                    if !call.behind && call.tool != Tool::Agent && ended > newest.0 {
                        newest = (ended, call);
                    }
                }
                (since(), says(newest.1))
            }
            (Body::Call(call), None) => (last.at + call.took.unwrap_or(0), idle.into()),
            // Never the name of another session, which its line in the talk has (#753, number 204).
            (Body::Did(did), None) if self.reads_above && matches!(did.what, What::Told | What::Asked) => {
                (since(), words::SENDS.into())
            }
            (Body::Did(did), None) if did.no.is_none() && !starts(last) => (since(), words::AT_WORK.into()),
            (Body::Thought { took, .. }, None) => (last.at + took.unwrap_or(0), idle.into()),
            _ => (last.at, idle.into()),
        })
    }

    /// The call that started this helper, as long as it goes on.
    pub fn asked(&self, helper: ThingId) -> Option<ItemId> {
        let is = |i: &&Item| matches!(&i.body, Body::Call(call) if call.helper == Some(helper) && call.state == CallState::Running);
        self.newest().find(is).map(|i| i.id)
    }

    /// Its agent hears nothing until this helper is done: it did not send it to work behind the turn.
    pub fn stands_still_for(&self, helper: ThingId) -> bool {
        self.asked(helper)
            .and_then(|id| self.item(id))
            .is_some_and(|it| matches!(&it.body, Body::Call(call) if !call.behind))
    }

    /// Whether the call that sent this helper is loaded here, however it stands.
    pub fn sent_it(&self, helper: ThingId) -> bool {
        self.items.iter().any(|i| matches!(&i.body, Body::Call(call) if call.helper == Some(helper)))
    }

    /// Something runs in its turn, or comes.
    pub fn has_in_hand(&self) -> bool {
        self.turn().any(|i| match &i.body {
            Body::Call(call) => call.state == CallState::Running && !call.behind,
            Body::Words { done, .. } => !done,
            Body::Thought { took, .. } => took.is_none(),
            _ => false,
        })
    }

    /// Nothing runs in its turn but those it asked.
    pub fn only_asks(&self) -> bool {
        let runs = |i: &&Item| matches!(&i.body, Body::Call(call) if call.state == CallState::Running && !call.behind);
        let comes = matches!(
            self.items.back().map(|i| &i.body),
            Some(Body::Words { done: false, .. } | Body::Thought { took: None, .. })
        );
        let mut all = self.turn().filter(runs).peekable();
        !comes && all.peek().is_some() && all.all(|i| matches!(&i.body, Body::Call(call) if call.tool == Tool::Agent))
    }

    /// Between two steps of its own. After one that sent somebody it waits, whether its program says so or not.
    pub fn goes_on(&self) -> bool {
        let last = self
            .turn()
            .find(|i| !matches!(i.body, Body::Said(_) | Body::Note(_) | Body::Compacted(_) | Body::Shared(_)));
        last.is_some_and(|i| match &i.body {
            Body::Call(call) => call.tool != Tool::Agent && !call.behind,
            Body::Did(did) => did.what != What::Helper,
            Body::Thought { .. } => true,
            _ => false,
        })
    }

    /// All of it was asked for, and until the answer comes its last turn has no end here. One who works has none either.
    pub fn lacks_end(&self) -> bool {
        let waits = |i: &Item| matches!(i.body, Body::Said(_) | Body::Note(_) | Body::Compacted(_) | Body::Shared(_));
        self.asked != 0 && (self.items.is_empty() || self.turn().any(|i| !waits(i)))
    }

    /// How the last turn that is over ended.
    pub fn last_end(&self) -> Option<ItemId> {
        self.newest().find(|i| is_end(i)).map(|i| i.id)
    }

    /// The person stopped its last turn, and nothing began since.
    pub fn was_stopped(&self) -> bool {
        let last = self.newest().find(|i| is_end(i) || matches!(&i.body, Body::Said(it) if it.by == Who::Me));
        last.is_some_and(|i| matches!(&i.body, Body::Ended(it) if it.why == Why::Stopped))
    }

    /// The turn that runs, its newest first.
    fn turn(&self) -> impl Iterator<Item = &Item> {
        self.items.iter().rev().take_while(|i| !is_end(i))
    }

    /// The plan of the turn that runs, and when that turn began.
    pub fn plan_now(&self) -> Option<(ItemId, &Plan)> {
        self.turn().find_map(|i| if let Body::Plan(plan) = &i.body { Some((i.id, plan)) } else { None })
    }

    /// When the person began something here last.
    pub fn wished(&self) -> Option<Ms> {
        self.wish().map(|i| i.at)
    }

    /// What its helpers bring begins a turn too, and so does what is said to them.
    fn wish(&self) -> Option<&Item> {
        let mine = |i: &&Item| matches!(&i.body, Body::Said(it) if it.by == Who::Me && nova_model::to_helpers(&it.text).is_none());
        let begins = |i: &&Item| self.before(i.n).all(|it| matches!(it.body, Body::Said(_)));
        self.items.iter().rev().filter(mine).find(begins)
    }

    /// What came of the turn that goes on, until now.
    pub fn tally(&self) -> crate::story::Tally {
        crate::story::tally(self.turn())
    }

    pub fn began(&self) -> Option<Ms> {
        self.turn().last().map(|i| i.at)
    }

    /// The command that it waits for, and what that has printed until now. While it thinks, what it thinks.
    pub fn prints(&self) -> Option<(&str, &str)> {
        self.items.iter().rev().take_while(|i| !is_end(i)).find_map(|i| match &i.body {
            Body::Call(it) if it.behind => None,
            Body::Call(it) if it.tool == Tool::Run && it.state == CallState::Running && !it.out.trim().is_empty() => {
                Some((&*it.target, it.out.trim_end()))
            }
            Body::Thought { text, took: None } if !is_blank(i) => Some((words::THINKING, text.trim_end())),
            _ => None,
        })
    }

    /// What it thinks or thought last, as long as nothing newer stands in its turn: no step, also none that only runs yet, and
    /// no word. What waits to be read stands behind it, and what the person says meanwhile ends no thought.
    pub fn thinks(&self) -> Option<Thinks<'_>> {
        if self.nova {
            return None;
        }
        let waits = |i: &Item| matches!(&i.body, Body::Said(it) if it.sent == Sent::Waiting);
        let said = |i: &Item| matches!(&i.body, Body::Said(it) if it.by == Who::Me);
        let mut all =
            self.turn().filter(|i| !is_blank(i) && !waits(i) && !is_plan(i) && !matches!(i.body, Body::Plan(_)));
        let mut newest = all.next()?;
        while said(newest) {
            newest = all.next()?;
        }
        match &newest.body {
            Body::Thought { text, took: None } => {
                let open = self.is_open(RowId { item: newest.id, part: Part::Item });
                Some(Thinks { id: newest.id, text, live: true, since: newest.at, open })
            }
            _ => None,
        }
    }

    /// Helpers of its own program that it asked in the turn that runs, in that order, and before them what runs on behind
    /// it from an earlier one.
    pub fn asked_now(&self, works: bool) -> Vec<Helper> {
        let turn = if works { self.began().unwrap_or(Ms::MAX) } else { Ms::MAX };
        let call = |i: &Item| {
            let Body::Call(call) = &i.body else { return None };
            let runs = call.state == CallState::Running;
            let counts = call.behind && runs || call.tool == Tool::Agent && (i.at >= turn || works && runs);
            counts.then(|| by_call(i, call))
        };
        self.items.iter().filter_map(call).collect()
    }

    /// How the turn ended whose answer ends with this row: its last words, what it made, or the files under them.
    pub fn ended_with(&self, at: usize) -> Option<(&Item, &Ended)> {
        let words = |i: &Item| matches!(i.body, Body::Words { .. }) && !is_blank(i);
        let none = |i: &Item, part| self.made(RowId { item: i.id, part }).is_none();
        let bare = |i: &&Item| none(i, Part::Files) && none(i, Part::Saw);
        // A line of its own says how it ended, and has the rest of it at its end.
        let says = |i: &Item| matches!(self.made(RowId { item: i.id, part: Part::Item }), Some(Made::Ends(..)));
        let (slot, item, _) = self.slot_item(at)?;
        let end = match slot.id.part {
            Part::Files => item,
            Part::Saw => Some(item).filter(|i| none(i, Part::Files))?,
            Part::Made => Some(item).filter(bare).filter(|i| !says(i))?,
            Part::Item if says(item) => Some(item).filter(bare)?,
            Part::Item if words(item) => {
                let end = (item.n + 1..self.end()).filter_map(|n| self.at(n)).find(|i| words(i) || is_end(i))?;
                Some(end)
                    .filter(bare)
                    .filter(|it| !says(it))
                    .filter(|it| !matches!(&it.body, Body::Ended(it) if it.came().next().is_some()))?
            }
            _ => return None,
        };
        if let Body::Ended(it) = &end.body { Some((end, it)) } else { None }
    }

    /// All words after the last step of the turn that this item is in.
    pub fn whole_answer(&self, ends: ItemId, copy: impl Fn(&str) -> String) -> Option<String> {
        self.answer_at(self.item(ends)?.n, copy)
    }

    fn answer_at(&self, n: u64, copy: impl Fn(&str) -> String) -> Option<String> {
        let (_, end) = self.turn_of(n)?;
        let words = |i: &'_ Item| if let Body::Words { text, .. } = &i.body { Some(copy(text.trim())) } else { None };
        let mut all: Vec<_> =
            self.before(end).take_while(|i| !self.is_step(i)).filter_map(words).filter(|it| !it.is_empty()).collect();
        all.reverse();
        Some(all.join("\n\n")).filter(|it| !it.is_empty())
    }

    /// The line under the answer says the same lines of the one file that the turn changed.
    pub(crate) fn is_counted_below(&self, n: u64, changes: Changes) -> bool {
        let ends = self.turn_of(n).and_then(|it| self.at(it.1));
        let files = ends.and_then(|end| self.made(RowId { item: end.id, part: Part::Files }));
        matches!(files, Some(Made::Files(all, _)) if matches!(&all[..], [one] if (one.added, one.removed) == (changes.added, changes.removed)))
    }

    /// The steps of the turns that end here whose figures a line under the answer can say.
    fn wrote_in(&self, ends: &HashSet<u64>) -> Vec<(u64, ItemId)> {
        let steps = ends.iter().flat_map(|end| self.before(*end));
        let wrote = |i: &&Item| matches!(&i.body, Body::Call(call) if words::lines_of(call).is_some());
        steps.filter(wrote).map(|i| (i.n, i.id)).collect()
    }

    /// The places of the pictures that its agent looked at after the last change of the turn that ends here, oldest first:
    /// each file once, none that the answer shows itself, and none of a page on which one signs in.
    fn saw(&self, end: &Item) -> Vec<u64> {
        let wrote =
            |i: &&Item| matches!(&i.body, Body::Call(call) if call.tool == Tool::Write && call.changes.is_some());
        let mut shown = self.answer_at(end.n, str::to_owned).map_or_else(Vec::new, |it| words::pictures_in(&it));
        if let Body::Ended(it) = &end.body {
            shown.extend(it.came().map(str::to_owned));
        }
        let (mut all, mut paths) = (vec![], HashSet::new());
        for item in self.before(end.n).take_while(|i| !wrote(i)).filter(|i| i.run == end.run) {
            let Some(shot) = crate::row::seen(item) else { continue };
            // A file that it read, or a page of which one knows that nobody signs in there. What another tool saw may be
            // the same page under another name, and nobody says what is on it.
            // Open: a sign-in still stands here on a picture that an agent saved with its own browser and then read, and on
            // a page with its form in a closed shadow root, or with only a name or a QR code to ask for, when neither the field
            // nor the address says so (`asksIn` in `nova-pages`).
            let open = match &item.body {
                Body::Did(did) => did.sign_in == Some(false),
                Body::Call(call) => call.tool == Tool::Read && FileKind::of(&call.target) == FileKind::Picture,
                _ => false,
            };
            // Looked at once more, it is the newer one that counts.
            let new = shot.path.is_empty() || paths.insert(shot.path);
            if open && new && !shown.iter().any(|it| crate::made::leads(shot.path, it)) {
                all.push(item.n);
            }
        }
        all.reverse();
        all
    }

    /// What the turn that ends here changed, by file, in the order it was touched.
    fn files(&self, end: &Item) -> Vec<File> {
        if let Some(plan) = crate::proof::through(end) {
            return plan.files.clone();
        }
        let mut files: Vec<File> = vec![];
        let wrote = self.before(end.n).filter(|i| i.run == end.run).filter_map(|i| match &i.body {
            Body::Call(call) if call.tool == Tool::Write => Some((call, call.changes?)),
            _ => None,
        });
        let mut seen: HashMap<String, usize> = HashMap::new();
        let mut add = |path: &str, added: u32, removed: u32| {
            let at = seen.get(path).copied().unwrap_or_else(|| {
                files.push(File { path: path.into(), added: 0, removed: 0, new: false });
                seen.insert(path.into(), files.len() - 1);
                files.len() - 1
            });
            files[at].added += added;
            files[at].removed += removed;
        };
        for (call, changes) in wrote.collect::<Vec<_>>().into_iter().rev() {
            // Codex changes several with one patch, and names them only in it.
            let Some(each) = nova_model::proof::each_file(call) else {
                add(&call.target, changes.added, changes.removed);
                continue;
            };
            for (path, lines) in each {
                let many = |sign| lines.iter().filter(|it| it.starts_with(sign)).count() as u32;
                add(path, many('+'), many('-'));
            }
        }
        if let Body::Ended(end) = &end.body {
            files.extend(end.wrote.iter().cloned());
        }
        files
    }
}

#[cfg(test)]
mod storm;

#[cfg(test)]
mod tests {
    use super::*;
    use nova_model::{Did, Said, Spent, StartId};

    thread_local! {
        pub(super) static SEEN: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
        pub(super) static LOOKED: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
        pub(super) static PASSED: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    }

    fn id(n: u64) -> uuid::Uuid {
        uuid::Uuid::from_u128(u128::from(n) + 1)
    }

    fn item(n: u64, rev: u64, run: Option<u64>, body: Body) -> Item {
        Item {
            id: ItemId(id(n)),
            thing: ThingId(id(0)),
            n,
            rev,
            at: 0,
            run: run.map(|it| nova_model::RunId(id(it))),
            stands: None,
            body,
        }
    }

    fn said(sent: Sent) -> Body {
        Body::Said(Said {
            by: Who::Me,
            text: "And this".into(),
            files: vec![],
            pick: None,
            sent,
            answers: vec![],
            left_out: false,
            chosen: vec![],
        })
    }

    /// The first queued message has a run before the host replies about the next one.
    #[test]
    fn a_local_follow_up_stays_queued_as_the_previous_message_starts() {
        let mut chat = Chat::new(ThingId(id(0)), false);
        let second = item(4, 1, None, said(Sent::Waiting));
        let first = item(2, 1, None, said(Sent::Waiting));
        chat.take(vec![item(1, 1, Some(1), said(Sent::Taken)), first.clone()]);
        chat.typed(vec![Typed { item: second.clone(), state: State::Going }]);
        assert_eq!(chat.listed(), &[first.id, second.id]);
        chat.take(vec![item(3, 1, Some(1), Body::Ended(Ended::default()))]);
        assert_eq!(chat.listed(), &[first.id, second.id]);
        chat.take(vec![item(2, 2, Some(2), said(Sent::Starting))]);
        assert_eq!(chat.listed(), &[second.id], "before the engine acknowledges it");
        chat.take(vec![second.clone()]);
        assert_eq!(chat.listed(), &[second.id], "after acknowledgement");
        assert_eq!(chat.goes, None);
        chat.take(vec![item(2, 3, Some(2), said(Sent::Taken))]);
        assert_eq!(chat.listed(), &[second.id], "before the first reply");
        chat.take(vec![item(5, 1, Some(2), Body::Ended(Ended::default()))]);
        chat.take(vec![item(4, 2, Some(3), said(Sent::Starting))]);
        assert!(chat.listed().is_empty());
    }

    #[test]
    fn a_follow_up_waits_for_a_turn_started_by_another_agent() {
        let mut chat = Chat::new(ThingId(id(0)), false);
        let mut letter = said(Sent::Starting);
        let Body::Said(it) = &mut letter else { unreachable!() };
        it.by = Who::Agent(ThingId(id(99)));
        let second = item(4, 1, None, said(Sent::Waiting));
        chat.take(vec![item(1, 1, Some(1), said(Sent::Taken)), item(2, 1, Some(2), letter)]);
        chat.typed(vec![Typed { item: second.clone(), state: State::Going }]);
        assert_eq!(chat.listed(), &[second.id]);
        chat.take(vec![item(3, 1, Some(1), Body::Ended(Ended::default()))]);
        assert_eq!(chat.listed(), &[second.id]);
        chat.take(vec![second.clone()]);
        assert_eq!(chat.listed(), &[second.id]);
        assert_eq!(chat.goes, None);
    }

    #[test]
    fn a_follow_up_waits_when_another_message_joins_the_starting_turn() {
        let mut chat = Chat::new(ThingId(id(0)), false);
        let third = item(5, 1, None, said(Sent::Waiting));
        let second = Item { stands: Some(4), ..item(3, 2, Some(2), said(Sent::Starting)) };
        chat.take(vec![
            item(1, 1, Some(1), said(Sent::Taken)),
            item(2, 2, Some(2), said(Sent::Taken)),
            second.clone(),
            item(4, 1, Some(1), Body::Ended(Ended::default())),
            third.clone(),
        ]);
        assert_eq!(chat.listed(), &[second.id, third.id]);
        assert_eq!(chat.goes, None);
    }

    #[test]
    fn a_follow_up_waits_through_the_first_reply() {
        let mut chat = Chat::new(ThingId(id(0)), false);
        let second = item(4, 1, None, said(Sent::Waiting));
        chat.take(vec![
            item(1, 1, Some(1), said(Sent::Taken)),
            item(2, 2, Some(2), said(Sent::Taken)),
            item(3, 1, Some(1), Body::Ended(Ended::default())),
            second.clone(),
        ]);
        chat.take(vec![item(5, 1, Some(2), Body::Words { text: "Answer".into(), done: true })]);
        assert_eq!(chat.listed(), &[second.id]);
        assert_eq!(chat.goes, None);
        chat.take(vec![item(6, 1, Some(2), Body::Ended(Ended::default()))]);
        chat.take(vec![item(4, 2, Some(3), said(Sent::Starting))]);
        assert!(chat.listed().is_empty());
    }

    #[test]
    fn a_follow_up_waits_after_an_older_message_is_resent_or_reordered() {
        for resend in [true, false] {
            let mut chat = Chat::new(ThingId(id(0)), false);
            let mut rows = if resend {
                vec![item(1, 1, Some(1), said(Sent::NotSent)), item(2, 1, Some(1), Body::Ended(Ended::default()))]
            } else {
                vec![item(1, 1, Some(1), said(Sent::Taken)), item(2, 1, None, said(Sent::Waiting))]
            };
            let first = if resend { 1 } else { 2 };
            rows.push(item(3, 1, Some(2), said(Sent::Taken)));
            if resend {
                rows.push(item(4, 1, Some(2), Body::Words { text: "One".into(), done: true }));
            } else {
                rows.push(item(4, 1, Some(1), Body::Ended(Ended::default())));
            }
            rows.push(item(5, 1, Some(2), Body::Words { text: "Done".into(), done: true }));
            rows.push(item(6, 1, Some(2), Body::Ended(Ended::default())));
            chat.take(rows);
            chat.take(vec![item(first, 2, Some(3), said(Sent::Starting))]);
            let next = item(7, 1, None, said(Sent::Waiting));
            chat.take(vec![next.clone()]);
            assert_eq!(chat.listed(), &[next.id], "resent: {resend}");
            assert_eq!(chat.goes, None);
            chat.take(vec![
                item(first, 3, Some(3), said(Sent::Unsure)),
                item(8, 1, Some(3), Body::Ended(Ended::default())),
            ]);
            chat.take(vec![item(7, 2, Some(4), said(Sent::Starting))]);
            assert!(chat.listed().is_empty());
        }
    }

    /// What its agent did for it before the request was refused stays below it, also while it waits to go once more.
    #[test]
    fn a_message_that_goes_again_stands_before_its_first_try() {
        let words = || Body::Words { text: "OK".into(), done: true };
        let of = |to: Option<u64>, reason| {
            Body::Ended(Ended { goes_on: to.map(|n| ItemId(id(n))), reason, ..Ended::default() })
        };
        let refused = Some(nova_model::Reason::TooLong);
        // The second one came while the first was worked on.
        let before = [
            item(1, 1, Some(1), said(Sent::Taken)),
            item(2, 1, Some(2), said(Sent::Taken)),
            item(3, 1, Some(1), of(None, None)),
            item(4, 1, Some(2), words()),
        ];
        let mut chat = Chat::new(ThingId(id(0)), false);
        chat.take([&before[..], &[item(5, 1, Some(2), of(Some(2), refused))]].concat());
        chat.take(vec![item(2, 2, Some(2), said(Sent::Waiting)), item(6, 1, None, Body::Note("Fresh".into()))]);
        assert_eq!(chat.late, [(3, 2)], "while it waits");
        chat.take(vec![item(2, 3, Some(3), said(Sent::Starting))]);
        chat.take(vec![item(2, 4, Some(3), said(Sent::Taken)), item(7, 1, Some(3), words())]);
        assert_eq!(chat.late, [(3, 2)], "while it is worked on");
        chat.take(vec![item(8, 1, Some(3), of(None, None))]);
        assert_eq!(chat.late, [(3, 2)]);
        // A turn that was ended for it was one of another message.
        let mut chat = Chat::new(ThingId(id(0)), false);
        let other = [item(5, 1, Some(2), of(Some(2), None)), item(6, 1, Some(3), words())];
        chat.take([&before[..], &other].concat());
        chat.take(vec![item(2, 2, Some(3), said(Sent::Taken))]);
        assert_eq!(chat.late, [(5, 2)]);
    }

    /// Entries come, change and are asked for from further up, all by chance. `refresh` compares itself with the slow way.
    #[test]
    fn who_came_late_is_the_same_as_for_one_who_goes_through_the_whole_talk() {
        let mut seed = 7_u64;
        let mut to = |n: u64| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (seed >> 33) % n
        };
        let mut most = 0;
        for _ in 0..40 {
            let (mut chat, from) = (Chat::new(ThingId(id(0)), false), 200);
            let mut any = |n: u64, rev: u64| {
                let run = to(5).checked_sub(1).map(|back| (n / 6 + 1).saturating_sub(back / 3));
                let body = match to(8) {
                    0 | 1 => said([Sent::Taken, Sent::Waiting, Sent::Starting][to(3) as usize].clone()),
                    2 => {
                        let goes_on = Some(to(12)).filter(|it| *it < 6).map(|back| ItemId(id(n.saturating_sub(back))));
                        Body::Ended(Ended {
                            goes_on,
                            reason: goes_on.map(|_| nova_model::Reason::TooLong),
                            ..Ended::default()
                        })
                    }
                    _ => Body::Words { text: "OK".into(), done: true },
                };
                let stands = matches!(body, Body::Said(_)).then(|| to(6)).filter(|it| *it < 4).map(|more| n + more);
                Item { stands, ..item(n, rev, run, body) }
            };
            let (mut first, mut end) = (from, from);
            for step in 0..100 {
                match step % 10 {
                    8 if first > 20 => {
                        let more: Vec<_> = (first - 7..first).rev().map(|n| any(n, step)).collect();
                        first -= 7;
                        chat.take_older(more);
                    }
                    9 => {
                        let all: Vec<_> = (first..end - end.saturating_sub(first) / 5).map(|n| any(n, step)).collect();
                        end = first + all.len() as u64;
                        chat.begin(all);
                    }
                    // An old one is another one now.
                    7 if end > first => {
                        let n = first + (step * 31) % (end - first);
                        chat.take(vec![any(n, step)]);
                    }
                    _ => {
                        chat.take(vec![any(end, step)]);
                        end += 1;
                    }
                }
                most = most.max(chat.late.len());
            }
        }
        assert!(most > 2, "nobody came late: {most}");
    }

    /// Thoughts, words, steps, helpers and plans come, end and are asked for from further up, all by chance. The rows are the
    /// same as for one who gets it all at once.
    #[test]
    fn a_thought_is_in_the_same_line_however_the_talk_came() {
        let step = |tool: Tool, state| {
            Body::Call(Call { tool, target: "a".into(), state, took: Some(900), ..Call::default() })
        };
        let plan = || {
            let (what, name) = (What::Plan, "First".into());
            Body::Did(Did {
                sign_in: None,
                what,
                thing: None,
                name,
                no: None,
                picture: None,
                set: None,
                drew: None,
                said: None,
                sorted: None,
                leads: None,
                shown: false,
                url: None,
            })
        };
        // And as many in which two other sessions write to this one (#756).
        for (seed, talks) in [false, true].into_iter().flat_map(|talks| (1..=600_u64).map(move |it| (it, talks))) {
            let mut now = seed;
            let mut to = |n: u64| {
                now = now.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
                (now >> 33) % n
            };
            let mut any = |n: u64, rev: u64| {
                let body = match to(if talks { 22 } else { 18 }) {
                    0..5 => Body::Thought { text: format!("Thought {n}"), took: Some(900) },
                    5..9 => Body::Words { text: format!("Words {n}"), done: true },
                    9 => Body::Words { text: String::new(), done: false },
                    10..13 => step(Tool::Read, CallState::Done),
                    13 => step(Tool::Run, CallState::Running),
                    14 | 15 => step(Tool::Agent, CallState::Done),
                    16 => plan(),
                    it @ 18.. => match said(Sent::Taken) {
                        Body::Said(said) => Body::Said(Said { by: Who::Agent(ThingId(id(900 + it % 2))), ..said }),
                        other => other,
                    },
                    _ => Body::Ended(Ended::default()),
                };
                item(n, rev, Some(1), body)
            };
            let (first, mut end) = (seed % 7 + 1, 12);
            let mut chat = Chat::new(ThingId(id(0)), false);
            chat.begin((first..end).map(|n| any(n, 1)).collect());
            for rev in 2..16 {
                // What came at once stands for a second, and who comes later has missed that.
                let late = rev as Ms * 2 * STANDS;
                chat.time(late);
                match rev % 7 {
                    3 => {
                        let runs = |i: &&Item| is_live(i) || is_blank(i);
                        let Some(it) = chat.items.iter().find(runs).cloned() else { continue };
                        let body = match it.body {
                            Body::Call(call) => step(call.tool, CallState::Done),
                            _ => Body::Words { text: "At last".into(), done: true },
                        };
                        chat.take(vec![Item { rev, body, ..it }]);
                    }
                    4 if rev < 7 => chat.take_older((1..first).rev().map(|n| any(n, 1)).collect()),
                    5 => {
                        let says = |id: &RowId| chat.item(id.item).is_some_and(|i| chat.talks.has(i.n));
                        let opens = |id: &RowId| matches!(id.part, Part::Rest | Part::Live) || talks && says(id);
                        let all: Vec<_> = chat.slots.iter().map(|s| s.id).filter(opens).collect();
                        let line = all.get(if talks { rev as usize * 5 % all.len().max(1) } else { 0 }).copied();
                        line.into_iter().for_each(|id| chat.unfold(id));
                    }
                    _ => {
                        chat.take(vec![any(end, rev)]);
                        end += 1;
                    }
                }
                let mut fresh = Chat::new(ThingId(id(0)), false);
                (fresh.unfolded, fresh.shut, fresh.beside) =
                    (chat.unfolded.clone(), chat.shut.clone(), chat.beside.clone());
                fresh.read_turns.clone_from(&chat.read_turns);
                fresh.shut_at.clone_from(&chat.shut_at);
                fresh.time(late);
                fresh.begin(chat.items.iter().cloned().collect());
                chat.time(late + STANDS);
                fresh.time(late + STANDS);
                let shows = |it: &Chat| {
                    it.slots.iter().map(|s| (s.id, s.inside, it.made.get(&s.id).cloned())).collect::<Vec<_>>()
                };
                let says = || chat.items.iter().map(|i| format!("{} {:?}", i.n, i.body)).collect::<Vec<_>>();
                assert_eq!(shows(&chat), shows(&fresh), "seed {seed}, {rev}, others write {talks}: {:#?}", says());
            }
        }
    }

    /// Who opens a message and shuts it again finds all else as it stood (#756). It counted as a step that was shut, and those
    /// beside such a one stay in sight.
    #[test]
    fn a_message_that_was_open_leaves_the_steps_as_they_stood() {
        let step = |it: &str| Body::Call(Call { tool: Tool::Read, target: it.into(), ..Call::default() });
        let by = |body| match body {
            Body::Said(said) => Body::Said(Said { by: Who::Agent(ThingId(id(900))), ..said }),
            other => other,
        };
        let words = |it: &str| Body::Words { text: it.into(), done: true };
        let thought = |it: &str| Body::Thought { text: it.into(), took: Some(900) };
        let all =
            [words("I look."), step("a"), thought("It rounds"), by(said(Sent::Taken)), step("b"), step("c"), step("d")];
        let mut chat = Chat::new(ThingId(id(0)), false);
        chat.time(STANDS);
        chat.begin(all.into_iter().zip(1..).map(|(body, n)| item(n, 1, Some(1), body)).collect());
        chat.time(3 * STANDS);
        let shows =
            |it: &Chat| it.slots.iter().map(|s| (s.id, s.inside, it.made.get(&s.id).cloned())).collect::<Vec<_>>();
        let stood = shows(&chat);
        let message = RowId { item: ItemId(id(4)), part: Part::Item };
        assert!(stood.iter().any(|it| it.0 == message), "{stood:#?}");
        for open in [true, false] {
            chat.unfold(message);
            assert_eq!(shows(&chat), stood, "open: {open}");
        }
        chat.take(vec![item(8, 2, Some(1), step("d"))]);
        let mut fresh = Chat::new(ThingId(id(0)), false);
        fresh.time(3 * STANDS);
        fresh.begin(chat.items.iter().cloned().collect());
        [&mut chat, &mut fresh].map(|it| it.time(6 * STANDS));
        assert_eq!(shows(&chat), shows(&fresh), "and with one more step");
    }

    /// What can come of an item, by its kind: a step ends, words grow and a message is taken.
    #[derive(Clone, Debug)]
    enum Comes {
        New(Item),
        Goes(u64),
        Press(u64),
    }

    fn goes_on(it: &Item) -> Item {
        let mut it = it.clone();
        it.rev += 1;
        match &mut it.body {
            Body::Call(call) if call.state == CallState::Running => call.state = CallState::Done,
            Body::Thought { took: took @ None, .. } => *took = Some(900),
            Body::Words { text, done } if !*done => (*text, *done) = ("So it is".into(), true),
            Body::Said(said) => said.sent = Sent::Taken,
            _ => {}
        }
        it
    }

    /// The row that stands twice after this, and what was opened by then.
    fn plays(all: &[Comes], nova: bool, opened: &mut HashSet<Part>) -> Option<(usize, RowId)> {
        let mut chat = Chat::new(ThingId(id(0)), nova);
        for (at, it) in all.iter().enumerate() {
            match it {
                Comes::New(it) => {
                    // What was left out before it leaves no hole.
                    let n = if chat.items.is_empty() { 1 } else { chat.end() };
                    chat.take(vec![Item { n, ..it.clone() }]);
                }
                Comes::Goes(n) if !chat.items.is_empty() => {
                    let it = goes_on(&chat.items[*n as usize % chat.items.len()]);
                    chat.take(vec![it]);
                }
                Comes::Press(n) if !chat.slots.is_empty() => {
                    let it = chat.slots[*n as usize % chat.slots.len()].id;
                    opened.insert(it.part);
                    chat.unfold(it);
                }
                _ => {}
            }
            if let Some(id) = chat.twice() {
                return Some((at, id));
            }
        }
        None
    }

    /// Turns come, grow and end, and any line is opened and closed, all by chance.
    #[test]
    fn no_row_stands_in_a_talk_twice() {
        let mut opened = HashSet::new();
        let mut bad: Vec<(usize, String)> = vec![];
        let rounds = std::env::var("NOVA_ROUNDS").ok().and_then(|it| it.parse().ok()).unwrap_or(4_000_u64);
        for seed in 1..=rounds {
            let mut now = seed;
            let mut to = |n: u64| {
                now = now.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
                (now >> 33) % n
            };
            let mut run = 1;
            let mut all = vec![];
            for n in 1..60 {
                let call = |tool, how: u64, target: u64| {
                    let state = [CallState::Done, CallState::Running, CallState::Failed][how as usize % 3].clone();
                    let changes = (tool == Tool::Write).then_some(Changes { files: 1, added: 2, removed: 1 });
                    let picture = (tool == Tool::Read && target == 0).then(|| "a.png".into());
                    let (target, took) = (format!("{target}.ts"), Some(900));
                    Body::Call(Call { tool, target, state, changes, picture, took, ..Call::default() })
                };
                let body = match to(40) {
                    0..12 => {
                        all.push(Comes::Press(to(1 << 20)));
                        continue;
                    }
                    12..18 => {
                        all.push(Comes::Goes(to(1 << 20)));
                        continue;
                    }
                    18..22 => Body::Thought { text: format!("Thought {n}"), took: Some(900).filter(|_| to(3) > 0) },
                    22..25 => Body::Words { text: format!("Words {n}"), done: true },
                    25 => Body::Words { text: String::new(), done: false },
                    26..29 => call(Tool::Read, to(4), to(3)),
                    29..32 => call(Tool::Write, to(4), to(3)),
                    32..34 => call(Tool::Run, to(4), to(3)),
                    34..36 => call(Tool::Agent, to(3), to(3)),
                    36 | 37 => said([Sent::Taken, Sent::Waiting, Sent::Starting][to(3) as usize].clone()),
                    _ => Body::Ended(Ended {
                        why: [Why::Done, Why::Stopped][to(2) as usize].clone(),
                        ..Ended::default()
                    }),
                };
                let ends = matches!(body, Body::Ended(_));
                all.push(Comes::New(item(n, 1, Some(run), body)));
                run += u64::from(ends);
            }
            let nova = seed % 5 == 0;
            let Some((last, _)) = plays(&all, nova, &mut opened) else { continue };
            // The shortest that still does it.
            all.truncate(last + 1);
            let mut at = 0;
            while at < all.len() {
                let mut less = all.clone();
                less.remove(at);
                if plays(&less, nova, &mut HashSet::new()).is_some() { all = less } else { at += 1 }
            }
            let is = plays(&all, nova, &mut HashSet::new());
            bad.push((all.len(), format!("seed {seed}, Nova's own {nova}: {is:?} after {all:#?}")));
        }
        bad.sort();
        assert!(bad.is_empty(), "{} talks, the shortest: {}", bad.len(), bad[0].1);
        assert!(opened.len() > 6, "only {opened:?} were opened");
    }

    fn call(tool: Tool, state: CallState) -> Body {
        Body::Call(Call { tool, target: "a".into(), state, took: Some(900), ..Call::default() })
    }

    /// Another session that this one put on something.
    fn put_to_work(n: u64) -> Body {
        let said = nova_model::Sending { id: ItemId(id(n + 90)), line: "Do it".into(), waits: true };
        let (what, thing) = (What::Helper, Some(ThingId(id(n + 900))));
        Body::Did(Did {
            sign_in: None,
            what,
            thing,
            name: format!("Helper {n}"),
            no: None,
            picture: None,
            set: None,
            drew: None,
            said: Some(said),
            sorted: None,
            leads: None,
            shown: false,
            url: None,
        })
    }

    fn asks() -> Body {
        let kind = AskKind::Choice { options: vec![], many: false, free: true };
        Body::Ask(Ask {
            id: nova_model::AskId(id(7)),
            kind,
            text: "Which one?".into(),
            why: String::new(),
            window: None,
            needs: None,
            would: None,
            helper: None,
            wants: nova_model::Wants::default(),
            state: AskState::Open,
        })
    }

    /// They come one after the other. The rows are those of one who gets them all at once, and none stands there twice.
    fn stands_once(chat: &mut Chat, all: Vec<Item>) {
        let shows = |it: &Chat| it.slots.iter().map(|s| (s.id, s.inside)).collect::<Vec<_>>();
        for it in all {
            chat.take(vec![it]);
            assert_eq!(chat.twice(), None, "{:#?}", shows(chat));
            let mut fresh = Chat::new(chat.thing, chat.nova);
            (fresh.unfolded, fresh.shut, fresh.beside) =
                (chat.unfolded.clone(), chat.shut.clone(), chat.beside.clone());
            fresh.read_turns.clone_from(&chat.read_turns);
            fresh.shut_at.clone_from(&chat.shut_at);
            fresh.begin(chat.items.iter().cloned().collect());
            assert_eq!(shows(chat), shows(&fresh));
        }
    }

    #[test]
    fn a_question_behind_two_that_were_put_to_work_leaves_their_block_whole() {
        let mut chat = Chat::new(ThingId(id(0)), false);
        let (read, run) = (call(Tool::Read, CallState::Done), call(Tool::Run, CallState::Done));
        let all = [put_to_work(1), put_to_work(2), read, run, asks()];
        stands_once(&mut chat, (1..).zip(all).map(|(n, body)| item(n, 1, Some(1), body)).collect());
    }

    /// What a list in the window knows them by: each row of a talk with another session, and each message in it.
    fn names_of(chat: &Chat) -> Vec<(RowId, Vec<ThingId>, Vec<(ItemId, bool)>)> {
        let one = |id: RowId| {
            let Is::Passed { all, .. } = chat.talks_at(chat.item(id.item)?, true)? else { return None };
            let said = all.iter().flat_map(|it| &it.all).map(|it| (it.0.id, it.0.answer)).collect();
            Some((id, all.iter().map(|it| it.other).collect(), said))
        };
        chat.slots.iter().filter(|it| it.id.part == Part::Item).filter_map(|it| one(it.id)).collect()
    }

    fn answers(of: &[(u64, u64)]) -> Body {
        let one = |&(from, to): &(u64, u64)| nova_model::Answered {
            to: ItemId(id(to)),
            from: ThingId(id(from)),
            last: None,
            why: Some(Why::Done),
            line: "Done".into(),
        };
        let (by, answers) = (Who::Agent(ThingId(id(0))), of.iter().map(one).collect());
        let (text, sent) = ("All of it".into(), Sent::Taken);
        Body::Said(Said { by, text, files: vec![], pick: None, sent, answers, left_out: false, chosen: vec![] })
    }

    /// The same one twice in a turn, before and behind words, and once more in the next.
    #[test]
    fn the_same_session_has_a_row_of_its_own_name_wherever_it_wrote() {
        let mut chat = Chat::new(ThingId(id(0)), false);
        let ends = || Body::Ended(Ended::default());
        let words = |text: &str| Body::Words { text: text.into(), done: true };
        let all = [
            call(Tool::Read, CallState::Done),
            answers(&[(950, 1)]),
            words("I go on."),
            call(Tool::Run, CallState::Done),
            answers(&[(950, 2), (951, 3)]),
            words("That was it."),
            ends(),
            call(Tool::Read, CallState::Done),
            answers(&[(950, 4)]),
            words("And this."),
            ends(),
        ];
        let run = |n| Some(if n < 8 { 1 } else { 2 });
        stands_once(&mut chat, (1..).zip(all).map(|(n, body)| item(n, 1, run(n), body)).collect());
        let names = names_of(&chat);
        let whose: Vec<_> = names.iter().flat_map(|it| &it.1).map(|it| it.0.as_u128() - 1).collect();
        assert_eq!(whose, [950, 950, 951, 950], "where each came: {names:?}");
    }

    /// Two that were put to work here answer in one go, and the first of them two questions. Whoever goes to that message sees
    /// it whole, with one row for each of the two.
    #[test]
    fn one_that_answers_two_questions_around_another_has_one_row() {
        let mut chat = Chat::new(ThingId(id(0)), false);
        let all = [put_to_work(1), put_to_work(2), answers(&[(901, 1), (902, 2), (901, 3)])];
        chat.take((1..).zip(all).map(|(n, body)| item(n, 1, Some(1), body)).collect());
        chat.unfold(RowId { item: chat.at(3).expect("the answers").id, part: Part::Item });
        let names = names_of(&chat);
        let [(_, others, said)] = &names[..] else { panic!("{names:?}") };
        assert_eq!(others, &[901, 902].map(|n| ThingId(id(n))));
        assert_eq!(said, &[(1, true), (3, true), (2, true)].map(|(n, it)| (ItemId(id(n)), it)));
    }

    #[test]
    fn a_question_that_is_still_open_stands_once_in_an_opened_turn() {
        let mut chat = Chat::new(ThingId(id(0)), false);
        let thought = Body::Thought { text: "It waits for the answer".into(), took: Some(900) };
        let words = Body::Words { text: "I wait for you.".into(), done: true };
        let all = [call(Tool::Read, CallState::Done), asks(), thought, words, Body::Ended(Ended::default())];
        // Asked with a tool of Nova it belongs to no turn, and stays open when that is over.
        let all = (1..).zip(all).map(|(n, body)| item(n, 1, Some(1).filter(|_| n != 2), body)).collect();
        stands_once(&mut chat, all);
        chat.unfold(chat.slots[0].id);
        assert!(chat.slots.len() > 3, "it is open");
        assert_eq!(chat.twice(), None);
    }

    #[test]
    fn a_message_that_was_taken_back_parts_no_steps() {
        let mut chat = Chat::new(ThingId(id(0)), false);
        let step = |n, tool| item(n, 1, Some(1), call(tool, CallState::Done));
        for it in [step(1, Tool::Read), step(2, Tool::Run), item(3, 1, None, said(Sent::TakenBack))] {
            chat.take(vec![it]);
        }
        chat.unfold(chat.slots[0].id);
        stands_once(&mut chat, vec![step(4, Tool::Search), item(5, 1, Some(1), asks())]);
    }

    #[test]
    fn a_look_that_waits_for_its_picture_is_one_piece_with_the_work_behind_it() {
        let mut chat = Chat::new(ThingId(id(0)), false);
        let mut looks = put_to_work(1);
        if let Body::Did(did) = &mut looks {
            (did.what, did.said, did.picture) = (What::Looked, None, Some(String::new()));
        }
        let thought = Body::Thought { text: "It could be the till".into(), took: Some(900) };
        let reads = |rev, state| item(3, rev, Some(1), call(Tool::Read, state));
        chat.take(vec![item(1, 1, Some(1), looks), item(2, 1, Some(1), thought), reads(1, CallState::Running)]);
        chat.unfold(chat.slots[0].id);
        stands_once(&mut chat, vec![reads(2, CallState::Done)]);
    }

    #[test]
    fn looks_with_one_name_are_another_row_once_their_turn_is_over() {
        let mut chat = Chat::new(ThingId(id(0)), false);
        let look = |n| {
            let mut body = put_to_work(1);
            if let Body::Did(did) = &mut body {
                (did.what, did.said, did.picture) = (What::Looked, None, Some(format!("{n}.png")));
            }
            Item { at: n as Ms * 4_000, ..item(n, 1, Some(1), body) }
        };
        let row = |chat: &Chat| {
            let row = chat.row(0, |_| false, crate::row::Wall { now: 0, ahead: 0 }).unwrap();
            let crate::Is::Work(line) = row.is else { panic!("no step") };
            (row.version, line.pictures.into_iter().map(|it| it.2).collect::<Vec<_>>())
        };
        chat.take(vec![look(1), look(2)]);
        // Somebody sees it from there on.
        chat.stand(0);
        let was = row(&chat);
        chat.take(vec![item(3, 1, Some(1), Body::Ended(Ended { why: Why::CutOff, ..Ended::default() }))]);
        let is = row(&chat);
        assert_ne!(was.1, is.1, "now each says when it was");
        assert_ne!(was.0, is.0, "it has the number of the row without the times");
    }

    #[test]
    fn a_look_behind_a_picture_stays_with_it_when_work_begins() {
        let mut chat = Chat::new(ThingId(id(0)), false);
        let look = |n, picture: &str| {
            let mut body = put_to_work(n);
            if let Body::Did(did) = &mut body {
                (did.what, did.said, did.picture) = (What::Looked, None, Some(picture.into()));
            }
            item(n, 1, Some(1), body)
        };
        let runs = item(3, 1, Some(1), call(Tool::Web, CallState::Running));
        stands_once(&mut chat, vec![look(1, "a.png"), look(2, ""), runs]);
    }

    #[test]
    fn a_thought_goes_over_a_message_that_was_taken_back_to_its_work() {
        let mut chat = Chat::new(ThingId(id(0)), false);
        let thought =
            |n, rev, took| item(n, rev, Some(1), Body::Thought { text: format!("Thought {n}"), took: Some(took) });
        let words = item(2, 1, Some(1), Body::Words { text: "I look at the till.".into(), done: true });
        let step = |n, tool| item(n, 1, Some(1), call(tool, CallState::Done));
        chat.take(vec![thought(1, 1, 900), words, thought(3, 1, 900), item(4, 1, None, said(Sent::TakenBack))]);
        chat.take(vec![step(5, Tool::Read), step(6, Tool::Write)]);
        chat.unfold(chat.slots[1].id);
        stands_once(&mut chat, vec![thought(1, 2, 901)]);
    }

    #[test]
    fn a_look_that_never_got_its_picture_keeps_the_thoughts_behind_the_next_one() {
        let mut chat = Chat::new(ThingId(id(0)), false);
        let look = |n, picture: &str| {
            let mut body = put_to_work(n);
            if let Body::Did(did) = &mut body {
                (did.what, did.said, did.picture) = (What::Looked, None, Some(picture.into()));
            }
            item(n, 1, Some(1), body)
        };
        let thought = Body::Thought { text: "It could be the till".into(), took: Some(900) };
        let thought = item(3, 1, Some(1), thought);
        chat.take(vec![look(1, ""), look(2, "a.png"), thought, item(4, 1, Some(1), put_to_work(4))]);
        chat.unfold(chat.slots[0].id);
        stands_once(&mut chat, vec![item(5, 1, Some(1), call(Tool::Read, CallState::Failed))]);
    }

    #[test]
    fn a_thought_goes_over_those_that_were_put_to_work_to_the_work_that_goes_on() {
        let mut chat = Chat::new(ThingId(id(0)), false);
        let words = |rev, text: &str| item(2, rev, Some(1), Body::Words { text: text.into(), done: true });
        let thought = Body::Thought { text: "It could be the till".into(), took: Some(900) };
        chat.take(vec![item(1, 1, Some(1), thought), words(1, "Both of you.")]);
        let steps = [Tool::Read, Tool::Run, Tool::Search, Tool::Write, Tool::Web, Tool::Read, Tool::Run];
        let step = |(at, tool)| {
            let Body::Call(it) = call(tool, CallState::Failed) else { unreachable!() };
            Body::Call(Call { target: format!("{at}"), ..it })
        };
        let more = [put_to_work(3), put_to_work(4)].into_iter().chain((0..).zip(steps).map(step));
        chat.take((3..).zip(more).map(|(n, body)| item(n, 1, Some(1), body)).collect());
        chat.unfold(chat.slots.iter().map(|s| s.id).find(|id| id.part == Part::Live).expect("a line of the work"));
        stands_once(&mut chat, vec![words(2, "Both of you, please.")]);
    }

    #[test]
    fn steps_before_one_more_picture_are_one_piece_with_the_work_behind_it() {
        let mut chat = Chat::new(ThingId(id(0)), false);
        let look = |n| {
            let mut body = put_to_work(n);
            if let Body::Did(did) = &mut body {
                (did.what, did.said, did.picture) = (What::Looked, None, Some("a.png".into()));
            }
            item(n, 1, Some(1), body)
        };
        let step = |n, tool| item(n, 1, Some(1), call(tool, CallState::Failed));
        let thought = |n| item(n, 1, Some(1), Body::Thought { text: format!("Thought {n}"), took: Some(900) });
        let steps = [Tool::Run, Tool::Write, Tool::Read, Tool::Search, Tool::Web];
        let step = |n, tool| {
            let mut it = step(n, tool);
            if let Body::Call(call) = &mut it.body {
                call.target = format!("{n}");
            }
            it
        };
        let steps = steps.into_iter().chain([Tool::Read, Tool::Write]);
        chat.take([look(1)].into_iter().chain((2..).zip(steps).map(|(n, tool)| step(n, tool))).collect());
        chat.unfold(chat.slots.iter().map(|s| s.id).find(|id| id.part == Part::Live).expect("a line of the steps"));
        stands_once(&mut chat, vec![look(9), thought(10), item(11, 1, Some(1), put_to_work(11)), thought(12)]);
    }

    #[test]
    fn a_thought_behind_a_message_that_was_read_in_the_work_belongs_to_the_work_behind_it() {
        let words = |n, rev, text: &str| item(n, rev, Some(1), Body::Words { text: text.into(), done: true });
        let thought = Body::Thought { text: "It could be the till".into(), took: Some(900) };
        // It was read behind the command, so its row parts that from the thought.
        let read = Item { stands: Some(3), ..item(2, 1, None, said(Sent::Taken)) };
        let step = |n, tool| item(n, 1, Some(1), call(tool, CallState::Failed));
        let all = vec![words(1, 1, "I look."), read, step(3, Tool::Run), item(4, 1, Some(1), thought)];
        let more = vec![words(5, 1, "Now you."), step(6, Tool::Agent), step(7, Tool::Read)];
        // While the work goes on, and once words stand behind it.
        for ends in [vec![], vec![words(8, 1, "It is mended.")]] {
            let mut chat = Chat::new(ThingId(id(0)), false);
            [all.clone(), more.clone(), ends].into_iter().for_each(|items| chat.take(items));
            let line = chat.slots.iter().rev().find(|it| it.id.part == Part::Live).map(|it| it.id);
            line.into_iter().for_each(|id| chat.unfold(id));
            stands_once(&mut chat, vec![words(1, 2, "I look at it.")]);
        }
    }

    /// An answer is one to every card that asked before its agent read it, also to one that came after it was said.
    #[test]
    fn what_was_said_into_the_work_stands_under_all_that_came_until_it_was_read() {
        let mut chat = Chat::new(ThingId(id(0)), false);
        let asks = |n, run| item(n, 1, Some(run), Body::Words { text: "Which?".into(), done: true });
        let answer = ItemId(id(3));
        let under = |chat: &Chat, n| chat.after(ItemId(id(n))).filter(|it| it.id == answer).count();
        let first = item(1, 1, Some(1), said(Sent::Taken));
        chat.take(vec![first, asks(2, 1), item(3, 1, None, said(Sent::Waiting)), asks(4, 1)]);
        assert_eq!([2, 4].map(|n| under(&chat, n)), [1, 1]);
        assert_eq!(chat.stands_under(answer), u64::MAX);
        // It begins the next turn, and what that one asks again is a new question.
        let ends = item(5, 1, Some(1), Body::Ended(Ended::default()));
        chat.take(vec![item(3, 2, Some(2), said(Sent::Taken)), ends, asks(6, 2)]);
        assert_eq!([2, 4, 6].map(|n| under(&chat, n)), [1, 1, 0]);
        assert_eq!(chat.stands_under(answer), 5);
    }

    #[test]
    fn a_message_that_was_read_behind_a_helper_is_no_helper() {
        let mut chat = Chat::new(ThingId(id(0)), false);
        let read = Item { stands: Some(2), ..item(1, 1, None, said(Sent::Taken)) };
        let words = Body::Words { text: "It is there.".into(), done: true };
        chat.take(vec![read, item(2, 1, Some(1), call(Tool::Agent, CallState::Done)), item(3, 1, Some(1), words)]);
        let shows: Vec<_> = chat.slots.iter().map(|s| (s.id.item, s.id.part)).collect();
        assert_eq!(shows, [2, 1, 3].map(|n| (ItemId(id(n)), Part::Item)));
    }

    /// The plan of its agent did not open, so the first was given up, and with it the one that waited behind it.
    #[test]
    fn messages_that_were_not_sent_stand_in_the_order_in_which_they_were_written() {
        let mut chat = Chat::new(ThingId(id(0)), false);
        let refused = |n, goes_on| {
            let why = Why::Limit { until: Some(1) };
            item(n, n, Some(n), Body::Ended(Ended { why, goes_on, ..Ended::default() }))
        };
        // Refused at the limit, once more when it was to be open, and then given up: only the last turn is still its own.
        let one = Some(ItemId(id(1)));
        chat.take(vec![item(1, 2, Some(2), said(Sent::Waiting)), refused(2, one)]);
        chat.take(vec![item(3, 3, None, said(Sent::Waiting))]);
        chat.take(vec![item(1, 4, Some(4), said(Sent::Waiting)), refused(4, one)]);
        let gone = [(1, Some(5)), (3, None)].map(|(n, run)| item(n, 5, run, said(Sent::NotSent)));
        chat.take(gone.into_iter().chain([refused(5, None)]).collect());
        let shows: Vec<_> = chat.slots.iter().map(|s| s.id.item).collect();
        assert_eq!(shows[..2], [1, 3].map(|n| ItemId(id(n))));
    }

    #[test]
    fn a_message_at_the_box_leaves_the_work_before_an_open_question_as_it_is() {
        let mut chat = Chat::new(ThingId(id(0)), false);
        let steps = [Tool::Read, Tool::Write, Tool::Run].map(|tool| call(tool, CallState::Done));
        let all = steps.into_iter().chain([asks()]);
        chat.take((1..).zip(all).map(|(n, body)| item(n, 1, Some(1), body)).collect());
        let shows = |it: &Chat| (it.run, it.slots.iter().map(|s| (s.id, s.inside)).collect::<Vec<_>>());
        let before = shows(&chat);
        assert_eq!(before.0, Some((1, 3)));
        for (rev, sent) in [(1, Sent::Waiting), (2, Sent::TakenBack)] {
            chat.take(vec![item(5, rev, None, said(sent.clone()))]);
            assert_eq!(shows(&chat), before, "{sent:?}");
        }
    }

    #[test]
    fn a_command_that_ends_late_stays_in_the_line_of_its_steps() {
        let mut chat = Chat::new(ThingId(id(0)), false);
        let runs = |rev, state| item(4, rev, Some(1), call(Tool::Run, state));
        let words = Body::Words { text: "I go on.".into(), done: true };
        let before = [put_to_work(1), call(Tool::Read, CallState::Done), put_to_work(3)];
        chat.take((1..).zip(before).map(|(n, body)| item(n, 1, Some(1), body)).collect());
        chat.take(vec![runs(1, CallState::Failed)]);
        chat.take(vec![item(5, 1, Some(1), words)]);
        let line = chat.slots.iter().map(|s| s.id).find(|id| id.part == Part::Live);
        chat.unfold(line.expect("the line of a step"));
        stands_once(&mut chat, vec![runs(2, CallState::Done)]);
    }

    /// Talks by chance, whole or with only their last pages. One that let go of its beginning says the same of itself as before,
    /// also when something comes behind it, shows the same from there on, and is as it was once the rest is there again.
    #[test]
    fn a_talk_that_let_go_of_its_beginning_says_the_same_of_itself() {
        let says = |it: &Chat| {
            let words = |i: &&Item| matches!(i.body, Body::Words { done: true, .. });
            let last = it.items.iter().rev().find(words).map(|i| i.id);
            let lines = it.wrote().map(|all| {
                let all: Vec<_> = all.collect();
                let sum = |of: fn(&File) -> u32| all.iter().map(|it| of(it)).sum::<u32>();
                (all.len(), sum(|it| it.added), sum(|it| it.removed))
            });
            let now = (it.now(), it.commands(), it.prints(), it.thinks(), it.asked_now(true), it.asked_now(false));
            let turn = (it.began(), it.wished(), it.last_end(), it.plan_now(), it.goes_on(), it.handed_on());
            let rest = (it.memory(None), it.unread(), it.said_last(true), it.said_last(false), it.only_asks(), last);
            format!("{now:?} {turn:?} {rest:?} {lines:?} {:?}", it.wrote_last())
        };
        let shows = |it: &Chat| {
            let row = |s: &Slot| (s.id, s.inside, it.made.get(&s.id).cloned());
            it.slots.iter().map(row).collect::<Vec<_>>()
        };
        let (mut whole, mut parts, mut held) = (0, 0, 0);
        for seed in 1..=800_u64 {
            let mut now = seed;
            let mut to = |n: u64| {
                now = now.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
                (now >> 33) % n
            };
            let first = [1, 40][to(2) as usize];
            let mut all: Vec<Item> = vec![];
            for turn in 0..3 + to(6) {
                let mut add = |body| {
                    let n = first + all.len() as u64;
                    all.push(Item { at: n as Ms * 1_000, ..item(n, 1, Some(turn), body) });
                };
                if to(5) > 0 {
                    add(said(Sent::Taken));
                }
                for _ in 0..to(9) {
                    let call =
                        |tool, state| Call { tool, target: "a".into(), state, took: Some(900), ..Call::default() };
                    let changes = Some(Changes { files: 1, added: to(9) as u32, removed: to(9) as u32 });
                    let written =
                        Call { target: format!("{}.ts", to(4)), changes, ..call(Tool::Write, CallState::Done) };
                    let helper = Some(ThingId(id(to(3) + 900)));
                    add(match to(40) {
                        0..8 => Body::Thought { text: "It could be the till".into(), took: Some(900) },
                        8..18 => Body::Words { text: "OK".into(), done: true },
                        18..24 => Body::Call(call(Tool::Read, CallState::Done)),
                        24..32 => Body::Call(written),
                        32..35 => Body::Plan(Plan::default()),
                        35..38 => Body::Call(Call { helper, ..call(Tool::Agent, CallState::Done) }),
                        38 => Body::Call(Call { behind: true, ..call(Tool::Run, CallState::Running) }),
                        _ => said(Sent::Waiting),
                    });
                }
                if to(6) > 0 {
                    let spent = Spent { memory: Some((to(90), 200)).filter(|_| to(3) == 0), ..Spent::default() };
                    add(Body::Ended(Ended { spent: Some(spent), ..Ended::default() }));
                }
            }
            let mut chat = Chat::new(ThingId(id(0)), false);
            (chat.since, chat.stands) =
                (Some(Since { start: StartId(id(1)), rev: 1, half: None, tail: None }), u64::MAX);
            chat.begin(all.clone());
            let (said_before, shown_before) = (says(&chat), shows(&chat));
            let works = |it: ThingId| it == ThingId(id(900));
            chat.lets_go(4, works);
            assert_eq!(says(&chat), said_before, "seed {seed}, without {} of {}", chat.from() - first, all.len());
            let goes = (chat.from() - first) as usize;
            if goes == 0 {
                held += 1;
                assert_eq!(shows(&chat), shown_before, "seed {seed}");
                continue;
            }
            *(if first == 1 { &mut whole } else { &mut parts }) += 1;
            assert!(chat.items.len() >= 4 && is_end(&all[goes - 1]), "seed {seed}");
            let mut alone = Chat::new(ThingId(id(0)), false);
            alone.begin(all[goes..].to_vec());
            assert_eq!(shows(&chat), shows(&alone), "seed {seed}");

            // It goes on, here and in one that kept everything.
            let mut kept = Chat::new(ThingId(id(0)), false);
            kept.since = chat.since;
            kept.begin(all.clone());
            let end = first + all.len() as u64;
            for (n, body) in (end..).zip([said(Sent::Taken), Body::Ended(Ended::default())]) {
                let more = Item { at: n as Ms * 1_000, ..item(n, 2, Some(90), body) };
                chat.take(vec![more.clone()]);
                kept.take(vec![more]);
                assert_eq!(says(&chat), says(&kept), "seed {seed}, and one more");
            }
            chat.take_older(all[..goes].iter().rev().cloned().collect());
            assert_eq!((says(&chat), shows(&chat)), (says(&kept), shows(&kept)), "seed {seed}, all of it again");
        }
        assert!(whole > 100 && parts > 100, "{whole} and {parts} let go of something, {held} did not");
    }

    #[test]
    fn a_step_in_a_long_talk_looks_only_at_the_turn_that_goes_on() {
        let mut chat = Chat::new(ThingId(id(0)), false);
        let any = |n: u64| {
            let body = match n % 10 {
                0 => said(Sent::Taken),
                9 => Body::Ended(Ended::default()),
                _ => Body::Words { text: "OK".into(), done: true },
            };
            item(n, 1, Some(n / 10), body)
        };
        chat.begin((0..5_000).map(any).collect());
        let mut most = 0;
        for n in 5_000..5_009 {
            // Without the comparison that a build for tests makes.
            SEEN.set(0);
            chat.latecomers(chat.sure);
            most = most.max(SEEN.get());
            chat.take(vec![any(n)]);
        }
        assert!(most <= 40, "{most} entries gone through for one more");
    }

    /// Each row of a page that comes knows its place. Looked for by its name it would pass by all that is here already, and
    /// 0.0.12 did so several times for each turn: with a hundred thousand entries a page took 20 ms, and 9 in 0.0.11.
    #[test]
    fn a_page_of_older_ones_passes_by_nothing_that_is_here() {
        // A turn of thirty in which the agent says what comes, thinks, reads, writes one file and lets somebody help.
        let any = |n: u64| {
            let words = |text: String| Body::Words { text, done: true };
            let body = match n % 30 {
                0 => said(Sent::Taken),
                1 | 11 | 21 => words(format!("**Part {n}**\n\nNow the next one.")),
                2 | 12 => Body::Thought { text: "So it is.".into(), took: Some(900) },
                7 | 17 => Body::Call(Call {
                    tool: Tool::Write,
                    target: format!("{}.rs", n / 30),
                    state: CallState::Done,
                    changes: Some(Changes { files: 1, added: 9, removed: 3 }),
                    ..Call::default()
                }),
                9 => call(Tool::Agent, CallState::Done),
                28 => words("OK".into()),
                29 => Body::Ended(Ended::default()),
                _ => call(Tool::Read, CallState::Done),
            };
            item(n, 1, Some(n / 30), body)
        };
        for here in [300, 3_000] {
            let mut chat = Chat::new(ThingId(id(0)), false);
            chat.begin((300..300 + here).map(any).collect());
            PASSED.set(0);
            chat.take_older((0..300).rev().map(any).collect());
            assert_eq!(chat.from(), 0);
            // The end of the last turn is looked at four times, and its newest step is found from there.
            assert_eq!(PASSED.get(), 7, "entries passed by for a page, {here} were here");
        }
    }

    fn ran(target: &str, state: CallState) -> Body {
        Body::Call(nova_model::Call { tool: Tool::Run, target: target.into(), state, ..Default::default() })
    }

    /// Of the second reader, counted and not timed: a clock says something else on each machine. Each step is read when it comes
    /// and when it changes, and one more asks for what is known of those before it no more than a few times each.
    #[test]
    fn a_turn_of_a_thousand_steps_reads_each_of_them_when_it_changes_and_never_again() {
        use crate::kept::tests::{ASKED, READ};
        const STEPS: u64 = 1_000;
        let mut chat = Chat::new(ThingId(id(0)), false);
        chat.begin(vec![item(1, 1, Some(1), said(Sent::Taken))]);
        let of = |n: u64, state| {
            let (tool, target) = match n % 4 {
                0 => (Tool::Read, format!("src/{n}.ts")),
                1 => (Tool::Run, format!("node a.mjs {n}")),
                2 => (Tool::Other("mcp__linear__get_issue".into()), format!("Issue {n}")),
                _ => (Tool::Run, "npm test".into()),
            };
            Body::Call(nova_model::Call { tool, target, state, ..Default::default() })
        };
        READ.set(0);
        let mut most = 0;
        for n in 2..STEPS + 2 {
            for (rev, state) in [(n * 2, CallState::Running), (n * 2 + 1, CallState::Done)] {
                ASKED.set(0);
                chat.take(vec![item(n, rev, Some(1), of(n, state))]);
                most = most.max(ASKED.get() / n);
            }
        }
        assert_eq!(READ.get(), 2 * STEPS);
        chat.take(vec![item(STEPS + 2, 9_000, Some(1), Body::Ended(Ended::default()))]);
        assert_eq!(READ.get(), 2 * STEPS, "it is over, and nothing is read again");
        assert!(most <= 4, "asked {most} times for each of them");
    }

    /// A turn that goes on all night has thousands of steps, and its chapter says how many of them are done. For each further
    /// one every line of it was looked for by its name, past all that came after it, and every step in each of the lines, three
    /// times: 25 ms with three thousand steps, and 8 in 0.0.11.
    #[test]
    fn one_more_step_in_a_long_turn_passes_by_each_of_them_a_few_times() {
        let any = |n: u64, state: CallState| {
            let (tool, target) = match n % 4 {
                0 => (Tool::Read, format!("part-{n}.rs")),
                1 => (Tool::Run, format!("cargo test part_{n}")),
                2 => (Tool::Write, format!("part-{n}.rs")),
                _ => (Tool::Search, format!("fn part_{n}")),
            };
            item(n, 1, Some(1), Body::Call(Call { tool, target, state, ..Call::default() }))
        };
        for steps in [100, 400] {
            let mut chat = Chat::new(ThingId(id(0)), false);
            chat.begin(vec![item(1, 1, Some(1), said(Sent::Taken))]);
            chat.take((2..steps).map(|n| any(n, CallState::Done)).collect());
            assert!(chat.slots.iter().any(|it| it.id.part == Part::Past), "no line over those that are done");
            PASSED.set(0);
            chat.take(vec![any(steps, CallState::Running)]);
            let passed = PASSED.get();
            assert!(passed <= 10 * steps, "entries and lines passed by for one more of {steps} steps: {passed}");
        }
    }

    /// A turn of thousands of steps in many parts, or in one, is gone through a few times for one step more, also when somebody
    /// opened it (LEAD, 2 January, #755: 10,000 steps in one part were 50 million comparisons).
    #[test]
    fn a_turn_of_thousands_of_steps_is_gone_through_a_few_times() {
        for parts in [1, 100] {
            for opened in [false, true] {
                let mut looked = vec![];
                for steps in [750, 3_000] {
                    let any = |n: u64| {
                        let body = match n {
                            _ if n == steps && opened => Body::Ended(Ended::default()),
                            _ if n > 1 && n % (steps / parts) == 2 => {
                                Body::Words { text: format!("**Part {n}**"), done: true }
                            }
                            _ => Body::Call(nova_model::Call {
                                target: format!("{n}.ts"),
                                state: CallState::Done,
                                ..Default::default()
                            }),
                        };
                        item(n, 1, Some(1), body)
                    };
                    let mut chat = Chat::new(ThingId(id(0)), false);
                    chat.begin(
                        [item(1, 1, Some(1), said(Sent::Taken))].into_iter().chain((2..=steps).map(any)).collect(),
                    );
                    if opened {
                        let line = chat
                            .slots
                            .iter()
                            .map(|it| it.id)
                            .find(|it| it.part == Part::Fold)
                            .expect("a line of the turn");
                        LOOKED.set(0);
                        chat.unfold(line);
                    } else {
                        LOOKED.set(0);
                        chat.take(vec![any(steps + 1)]);
                    }
                    looked.push(LOOKED.get());
                }
                assert!(looked[1] <= 6 * looked[0].max(750), "{parts} parts, opened {opened}: {looked:?}");
                assert!(looked[1] <= 80 * 3_000, "{parts} parts, opened {opened}: {looked:?}");
            }
        }
    }

    /// Steps that come one by one and become others leave the same red as all of them read at once.
    #[test]
    fn what_is_wrong_does_not_depend_on_how_the_steps_came() {
        let mut seen = 0;
        for seed in 1..200_u64 {
            let mut by = seed * 7919;
            let mut any = |most: u64| {
                by = by.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
                (by >> 33) % most
            };
            let (mut chat, mut all) = (Chat::new(ThingId(id(0)), false), vec![item(1, 1, Some(1), said(Sent::Taken))]);
            chat.begin(all.clone());
            for rev in 2..60 {
                let state = [CallState::Failed, CallState::Done, CallState::Running][any(3) as usize];
                let target = ["npm test", "npm run build", "npm test | tail", "npm test --silent"][any(4) as usize];
                let body = if any(12) == 0 { Body::Ended(Ended::default()) } else { ran(target, state) };
                let calls: Vec<_> = (0..all.len()).filter(|at| matches!(all[*at].body, Body::Call(_))).collect();
                let one = if any(3) == 0 && !calls.is_empty() {
                    let at = calls[any(calls.len() as u64) as usize];
                    all[at] = item(all[at].n, rev, Some(1), ran(target, state));
                    all[at].clone()
                } else {
                    all.push(item(all.len() as u64 + 1, rev, Some(1), body));
                    all[all.len() - 1].clone()
                };
                chat.take(vec![one]);
                // Its computer broke before it had written down the last of them, and says all of it anew.
                if any(9) == 0 && all.len() > 3 {
                    all.truncate(all.len() - 1 - any(2) as usize);
                    chat.begin(all.clone());
                }
                let mut alone = Chat::new(ThingId(id(0)), false);
                alone.begin(all.clone());
                assert_eq!(chat.wrong, alone.wrong, "seed {seed}, step {rev}: {all:#?}");
                seen += chat.wrong.len();
            }
        }
        assert!(seen > 1_000, "{seen}");
    }
}
