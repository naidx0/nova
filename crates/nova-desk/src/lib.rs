//! Everything a window knows and decides. No drawing, no files, no sockets, no clock: bytes and time come in as
//! arguments, and what has to be done comes out as `Out`s. See `docs/plans/desk.md`.
//!
//! The app says the time, hands in what happened, then calls `take` and does what it says, in order. Then it draws.
#![forbid(unsafe_code)]

mod able;
mod absent;
pub mod accounts;
mod acts;
pub mod adds;
mod aside;
pub mod attached;
mod away;
mod batches;
mod behind;
pub mod brings;
mod bundles;
mod by_hand;
pub mod came;
mod card;
pub mod carry;
mod chart;
mod chat;
pub mod cites;
mod command;
pub mod connected;
mod control;
mod deeds;
mod does;
pub mod door;
mod drafts;
mod eight;
mod errands;
mod find;
pub mod first;
mod folds;
mod fork;
mod given;
pub mod goals;
mod groups;
mod habits;
mod halves;
mod heads;
mod health;
mod held;
mod here;
mod hints;
mod holds;
mod hops;
mod inbox;
mod jobs;
mod kept;
mod keys;
pub mod known;
mod leans;
pub mod leaving;
mod letters;
mod line;
mod list;
mod looks;
mod made;
mod missed;
mod models;
mod moments;
mod moves;
mod names;
pub mod notice;
mod numbered;
mod own;
pub use own::is_code;
mod places;
mod plans;
mod proof;
pub mod relay;
mod roads;
mod rooms;
pub mod roster;
mod routines;
mod row;
mod same;
pub mod search;
pub mod seats;
mod servers;
pub mod services;
pub mod settings;
mod short;
pub mod signed;
pub mod skills;
pub mod sorts;
pub mod sources;
mod steers;
pub mod steps;
mod story;
pub use deeds::{Now, Opened, Uses, WayTo};
pub use story::CARD;
pub use story::{BLOCK, Tally};
pub mod panels;
mod swap;
pub mod table;
mod takes;
mod taste;
pub mod there;
pub mod through;
mod turns;
mod unused;
mod usage;
mod uses;
mod waits;
mod weighs;
pub mod went;
pub mod whence;
pub mod words;
pub mod works;
pub mod wrote;

pub use absent::Absent;
pub use acts::{CameBack, IN_NUMBERS, LineNote};
pub use aside::AtBox;
pub use away::Back;
pub use batches::{Batch, ByBatch, Next};
pub use bundles::{Bundle, COLOURS};
pub use card::{Button, Card, Goes, Letter, Press, Shows, letter, sends};
pub use chart::{Did, Dot, SOURCE};
pub use chat::{AGAIN as START_AGAIN, Command as Runs, File, Hand, Helper, Part, RowId, Splice, Thinks, then};
pub use control::{Done, ways};
pub use does::{BROKE, CanDo, Doable, IMPORT, Where, telling};
pub use drafts::With;
pub use eight::Leaves;
pub use find::Hit;
pub use groups::{Group, Left, Lines, SIZES};
pub use halves::CanCome;
pub use hints::{Help, Hint, Near};
pub use holds::GoesOn;
pub use hops::{Among, Arrived, Job, Passed, Talk, Trace};
pub use jobs::{LeftBehind, holds, job_name};
pub use keys::{Command, KEYS, Key, command};
pub use line::{Meter, Number, is_full, load_meters, load_words, percent, size, speed};
pub use list::{Computer, Entry, Look, Need, Open, Project, Sentence, WaitsFor};
pub use looks::{RanOn, Run};
pub use made::Out as CameOut;
pub use models::{Choosing, InList, Model, Move, Provider};
pub use names::{Offer, Offered, Wish, sign};
pub use notice::Notice;
pub use numbered::{Common, Order, RowNumber, RowStands};
pub use places::{Area, Divider, Fact, Held as Hold, Onto, Pane, PaneId, Side, Stood, Strip, Tab, TabId, View};
pub use plans::{Doing, Far, Under, far, goes, plan_says};
pub use proof::{Changed, Proof, Ran as TestRun, Shows as Proves, Stand, Tests};
pub use row::{Close, End, Is, Line, Message, Question, Reads, Row, Shot, Told};
pub use servers::Added;
pub use short::{command as command_name, name as short_name, one as one_word, page as page_name};
pub use steers::BOX_KEYS;
pub use swap::{Speaker, Swap};
pub use takes::{Taker, memory};
pub use turns::Leads;
pub use usage::{Even, Extra, Limit, Model as ModelUse, Much, Other, Plan as PlanUse, Series};
pub use waits::Waits;
pub use weighs::{Weight, written};

use acts::Slip;
use chat::{Chat, Keeps};
use find::Looked;
use held::Held;
use list::List;
pub use moves::Moved;
use nova_model::{
    ActId, AgentInfo, AskState, Body, Copied, Down, DraftId, Fares, Fill, Get, Goal, Gone, Got, Half, HostId, ItemId,
    Kind, Mark, MemoryId, Ms, Plan, Rights, Row as Said, ServerId, Since, Slash, Soon, Stage, StartId, Thing, ThingId,
    Up, Work, WorkspaceId,
    files::Files,
    health::{Device, Logged, Part as Of, Spending, Used},
    parts,
    sums::{self, Sums},
};
use places::Places;
use serde::{Deserialize, Serialize};
pub use settings::SIGN_INS;
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;
use taste::Taste;
pub use taste::{DOORS, GAVE, Ground, MARKS, SHARED, SignIns};
pub use unused::{Closed, WentAway};
use uuid::Uuid;

/// Items a thread opens with, and how many a page before them has.
/// The road to the computer that the person sits at.
pub const HERE: &str = "here";
const PAGE: u32 = 100;
/// So many that wait for the person stand under an answer of Nova with what they ask. Of the others it says how many.
pub const ASKING: usize = 3;
/// So many rows back a list is looked for that stands at the side of its talk.
const LIST_BACK: usize = 2_000;
/// How many a page has on the way to something far back. An engine never gives more at once, whatever its version.
const FAR: u32 = 500;
/// And when the page before was light: it holds up nothing that comes behind it for longer than a usual one.
const LIGHT: u32 = 250;
/// So many at once fill a hole in a talk: whoever reads before it waits for all of them.
const FILLS: u32 = 500;
/// From so many who help on they are a swarm: one sees how far it is, and not what each of them does.
pub const SWARM: usize = 13;

/// Threads that stay in memory after the person left them, so that going back shows them at once.
const CHATS: usize = 12;
/// And of those whose tab stands open, which is where one goes back to.
const IN_TABS: usize = 40;
/// So long after the person left it a thread keeps all that came while it was open: who goes to and fro reads on.
const LEFT: Ms = 60_000;
/// And so long after it no more of it stays than what one sees when one comes back, and the engine has the rest.
const RESTS: Ms = 300_000;
/// So long a line may take to come about. Nearly all do in a few seconds, also in a bad net.
const COMES: Ms = 60_000;
/// Nobody looks so much later than it wanted to unless this computer slept.
const LATE: Ms = 5_000;
/// So long what is done is new also to whoever looks on.
const A_MOMENT: Ms = 10_000;

/// What the app does, in this order.
#[derive(Clone, Debug, PartialEq)]
pub enum Out {
    /// Write this piece whole under its name, or remove it. `now`: it must be on the disk itself before the next `Out`
    /// is looked at, and when that fails nothing goes on. Else within a second; a later one replaces it.
    Keep {
        name: String,
        bytes: Option<Vec<u8>>,
        now: bool,
    },
    /// For the link of this road.
    Say {
        road: String,
        up: Up,
    },
    Show(Show),
}

/// What is different, so what to draw again.
#[derive(Clone, Debug, PartialEq)]
pub enum Show {
    /// Which threads stand where at the left.
    List,
    /// The words or the mark of one thing: at the left, in its pane and its tab.
    Thing(ThingId),
    /// The tabs or the panes.
    Tabs,
    /// What went by itself, see `Desk::tidied_line`.
    Tidied,
    /// An edge between two panes was pulled, and nothing else is different. It comes with each movement of a hand.
    Edge,
    /// Exactly these rows of a thread. Do them in order.
    Rows {
        thing: ThingId,
        splice: Splice,
    },
    /// Something around the rows: it is loaded, there is more before it, it cannot be opened.
    Chat(ThingId),
    /// The thought that streams in this thread has more words, and nothing else is new.
    Thinks(ThingId),
    /// A step that runs in this thread said more, and its row is the same one.
    Says(ThingId),
    /// The box of a thread: its words, model or button.
    Box(ThingId),
    Computers,
    /// What is to be done in this thread.
    Plan(ThingId),
    /// What agents said to each other in the work that began there.
    Trace(ThingId),
    /// The command centre: what needs the person, what runs, what is remembered.
    Control,
    Models,
    /// Which programs take a computer, and which folders its disk.
    Takes,
    /// What was found, or who still looks.
    Found,
    /// This row is the one the person wanted to see: scroll there.
    At {
        thing: ThingId,
        row: usize,
    },
    /// The person read here when they left the talk: it begins with this row again.
    On {
        thing: ThingId,
        row: usize,
    },
    /// It is settled or gone for good. Whoever draws a page of it can let go of the page.
    Over(ThingId),
    /// The person left the room at the end of this road, and its computer knows.
    Left(String),
    /// Words to those who help here were taken back. One has them in its box again, so none stand here. Those to several go
    /// where one tells several, with the same ones chosen.
    Back {
        of: ThingId,
        to: Vec<ThingId>,
        words: String,
    },
    /// Words for the person that go away by themselves.
    Note(String),
    /// The same of presses that no link took to their computer. `again`: they can still be done, see `Desk::do_missed`.
    Missed {
        words: String,
        again: bool,
    },
    /// The person wants to the address of this page, also when its site asks them to sign in first.
    Bound(ThingId),
    /// This one is read in the Inbox: it has no place of its own elsewhere.
    Reads(notice::About),
}

/// The five shapes of work.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Shape {
    Think,
    Read,
    Write,
    Run,
    Helpers,
}

/// The one mark of a thread or a tab. Colour is the state, shape is the work.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Sign {
    None,
    Works(Shape),
    /// Its turn ended, and something it began still runs: a helper, or a command in the background.
    Waits,
    NeedsYou,
    /// Done, and not looked at.
    New,
    Seen,
    /// The limit of its plan is reached. Nothing went wrong.
    Limit,
    Stopped,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Reach {
    /// A link is being made, or its list is on the way.
    Coming,
    Here,
    #[default]
    Away,
}

/// What lies on top of everything, if something does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Over {
    #[default]
    Nothing,
    Find,
    Settings,
}

/// A session that only the person can let go on, as it stands under the words of Nova that tell of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Asking<'a> {
    pub thing: ThingId,
    pub name: &'a str,
    pub asks: &'a str,
}

/// The box of a thread.
#[derive(Clone, Debug, PartialEq)]
pub struct Paper<'a> {
    pub text: &'a str,
    pub files: &'a [String],
    pub hint: &'static str,
    /// Where it works. Nothing when that is made with the first message.
    pub project: Option<&'a str>,
    /// The computer it is on, or a new one would be, when there are several; and whether that is away, so that what is
    /// sent waits.
    pub computer: Option<&'a str>,
    pub away: bool,
    pub model: String,
    pub effort: String,
    /// The button stops the turn: something runs and nothing is typed. Else it sends.
    pub stops: bool,
    /// Something runs, whatever is typed, and whether the person has stopped it and it has not ended yet.
    pub works: bool,
    pub stopping: bool,
    /// What is sent now is read only when it is done.
    pub later: bool,
}

/// What the round button of a box is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Round {
    /// Nothing is typed and nothing runs.
    Rests,
    Send,
    /// It was sent, and the agent has given no sign yet. A press stops it all the same.
    Waits,
    Stop,
    /// It was heard. There is nothing more to press.
    Stopping,
}

/// What stands around the rows of a thread.
#[derive(Clone, Debug, PartialEq)]
pub struct Around {
    pub loaded: bool,
    /// There is more before the first row: call `scrolled_up` when the person gets near it.
    pub older: bool,
    /// Why there is nothing to see.
    pub trouble: Option<String>,
    /// Under the last row while a turn runs: its shape and what it does.
    pub now: Option<(Shape, String)>,
    /// How full the memory of its agent is, as far as it said so.
    pub memory: Option<Fill>,
}

#[derive(Default)]
pub(crate) struct Host {
    pub road: Option<String>,
    pub id: Option<HostId>,
    /// What it calls itself. `called` is for whoever reads it.
    pub name: String,
    /// The same, with a number where another one has that name: see `tells_apart`.
    pub called: String,
    pub laptop: bool,
    /// What it says that it is. Nothing from an older version.
    pub made: Option<nova_model::computer::Kind>,
    /// The Nova that ran there when it was last here.
    pub version: String,
    system: String,
    /// Its main agent.
    nova: Option<ThingId>,
    pub reach: Reach,
    pub trouble: String,
    /// When it was last here.
    pub seen: Ms,
    /// When all of its list was here last. 0: nobody wrote that down. See `may_have`.
    whole: Ms,
    /// The start of the host that speaks.
    start: Option<StartId>,
    /// Up to where the list is known.
    since: Option<Since>,
    /// News of the list came, and not yet the answer that says that all of it is here.
    half: bool,
    /// The list is read from the beginning, and this is what was in it so far. The rest is void when all of it is there.
    named: Option<HashSet<Uuid>>,
    /// How far its clock is ahead of this one.
    fast: Ms,
    /// The link was told to watch the list.
    watching: bool,
    /// The answer to this question comes when all of the list is there.
    fence: u64,
    there: bool,
    pub agents: Vec<AgentInfo>,
    pub devices: Vec<Device>,
    /// The door for other programs there. Nothing until it said so, or it is from before there was one.
    pub door: Option<nova_model::door::Door>,
    rights: Option<Rights>,
    /// The last press on them, until it is done.
    lets: Option<health::Lets>,
    pub plans: Vec<Used>,
    /// What goes on there for its sessions.
    jobs: Vec<nova_model::Job>,
    /// What waits there for a word of the person, of all that came in.
    asking: came::Asking,
    /// When it was asked for them last.
    plans_asked: Option<Ms>,
    /// What the turns of the last days used there. Nothing while it has not said it: an older engine does not know.
    spent: Option<Vec<Spending>>,
    /// The same as the agents' programs wrote it down themselves, as far as it was read.
    logged: Logged,
    /// What takes it, as long as somebody looks at that.
    takes: takes::Heard,
    /// How often sessions were given there what is remembered, once it has said so, and how it stood when that was asked for.
    given: Option<nova_model::Given>,
    given_of: Option<panels::Stood>,
    /// What each job there holds, as long as somebody looks.
    weights: jobs::Weights,
    /// What Nova and its errands made there, once it has said so, and how it stood with them when that was asked for.
    library: Option<Vec<nova_model::Piece>>,
    library_of: Option<(usize, Ms)>,
    /// More of it lies there after this one.
    library_to: Option<own::Last>,
    /// The older ones are here, and are looked at once more from here on: some may be gone since.
    library_again: Option<own::Last>,
    /// An older Nova is there. It has more, and cannot say what.
    library_short: bool,
    /// How often agents used the services there, once somebody asked.
    server_uses: Option<nova_model::ServerUses>,
    /// What only some of its agents have as skills.
    own_skills: Option<nova_model::OwnSkills>,
    /// What the engine found there for these words.
    found: (String, Vec<nova_model::Piece>),
    /// It is too old to put away what nobody uses.
    no_tidy: bool,
    /// Something can have been made there that the other computers have to hear of.
    makes: bool,
    pub health: HashMap<Of, health::Checked>,
    /// Of another computer of the person: whether GitHub is signed in there. Nothing without its program.
    pub(crate) github: Option<bool>,
    /// And the names of its plugins, with the services that came with each.
    pub(crate) plugins: Vec<nova_model::servers::Plugin>,
    /// It said who can answer there, now or the last time.
    pub agents_known: bool,
    /// When the first of them that could answer was asked last and said nothing, and whether that took too long already.
    waits: Ms,
    late: bool,
    /// How many had not said how they are the last time, and how often that was so with nothing new.
    silent: (usize, u8),
    changed: bool,
    /// Another plan is put away than its list on the disk says.
    off: bool,
    looked: Looked,
    /// Since when its line is being made.
    coming: Ms,
    /// The last word about each sentence sent since this computer was reached.
    told: HashMap<MemoryId, (Ms, String)>,
    /// Where one is signed in there, and out of what. Nothing: it did not say it, and an older Nova cannot.
    signed: Option<nova_model::Signed>,
    /// Of what one signed out, as it was told since it was reached.
    outs_told: Vec<nova_model::SignOut>,
    /// A room that is no more. Its place stays, because the others are known by theirs.
    pub over: bool,
}

impl Host {
    /// It lets this window into one thread only, so it has no main agent for it.
    pub fn room(&self) -> bool {
        self.nova.is_some_and(|nova| nova.0.is_nil())
    }

    /// The pairing is over at its end. It is awake and lets nobody in, so nothing there works by waiting for it.
    pub(crate) fn refused(&self) -> bool {
        self.reach != Reach::Here && self.trouble == nova_model::NO_ENTRY
    }

    /// Who has to come back before anything goes on there.
    pub fn called(&self) -> &str {
        if self.road.as_deref() == Some(HERE) { words::ENGINE } else { &self.name }
    }

    /// All that is there is known. A list from last time, or from before a break, is not enough.
    pub fn listed(&self) -> bool {
        self.there && self.reach == Reach::Here
    }

    /// All of its list was read once, now or the last time.
    pub fn known(&self) -> bool {
        self.since.is_some() && !self.half
    }

    /// The session of one of the person's helpers can still be in what it has not said. Not in a room of somebody else, and
    /// nobody waits for one that lets this window in no more.
    fn may_say(&self) -> bool {
        let closed = self.reach != Reach::Here && self.trouble == words::CLOSED;
        self.road.is_some() && !self.over && !self.room() && !self.refused() && !closed
    }

    /// It said once what it has, also while the news since then come in.
    fn said_all(&self) -> bool {
        self.since.is_some() && self.named.is_none()
    }

    /// A session that is not known here can be there, when one that it began was made at `then`. Not once all of its list is
    /// here, or was after that.
    fn may_have(&self, then: Ms) -> bool {
        self.may_say() && !self.listed() && (self.since.is_none() || then > self.whole - APART)
    }

    /// The line to it is not there any more, and up to now all of its list was here.
    fn was_whole(&mut self, now: Ms) {
        if self.listed() {
            self.whole = now;
        }
    }
}

/// So long a line can have been dead before one knows it, and so far two clocks may be apart.
const APART: Ms = 5 * 60_000;

/// So many deleted sessions are remembered, whether somebody helps them or not.
const LOST: usize = 100;

/// Any question does to learn that everything asked for before it is here: its answer cannot overtake the others.
const NOTHING: Get = Get::Older { thing: ThingId(Uuid::nil()), before: 0, count: 0, light: false };

enum Asked {
    Fence,
    /// Since when.
    Agents,
    Open,
    Older(ThingId),
    /// All of a few steps of which only the end is here.
    Whole(ThingId),
    /// The next page of the hole behind what the person reads, before this place.
    Between(ThingId, u64),
    Find,
    Server,
    Plugins,
    /// Those of another computer.
    TheirPlugins,
    /// What another computer of the person has, or what of it came.
    Carry,
    /// The engine here was told which extensions and settings there are.
    CarryTold,
    /// The same of the sites at which one is signed in.
    SitesTold,
    ServerUses,
    /// Whether some are to come.
    OwnSkills(bool),
    SignIn(ServerId),
    Check(Of),
    /// The files of this project or folder, for the box of the thread that somebody began to write in. Until they come the
    /// thread can have moved to another one.
    Names(ThingId, (WorkspaceId, Option<String>)),
    /// Whether somebody had typed the sign.
    Slashes(ThingId, (WorkspaceId, String), bool),
    Skills(WorkspaceId),
    SkillWays(WorkspaceId),
    SkillLinks(WorkspaceId, String),
    Plans,
    Renew,
    Spent,
    Logged,
    /// What takes that computer, or with true its disk.
    Takes(bool),
    /// What each job holds there.
    Holds,
    Library,
    /// How often sessions were given what is remembered.
    Given,
    Moments(moments::Of),
    Came(came::Of),
    LibraryAfter(own::Last),
    Made(String),
    Showed(ItemId),
    /// How far this one knows what that computer has, and what it was told last.
    Shelve(usize, Option<Ms>),
    /// What this one has that is new to that computer.
    MadeSince(usize),
    /// A piece of a file, up to here.
    Bring(Uuid, usize),
    /// What agents said to each other in this work, before this place.
    Hops(ThingId, Option<u64>),
    /// Where the work of this helper can go on.
    Places(ThingId),
    /// Where all of this session can go on.
    Elsewhere(ThingId),
}

/// Ids out of the time and the luck the app gave.
#[derive(Default)]
struct Luck([u64; 2]);

impl Luck {
    pub fn id(&mut self, now: Ms) -> Uuid {
        let mut bytes = [0; 10];
        for (state, to) in self.0.iter_mut().zip([0..8, 2..10]) {
            // SplitMix64: every state gives another number.
            *state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
            let mut z = *state;
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            bytes[to].iter_mut().zip((z ^ (z >> 31)).to_le_bytes()).for_each(|(b, n)| *b ^= n);
        }
        uuid::Builder::from_unix_timestamp_millis(now.max(0) as u64, &bytes).into_uuid()
    }
}

/// So many of those are kept.
const SHOWED: usize = 80;

#[derive(Default)]
pub struct Desk {
    tried: Vec<chart::Tried>,
    index: bool,
    now: Ms,
    luck: Luck,
    outs: Vec<Out>,
    came: came::Came,
    files: attached::Files,
    writes: wrote::Writes,
    to_agents: went::Given,
    /// Files on their way to another computer, and where those that arrived lie here.
    gifts: HashMap<Uuid, given::Gift>,
    given: HashMap<String, (usize, String)>,
    /// Where the work of those in sight can go on, as the engine says, with how all stood when it was asked.
    goes_to: HashMap<ThingId, ((u64, Vec<Reach>), Option<Vec<nova_model::Place>>)>,
    rooms: relay::Rooms,
    goes_where: leaving::Where,
    /// Of those that work on another computer: which one has the session that sent them, how far it knows them to be, and since
    /// when it hears nothing from there.
    sent_far: HashMap<ThingId, (usize, nova_model::Relay, Option<Ms>)>,
    /// The person lets the work of these go on elsewhere, and is led there.
    leads: Vec<ThingId>,
    /// What was done to what is remembered, by computer and folder.
    moments: HashMap<(usize, Option<String>), moments::Heard>,
    /// The windows of other programs that are lent at this one, as its window says.
    pub lent: Vec<nova_model::Lent>,
    /// Of the last text that was pasted to add a server.
    pub added: Option<Added>,
    pub plugins: Vec<nova_model::servers::Plugin>,
    plugin_query: u64,
    /// This computer said which it has.
    pub(crate) plugins_known: bool,
    /// They were asked for before its engine was there.
    pub(crate) plugins_late: bool,
    /// The question behind that.
    adding: u64,
    visits: std::collections::VecDeque<(ServerId, nova_model::servers::Visit)>,
    /// The person closed the page where these ask for their Allow.
    shut_allow: std::collections::HashSet<ServerId>,
    pub(crate) hosts: Vec<Host>,
    /// Another one after each change of what was made or found.
    library_rev: u64,
    /// What agents only showed in their talks, for the small pictures of the library: the last that came first.
    showed: std::collections::VecDeque<(ItemId, String)>,
    asks_showed: std::collections::HashSet<ItemId>,
    /// What the person looks for in the library now.
    pub(crate) seeks_made: String,
    /// Every row as it shows: what the host said, with what was asked for here laid over it.
    pub(crate) rows: held::Rows,
    /// What the host said about rows that have something laid over them.
    under: HashMap<Uuid, Option<Said>>,
    slips: BTreeMap<Uuid, Slip>,
    /// The empty halves that are a whole new tab: they offer none that is open.
    whole_halves: HashSet<ThingId>,
    /// What each act that waits is about.
    acts: HashMap<ActId, Uuid>,
    seq: u64,
    /// What is open in the other windows.
    open_beside: HashSet<ThingId>,
    /// Slips that changed by typing and go to the disk with the next `take`.
    typing: BTreeSet<Uuid>,
    /// Slips with something in them that was done.
    answered: BTreeSet<Uuid>,
    /// Messages that the person wants back and that their agent may have read. What it says comes with the message.
    wants_back: BTreeSet<ItemId>,
    draws_cards: bool,
    /// The messages that wait and are being changed here.
    edits: BTreeMap<ThingId, waits::Edit>,
    /// Escape was pressed in its box, and when.
    escaped: Option<(ThingId, Ms)>,
    /// What was said into the work a moment ago, and until when it stands there as sent by itself: `waits.rs`.
    goes_in: Vec<(ThingId, ItemId, Ms)>,
    /// Where the key that goes through what waits led, and from where.
    led: Option<turns::Led>,
    /// What is sent from this new tab begins behind it, and the tab stays an empty one.
    stays_new: Option<ThingId>,
    /// Which of the person's own words the arrow brought into the box.
    recalled: Option<(ThingId, ItemId)>,
    /// What was removed of those that wait, the last one last, and whether it is to come back once its agent has given it
    /// back.
    removed: Vec<(ThingId, ItemId, waits::Undo)>,
    /// The message whose late words went last.
    late: HashMap<ThingId, ItemId>,
    /// Plans whose offer was put away in this version, which their computer cannot keep: see `take_off_only_here`.
    off_only_here: Vec<(ThingId, Uuid)>,
    chats: Vec<Chat>,
    /// The files of projects, or of the folder in which one works for them, and when they were asked for.
    names: HashMap<(WorkspaceId, Option<String>), (Ms, Arc<Files>)>,
    /// The same for what the program of an agent does behind `/` in a project.
    slashes: HashMap<(WorkspaceId, String), (Ms, Vec<Slash>)>,
    skills: HashMap<WorkspaceId, skills::List>,
    skill_links: HashMap<WorkspaceId, skills::Preview>,
    /// Which of them can go, and which did.
    skill_ways: HashMap<WorkspaceId, nova_model::SkillWays>,
    /// Those that went from here.
    skills_went: Vec<skills::Went>,
    asked: HashMap<u64, (usize, Asked)>,
    asks: u64,
    /// Where an agent starts already, for which tab, and when that was said last.
    pub(crate) soon: Option<(usize, Soon, Ms)>,
    places: Places,
    taste: Taste,
    taste_was: taste::Was,
    groups: groups::Groups,
    newer: groups::Newer,
    kept_places: Vec<u8>,
    /// What was read at the start was compared with what is so now.
    wrote_places: bool,
    /// How all stood before an edge was pulled, which one, and how far.
    pulled: Option<(Places, PaneId, f32)>,
    /// As they were shown last.
    shown_places: Places,
    traces: HashMap<ThingId, Trace>,
    /// The pages of messages that show only those of one block.
    among: HashMap<ThingId, Among>,
    /// Something may have changed in what agents say to each other, or in how those that help stand.
    told: bool,
    /// The session that one went to from the messages of this work.
    came_by: Option<(ThingId, ThingId)>,
    /// See `asks_for_less`.
    less: bool,
    /// See `finishes_no_words`.
    unfinished: bool,
    list: List,
    /// The lists have to be made again.
    stale: bool,
    /// How often they were.
    listed: u64,
    /// So many sessions have room beside each other. None: nobody said how wide the window is.
    most_beside: Option<usize>,
    /// Sessions that go on with more than the person said last, and when their turn began.
    as_begun: Vec<(ThingId, Ms)>,
    /// Something that is remembered came or went, so another computer may lack it.
    carries: bool,
    /// So often the engine here said where one is signed in, since this window is open.
    signed_said: u64,
    /// What another computer has that one can bring over, and what came.
    carry: carry::Carry,
    ahead: Ms,
    choosing: Option<Choosing>,
    /// The favourites, the first one first.
    stars: Vec<models::Star>,
    /// What this person wrote. It is read beside the window, which waits for nothing.
    habits: std::sync::Arc<std::sync::OnceLock<habits::Habits>>,
    lessons: Vec<habits::Lesson>,
    /// What lies over the window, and where the person was when it came: it goes when they go somewhere else.
    over: (Over, View),
    /// What opens now gets a tab of its own, and whether that is in front.
    apart: Option<bool>,
    /// What was closed together last, until it is taken back.
    tidied: Option<holds::Tidied>,
    /// What goes on in what was closed just now, until the person was told.
    going_on: Option<holds::GoesOn>,
    /// The jobs that were stopped here, and when each was gone.
    jobs_stopped: HashMap<nova_model::JobId, Option<Ms>>,
    /// The main agent's talk lies over the window, whatever is in front.
    reached: Option<ThingId>,
    folds: folds::Folds,
    eight: eight::Eight,
    /// Of each session whom of its helpers the person looks at below the list of them.
    looks: HashMap<ThingId, ThingId>,
    /// When somebody last looked at Nova's talk, and from when to when nobody did before they came back.
    looked: Ms,
    back: Option<(Ms, Ms)>,
    focus: bool,
    away: control::Away,
    /// What Find looks for, and what it has.
    finds: String,
    hits: Vec<find::Place>,
    /// The item of a thread that the person wants to see, and where they read in those that came into sight.
    seek: Vec<find::Sought>,
    /// The talks in sight: whoever draws them knows where one reads.
    seen_since: HashSet<ThingId>,
    /// Threads whose turn the person stopped, the last end there was then, when, and whether the host heard Stop.
    stopped: HashMap<ThingId, (Option<ItemId>, Ms, bool)>,
    /// What went away with a link and was not said yet, and what the last such line told of.
    missed: Vec<missed::Missed>,
    not_done: Vec<missed::Missed>,
    /// The computer did not take the person's answer to this question, and which one is open in its place: mostly the same.
    /// Until they answer that.
    refused: HashMap<nova_model::AskId, Option<nova_model::AskId>>,
    /// What the engine said to who signs out, until the window has heard it.
    signed_out: Vec<(ActId, Result<(), String>)>,
    /// What the person wrote to be remembered and an engine did not take. The window gives them their words back.
    not_known: Vec<(MemoryId, String)>,
    /// This device, for life, and its name when it is no computer.
    me: Uuid,
    called: Option<String>,
    /// What is typed and not sent, on any device, and how the boxes here stand to it.
    drafts: HashMap<ThingId, BTreeSet<DraftId>>,
    boxes: HashMap<ThingId, drafts::Boxed>,
    /// Boxes to look at with the next `take`.
    unsent: BTreeSet<Uuid>,
    used: uses::Used,
    hands: unused::Hands,
}

/// The first line of a computer's piece. A row stands on each line after it.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Last {
    id: Option<HostId>,
    road: Option<String>,
    name: String,
    laptop: bool,
    made: Option<nova_model::computer::Kind>,
    version: String,
    system: String,
    nova: Option<ThingId>,
    seen: Ms,
    whole: Ms,
    since: Option<Since>,
    agents: Vec<AgentInfo>,
    #[serde(skip_serializing_if = "Option::is_none")]
    github: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    signed: Option<nova_model::Signed>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    plugins: Vec<nova_model::servers::Plugin>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    jobs: Vec<nova_model::Job>,
}

/// What was kept is of the computer that the window is at.
fn is_here(kept: &[u8]) -> bool {
    let last = kept.split(|b| *b == b'\n').find(|line| !line.is_empty());
    let last = last.and_then(|line| serde_json::from_slice::<Last>(line).ok());
    last.is_some_and(|it| it.road.as_deref() == Some(HERE))
}

#[derive(Serialize, Deserialize)]
struct Kept<S> {
    host: Option<HostId>,
    road: Option<String>,
    slip: S,
}

/// Only a complete, unsent action can replace the last saved draft after a crash.
pub fn pending_send(bytes: &[u8]) -> bool {
    serde_json::from_slice::<Kept<Slip>>(bytes).is_ok_and(|kept| !kept.slip.acts.is_empty())
}

fn has_items(kind: &Kind) -> bool {
    matches!(kind, Kind::Thread { .. } | Kind::Room)
}

/// What the plus of a pane with tools can open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Opens {
    Changes,
    Page,
    Terminal,
}

/// How the side of a session is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Aside {
    /// Nothing was opened there.
    Empty,
    Shown,
    /// So much stands in it.
    Hidden(usize),
}

/// Longer than this nobody waits for a stop without a word.
const SLOW: Ms = 3_000;
/// Claude Code moves a command behind its turn after two seconds, to read. One that is still there then stays.
const MOVES: Ms = 3_000;

impl Desk {
    /// Everything that was kept, in any order, the time, and 16 bytes of chance that were never used before.
    pub fn open(kept: impl IntoIterator<Item = (String, Vec<u8>)>, now: Ms, luck: [u8; 16]) -> Self {
        let luck = u128::from_le_bytes(luck);
        let luck = Luck([luck as u64, (luck >> 64) as u64]);
        let mut desk = Self { now, luck, stale: true, focus: true, ..Self::default() };
        let mut slips = vec![];
        let (mut taste, mut habits) = (None, None);
        // The computer that the window is at is the first, whatever its id is: most of what is for "this one" goes there.
        let mut kept: Vec<_> = kept.into_iter().collect();
        kept.sort_by_cached_key(|(name, bytes)| !(name.starts_with("host-") && is_here(bytes)));
        for (name, bytes) in kept {
            if name == SOURCE || name == chart::INDEX {
                let rows = chart::table(&bytes);
                if !desk.index && !rows.is_empty() {
                    desk.index = name == chart::INDEX;
                    desk.tried = rows;
                }
                continue;
            }
            if name == habits::PIECE {
                habits = Some(bytes);
                continue;
            }
            let read = if name == "places" {
                desk.kept_places = bytes.clone();
                let places = serde_json::from_slice(&bytes).ok().and_then(Places::check);
                places.map(|places| desk.places = places).is_some()
            } else if name == taste::PIECE {
                taste = Some(bytes);
                continue;
            } else if name == drafts::PIECE {
                serde_json::from_slice(&bytes).map(|me| desk.me = me).is_ok()
            } else if name == models::STARS {
                serde_json::from_slice(&bytes).map(|stars| desk.stars = stars).is_ok()
            } else if name == control::PIECE {
                desk.away_was(&bytes)
            } else if name == uses::PIECE {
                desk.read_uses(&bytes)
            } else if name == carry::PIECE {
                desk.read_carried(&bytes)
            } else if name == carry::SETTLED {
                desk.read_settled(&bytes)
            } else if name == went::WENT {
                desk.read_went(&bytes)
            } else if name == wrote::PIECE {
                desk.read_letters(&bytes)
            } else if name.starts_with("came-") {
                desk.read_came(&name, &bytes)
            } else if name.starts_with("host-") {
                desk.read_host(&bytes)
            } else if let Some(about) = name.strip_prefix("slip-").and_then(|id| id.parse().ok()) {
                serde_json::from_slice(&bytes).map(|kept: Kept<Slip>| slips.push((about, kept))).is_ok()
            } else {
                continue;
            };
            if !read {
                // Under a name that nothing writes over.
                desk.outs.push(Out::Keep { name: format!("unread-{name}"), bytes: Some(bytes), now: true });
                desk.say_note(words::UNREADABLE);
            }
        }
        desk.reads_habits(habits);
        let places = Some(desk.kept_places.clone()).filter(|it| !it.is_empty());
        if !desk.read_taste(taste.clone(), places.as_deref()) {
            desk.outs.push(Out::Keep { name: format!("unread-{}", taste::PIECE), bytes: taste, now: true });
            desk.say_note(words::UNREADABLE);
        }
        if desk.me.is_nil() {
            desk.me = desk.luck.id(now);
            let me = desk.me;
            desk.keep(drafts::PIECE.into(), Some(&me), true);
        }
        // Those that know their computer first: the others only know the road to it.
        slips.sort_by_key(|(_, kept)| kept.host.is_none());
        for (about, mut kept) in slips {
            let edit = kept.slip.edit.as_ref().map(|it| &it.words);
            let named = edit.map(|it| desk.names_in(&it.text, &it.files)).unwrap_or_default();
            let sent = edit.map(|it| it.files.clone()).unwrap_or_default();
            kept.slip.edit_in_box(&named);
            // Where it was seen last counts more than where it was meant to go.
            let h = desk.host_of(about).unwrap_or_else(|| desk.host_at(kept.host, kept.road));
            if h != desk.home() {
                kept.slip.there.extend(sent);
            }
            desk.seq = kept.slip.acts.iter().map(|s| s.seq).fold(desk.seq, u64::max);
            desk.acts.extend(kept.slip.acts.iter().map(|s| (s.id, about)));
            if kept.slip.acts.iter().any(|s| !acts::for_host(&s.act)) {
                // Its tab can be from before: an empty page about which something was done is a thread.
                desk.places.begun(ThingId(about), None);
            }
            desk.slips.insert(about, Slip { h, ..kept.slip });
        }
        // Keep the latest pending rights choice visible until the computer answers.
        let mut latest_rights: HashMap<usize, (u64, ActId, Rights)> = HashMap::new();
        for slip in desk.slips.values() {
            for s in &slip.acts {
                if let nova_model::Act::Rights(rights) = s.act
                    && latest_rights.get(&slip.h).is_none_or(|(seq, ..)| s.seq > *seq)
                {
                    latest_rights.insert(slip.h, (s.seq, s.id, rights));
                }
            }
        }
        for (h, (_, id, rights)) in latest_rights {
            desk.restore_lets(h, id, rights);
        }
        // New tabs that were left empty go, but for the one in front.
        let left = |t: &&Tab| desk.places.now != Some(t.id) && desk.is_blank(t);
        let left: Vec<_> = desk.places.tabs.iter().filter(left).map(|t| t.id).collect();
        left.into_iter().for_each(|id| desk.places.close(id, None));
        // Workspaces before what is made in them.
        let mut all: Vec<_> = desk.slips.iter().map(|(about, s)| (s.acts.first().map(|a| a.seq), *about)).collect();
        all.sort_unstable();
        all.into_iter().for_each(|(_, about)| desk.overlay(about));
        desk.opens_came();
        desk.opens();
        desk
    }

    fn read_host(&mut self, bytes: &[u8]) -> bool {
        // All of it is looked at once here: letters checked line by line, or byte by byte, cost 1 ms more for 5,000 threads.
        let Ok(text) = str::from_utf8(bytes) else { return false };
        let mut lines = text.lines().filter(|l| !l.is_empty());
        let Some(last) = lines.next().and_then(|l| serde_json::from_str::<Last>(l).ok()) else { return false };
        let h = self.hosts.len();
        self.rows.reserve(text.lines().count());
        // With a row this version cannot read, the list has to come whole again.
        let mut since = last.since;
        // An older Nova did not write down when its list was whole, but when it was there last.
        let whole = if last.whole > 0 { last.whole } else { last.seen };
        for line in lines {
            // Nearly all are things. Asking serde which of all rows it is costs 3 ms more for 5,000.
            let thing = line.strip_prefix(r#"{"thing":"#).and_then(|l| l.strip_suffix('}'));
            let thing = thing.and_then(|l| serde_json::from_str(l).ok()).map(Said::Thing);
            match thing.map_or_else(|| serde_json::from_str(line), Ok) {
                Ok(row) => {
                    if let Said::Draft(it) = &row {
                        self.drafts.entry(it.thing).or_default().insert(it.id);
                    }
                    same::place(last.id, &row).map(|id| self.rows.insert(id, Held::new(h, held::lean(row))));
                }
                Err(_) => since = None,
            }
        }
        let Last { id, road, name, laptop, made, version, system, nova, seen, agents, github, .. } = last;
        let (signed, plugins, jobs) = (last.signed, last.plugins, last.jobs);
        let agents_known = !agents.is_empty();
        self.hosts.push(Host {
            id,
            road,
            name,
            laptop,
            made,
            version,
            system,
            nova,
            seen,
            whole,
            since,
            agents,
            agents_known,
            github,
            signed,
            plugins,
            jobs,
            ..Host::default()
        });
        self.tells_apart();
        true
    }

    /// The computer with this id or, when it has none yet, at the end of this road.
    fn host_at(&mut self, id: Option<HostId>, road: Option<String>) -> usize {
        let is = |h: &Host| if id.is_some() { h.id == id } else { h.road.is_some() && h.road == road };
        self.hosts.iter().position(is).unwrap_or_else(|| {
            self.hosts.push(Host { id, road, ..Host::default() });
            self.hosts.len() - 1
        })
    }

    /// The time now. Say it before anything else that happened.
    pub fn time(&mut self, now: Ms) {
        self.now = now;
        self.comes_no_more();
        self.again_is_over();
        self.comes_back();
        self.tell_edits();
        self.escape_over(None);
        self.goes_in_over();
        self.give_up_stops();
        self.give_up_missed();
        self.chats.iter_mut().for_each(|it| it.time(now));
        // A plan that opens again is something that the person can go on with.
        if self.groups.opens.take_if(|at| *at <= now).is_some() {
            self.stale = true;
            // Its row says so, also where it stays in its place.
            self.show(Show::List);
        }
        for h in 0..self.hosts.len() {
            if self.asks_again(h).is_some_and(|at| now >= at) {
                (self.hosts[h].waits, self.hosts[h].late) = (now, true);
                if !self.asks_agents(h) {
                    self.ask(h, Asked::Agents, Get::Agents);
                }
                self.show_boxes();
            }
        }
    }

    // The computers, and what they say.

    /// Nothing is offered here while one types, but behind a sign. So the names of all files can wait until there is one.
    pub fn finishes_no_words(&mut self) {
        self.unfinished = true;
    }

    /// Over a slow line it asks for what steps said only where somebody opens them.
    pub fn asks_for_less(&mut self) {
        self.less = true;
    }

    /// The app starts a new link on this road.
    pub fn link(&mut self, road: &str) {
        // Of several that were at its end, the last one.
        let ends = (0..self.hosts.len()).filter(|h| self.hosts[*h].road.as_deref() == Some(road));
        let h = ends.max_by_key(|h| self.hosts[*h].seen).unwrap_or(self.hosts.len());
        if h == self.hosts.len() {
            self.hosts.push(Host { name: road.into(), ..Host::default() });
        }
        self.hosts.iter_mut().filter(|h| h.road.as_deref() == Some(road)).for_each(|h| h.road = None);
        self.hosts[h].road = Some(road.into());
        (self.hosts[h].reach, self.hosts[h].coming) = (Reach::Coming, self.now);
        self.tells_apart();
        self.unlinked(h);
        // What still has to arrive there can change what it says of its agents, and goes first.
        let owes = self.slips.values().any(|s| s.h == h && s.acts.iter().any(|it| !it.done));
        if self.answers(h) && !owes {
            self.ask(h, Asked::Agents, Get::Agents);
        }
    }

    /// It can be asked. The engine of this computer also before it greets: the window hears of that only with its first
    /// picture, and the link holds the question until then. Another computer could be off for days.
    fn answers(&self, h: usize) -> bool {
        let it = &self.hosts[h];
        it.reach == Reach::Here || it.reach == Reach::Coming && it.id.is_some() && it.road.as_deref() == Some(HERE)
    }

    /// This link no longer holds anything for this computer. A new one will take the unanswered work.
    fn unlinked(&mut self, h: usize) {
        if let Some(road) = self.hosts[h].road.as_ref() {
            self.outs.retain(|out| !matches!(out, Out::Say { road: to, .. } if to == road));
        }
        self.hosts[h].watching = false;
        self.server_lost(h);
        self.carry_lost(h);
        self.came_lost(h);
        // What was not answered is asked for once more.
        if self.asked.values().any(|(at, it)| *at == h && matches!(it, Asked::Library)) {
            self.hosts[h].library_of = None;
        }
        if self.asked.values().any(|(at, it)| *at == h && matches!(it, Asked::Given)) {
            self.hosts[h].given_of = None;
        }
        for (_, it) in self.asked.values().filter(|it| it.0 == h) {
            if let Asked::Showed(item) = it {
                self.asks_showed.remove(item);
            }
        }
        self.asked.retain(|_, (at, _)| *at != h);
        self.came_unlinked(h);
        self.soon.take_if(|(at, ..)| *at == h);
        self.skill_links.retain(|p, _| self.rows.get(&p.0).is_some_and(|r| r.h != h));
        self.hosts[h].looked = Looked::default();
        self.drafts_unlinked(h);
        // This link was told nothing yet.
        let (mut told, mut gone) = (vec![], vec![]);
        for (about, slip) in self.slips.iter_mut().filter(|(_, s)| s.h == h) {
            // A Stop or a start that nobody answered goes out with the next one, as long as it may wait at all. Its computer does
            // it once.
            slip.acts.retain(|s| {
                let stays = !acts::passes(&s.act) || (s.act.stops() || s.act.starts()) && !s.done;
                if !stays && !s.done && !acts::is_quiet(&s.act) {
                    gone.push((*about, (s.act.clone(), s.left)));
                }
                stays
            });
            slip.acts.iter_mut().for_each(|s| s.said = s.done);
            told.push(*about);
        }
        for about in told {
            self.typing.insert(about);
            self.overlay(about);
        }
        let over = self.stopped.keys().copied().filter(|t| self.host_of(t.0) == Some(h) && !self.stop_waits(*t));
        over.collect::<Vec<_>>().into_iter().for_each(|t| _ = self.stopped.remove(&t));
        gone.into_iter().for_each(|(about, it)| self.missed(h, about, it));
        self.acts.retain(|id, about| self.slips.get(about).is_some_and(|s| s.acts.iter().any(|a| a.id == *id)));
        let its = |c: &&mut Chat| self.rows.get(&c.thing.0).is_none_or(|r| r.h == h);
        self.chats.iter_mut().filter(its).for_each(Chat::let_go);
        self.stale = true;
        self.show(Show::Computers);
    }

    /// What came out of the link of this road.
    pub fn hear(&mut self, road: &str, down: Down) {
        self.hear_with(road, down, &mut |_, _, _, _| {});
    }

    /// Observe live changes of mark kind before each row takes effect, including several in one write.
    pub fn hear_with(&mut self, road: &str, down: Down, changed: &mut dyn FnMut(&Self, ThingId, Mark, Mark)) {
        let Some(h) = self.hosts.iter().position(|h| h.road.as_deref() == Some(road)) else { return };
        let down = plainly(if road == HERE { down } else { self.of_another(h, down) });
        if let Down::Welcome { host, start, nova, .. } = down {
            return self.welcome(h, host, start, nova);
        }
        if let Down::Bye { words } = down {
            return self.bye(h, words);
        }
        if self.hosts[h].reach != Reach::Here {
            return;
        }
        match down {
            // Pages are not in here: whoever has them hears that before.
            Down::Welcome { .. }
            | Down::Bye { .. }
            | Down::ComesNewest
            | Down::Page(_)
            | Down::Window(_)
            | Down::Another(_)
            | Down::PageCut { .. }
            | Down::ShowLent { .. }
            | Down::Passwords(_)
            | Down::Freely(_)
            | Down::PageMay { .. } => {}
            Down::Swaps => self.asks_swaps(),
            Down::Here(it) => {
                let answer = self.here(&it);
                self.tell(h, Up::Paged { id: it.id, answer });
            }
            Down::SetHere(it) => {
                let answer = self.sets(it.key.as_deref(), it.to.as_deref());
                let answer = answer.unwrap_or_else(|text| nova_model::PageAnswer { text, ..Default::default() });
                self.tell(h, Up::Paged { id: it.id, answer });
            }
            Down::Clock(says) => self.heard_clock(h, says),
            Down::Again { page } => self.opened_again(page),
            // Whoever draws the line has these.
            Down::Busy(_) => {}
            Down::Jobs(all) => self.heard_jobs(h, all),
            Down::Signed(it) => self.heard_signed(h, it),
            Down::Renewal(it) => self.heard_renewal(h, it),
            Down::Waits(all) => {
                self.heard_asking(h, all);
                self.asks_moved(h);
            }
            Down::Plans(all) => {
                self.hosts[h].plans = all;
                self.ways_out();
                self.show(Show::Computers);
            }
            Down::Rights(rights) => {
                match &mut self.hosts[h].lets {
                    // It can still be speaking of an earlier press.
                    Some(lets) => lets.said = Some(rights),
                    None => self.hosts[h].rights = Some(rights),
                }
                self.show(Show::Control);
                // The one that waits was started with others.
                if let Some((at, soon, _)) = self.soon.clone().filter(|(at, ..)| *at == h) {
                    self.tell(at, Up::Soon(Some(soon)));
                }
            }
            Down::Door(door) => {
                self.hosts[h].door = Some(door);
                self.show(Show::Control);
            }
            Down::Devices(all) => {
                self.hosts[h].devices = all;
                self.show(Show::Control);
            }
            Down::Rows { rev, rows, anew } => {
                let host = &mut self.hosts[h];
                if anew {
                    host.named = Some(HashSet::new());
                    self.sent_far.retain(|_, it| it.0 != h);
                }
                (host.since, host.changed) = (host.start.map(|it| Since::heard(it, host.since, rev, anew)), true);
                host.half |= !host.there;
                self.told = true;
                let off = |it: &Thing| self.thing(it.id).is_some_and(|had| had.plan_off != it.plan_off);
                let off = rows.iter().any(|row| matches!(row, Said::Thing(it) if off(it)));
                self.hosts[h].off |= off;
                rows.into_iter().for_each(|row| self.row_in(h, row, changed));
                self.list_heard(h);
                // Whoever kills the window has read that it is put away: the next one does not ask about it again.
                if off && self.hosts[h].there {
                    self.keep_host(h);
                }
            }
            // Asked before it was known that another computer has it.
            Down::Items { thing, .. } | Down::NotOpen { thing, .. } | Down::Grow { thing, .. }
                if self.host_of(thing.0).is_some_and(|at| at != h) => {}
            Down::Items { thing, rev, items, older, anew } => {
                self.told = true;
                // Since when it asks is in there.
                self.stale |= self.list.asks().any(|t| t == thing);
                self.goes_in_heard(&items);
                let start = self.hosts[h].start;
                let Some(chat) = self.chats.iter_mut().find(|c| c.thing == thing) else { return };
                if older.is_none() && !chat.loaded() {
                    // News for what was not answered yet: the answer has it.
                    return;
                }
                chat.since = start.map(|start| match older {
                    Some(_) => Since::heard_part(start, chat.since, rev, anew, Half::of_items(&items)),
                    None => Since::heard(start, chat.since, rev, anew),
                });
                let offers = items.iter().any(|it| matches!(&it.body, Body::Ended(end) if end.offers.is_some()));
                let said =
                    items.iter().any(|it| matches!(&it.body, Body::Said(said) if said.by == nova_model::Who::Me));
                let opened = items.iter().any(crate::story::is_opened);
                if items.iter().any(|it| matches!(&it.body, Body::Note(note) if note == nova_model::NOT_BACK)) {
                    // It stays there, and can be wanted back again.
                    items.iter().filter(|it| acts::is_there(it)).for_each(|it| _ = self.wants_back.remove(&it.id));
                }
                if anew {
                    chat.begin(items);
                } else {
                    chat.take(items);
                }
                chat.list_heard(self.hosts[h].since);
                // What was filled in for a question goes with it, wherever it was answered.
                let over = |id| matches!(chat.item(id).map(|it| &it.body), Some(Body::Ask(ask)) if ask.state != AskState::Open);
                let filled = self.slips.get_mut(&thing.0).is_some_and(|slip| {
                    let had = slip.cards.len();
                    slip.cards.retain(|it| !over(it.0));
                    slip.cards.len() < had
                });
                let back: Vec<_> = self.wants_back.iter().filter_map(|id| chat.item(*id)).cloned().collect();
                if opened {
                    let rows = &self.rows;
                    chat.called(|id| match &rows.get(&id.0)?.row {
                        Said::Thing(it) => Some(it.name.clone()),
                        _ => None,
                    });
                }
                // What goes on now has no row, and the line over the box says it.
                let no_row = chat.rows_stand();
                let more = chat.says_more();
                if older.is_some() {
                    (chat.gap, chat.trouble) = (false, None);
                    self.retype(thing);
                    self.show(Show::Chat(thing));
                } else if offers || no_row {
                    self.show(Show::Box(thing));
                }
                if more {
                    self.show(Show::Says(thing));
                }
                self.came_back(back);
                if filled {
                    self.keep_slip(thing.0, true);
                }
                // A helper that failed counts since the last wish of the person, which is in there.
                self.stale |= (said || anew) && self.rows.kin(thing).next().is_some();
                if said {
                    // What waits for a helper stands on the page of that one too.
                    let its: Vec<_> =
                        self.rows.kin(thing).filter(|t| t.inside && t.from == Some(thing)).map(|t| t.id).collect();
                    its.into_iter().for_each(|it| self.show(Show::Box(it)));
                }
                self.fill_hole(h, thing);
            }
            Down::NotOpen { thing, no } => {
                if let Some(chat) = self.chats.iter_mut().find(|c| c.thing == thing) {
                    (chat.trouble, chat.open) = (Some(no.words), false);
                    self.show(Show::Chat(thing));
                }
            }
            Down::Grow { thing, item, at, text } => {
                let Some(chat) = self.chats.iter_mut().find(|c| c.thing == thing) else { return };
                if chat.loaded() && !chat.grow(item, at, &text) && !chat.gap {
                    // Once, not for each piece that follows.
                    chat.gap = true;
                    self.open_chat(h, thing);
                } else if chat.rows_stand() {
                    self.show(Show::Thinks(thing));
                }
            }
            Down::Done { id, outcome } if self.draft_done(h, id, &outcome) => {}
            Down::Done { id, outcome } => self.done(h, id, outcome),
            Down::Got { id, got } => self.got(h, id, got),
            // The window keeps terminals itself.
            Down::Terminal { .. } | Down::Does { .. } => {}
        }
    }

    /// The line broke, and nobody knows yet whether it is away. What is asked meanwhile waits, and nothing is refused.
    fn comes_again(&mut self, h: usize) {
        let host = &mut self.hosts[h];
        host.was_whole(self.now);
        if host.reach == Reach::Here {
            (host.reach, host.seen, host.coming) = (Reach::Coming, self.now, self.now);
            self.keep_host(h);
            self.came_lost(h);
            self.reached(h);
        }
    }

    /// An engine says "this computer" and means its own. What it says itself is read here with its name. What a person or an
    /// agent wrote stays as it is.
    fn of_another(&self, h: usize, mut down: Down) -> Down {
        let named = |all: &mut [&mut String]| {
            let of_it = |it: &&mut &mut String| it.contains("this computer") || it.contains("This computer");
            for it in all.iter_mut().filter(of_it) {
                **it = words::of_another(it, &self.nick(h));
            }
        };
        match &mut down {
            // Its name stands beside that already.
            Down::Bye { words } => *words = words.replace("on this computer", "there"),
            Down::Done { outcome: nova_model::Outcome::No(no), .. }
            | Down::NotOpen { no, .. }
            | Down::Got { got: Err(no), .. } => {
                named(&mut [&mut no.words]);
            }
            Down::Got { got: Ok(Got::Checked(it)), .. } => named(&mut [&mut it.words]),
            Down::Rows { rows, .. } => {
                for row in rows {
                    if let Said::Decision(it) = row
                        && it.source == "trouble"
                    {
                        named(&mut [&mut it.title, &mut it.why]);
                    }
                }
            }
            Down::Items { items, .. } => {
                for item in items {
                    if let Body::Ended(nova_model::Ended { why: nova_model::Why::Failed(words), .. }) = &mut item.body {
                        named(&mut [words]);
                    }
                }
            }
            _ => {}
        }
        down
    }

    /// Its link ended, or never came about.
    fn bye(&mut self, h: usize, words: String) {
        if words == nova_model::COMING {
            return self.comes_again(h);
        }
        let words = words::of_note(&words).to_owned();
        let host = &mut self.hosts[h];
        host.was_whole(self.now);
        match std::mem::replace(&mut host.reach, Reach::Away) {
            // Not let in, and it says why already.
            Reach::Away if host.trouble == words::TWIN || host.trouble == words => return,
            // It was only gone, and now it answers and says why it lets nobody in.
            Reach::Away | Reach::Coming => {}
            Reach::Here => host.seen = self.now,
        }
        host.trouble = words;
        // Nobody knows what runs there until it says so again.
        host.jobs.clear();
        self.keep_host(h);
        self.came_lost(h);
        self.reached(h);
        // Nobody waits for its list now.
        self.list_in();
    }

    /// A line that is not there after so long ends the waiting: that computer does not answer, and why nobody knows. Nova goes on
    /// trying. The window comes back for that moment. Whoever comes much later slept in between and did not try, so it counts
    /// anew.
    fn comes_no_more(&mut self) {
        for h in 0..self.hosts.len() {
            let (now, host) = (self.now, &mut self.hosts[h]);
            if host.reach != Reach::Coming || host.road.is_none() {
                continue;
            }
            match now - host.coming - COMES {
                ..0 => {}
                0..LATE => self.bye(h, words::SILENT.into()),
                _ => host.coming = now,
            }
        }
    }

    /// When the next one has been made for so long.
    pub(crate) fn comes_until(&self) -> Option<Ms> {
        self.hosts.iter().filter(|it| it.reach == Reach::Coming && it.road.is_some()).map(|it| it.coming + COMES).min()
    }

    /// A computer came or went: whatever says so looks different.
    fn reached(&mut self, h: usize) {
        self.stale = true;
        self.show(Show::Computers);
        self.models_came();
        self.look_on(h);
        let waits: Vec<_> = self.slips.iter().filter(|(_, s)| s.h == h).map(|(about, _)| ThingId(*about)).collect();
        waits.into_iter().for_each(|thing| self.retype(thing));
        self.show(Show::List);
    }

    fn welcome(&mut self, mut h: usize, host: nova_model::Host, start: StartId, nova: ThingId) {
        let known = self.hosts.iter().position(|o| o.id == Some(host.id));
        if known.is_some_and(|k| k != h && self.hosts[k].reach == Reach::Here) {
            self.unlinked(h);
            (self.hosts[h].reach, self.hosts[h].trouble) = (Reach::Away, words::TWIN.into());
            return self.show(Show::Computers);
        }
        if self.hosts[h].id != Some(host.id) && (known.is_some() || self.hosts[h].id.is_some()) {
            // Another computer than last time at the end of this road. The old one stays as it was seen last.
            self.unlinked(h);
            let road = self.hosts[h].road.take();
            self.hosts[h].reach = Reach::Away;
            let met = self.hosts[h].id.is_some();
            let to = known.unwrap_or(self.hosts.len());
            if known.is_none() {
                self.hosts.push(Host::default());
            } else if self.hosts[to].road.is_some() {
                self.unlinked(to);
            }
            self.hosts[to].road = road;
            if !met {
                // It was only a road so far; what was typed for it belongs to the computer that answers.
                self.slips.values_mut().filter(|s| s.h == h).for_each(|s| s.h = to);
                self.rows.moves(h, to);
            }
            h = to;
        }
        let it = &mut self.hosts[h];
        (it.id, it.name, it.laptop, it.made, it.system, it.nova) =
            (Some(host.id), host.name, host.laptop, host.made, host.system, Some(nova));
        it.version = host.version;
        (it.reach, it.trouble, it.seen) = (Reach::Here, String::new(), self.now);
        // After an update it knows other agents, and says more of them than the one before.
        let other = it.start.replace(start) != Some(start);
        it.there = false;
        it.told.clear();
        it.outs_told.clear();
        it.no_tidy = false;
        self.tells_apart();
        let it = &mut self.hosts[h];
        // Half an answer can hold what an old copy of the file, put back since, never had.
        let void = |since: Option<Since>| since.is_some_and(|s| s.start != start);
        if it.half && void(it.since) {
            (it.since, it.watching) = (None, false);
        }
        let mine = |c: &&mut Chat| self.rows.get(&c.thing.0).is_none_or(|r| r.h == h);
        let mut opens = vec![];
        for chat in self.chats.iter_mut().filter(mine).filter(|c| c.coming() && void(c.since)) {
            chat.since = None;
            opens.push(chat.thing);
        }
        opens.into_iter().for_each(|thing| self.open_chat(h, thing));
        let it = &mut self.hosts[h];
        // After a break the link goes on by itself from where it was.
        let (watching, since) = (std::mem::replace(&mut it.watching, true), it.since);
        if !watching && self.wants_guesses() {
            self.tell(h, Up::Offers(true));
        }
        self.hand_over(h);
        self.hands_came(h);
        if !watching {
            self.tell(h, Up::Watch { since });
        }
        let fence = self.ask(h, Asked::Fence, NOTHING);
        self.hosts[h].fence = fence;
        let lists: Vec<_> = self.skills.keys().copied().filter(|p| self.host_of(p.0) == Some(h)).collect();
        for project in lists {
            self.refresh_skills(project);
        }
        // The link asked for the open threads again by itself, before this.
        let mine = |c: &&mut Chat| self.rows.get(&c.thing.0).is_none_or(|r| r.h == h);
        self.chats.iter_mut().filter(mine).filter(|c| c.open && c.asked == 0).for_each(|c| c.asked = fence);
        if !watching || other {
            (self.hosts[h].waits, self.hosts[h].late, self.hosts[h].silent) = (self.now, false, (0, 0));
            if !self.asked.values().any(|(at, asked)| *at == h && matches!(asked, Asked::Agents)) {
                self.ask(h, Asked::Agents, Get::Agents);
            }
        }
        self.reached(h);
    }

    fn all_there(&mut self, h: usize) {
        (self.hosts[h].there, self.hosts[h].half, self.hosts[h].whole) = (true, false, self.now);
        self.carries = true;
        // It lacks what the others have, and they what it has.
        self.hosts.iter_mut().for_each(|it| it.makes = true);
        self.show(Show::Computers);
        if let Some(named) = self.hosts[h].named.take() {
            // Also those that do not show, because something was asked for that takes them away.
            let all = self.rows.keys().chain(self.under.keys()).filter(|id| self.host_of(**id) == Some(h));
            let mut gone: Vec<Uuid> = all.filter(|id| !named.contains(id)).copied().collect();
            gone.sort_unstable();
            gone.into_iter().for_each(|id| self.put_host(id, h, None));
            self.hosts[h].changed = true;
        }
        self.keep_host(h);
        // Even a partial list can have removed a thread. Only now can its draft enter the inbox.
        self.stale = true;
        self.drafts_listed(h);
        self.tell_all_uses(h);
        self.gives_again(h);
        self.ask_what_works(h);
        self.list_in();
        if self.focus {
            self.plans_again();
        }
        self.tell_missed(h);
    }

    fn row_in(&mut self, h: usize, mut row: Said, changed: &mut dyn FnMut(&Self, ThingId, Mark, Mark)) {
        // The engine says it as older windows know it.
        if let Said::Thing(it) = &mut row
            && it.line == nova_model::SHORTENS
        {
            it.line = words::SHORTENS.into();
        }
        let Some(id) = same::place(self.hosts[h].id, &row) else { return };
        let first = self.hosts[h].named.as_mut().is_some_and(|named| named.insert(id));
        let gone = matches!(row, Said::Gone(_));
        if gone && self.host_of(id).is_some_and(|at| at != h) {
            // It lives on another computer by now.
            return;
        }
        if let Said::Gone(Gone::Draft(id)) = row {
            self.draft_gone(id);
        } else if let Said::Gone(Gone::Thing(thing)) = row
            && self.rows.contains_key(&id)
        {
            self.drafts_go(thing);
        }
        if matches!(row, Said::Server(_) | Said::Gone(Gone::Server(_))) {
            self.came_changed();
        }
        // A letter that was answered as a card is done in the list, too.
        if matches!(&row, Said::Decision(it) if it.came_in()) {
            self.came_stirs(h);
        }
        if gone && let Some(named) = &mut self.hosts[h].named {
            named.remove(&id);
        }
        self.copy_in(h, id, &row);
        // The same session as another computer has it: the one on which it works counts, and not a copy of it. Once another
        // one goes on with its work the copy does, for nothing more comes of it.
        let copied = |row: &Said| matches!(row, Said::Thing(it) if it.on.is_some());
        let over = |row: &Said| matches!(row, Said::Thing(it) if it.on.is_some() && it.relay.to.is_some());
        let held = self.rows.get(&id).filter(|it| it.h != h && !self.hosts[it.h].over);
        let itself = held.is_some_and(|it| copied(&it.row) != copied(&row)) && !gone;
        if held.is_some_and(|it| !copied(&it.row)) && copied(&row) && !over(&row)
            || held.is_some_and(|it| over(&it.row)) && !copied(&row)
        {
            if let Some(named) = &mut self.hosts[h].named {
                named.remove(&id);
            }
            return;
        }
        // An old copy of what is known already. In another history the first word about a row counts, whatever its rev.
        let mine = self.under.get(&id).map(Option::as_ref).unwrap_or_else(|| self.rows.get(&id).map(|r| &r.row));
        if !first && !gone && !itself && mine.is_some_and(|mine| mine.rev() > row.rev()) {
            return;
        }
        if self.hosts[h].there
            && self.hosts[h].named.is_none()
            && let (Some(Said::Thing(before)), Said::Thing(next)) = (mine, &row)
            && !next.settled
            && std::mem::discriminant(&before.mark) != std::mem::discriminant(&next.mark)
            && self.host_of(id) == Some(h)
        {
            changed(self, next.id, before.mark, next.mark);
        }
        let new = mine.is_none();
        let opened = match &row {
            // Only what it opens now, not what is in a list that is read for the first time.
            Said::Thing(t) if new && self.hosts[h].there && !has_items(&t.kind) => {
                t.from.or(t.with).map(|from| (from, t.id))
            }
            _ => None,
        };
        self.put_host(id, h, (!gone).then_some(row));
        if let Some((from, id)) = opened {
            self.opened_by(from, id);
        }
    }

    /// The host's own word about a row.
    fn put_host(&mut self, id: Uuid, h: usize, row: Option<Said>) {
        if let Some(slip) = self.slips.get_mut(&id).filter(|s| s.h != h) {
            // It lives on another computer than the one it was meant for, so what waits goes there.
            slip.h = h;
            self.hand_over(h);
        }
        let row = row.map(held::lean);
        match self.under.get_mut(&id) {
            Some(under) => {
                *under = row;
                self.overlay(id);
            }
            None => self.put(id, h, row),
        }
    }

    /// A row as it shows from now on.
    pub(crate) fn put(&mut self, id: Uuid, h: usize, row: Option<Said>) {
        let old = match &row {
            Some(row) => self.rows.insert(id, Held::new(h, row.clone())),
            None => self.rows.remove(&id),
        };
        let thing = ThingId(id);
        let from = old.as_ref().map_or(h, |r| r.h);
        if from != h
            && let Some(chat) = self.chats.iter_mut().find(|c| c.thing == thing && c.open)
        {
            // It was asked for where it is not.
            chat.let_go();
            self.tell(from, Up::Close { thing });
        }
        match (old.map(|r| r.row), row) {
            (Some(Said::Thing(a)), Some(Said::Thing(b))) => {
                // A helper within a program stands in no list, so while it works its time moves nothing in one.
                let inside = |it: &Thing| it.inside && matches!(it.mark, nova_model::Mark::Working { .. });
                let word = a.touched != b.touched;
                let order = word && !(inside(&a) && inside(&b))
                    || (a.settled, a.settled_at, a.pinned, a.from, a.moment)
                        != (b.settled, b.settled_at, b.pinned, b.from, b.moment);
                // Even a rename alone can change the initials and the ends of similar names in the list.
                let place = (a.workspace, &a.group, &a.name) != (b.workspace, &b.group, &b.name);
                // Whether it waits for a place, and whether what it changed waits for the person.
                let stands = |it: &Thing| (it.mark, it.limit, it.waits, it.waits());
                // No list asks at what it works, only whether it does: its own row says that. One that was stopped says so in its line
                // alone, and waits for none of its commands any more (`Thing::fares`).
                let lists = |it: &Thing| {
                    let stopped = it.line == nova_model::STOPPED;
                    (std::mem::discriminant(&it.mark), it.limit, it.waits, it.waits(), stopped)
                };
                // What it began and still waits for, one by one: its row says how many or which.
                let runs = (&a.commands, &a.background) != (&b.commands, &b.background);
                let does = a.mark != b.mark || word || runs;
                // Those that help are looked at again, and so is what one looks for: it can be in what it does now.
                self.told |= does;
                self.stale |= order
                    || place
                    || lists(&a) != lists(&b)
                    || does && !self.finds.is_empty()
                    || (a.times.later, a.without) != (b.times.later, b.without)
                    || a.waiting.held != b.waiting.held;
                self.hosts[h].makes |= a.busy() && !b.busy();
                if b.settled && !a.settled {
                    self.show(Show::Over(thing));
                    self.goes_soon(&b);
                    // It was put away elsewhere, or by Nova. Not when the person opened it after that: this is no news then.
                    let known = self.places.away.get(&thing) == Some(&b.put_away());
                    if matches!(b.kind, Kind::Page { .. } | Kind::Terminal { .. }) && !known {
                        let was = self.places.now;
                        self.places.behind.remove(&thing);
                        self.places.lent.retain(|it| *it != thing);
                        self.places.take_out(&[thing], false);
                        self.begin_anew(was);
                    }
                }
                if a.settled && !b.settled {
                    self.is_there_again(thing);
                }
                if a.tidied != b.tidied {
                    self.stale = true;
                    self.show(Show::Tidied);
                    if b.settled && !b.tidied {
                        self.places.is_heard_of(View::Thing(thing));
                    }
                }
                if a.name != b.name
                    && !b.is_thread()
                    && let Some(chat) = self.chats.iter_mut().find(|it| Some(it.thing) == b.from)
                {
                    chat.called(|id| (id == thing).then(|| b.name.clone()));
                }
                if let Some(of) = b.from.filter(|_| {
                    (runs
                        || (&a.name, &a.line, a.touched, stands(&a), a.without, a.settled)
                            != (&b.name, &b.line, b.touched, stands(&b), b.without, b.settled))
                        && b.is_thread()
                }) {
                    // Whom it helps says what the newest of them does, and for whom it waits.
                    self.show(Show::Thing(of));
                }
                let looks = (&a.name, &a.line, stands(&a), &a.kind, a.workspace, a.pinned);
                let under = (&a.works, &a.branch, a.fill, a.settled);
                if runs
                    || (looks, under)
                        != (
                            (&b.name, &b.line, stands(&b), &b.kind, b.workspace, b.pinned),
                            (&b.works, &b.branch, b.fill, b.settled),
                        )
                {
                    self.show(Show::Thing(thing));
                }
                // Its group stands in the row of tabs, also when another computer put it there.
                if a.group != b.group && b.kind.is_site() {
                    self.show(Show::Tabs);
                }
                if a.relay != b.relay {
                    self.told = true;
                    self.show(Show::Box(thing));
                    b.from.into_iter().for_each(|of| self.show(Show::Thing(of)));
                }
                if (&a.ran, a.cloud, &a.follows, a.batch) != (&b.ran, b.cloud, &b.follows, b.batch)
                    || looks::agent_of(&a) != looks::agent_of(&b)
                {
                    // The list of the helpers says where each of them ran, and the sign of each is the icon of its provider.
                    [Some(thing), b.from].into_iter().flatten().for_each(|it| self.show(Show::Thing(it)));
                }
                if a.on != b.on {
                    // Its computer came, went away or has another name, and whom it helps says so too.
                    self.stale = true;
                    [Some(thing), b.from].into_iter().flatten().for_each(|it| self.show(Show::Thing(it)));
                }
                if a.at_it != b.at_it {
                    self.show(Show::Box(thing));
                    self.chats.iter_mut().filter(|it| it.thing == thing).for_each(Chat::touch_names);
                }
                if (a.again, a.plan_off, &a.elsewhere) != (b.again, b.plan_off, &b.elsewhere) {
                    self.show(Show::Box(thing));
                }
                if a.elsewhere != b.elsewhere {
                    // Its row says where it went, and can be another height for that.
                    self.stale = true;
                    self.show(Show::Thing(thing));
                }
                if a.nick != b.nick {
                    // It stands on every session of that computer, and where computers are listed.
                    [Show::List, Show::Computers, Show::Control].into_iter().for_each(|it| self.show(it));
                }
                if a.face != b.face {
                    [Show::List, Show::Tabs, Show::Control].into_iter().for_each(|it| self.show(it));
                }
                if a.panels != b.panels {
                    self.show(Show::Control);
                }
                self.stale |= a.heads != b.heads;
                if a.board != b.board {
                    self.show(Show::Tabs);
                }
                if a.forked != b.forked {
                    self.show(Show::Box(thing));
                    let line = b.forked.as_ref().map(|it| it.n);
                    self.chats.iter_mut().filter(|it| it.thing == thing).for_each(|it| it.touch_at(line));
                }
                if a.copy != b.copy {
                    // Its line stands over the box of who asked it too.
                    b.from.into_iter().chain([thing]).for_each(|it| self.show(Show::Box(it)));
                }
            }
            (None, None) => {}
            (Some(Said::Workspace(a)), Some(Said::Workspace(b))) => {
                self.stale |= a.folder != b.folder || a.closed != b.closed;
                if a.skills_off != b.skills_off {
                    self.show(Show::Control);
                } else if a.rev != b.rev && self.skills.contains_key(&b.id) {
                    self.refresh_skills(b.id);
                }
                if (&a.name, a.closed) != (&b.name, b.closed) {
                    // It stands on every thread in it, and where one chooses.
                    self.show(Show::List);
                    self.show(Show::Tabs);
                }
            }
            (None, Some(Said::Workspace(_))) => {
                self.stale = true;
                self.show(Show::List);
            }
            (
                Some(it @ (Said::Memory(_) | Said::Rule(_) | Said::Routine(_) | Said::Server(_) | Said::Errand(_))),
                _,
            )
            | (
                None,
                Some(it @ (Said::Memory(_) | Said::Rule(_) | Said::Routine(_) | Said::Server(_) | Said::Errand(_))),
            ) => {
                // An errand that waits is among what needs the person.
                self.stale |= matches!(it, Said::Errand(_));
                self.carries |= matches!(it, Said::Memory(_));
                self.show(Show::Control);
            }
            (Some(Said::Plan(it)), _) | (None, Some(Said::Plan(it))) => {
                // What it holds up is the order of what needs the person.
                self.stale = true;
                self.show(Show::Plan(it.thing));
            }
            // Only the page of the helpers says anything of it.
            (Some(Said::Batch(it)), _) | (None, Some(Said::Batch(it))) => self.show(Show::Thing(it.of)),
            (Some(Said::Draft(old)), Some(Said::Draft(new))) => self.draft_in(Some(old), Some(&new)),
            (Some(Said::Draft(old)), _) => self.draft_in(Some(old), None),
            (None, Some(Said::Draft(new))) => self.draft_in(None, Some(&new)),
            (_, Some(Said::Room(room))) => {
                self.show(Show::Thing(room.thing));
                self.show(Show::Box(room.thing));
            }
            (old, new) => {
                self.stale = true;
                if let Some(Said::Decision(_)) = &new {
                    self.show(Show::Control);
                }
                if let Some(Said::Thing(t)) = &new {
                    let host = &self.hosts[h];
                    if old.is_none() && host.listed() && host.named.is_none() {
                        self.newer.hears(t);
                    }
                    // Its tab can be from before it was made.
                    self.places.begun(t.id, None);
                    self.show(Show::Thing(thing));
                }
                if new.is_none()
                    && let Some(Said::Thing(old)) = &old
                {
                    if old.is_thread() && !old.inside {
                        self.is_lost(thing);
                    }
                    self.forget(thing, h);
                    self.show(Show::Over(thing));
                }
            }
        }
    }

    /// This session is deleted. Of many only those are kept that somebody still helps, and the last ones, as who helps one can be
    /// heard of later.
    fn is_lost(&mut self, id: ThingId) {
        self.places.lost.retain(|it| *it != id);
        self.places.lost.push(id);
        if self.places.lost.len() > 2 * LOST {
            let helped: HashSet<ThingId> = self.things().filter_map(|it| it.from).collect();
            let lost = &mut self.places.lost;
            let last = lost.split_off(lost.len() - LOST);
            lost.retain(|it| helped.contains(it));
            lost.extend(last);
        }
    }

    /// A thing is gone, with everything that showed it. What was typed for it stays, and Control says so.
    fn forget(&mut self, thing: ThingId, h: usize) {
        self.newer.forget(thing);
        let (was, was_here) = (self.places.now, self.in_sight().iter().any(|v| v.thing() == Some(thing)));
        self.places.take_out(&[thing], true);
        self.begin_anew(was);
        if let Some(at) = self.chats.iter().position(|c| c.thing == thing) {
            let chat = self.chats.remove(at);
            self.drop_chat(chat, h);
        }
        self.boxes.remove(&thing);
        self.places.read.remove(&thing);
        // A full list can omit a thread after rollback. Only an explicit Delete discards saved words.
        let deleting = |s: &Slip| s.waits().any(|it| matches!(it.act, nova_model::Act::Delete { .. }));
        if self.slips.get(&thing.0).is_some_and(deleting) {
            self.drafts_go(thing);
        }
        if was_here && self.slips.get(&thing.0).is_some_and(Slip::has_words) {
            self.say_note(words::TYPED_BEFORE_IT_WENT);
        }
    }

    /// One that has said nothing this time, or was checked since this ask began, stays as it was before.
    fn agents_came(&mut self, h: usize, ask: u64, mut agents: Vec<AgentInfo>) {
        let host = &mut self.hosts[h];
        // The old, window-wide default could have come from another computer.
        if host.road.as_deref() == Some(HERE)
            && let Some(id) = host.id
            && let Some(pick) = self.taste.pick.take_if(|p| models::offered(&agents, p))
        {
            self.taste.picks.entry(id).or_insert(pick);
        }
        // Until one was asked its computer has only the name of its program for it.
        for it in agents.iter_mut().filter(|it| it.label == it.name) {
            it.label = known::known(&it.name).map_or(&*it.name, |known| known.label).into();
        }
        let mut silent = 0;
        for it in &mut agents {
            let is_silent = it.silent();
            silent += usize::from(is_silent);
            let stale = host.health.get(&nova_model::health::Part::Agent(it.name.clone())).is_some_and(|c| c.id > ask);
            if (is_silent || stale)
                && let Some(before) = host.agents.iter().find(|old| old.name == it.name && !old.silent())
            {
                // The check asked nothing about its other accounts.
                let accounts = it.accounts.take().filter(|_| !is_silent).or_else(|| before.accounts.clone());
                *it = AgentInfo { accounts, ..before.clone() };
            }
        }
        host.silent = (silent, if silent == host.silent.0 { host.silent.1.saturating_add(1) } else { 0 });
        let named = host.agents != agents;
        (host.agents, host.agents_known, host.changed) = (agents, true, true);
        if named {
            // Who speaks and who answers next is said with the names that stand there.
            self.chats.iter_mut().for_each(Chat::touch_names);
        }
        let again = silent > 0 && host.silent.1 < models::AGAIN;
        self.ways_out();
        if again {
            self.ask(h, Asked::Agents, Get::Agents);
        }
    }

    /// The program of an agent changed there, or is about to. Its models are those of the new one at once.
    fn heard_renewal(&mut self, h: usize, it: nova_model::Renewal) {
        if it.check_sign_in {
            self.ask(h, Asked::Agents, Get::Agents);
            return;
        }
        let mut agents = self.hosts[h].agents.clone();
        let Some(agent) = agents.iter_mut().find(|agent| agent.name == it.agent) else { return };
        if !it.models.is_empty() && agent.models != it.models {
            // It does not say where they were heard.
            (agent.models, agent.listed) = (it.models, nova_model::Listed::Unknown);
        }
        let other = agent.version.as_ref() != Some(&it.version);
        agent.version = Some(it.version);
        (agent.newer, agent.renewing, agent.renewed) = (it.newer, it.renewing, it.renewed);
        (agent.stuck, agent.renew) = (it.stuck, it.renew);
        if other {
            // That check was of the one before.
            self.hosts[h].health.remove(&nova_model::health::Part::Agent(it.agent));
        }
        self.agents_came(h, u64::MAX, agents);
        self.agents_in(h);
        self.models_came();
        self.show(Show::Models);
        self.show_boxes();
        self.show(Show::Control);
    }

    /// Another agent, or what is left of a plan, can be a way past a limit.
    fn ways_out(&mut self) {
        let any = self.things().any(|it| it.limit.is_some());
        self.stale |= any;
    }

    fn show_boxes(&mut self) {
        let front = self.in_sight().into_iter().filter_map(View::thing);
        self.outs.extend(front.map(|t| Out::Show(Show::Box(t))));
    }

    fn got(&mut self, h: usize, id: u64, got: Result<Got, nova_model::No>) {
        let std::collections::hash_map::Entry::Occupied(entry) = self.asked.entry(id) else { return };
        if entry.get().0 != h {
            return;
        }
        let (_, asked) = entry.remove();
        for chat in self.chats.iter_mut().filter(|c| c.asked == id) {
            // What stood back for its end can be there now.
            self.outs.extend(chat.lacks_end().then_some(Out::Show(Show::Chat(chat.thing))));
            chat.asked = 0;
        }
        match (asked, got) {
            (Asked::Fence, _) if self.hosts[h].fence == id => self.all_there(h),
            (Asked::Fence | Asked::Open, _) => {}
            (Asked::Agents, Ok(Got::Agents(agents))) => {
                // Only fresh answers count, before silent agents get their old details back.
                self.agents_looked(h, id, &agents);
                self.agents_came(h, id, agents);
                self.agents_in(h);
                self.models_came();
                self.show(Show::Models);
                self.show(Show::Control);
                self.show_boxes();
            }
            (Asked::Find, got) => self.looked(h, if let Ok(Got::Find(found)) = got { found } else { vec![] }),
            (Asked::Plugins, got) => {
                if id == self.plugin_query {
                    match got {
                        Ok(Got::Plugins(list)) => {
                            (self.plugins, self.plugins_known) = (list, true);
                            let projects: Vec<_> = self.skills.keys().copied().collect();
                            for project in projects {
                                self.refresh_skills(project);
                            }
                            self.show(Show::Control);
                        }
                        Err(no) => self.say_note(&no.words),
                        _ => {}
                    }
                }
            }
            (Asked::TheirPlugins, got) => self.their_plugins(h, got),
            (Asked::Carry, got) => self.carry_got(id, got),
            // An older engine does not know it, and then the others hear nothing of them.
            (Asked::CarryTold | Asked::SitesTold, _) => {}
            (Asked::Server, got) => self.server_came(id, got),
            (Asked::ServerUses, got) => self.server_uses_came(h, got),
            (Asked::OwnSkills(comes), got) => self.own_skills_came(h, comes, got),
            (Asked::Plans, got) => {
                if let Ok(Got::Plans(all)) = got {
                    self.hosts[h].plans = all;
                }
                self.show(Show::Computers);
            }
            (Asked::Spent, Ok(Got::Spent(all))) => {
                self.hosts[h].spent = Some(all);
                self.show(Show::Computers);
            }
            (Asked::Logged, Ok(Got::Logged(all))) => {
                let more = all.read < 100;
                self.hosts[h].logged = all;
                self.show(Show::Computers);
                if more {
                    self.ask_logged(h);
                }
            }
            // One from before this has nothing to say.
            (Asked::Takes(disk), got) => {
                let all = if let Ok(Got::Takes(all)) = got { all } else { vec![] };
                if let Some(host) = self.hosts[h].id.filter(|_| disk && !all.is_empty()) {
                    let kinds: Vec<_> = all.iter().filter(|it| takes::is_said(it)).map(|it| it.by.clone()).collect();
                    if self.taste.folders.get(&host) != Some(&kinds) {
                        self.taste.folders.insert(host, kinds);
                        self.stale = true;
                    }
                }
                *self.hosts[h].takes.of(disk) = Some((self.now, all));
                self.show(Show::Takes);
            }
            (Asked::Holds, got) => {
                self.heard_weights(h, if let Ok(Got::Holds(all)) = got { all } else { vec![] });
            }
            (Asked::Came(of), got) => self.came_came(h, id, of, got),
            (Asked::Library, Ok(Got::Library(all))) => {
                self.library_came(h, all);
                self.show(Show::Control);
            }
            (Asked::Given, Ok(Got::Given(all))) => {
                self.hosts[h].given = Some(all);
                self.show(Show::Control);
            }
            (Asked::Moments(of), got) => {
                // One that does not know the question has none to show, and is not asked again and again.
                self.moments_came(h, of, if let Ok(Got::Moments(all)) = got { all } else { vec![] });
                self.show(Show::Control);
            }
            (Asked::LibraryAfter(after), got) => {
                self.hosts[h].library_short = matches!(&got, Err(no) if no.code == nova_model::NoCode::Invalid);
                self.older_library_came(h, after, if let Ok(Got::Library(all)) = got { Some(all) } else { None });
                self.show(Show::Control);
            }
            // The broad words of before can take longer than the last ones.
            (Asked::Made(words), got) => {
                if words == self.seeks_made {
                    self.hosts[h].found = (words, if let Ok(Got::Library(all)) = got { all } else { vec![] });
                    self.library_rev += 1;
                    self.show(Show::Control);
                }
            }
            (Asked::Showed(item), got) => {
                if let Ok(Got::Shared(words)) = got {
                    self.asks_showed.remove(&item);
                    self.showed.push_front((item, words));
                    self.showed.truncate(SHOWED);
                    self.show(Show::Control);
                }
            }
            (Asked::Library, _) => _ = self.hosts[h].library.get_or_insert_default(),
            (Asked::Spent | Asked::Logged | Asked::Given, _) => {}
            // An older computer does not know these two, and then it does without.
            (Asked::Shelve(from, last), Ok(Got::Shelved(knows))) => self.knows_until(h, from, last, knows),
            (Asked::MadeSince(to), Ok(Got::Library(all))) => self.shelve(h, to, all),
            (Asked::Shelve(..) | Asked::MadeSince(_), _) => {}
            (Asked::Skills(project), got) => self.skills_came(project, got),
            (Asked::SkillWays(project), got) => self.skill_ways_came(project, got),
            (Asked::SkillLinks(project, link), got) => self.links_came(project, link, got),
            (Asked::SignIn(server), Ok(Got::Visit(visit))) => {
                self.visits.push_back((server, visit));
                self.show(Show::Control);
            }
            (Asked::SignIn(_), Ok(_)) => self.say_note("Update Nova on this computer to sign in."),
            (Asked::Hops(work, before), got) => self.letters_came(work, before, got),
            (Asked::Places(thing), got) => self.places_came(thing, got),
            (Asked::Elsewhere(thing), got) => self.elsewhere_came(thing, got),
            (Asked::Check(part), got) => self.checked(h, id, part, got),
            (Asked::Whole(thing), got) => {
                let Some(chat) = self.chats.iter_mut().find(|c| c.thing == thing) else { return };
                chat.take_whole(if let Ok(Got::Older { items, .. }) = got { items } else { vec![] });
                self.show(Show::Chat(thing));
            }
            (Asked::Older(thing), got) => {
                let Some(chat) = self.chats.iter_mut().find(|c| c.thing == thing) else { return };
                chat.paging = false;
                if let Ok(Got::Older { items, .. }) = got {
                    chat.take_older(items);
                }
                self.show(Show::Chat(thing));
            }
            (Asked::Between(thing, before), got) => {
                let Some(chat) = self.chats.iter_mut().find(|c| c.thing == thing) else { return };
                chat.filling = false;
                if !chat.open {
                    return;
                }
                let items = if let Ok(Got::Older { items, .. }) = got { items } else { vec![] };
                if !chat.fill(before, items) {
                    // It cannot be had, and nobody may take what is there for all of it.
                    chat.skips();
                }
                self.fill_hole(h, thing);
                self.retype(thing);
                self.show(Show::Chat(thing));
            }
            // An older computer does not know this question. Then the box finishes other words.
            (Asked::Names(thing, at), got) => {
                if let (Ok(Got::Names(all)), Some(names)) = (got, self.names.get_mut(&at)) {
                    names.1 = all.into();
                    self.show(Show::Box(thing));
                }
            }
            (Asked::Slashes(thing, of, typed), got) => {
                if let Some(slashes) = self.slashes.get_mut(&of) {
                    // One that could not say is asked again soon.
                    match got {
                        Ok(Got::Slashes(all)) if !all.is_empty() => slashes.1 = all,
                        // Some say it only once somebody wants to know, who may have begun to type meanwhile.
                        _ if !typed => {
                            slashes.0 = self.now - names::OLD[1];
                            self.ask_names(thing);
                        }
                        _ => slashes.0 = self.now - names::OLD[1] + names::SOON,
                    }
                    self.show(Show::Box(thing));
                }
            }
            (Asked::Bring(id, end), got) => self.gift_came(id, end, got),
            // Its row says it already.
            (Asked::SignIn(id), Err(no))
                if self.sees_connections()
                    && self
                        .server(id)
                        .is_some_and(|it| it.works == nova_model::servers::Works::No(no.words.clone())) => {}
            (_, Err(no)) => self.say_note(&no.words),
            _ => {}
        }
    }

    pub(crate) fn tell(&mut self, h: usize, up: Up) {
        if let Some(road) = self.hosts[h].road.clone() {
            self.outs.push(Out::Say { road, up });
        }
    }

    /// Asks a computer. The number comes back with the answer.
    fn ask(&mut self, h: usize, asked: Asked, get: Get) -> u64 {
        self.asks += 1;
        self.asked.insert(self.asks, (h, asked));
        self.tell(h, Up::Get { id: self.asks, get });
        self.asks
    }

    /// Asks for a thread, and puts a question behind it.
    fn open_chat(&mut self, h: usize, thing: ThingId) {
        let since = self.chat(thing).and_then(|c| c.asks_from(PAGE));
        self.tell(h, Up::Open { thing, since, last: PAGE });
        let asked = self.ask(h, Asked::Open, NOTHING);
        self.chats.iter_mut().filter(|c| c.thing == thing).for_each(|c| (c.open, c.asked) = (true, asked));
    }

    // Where the person is.

    /// The page Connections is in sight, and nothing lies over it.
    pub fn sees_connections(&self) -> bool {
        self.over() == Over::Nothing && self.tab().is_some_and(|tab| tab.views().contains(&View::Connections))
    }

    /// What the pane with the keyboard shows.
    pub fn front(&self) -> View {
        self.places.here().map_or(View::Control, Tab::front)
    }

    /// The tab the person is in, with its panes. None is the command centre.
    pub fn tab(&self) -> Option<&Tab> {
        self.places.here()
    }

    /// The person's one main agent, once it is known. Each computer has one, and this is the one they talked with last:
    /// the talk goes on wherever they sit. The one that they look at stays it, and one whose computer is away gives way
    /// to one that can answer. It has a place of its own, as the command centre has, and is in none of the lists; what
    /// stands beside it there is under Threads.
    pub fn nova(&self) -> Option<ThingId> {
        let front = self.places.in_front();
        let all = self.hosts.iter().enumerate().filter(|(_, h)| h.road.is_some());
        let all = all.filter_map(|(at, h)| Some((at, self.thing(h.nova?)?)));
        let first = all.max_by_key(|(at, nova)| {
            let used = nova.mark != Mark::Idle;
            (used && front.contains(&View::Thing(nova.id)), !self.away(*at), used, nova.touched, Reverse(*at))
        });
        first.map(|(_, nova)| nova.id)
    }

    /// Who opened the empty talk of this computer before the other one was there is taken along, unless they write.
    fn follow_nova(&mut self) {
        let View::Thing(front) = self.front() else { return };
        let fresh = |id| self.thing(id).is_some_and(|it| it.mark == Mark::Idle);
        let empty = self.is_nova(front) && fresh(front);
        let writes = self.slips.get(&front.0).is_some_and(|slip| slip.has_words() || slip.waits_to_go());
        if let Some(nova) = self.nova().filter(|nova| empty && !writes && !fresh(*nova)) {
            self.go(View::Thing(nova));
        }
    }

    /// The main agent that wrote this errand down. That can be another one than the person talked with last.
    pub fn nova_of(&self, errand: nova_model::ErrandId) -> Option<ThingId> {
        self.hosts.get(self.host_of(errand.0)?)?.nova
    }

    /// In no list: the main agent, those of other computers that nobody ever talked with, and helpers within a program.
    pub(crate) fn unlisted(&self, id: ThingId) -> bool {
        let it = self.thing(id);
        it.is_some_and(|it| it.inside)
            || self.is_nova(id) && (self.nova() == Some(id) || it.is_none_or(|it| it.mark == Mark::Idle))
    }

    pub(crate) fn is_nova(&self, thing: ThingId) -> bool {
        self.hosts.iter().any(|h| h.nova == Some(thing))
    }

    /// The place of a main agent, which is no tab for the person. One that it only stands beside is theirs.
    pub(crate) fn is_novas(&self, tab: &Tab) -> bool {
        self.hosts.iter().filter_map(|h| h.nova).any(|nova| tab.parent() == View::Thing(nova))
    }

    /// Its own place is in front: the talk, and beside it what it does by itself.
    pub fn at_nova(&self) -> bool {
        self.tab().is_some_and(|tab| self.is_novas(tab))
    }

    /// Its talk is in one tab at a time. When it stood beside something it is back in its own place.
    fn go_nova(&mut self) {
        let Some(nova) = self.nova() else { return };
        if !self.places.tabs.iter().any(|tab| tab.parent() == View::Thing(nova)) {
            self.places.take_out(&[nova], false);
        }
        self.go(View::Thing(nova));
    }

    /// Its talk lies over the window, or no longer. While it does the person sees it, as if it stood in a pane.
    pub fn reach(&mut self, open: bool) {
        self.reached = if open { self.nova() } else { None };
        self.stale = true;
    }

    /// Its talk stands in a pane of the tab in front, with the keyboard. It is in one tab at a time. The command centre
    /// has no panes, so there it gets its own place.
    pub fn nova_beside(&mut self) {
        let Some(nova) = self.nova() else { return };
        let view = View::Thing(nova);
        let has = self.tab().is_some_and(|t| t.pane_of(view).is_some());
        if !has && let Some((tab, pane)) = self.tab().map(|t| (t.id, t.at)) {
            self.places.take_out(&[nova], false);
            self.places.beside(tab, pane, Side::Right, view);
            self.brings_side(nova);
        }
        self.go(view);
    }

    /// Everything that is in front of the person.
    pub fn in_sight(&self) -> Vec<View> {
        let mut all = self.places.in_front();
        let more: Vec<_> =
            self.reached.map(View::Thing).into_iter().chain(self.helpers_in_front().map(View::Thing)).collect();
        all.extend(more.into_iter().filter(|it| !self.places.in_front().contains(it)));
        all
    }

    /// Nothing but an empty page where nothing is typed.
    fn is_blank(&self, tab: &Tab) -> bool {
        let page = tab.front();
        tab.is_only(page) && matches!(page, View::New(t) if self.slips.get(&t.0).is_none_or(|s| !s.has_words()))
    }

    /// On which side of the line it stands.
    pub fn strip(&self, view: View) -> Strip {
        let kind = view.thing().and_then(|t| self.thing(t)).map(|t| &t.kind);
        // A file is read, and no place in the browser.
        let page = |kind: &Kind| matches!(kind, Kind::Page { .. }) && kind.file().is_none();
        if matches!(view, View::Thing(_)) && kind.is_some_and(page) { Strip::Browser } else { Strip::Agent }
    }

    /// What opens in there gets a tab of its own: a press with Cmd, or Ctrl on Windows, and one with the middle button. Every
    /// opening goes through `go` or `page_beside`, and both ask for it. The one that is there already is no second one.
    /// Without `front` the person stays where they are.
    pub fn opens_in_a_tab(&mut self, front: bool) -> (Stood, (Over, View)) {
        self.apart = Some(front);
        (self.places.stands(), self.over)
    }

    /// For what can open only later.
    pub fn in_a_tab(&self) -> Option<bool> {
        self.apart
    }

    pub fn opened_in_a_tab(&mut self, (was, over): (Stood, (Over, View))) {
        if self.apart.take() == Some(false) {
            self.stay_in_tab(was, over);
        }
    }

    fn stay_in_tab(&mut self, was: Stood, over: (Over, View)) {
        self.stale = true;
        self.places.stay(was);
        self.over = over;
        self.show(Show::Tabs);
    }

    fn go_in_a_tab(&mut self, view: View) {
        if self.places.tabs.iter().any(|tab| tab.parent() == view) {
            self.places.find(view);
        } else if let Some(thing) = view.thing().filter(|_| self.places.tab_of(view).is_some()) {
            // One thing stands in one place, so it comes out of the side it stood in.
            self.put_down(Hold::Thing(thing), Onto::Strip(None));
        } else if !self.places.restore(view) {
            self.places.open(view, self.strip(view), None, false);
        }
    }

    /// The person looks at something. A session that has no tab takes the place of the last one that was only looked at.
    pub fn visit(&mut self, view: View) {
        let one = |id: ThingId| self.thing(id).is_some_and(Thing::is_thread) && !self.is_nova(id);
        let new = view.thing().filter(|id| view == View::Thing(*id) && one(*id));
        let new = new.filter(|id| self.carrier(*id).is_none() && !self.places.behind.contains(id));
        if new.is_none() || self.apart.is_some() || self.places.tab_of(view).is_some() {
            return self.go(view);
        }
        let old = self.only_looked_at();
        self.go(view);
        let Some(tab) = self.places.here().filter(|it| it.parent() == view) else { return };
        self.places.visited = Some((tab.id, tab.views().len()));
        if let Some(old) = old {
            self.places.replaces(old, self.now);
        }
    }

    /// Unless something was put beside it, it is in a group, or something waits in its box.
    fn only_looked_at(&self) -> Option<TabId> {
        let (id, stood) = self.places.visited?;
        let tab = self.places.tab(id)?;
        let has = |it: ThingId| self.has_draft(it) || self.slips.get(&it.0).is_some_and(Slip::has_words);
        let words = tab.views().into_iter().filter_map(View::thing).any(has);
        (tab.views().len() <= stood && tab.group.is_none() && !words).then_some(id)
    }

    /// The tab of this session stays: the person did something with it.
    pub fn keep_tab(&mut self, view: View) {
        if self.places.tab_of(view).is_some_and(|it| self.places.visited.is_some_and(|(id, _)| id == it.id)) {
            self.places.visited = None;
        }
    }

    /// Keeps in mind which pages and terminals are open although they are put away, for as long as they have a tab.
    fn opened_away(&mut self) {
        let open: HashSet<_> = self.places.tabs.iter().flat_map(Tab::views).filter_map(View::thing).collect();
        let tool = |it: &&Thing| it.settled && matches!(it.kind, Kind::Page { .. } | Kind::Terminal { .. });
        let away: Vec<_> =
            open.iter().filter_map(|id| self.thing(*id)).filter(tool).map(|it| (it.id, it.put_away())).collect();
        self.places.away.retain(|id, _| open.contains(id));
        self.places.away.extend(away);
    }

    /// An empty new tab goes when the person has left it. From the Inbox, from Nova, from Usage and from Connections they come back to it.
    fn leaves_blank(&mut self) {
        let left = |it: &&Tab| {
            !matches!(it.front(), View::Usage | View::Connections) && !self.is_novas(it) && !self.places.walks()
        };
        let Some(here) = self.places.here().filter(left) else { return };
        let here = here.id;
        let left = self.places.tabs.iter().filter(|it| it.id != here && self.is_blank(it)).map(|it| it.id);
        let left: Vec<_> = left.collect();
        left.into_iter().for_each(|id| self.places.close(id, None));
    }

    /// Opens something: goes to where it is, or makes a tab for it. An empty new tab becomes that one.
    pub fn go(&mut self, view: View) {
        self.stale = true;
        // Also when it is in front already, but behind that.
        self.put_over(Over::Nothing);
        self.takes_hold(view);
        match view {
            View::Control => self.places.control(),
            View::Thing(_) if self.apart.is_some() => self.go_in_a_tab(view),
            _ if self.places.find(view) => {}
            View::Thing(thing) if self.places.behind.contains(&thing) => self.watch(thing),
            View::Thing(thing) => match self.carrier(thing) {
                // In the tab of the session that carries it, at whose side it stood.
                Some(parent) => {
                    self.go(View::Thing(parent));
                    if !self.places.find(view) {
                        self.stand_beside(parent, view, true);
                        self.places.find(view);
                    }
                }
                None => {
                    let blank = self.places.here().filter(|t| !self.is_nova(thing) && self.is_blank(t)).map(|t| t.id);
                    if self.places.restore(view) {
                        blank.into_iter().for_each(|id| self.places.close(id, None));
                    } else {
                        self.places.open(view, self.strip(view), None, blank.is_some());
                    }
                    self.tools_of(thing).into_iter().for_each(|tool| self.back_beside(thing, tool));
                    self.places.find(view);
                }
            },
            // Beside its thread. The changes get the keyboard, for their keys.
            View::Plan(thing)
            | View::Changes(thing)
            | View::Windows(thing)
            | View::Trace(thing)
            | View::Helpers(thing)
            | View::Inbox(thing) => {
                self.go(View::Thing(thing));
                // It can have come back with that tab.
                if !self.places.find(view) {
                    self.stand_beside(thing, view, true);
                    if view == View::Changes(thing) {
                        self.places.find(view);
                    }
                }
            }
            // It comes only with its address: `opens_allow`.
            View::New(_) | View::Allow(_) => {}
            // Only looked at: an empty tab is still there when it is closed.
            View::Usage | View::Connections if self.places.restore(view) => {}
            View::Usage | View::Connections => self.places.open(view, Strip::Agent, None, false),
        }
    }

    /// The session that a page or a terminal goes with, or a helper within its program.
    pub(crate) fn parent(&self, it: &Thing) -> Option<ThingId> {
        let tool = it.inside || matches!(it.kind, Kind::Page { .. } | Kind::Terminal { .. });
        it.with.or(it.from).filter(|of| tool && *of != it.id)
    }

    /// The session that carries this one and is there. What is carried stands in no list by itself.
    pub fn carrier(&self, id: ThingId) -> Option<ThingId> {
        self.parent(self.thing(id)?).filter(|of| self.thing(*of).is_some_and(Thing::is_thread))
    }

    /// The session with which this helper is put away. Alone it would stand in the list as if somebody had taken it out. One
    /// that waits for the person stands there, and so does one that they gave a place of its own.
    pub fn settled_with(&self, it: &Thing) -> Option<ThingId> {
        if it.mark == Mark::Asks || it.pinned || it.group.is_some() { None } else { self.helped_one_settled(it) }
    }

    /// Whether this session is put away, and which one is to be brought back for it. With a name when it only went with that.
    pub fn settled_by(&self, id: ThingId) -> Option<(ThingId, Option<&str>)> {
        let it = self.thing(id).filter(|it| it.is_thread())?;
        if it.settled {
            return Some((id, None));
        }
        let with = self.thing(self.settled_with(it)?)?;
        Some((with.id, Some(&with.name)))
    }

    /// The first session that is settled of those that it helps.
    pub(crate) fn helped_one_settled(&self, it: &Thing) -> Option<ThingId> {
        let away = |id: &ThingId| self.thing(*id).is_some_and(|it| it.settled && it.mark != Mark::Asks);
        // A page is no session. One that was begun from it is no helper of it, and does not go with it.
        self.above(it).take_while(|id| self.thing(*id).is_some_and(Thing::is_thread)).find(away)
    }

    /// Whom it helps, and whom that one helps.
    fn above(&self, it: &Thing) -> impl Iterator<Item = ThingId> {
        // No chain is longer. Two that name each other would be one without an end.
        std::iter::successors(it.from.filter(|_| it.is_thread()), |id| self.thing(*id)?.from).take(8)
    }

    /// Whether `helper` works for this session, or for one that does.
    pub fn works_for(&self, helper: ThingId, of: ThingId) -> bool {
        self.thing(helper).is_some_and(|it| self.above(it).any(|it| it == of))
    }

    /// The pages and terminals that this session carries and is not done with, the oldest first.
    pub fn tools_of(&self, of: ThingId) -> Vec<ThingId> {
        let its = |t: &&Thing| !t.settled && !t.inside && self.parent(t) == Some(of);
        let mut all: Vec<_> = self.rows.kin(of).filter(its).collect();
        all.sort_unstable_by_key(|t| (t.made, t.id));
        all.into_iter().map(|t| t.id).collect()
    }

    /// The files that a session wrote, and how many lines came and went. Only when all of its talk is here: a part of it
    /// would be a wrong number.
    pub fn wrote(&self, thing: ThingId) -> Option<(usize, u32, u32)> {
        let all = self.chat(thing)?.wrote()?;
        let names: HashSet<&str> = all.clone().map(|it| &*it.path).collect();
        let lines = all.fold((0, 0), |(added, removed), it| (added + it.added, removed + it.removed));
        (!names.is_empty()).then_some((names.len(), lines.0, lines.1))
    }

    /// Puts something beside what is open, among the tools there. Unless the person opened it, it stays behind the tool
    /// that they are in.
    fn stand_beside(&mut self, thing: ThingId, view: View, by_person: bool) {
        let Some(tab) = self.places.tab_of(View::Thing(thing)) else { return };
        let Some(from) = tab.pane_of(View::Thing(thing)) else { return };
        let panes = if tab.tools(from).is_empty() { self.side_of(tab, View::Thing(thing)) } else { vec![from] };
        let not_in = panes.iter().rev().find(|p| **p != tab.at).filter(|_| !by_person);
        let pane = not_in.or(panes.last()).copied();
        // What comes by itself stands there, and pushes nothing aside that the person looks at.
        let id = tab.id;
        match pane {
            Some(pane) => self.places.tool(id, pane, view, by_person),
            None => self.places.first_tool(id, from, view),
        }
        if by_person && let Some(tab) = self.places.tab_mut(id) {
            tab.hide(&panes, false, from);
        }
    }

    /// The plan of this session, or the list that its agent keeps, stands at the right side of its talk now, and the next one comes
    /// there by itself until the person closes it. The keyboard stays with the talk.
    pub fn plan_beside(&mut self, thing: ThingId) {
        self.stale = true;
        self.places.plans = true;
        self.stands_plan(thing, true);
        self.places.find(View::Thing(thing));
    }

    /// The person has a plan beside its talk, so the next one comes there too.
    pub fn plans_follow(&self) -> bool {
        self.places.plans
    }

    /// Something goes on by a plan there that has no place yet. One that waits for Start stands at the box.
    pub fn wants_plan(&self, thing: ThingId) -> bool {
        self.has_no_side(thing) && self.doing(thing).is_some() && !self.plan(thing).is_some_and(|it| it.waits())
    }

    /// The last turn there left a list with something still to do, and it has no place yet.
    pub fn left_list(&self, thing: ThingId) -> bool {
        self.has_no_side(thing) && self.plan(thing).is_none() && self.list_of(thing).is_some_and(|it| !it.over())
    }

    /// After a start only the newest of a talk is here. The list of its agent can still come with what was before that.
    pub fn list_comes(&self, thing: ThingId) -> bool {
        let more = |it: &Chat| !it.loaded() || it.older() && it.newest().count() < LIST_BACK;
        // A page of the web has no talk, and one that nobody has open does not come.
        self.thing(thing).is_some_and(Thing::is_thread)
            && self.places.tab_of(View::Thing(thing)).is_some()
            && self.list_of(thing).is_none()
            && self.chat(thing).is_none_or(more)
    }

    /// Whether the page before what is here was not asked for yet.
    pub fn seeks_list(&self, thing: ThingId) -> bool {
        let asks = |it: &Chat| it.loaded() && !it.coming() && !it.paging && it.sought != it.from();
        self.list_comes(thing) && self.chat(thing).is_some_and(asks)
    }

    /// One page further back.
    pub fn seek_list(&mut self, thing: ThingId) {
        if self.ask_older(thing, PAGE)
            && let Some(chat) = self.chats.iter_mut().find(|it| it.thing == thing)
        {
            chat.sought = chat.from();
        }
    }

    fn has_no_side(&self, thing: ThingId) -> bool {
        self.places.plans && self.places.tab_of(View::Plan(thing)).is_none()
    }

    /// It comes by itself, and pushes nothing aside: behind a page it waits in its tab.
    pub fn plan_follows(&mut self, thing: ThingId) {
        if self.wants_plan(thing) || self.left_list(thing) {
            self.stale = true;
            self.stands_plan(thing, false);
        }
    }

    fn stands_plan(&mut self, thing: ThingId, by_person: bool) {
        let view = View::Plan(thing);
        if !by_person || !self.places.find(view) {
            self.stand_beside(thing, view, by_person);
            self.places.narrow(view);
        }
    }

    /// The panes of the side of this session, also while it is hidden. One stands there, or halves that the person made.
    fn side_of(&self, tab: &Tab, its: View) -> Vec<PaneId> {
        tab.side(its, &|v| self.talk_in(v).is_some())
    }

    /// The session in this pane, with its side.
    fn talk_and_side(&self, pane: PaneId) -> Option<(PaneId, Vec<PaneId>)> {
        let (tab, talk) = (self.tab()?, View::Thing(self.talk_of(pane)?));
        Some((tab.pane_of(talk)?, self.side_of(tab, talk)))
    }

    /// How the side of the session in this pane is. None: there is no session.
    pub fn aside(&self, pane: PaneId) -> Option<Aside> {
        let (tab, (_, side)) = (self.tab()?, self.talk_and_side(pane)?);
        Some(match side.first() {
            None => Aside::Empty,
            Some(first) if tab.hides(*first) => Aside::Hidden(side.iter().flat_map(|it| tab.tools(*it)).count()),
            Some(_) => Aside::Shown,
        })
    }

    /// The person hides the side of the session in this pane, or shows it as it was. Nothing in it ends.
    pub fn turn_side(&mut self, pane: PaneId) {
        self.stale = true;
        let Some(((_, side), hides)) = self.talk_and_side(pane).zip(self.aside(pane).map(|it| it == Aside::Shown))
        else {
            return;
        };
        // A new tab in which nothing was chosen is nothing to come back to.
        let new = |tab: &Tab| {
            side.iter().flat_map(|it| tab.tools(*it)).copied().filter(|v| matches!(v, View::New(_))).collect::<Vec<_>>()
        };
        if hides && let Some(tab) = self.tab() {
            new(tab).into_iter().for_each(|it| self.shut_tool(it));
        }
        let Some((talk, side)) = self.talk_and_side(pane) else { return };
        if let Some(tab) = self.places.here_mut() {
            tab.hide(&side, hides, talk);
        }
    }

    /// From what covers it back to this session, whose side is put away and not ended.
    pub fn goes_home(&mut self, thing: ThingId) {
        self.go(View::Thing(thing));
        let pane = self.tab().and_then(|it| it.pane_of(View::Thing(thing)));
        if let Some(pane) = pane.filter(|it| self.aside(*it) == Some(Aside::Shown)) {
            self.turn_side(pane);
        }
    }

    pub(crate) fn talk_in(&self, view: View) -> Option<ThingId> {
        view.thing().filter(|t| view == View::Thing(*t) && self.thing(*t).is_some_and(Thing::is_thread))
    }

    /// Moving a session beside a browser page leaves the page on its own. Only moving or opening the page
    /// can give it a session.
    fn independent_page(&self, tab: &Tab, pane: PaneId) -> bool {
        let Some(view @ View::Thing(page)) = tab.view_in(pane) else { return false };
        self.strip(view) == Strip::Browser && !tab.tooled(pane) && self.carrier(page).is_none()
    }

    /// The talk in this pane, or the one that the tools in it stand beside.
    pub fn talk_of(&self, pane: PaneId) -> Option<ThingId> {
        let tab = self.tab()?;
        if self.independent_page(tab, pane) {
            return None;
        }
        self.talk_at(tab, pane)
    }

    /// Placement also needs a neighbour for a page that is just being opened or moved.
    fn talk_at(&self, tab: &Tab, pane: PaneId) -> Option<ThingId> {
        let talk = |v: &View| self.talk_in(*v);
        if tab.tooled(pane) {
            return self.whose_side(tab, pane);
        }
        let of = |id: PaneId| tab.all_panes().iter().find(|p| p.id == id).and_then(|p| talk(&p.view));
        let first = || tab.views().iter().find_map(talk);
        of(pane).or_else(|| of(tab.near(pane, Side::Left)?)).or_else(first)
    }

    /// The session whose tools stand in this pane.
    pub(crate) fn whose_side(&self, tab: &Tab, pane: PaneId) -> Option<ThingId> {
        let mut talks = tab.views().into_iter().filter_map(|v| self.talk_in(v));
        talks.find(|it| self.side_of(tab, View::Thing(*it)).contains(&pane))
    }

    /// Whether this pane is what the tab is, and is closed with it: it is alone there, or a talk with only its own tools.
    pub fn leads(&self, pane: PaneId) -> bool {
        self.tab().is_some_and(|tab| {
            let all = tab.all_panes();
            let talks = || {
                self.talk_of(pane).is_some_and(|talk| all.iter().any(|p| p.id == pane && p.view == View::Thing(talk)))
            };
            all.len() == 1 || all.iter().filter(|p| tab.tools(p.id).is_empty()).count() == 1 && talks()
        })
    }

    /// The person opens a tool and has the keyboard there: behind the others of this pane, or beside the talk in it.
    pub fn open_tool(&mut self, pane: PaneId, tool: Opens) {
        self.stale = true;
        // An empty half becomes the tool, where it is.
        let takes = |t: &Tab| {
            !t.tools(pane).is_empty() || t.all_panes().iter().any(|p| p.id == pane && matches!(p.view, View::New(_)))
        };
        let Some((tab, among)) = self.tab().map(|t| (t.id, takes(t))) else { return };
        let talk = self.talk_of(pane);
        let view = match (tool, talk) {
            (Opens::Changes, Some(thing)) => View::Changes(thing),
            (Opens::Changes, None) => return,
            // One new tab in a side is enough.
            (Opens::Page, _) => self.new_in_side(pane).unwrap_or_else(|| View::New(ThingId(self.luck.id(self.now)))),
            _ => View::New(ThingId(self.luck.id(self.now))),
        };
        if !self.places.find(view) {
            match talk {
                _ if among => self.places.tool(tab, pane, view, true),
                Some(talk) => self.stand_beside(talk, view, true),
                None => return,
            }
            self.places.find(view);
        }
        if let (Opens::Page | Opens::Terminal, View::New(new)) = (tool, view) {
            let project = talk.and_then(|t| self.project_of(t));
            project.into_iter().for_each(|it| self.choose_project(new, it));
            if tool == Opens::Terminal {
                self.start(new, Kind::Terminal { shell: None }, "Terminal");
            }
        }
    }

    /// Whether an open tab has it, in sight or not.
    pub fn has_tab(&self, view: View) -> bool {
        self.places.tab_of(view).is_some()
    }

    /// The person chose a tool by its tab.
    pub fn choose_tool(&mut self, view: View) {
        self.stale = true;
        self.takes_hold(view);
        self.places.find(view);
    }

    /// The new tab was only the way to what opens now. Whoever opens that in another one still has it.
    pub fn leaves(&mut self, new: ThingId) {
        if self.apart.is_some() {
            return;
        }
        // So were the letters that found it. What was attached there is no way to anything.
        if let Some(slip) = self.slips.get_mut(&new.0) {
            slip.text.clear();
            if slip.is_empty() {
                self.throw_away(new);
            }
        }
        self.shut_tool(View::New(new));
    }

    /// The person is done with this tool of a session. What stood there for itself goes on in the list.
    pub fn shut_tool(&mut self, view: View) {
        self.stale = true;
        // Whoever closes a plan wants none there.
        self.places.plans &= !matches!(view, View::Plan(_));
        self.can_reopen(view);
        self.tells_going_on(self.runs_in(view));
        if let View::Thing(thing) = view
            && self.carrier(thing).is_some()
        {
            // Its agent goes on with it, only nobody looks.
            return if self.is_used(thing) { self.put_behind(thing) } else { self.settle(thing, true) };
        }
        match self.places.tab_of(view).map(|t| (t.id, t.is_only(view))) {
            Some((tab, true)) => self.close_tab(tab),
            Some((tab, false)) => {
                self.places.shut(tab, view);
                self.keep_typed(view);
            }
            None => {}
        }
    }

    /// An empty page went out of a tab that stays. With words in it, it can be opened again as a closed tab can.
    fn keep_typed(&mut self, view: View) {
        let View::New(new) = view else { return };
        if self.slips.get(&new.0).is_some_and(Slip::has_words) && !self.places.holds(view) {
            self.places.closed_alone(view, self.now);
        }
    }

    /// What goes out of the side of a session is opened again as a closed tab is.
    pub(crate) fn can_reopen(&mut self, view: View) {
        let of = self.places.tab_of(view).and_then(|tab| self.whose_side(tab, tab.pane_of(view)?));
        if let Some(of) = of.filter(|_| !matches!(view, View::New(_) | View::Inbox(_))) {
            self.places.closed_tool(view, View::Thing(of), self.now, false);
        }
    }

    /// The last thing that was closed is there again: a tab, or what stood in the side of a session.
    fn reopen(&mut self) {
        let back = self.places.reopen();
        self.is_back(back);
    }

    /// A tab is there again. What stood in the side of a session comes there.
    pub(crate) fn is_back(&mut self, tool: Option<(ThingId, View)>) {
        let Some((of, view)) = tool else { return };
        self.go(View::Thing(of));
        match view {
            View::Thing(it) if self.places.behind.contains(&it) => return self.watch(it),
            View::Thing(it) => return self.bring_back(of, it),
            _ => {}
        }
        self.view_beside(of, view);
        self.places.find(view);
    }

    /// Whether an empty page stands where everything typed is for a page: first in a tab of pages, or among the tools.
    pub fn is_for_page(&self, thing: ThingId) -> bool {
        let view = View::New(thing);
        let is_tool = |t: &Tab| t.pane_of(view).is_some_and(|p| !t.tools(p).is_empty());
        self.places.tab_of(view).is_some_and(|t| t.strip == Strip::Browser && t.parent() == view || is_tool(t))
    }

    /// The new tab that stands in the side of the session in this pane already.
    fn new_in_side(&self, pane: PaneId) -> Option<View> {
        let (tab, (_, side)) = (self.tab()?, self.talk_and_side(pane)?);
        side.iter().flat_map(|it| tab.tools(*it)).copied().find(|v| matches!(v, View::New(_)))
    }

    /// The session in whose side this new tab stands.
    pub fn side_for(&self, new: ThingId) -> Option<ThingId> {
        let tab = self.places.tab_of(View::New(new))?;
        let pane = tab.pane_of(View::New(new)).filter(|it| !tab.tools(*it).is_empty())?;
        self.whose_side(tab, pane)
    }

    /// What an agent opens lands in the side of its thread and never takes the keyboard. What Nova opens while its talk lies
    /// over the window is a tab in front: there it has no side. What only its row leads to is no tab there either.
    fn opened_by(&mut self, from: ThingId, id: ThingId) {
        let (view, over) = (View::Thing(id), self.reached == Some(from));
        if !over {
            // An older engine makes a tab of its own of it.
            if self.thing(id).is_some_and(|t| t.with == Some(id)) {
                self.act(id.0, nova_model::Act::With { id, to: Some(from) });
            }
            if self.goes_behind(from, id) {
                self.places.behind.insert(id);
            }
            self.back_beside(from, id);
            self.lends(id);
            return self.shows_asked(id);
        }
        if self.goes_behind(from, id) {
            self.places.behind.insert(id);
            return;
        }
        self.places.open(view, self.strip(view), None, false);
        self.lends(id);
    }

    /// Its agent opened an address that it has already. The page stands where it stood.
    fn opened_again(&mut self, page: ThingId) {
        let Some(from) = self.thing(page).and_then(|it| it.from) else { return };
        self.stale = true;
        if self.places.lent.contains(&page) {
            self.lends(page);
        }
        if !self.goes_behind(from, page) {
            self.places.behind.remove(&page);
        }
        let view = View::Thing(page);
        if self.places.tab_of(view).is_none() {
            return self.opened_by(from, page);
        }
        self.shows_asked(page);
    }

    /// What the person asked an agent to show is in front in its side, unless they are in something else there. It never
    /// takes the keyboard.
    fn shows_asked(&mut self, tool: ThingId) {
        let view = View::Thing(tool);
        let asked = self.thing(tool).is_some_and(|it| it.wanted);
        let Some(id) = self.places.tab_of(view).map(|tab| tab.id).filter(|_| asked) else { return };
        if let Some(tab) = self.places.tab_mut(id)
            && let Some(pane) = tab.pane_of(view)
            && pane != tab.at
            && !tab.hides(pane)
        {
            tab.show(view);
        }
    }

    /// What this session carries stands in its own tab, and not beside whoever is left where it was.
    fn brings_side(&mut self, talk: ThingId) {
        let tab = |it: ThingId| self.places.tab_of(View::Thing(it)).map(|tab| tab.id);
        let (at, tools) = (tab(talk), self.tools_of(talk));
        let left: Vec<_> = tools.iter().copied().filter(|it| tab(*it).is_some_and(|its| at != Some(its))).collect();
        self.places.take_out(&left, false);
        tools.into_iter().for_each(|tool| self.back_beside(talk, tool));
    }

    fn back_beside(&mut self, thing: ThingId, tool: ThingId) {
        if self.places.tab_of(View::Thing(tool)).is_none() && !self.places.behind.contains(&tool) {
            self.stand_beside(thing, View::Thing(tool), false);
        }
    }

    /// Makes something beside `from`, in its tab and its project, and goes there: a page that a page opened, a terminal
    /// for a thread.
    pub fn start_beside(&mut self, from: ThingId, kind: Kind, name: &str) -> ThingId {
        self.stale = true;
        let new = ThingId(self.luck.id(self.now));
        let strip = if let Kind::Page { .. } = kind { Strip::Browser } else { Strip::Agent };
        // A session that is open nowhere comes with its side. Nova's talk on the glass has none.
        if self.talk_in(View::Thing(from)).is_some()
            && !self.is_nova(from)
            && self.places.tab_of(View::Thing(from)).is_none()
        {
            self.go(View::Thing(from));
        }
        self.stand_beside(from, View::New(new), true);
        if !self.places.find(View::New(new)) {
            self.places.open(View::New(new), strip, None, false);
        }
        self.start_from(from, new, kind, name);
        new
    }

    /// An empty place in the side of the session in this pane, for what becomes of it. None: there is no session.
    pub fn new_beside(&mut self, pane: PaneId) -> Option<ThingId> {
        let talk = self.talk_of(pane)?;
        self.stale = true;
        let new = ThingId(self.luck.id(self.now));
        self.stand_beside(talk, View::New(new), true);
        self.places.find(View::New(new));
        self.project_of(talk).into_iter().for_each(|it| self.choose_project(new, it));
        Some(new)
    }

    /// One more new tab with a box, on this side of the strip. What is typed there decides what it becomes. It is in the
    /// project of what is in front, but for one on another computer: a person means the one where they sit.
    pub fn new_tab(&mut self, strip: Strip) -> ThingId {
        self.stale = true;
        let thing = ThingId(self.luck.id(self.now));
        let here = |it: &WorkspaceId| self.host_of(it.0) == Some(self.home());
        let project = self.front().thing().and_then(|t| self.project_of(t)).filter(here);
        let group = self.group_here();
        // An empty one goes when it is left, so a second press moves nothing in the row.
        if self.places.here().is_some_and(|it| it.strip == strip && it.group == group && self.is_blank(it)) {
            self.places.afresh(View::New(thing), project);
        } else {
            self.places.open(View::New(thing), strip, project, false);
            self.places.stood_in(group);
        }
        thing
    }

    /// Replace a draft with one of another kind, keeping the project or computer chosen for that draft.
    pub fn new_draft(&mut self, from: ThingId, strip: Strip) -> ThingId {
        let (project, h) = (self.project_chosen(from), self.host_of(from.0));
        let new = self.new_tab(strip);
        if let Some(project) = project {
            self.choose_project(new, project);
        } else if let Some(h) = h {
            self.begins_at(new, (h, None));
        }
        new
    }

    /// The project a thread is in or, on an empty page, would be made in: what was chosen there, that of the first
    /// thing beside it, or of where the person came from.
    pub fn project_of(&self, thing: ThingId) -> Option<WorkspaceId> {
        let usual = || {
            let its = self.places.tab_of(View::New(thing))?.project?;
            // It can stand on another computer than the last one, where nobody answers now.
            let there = self.host_of(its.0).is_none_or(|h| h == self.host_for(thing));
            (there && self.thing(ThingId(its.0)).is_none()).then_some(its)
        };
        self.project_chosen(thing).or_else(usual)
    }

    /// Where it works, or a new one will, also when that is off the list. Nothing: in no project, which is made with the first
    /// message.
    pub fn goes_into(&self, thing: ThingId) -> Option<Project<'_>> {
        let (space, h) = self.space(self.begins_in(thing)?)?;
        Some(self.as_project(space, h))
    }

    /// The same without the project of where the person came from, which nobody chose for this one.
    pub(crate) fn project_chosen(&self, thing: ThingId) -> Option<WorkspaceId> {
        // Nothing can be started in a room of somebody else.
        let mine = |t: ThingId| self.rows.get(&t.0).is_some_and(|r| !self.hosts[r.h].room());
        // Nova itself is in none, and so is what it starts by itself: that has the id of Nova where a project stands.
        // Nothing can be made there. Also a tab from before can have it.
        let real = |it: &WorkspaceId| self.thing(ThingId(it.0)).is_none();
        let of = |t: ThingId| self.thing(t).filter(|t| mine(t.id)).map(|t| t.workspace).filter(real);
        let tab = self.places.tab_of(View::New(thing));
        let beside = || tab?.views().into_iter().filter_map(View::thing).find_map(of);
        let chosen = || self.slips.get(&thing.0)?.project.filter(real);
        of(thing).or_else(chosen).or_else(beside)
    }

    pub fn go_tab(&mut self, id: TabId) {
        self.stale = true;
        if self.places.tab(id).is_some() {
            self.places.step_ends();
            self.places.go(id);
        }
    }

    pub fn set_most_beside(&mut self, most: usize) {
        self.most_beside = Some(most);
    }

    /// Whether `begin_beside` begins one. In a narrow window a second one stands in the place of the first.
    pub fn has_room_beside(&self) -> bool {
        let now = self.tab().map_or(0, Tab::sessions_beside);
        now < 2 || self.most_beside.is_none_or(|most| now < most)
    }

    /// A new session beside the one in this pane, or in front. A third one needs room for each session, and else nothing
    /// happens, also not to what is in front. A side with pages gives way, as in a window that gets narrower: it waits
    /// behind its session.
    pub fn begin_beside(&mut self, pane: Option<PaneId>) {
        if !self.has_room_beside() {
            return;
        }
        // One that fills the room would leave no beside.
        if let Some(tab) = self.places.here_mut() {
            tab.full = None;
        }
        pane.into_iter().for_each(|it| self.focus_pane(it));
        self.split(Side::Right);
    }

    /// Splits the pane with the keyboard. The new one is an empty page and has the keyboard.
    pub fn split(&mut self, side: Side) -> Option<ThingId> {
        self.stale = true;
        let (tab, pane) = self.places.here().map(|t| (t.id, t.at))?;
        let thing = ThingId(self.luck.id(self.now));
        self.places.beside(tab, pane, side, View::New(thing));
        self.places.find(View::New(thing));
        Some(thing)
    }

    /// Whether there is a pane on this side of the one with the keyboard.
    pub fn has_pane(&self, side: Side) -> bool {
        self.tab().is_some_and(|t| t.next(side).is_some())
    }

    /// The person pressed into a pane.
    pub fn focus_pane(&mut self, pane: PaneId) {
        if let Some(tab) = self.places.here_mut().filter(|t| t.panes().iter().any(|p| p.id == pane)) {
            tab.at = pane;
        }
    }

    /// The pane fills the room, or goes back to its place.
    pub fn fill(&mut self, pane: PaneId) {
        self.focus_pane(pane);
        if let Some(tab) = self.places.here_mut().filter(|t| t.at == pane) {
            tab.full = if tab.full == Some(pane) { None } else { Some(pane) };
        }
    }

    /// All panes of the tab in front have their places again.
    pub fn unfill(&mut self) {
        if let Some(tab) = self.places.here_mut() {
            tab.full = None;
        }
    }

    /// A divider was dragged: this much of what both parts share is for the first one.
    pub fn share(&mut self, divider: PaneId, share: f32) {
        let before = self.pulled.take().map_or_else(|| self.places.clone(), |it| it.0);
        self.places.share(divider, share);
        self.pulled = Some((before, divider, share));
    }

    /// Both parts are as large as they came.
    pub fn share_again(&mut self, divider: PaneId) {
        self.places.share_again(divider);
    }

    /// What it showed goes on, and stands under Threads. A side is only hidden, with all that is in it.
    pub fn close_pane(&mut self, pane: PaneId) {
        self.stale = true;
        if self.places.here().is_some_and(|t| !t.tools(pane).is_empty()) && self.talk_of(pane).is_some() {
            return self.turn_side(pane);
        }
        let Some(tab) = self.places.here() else { return };
        // A session goes with its side: that would stand beside the next one.
        let talk =
            tab.all_panes().iter().find(|p| p.id == pane).filter(|p| self.talk_in(p.view).is_some()).map(|p| p.view);
        let goes = [vec![pane], talk.map_or(vec![], |talk| self.side_of(tab, talk))].concat();
        match tab.all_ids().iter().all(|id| goes.contains(id)) {
            true => self.close_tab(tab.id),
            false => {
                let views: Vec<_> = tab.all_panes().iter().filter(|p| goes.contains(&p.id)).map(|p| p.view).collect();
                self.places.close_panes(&goes);
                views.into_iter().for_each(|view| self.keep_typed(view));
            }
        }
    }

    pub fn close_tab(&mut self, id: TabId) {
        self.leaves_bundle(id);
        self.puts_away(id);
    }

    /// Closes it, and its page stays in its group.
    pub(crate) fn puts_away(&mut self, id: TabId) {
        self.stale = true;
        let (was, Some(tab)) = (self.places.now, self.places.tab(id)) else { return };
        let blank = self.is_blank(tab);
        // An empty one that is alone is what would come.
        if blank && was == Some(id) && self.places.tabs.iter().all(|t| t.id == id || self.is_novas(t)) {
            return;
        }
        let again = !blank && !self.is_novas(tab);
        let (only, views) = (tab.parent(), tab.views());
        let own = |it: &View| matches!(self.runs_in(*it), Some(holds::GoesOn::Own { .. }));
        let goes_on: Vec<_> = views.into_iter().filter(|it| own(it) || tab.is_only(only)).collect();
        goes_on.into_iter().for_each(|it| self.tells_going_on(self.runs_in(it)));
        let back = self.places.leads_to_control(id);
        self.places.close(id, again.then_some(self.now));
        if back {
            return self.go(View::Control);
        }
        self.begin_anew(was);
    }

    /// What was in front went, and nothing but empty tabs is left: a new chat is there, and not the Inbox. Nova's own place
    /// is no tab.
    fn begin_anew(&mut self, was: Option<TabId>) {
        let mut left = self.places.tabs.iter().filter(|t| !self.is_novas(t));
        if was == self.places.now || !left.clone().all(|t| self.is_blank(t)) {
            return;
        }
        match left.next().map(|t| t.id) {
            Some(id) => self.places.go(id),
            None => drop(self.new_tab(Strip::Agent)),
        }
    }

    /// A page, a file or a terminal that has a tab of its own is let go on a session: it goes into the side of that one.
    pub fn into_side(&self, held: Hold, onto: Onto) -> Option<(ThingId, ThingId)> {
        let tab = match held {
            Hold::Tab(id) => self.places.tab(id)?,
            Hold::Thing(id) => self.places.tab_of(View::Thing(id))?,
            Hold::Pane(_) | Hold::Bundle(_) => return None,
        };
        let view = tab.parent();
        let tool =
            self.thing(view.thing()?).filter(|t| matches!(t.kind, Kind::Page { .. } | Kind::Terminal { .. }))?.id;
        let talk = match onto {
            Onto::Tab(to) => self.places.tab(to)?.views().into_iter().find_map(|v| self.talk_in(v)),
            // Over or under it is asked for by its name.
            Onto::Pane(_, Side::Up | Side::Down) if matches!(held, Hold::Thing(_)) => None,
            Onto::Pane(pane, _) => self.talk_of(pane),
            Onto::Strip(_) | Onto::Group(_) => None,
        };
        talk.filter(|_| tab.is_only(view)).map(|talk| (tool, talk))
    }

    /// Something was dragged: a tab, a pane or a line of the list, onto the strip, another tab or a side of a pane.
    pub fn put_down(&mut self, held: Hold, onto: Onto) {
        self.stale = true;
        if let Onto::Group(group) = onto {
            let group = group.and_then(|at| self.group(at));
            if group.is_some_and(|it| it.helpers) {
                return;
            }
            let name = group.map(|g| g.name.clone());
            let of = match held {
                Hold::Thing(thing) => Some(thing),
                Hold::Tab(id) => self.places.tab(id).and_then(|t| t.front().thing()),
                Hold::Pane(_) | Hold::Bundle(_) => None,
            };
            return of.into_iter().for_each(|id| self.put_in_group(id, name.as_deref()));
        }
        let view = match held {
            Hold::Thing(thing) => View::Thing(thing),
            Hold::Pane(id) => {
                let all = self.places.tabs.iter().flat_map(Tab::all_panes);
                all.into_iter().find(|p| p.id == id).map_or(View::Control, |p| p.view)
            }
            Hold::Bundle(tab) => {
                if let Onto::Strip(before) = onto {
                    self.move_bundle(tab, before);
                }
                return;
            }
            Hold::Tab(_) => View::Control,
        };
        if view.thing().is_some_and(|t| view == View::Thing(t) && self.is_nova(t)) {
            return;
        }
        // What is pulled is kept, and so is what something is put beside.
        let onto_tab = match (held, onto) {
            (_, Onto::Tab(id)) | (Hold::Tab(id), _) => self.places.tab(id).map(Tab::front),
            _ => None,
        };
        for it in [Some(view), onto_tab].into_iter().flatten() {
            self.takes_hold(it);
            self.keep_tab(it);
        }
        if let Some((tool, talk)) = self.into_side(held, onto) {
            self.places.take_out(&[tool], false);
            self.stand_beside(talk, View::Thing(tool), true);
            self.places.find(View::Thing(tool));
            return self.belongs(tool);
        }
        let talk = self.talk_in(view);
        // All that is in a pane goes with it.
        let mut tools = vec![view];
        if let Hold::Pane(id) = held {
            tools.extend(self.places.tabs.iter().flat_map(|tab| tab.tools(id)));
        }
        self.places.put(held, onto, self.strip(view));
        if let (Hold::Tab(tab), Onto::Strip(_)) = (held, onto) {
            self.landed(tab);
        }
        // A tool goes with the session that it stands beside now, and on the strip with none.
        tools
            .into_iter()
            .filter_map(|it| it.thing().filter(|id| it == View::Thing(*id)))
            .for_each(|it| self.belongs(it));
        // A session comes with all that is its own.
        talk.into_iter().for_each(|it| self.brings_side(it));
    }

    /// True when the key was for the desk.
    pub fn press(&mut self, key: Key) -> bool {
        let Some(command) = command(key) else { return false };
        match command {
            Command::Escape if self.choosing.is_some() => self.close_models(),
            Command::Escape if self.over() == Over::Nothing && self.tab().is_some_and(|t| t.full.is_some()) => {
                self.unfill()
            }
            Command::Escape if self.over() == Over::Nothing => return false,
            Command::Escape => self.put_over(Over::Nothing),
            _ => self.run(command),
        }
        true
    }

    pub fn run(&mut self, command: Command) {
        match command {
            Command::New(strip) => drop(self.new_tab(strip)),
            Command::NewHere => self.new_here(),
            // The window has a place for it beside a session, and that is no matter of the desk.
            Command::Control | Command::Inbox => self.go(View::Control),
            Command::Settings if self.over() == Over::Settings => self.put_over(Over::Nothing),
            Command::Settings => self.put_over(Over::Settings),
            Command::Waiting => self.go_on_waiting(),
            Command::Usage => self.go(View::Usage),
            Command::Size(by) => self.resize(by.into()),
            Command::List => self.make_slim(!self.slim()),
            Command::Alone => {
                if let Some(pane) = self.tab().map(|it| it.at) {
                    self.fill(pane);
                }
            }
            Command::Nova => self.go_nova(),
            // A tool settles its session. An independent page settles only itself.
            Command::Settle => {
                if let Some(tab) = self.tab()
                    && let Some(it) = tab.front().thing().and_then(|id| self.thing(id))
                {
                    let own = it.is_thread() || self.independent_page(tab, tab.at);
                    let id = if own { it.id } else { self.beside_whom(it.id).unwrap_or(it.id) };
                    self.settle(id, true);
                }
            }
            Command::Close if self.over() != Over::Nothing => self.put_over(Over::Nothing),
            Command::Close => {
                match self.tab().map(|t| (t.id, t.at, t.front(), t.tools(t.at).is_empty(), self.leads(t.at))) {
                    Some((_, _, tool, false, _)) => self.shut_tool(tool),
                    Some((tab, .., true)) => self.close_tab(tab),
                    Some((_, half, ..)) => self.close_pane(half),
                    None => {
                        self.places.leave_control();
                        if self.places.now.is_none() {
                            self.new_tab(Strip::Agent);
                        }
                    }
                }
            }
            Command::Reopen => self.reopen(),
            Command::Split(Side::Right) => self.begin_beside(None),
            Command::Split(side) => drop(self.split(side)),
            Command::LastTab => self.places.step(false),
            Command::LastTabBack => self.places.step(true),
            Command::Tab(n) => {
                let tabs = self.tabs();
                // As in every browser, 9 is the last one.
                let tab = if n == 9 { tabs.last() } else { tabs.iter().find(|t| t.key == Some(n)) }.map(|t| t.id);
                tab.into_iter().for_each(|id| self.go_tab(id));
            }
            Command::Pane(side) => self.places.step_pane(side),
            Command::Find => self.put_over(Over::Find),
            Command::Escape => self.put_over(Over::Nothing),
        }
        self.stale = true;
    }

    /// Ctrl was let go: the tab that Ctrl+Tab came to is the last used one now.
    pub fn ctrl_up(&mut self) {
        self.places.step_ends();
    }

    pub fn over(&self) -> Over {
        self.over.0
    }

    /// What lies over the tabs stays there, whichever of them is in front after this.
    pub fn under_all<T>(&mut self, does: impl FnOnce(&mut Self) -> T) -> T {
        let over = self.over();
        let out = does(self);
        if over != Over::Nothing {
            self.over = (over, self.front());
        }
        out
    }

    fn put_over(&mut self, over: Over) {
        if over != self.over() {
            self.over = (over, self.front());
            self.show(Show::Tabs);
        }
    }

    /// The person is in this window, and not in another program.
    pub fn focused(&self) -> bool {
        self.focus
    }

    /// The window is in front of the person, or not any more. Only what they can see counts as seen.
    pub fn focus(&mut self, focus: bool) {
        if self.focus && !focus {
            // Perhaps to go on with it on another device.
            self.write_drafts(true);
            self.keeps_letters(true);
        }
        self.note_front(focus);
        self.somebody_is_here();
    }

    // Reading a thread.

    /// How many rows it has.
    pub fn rows(&self, thing: ThingId) -> usize {
        self.chat(thing).map_or(0, |c| c.rows().len())
    }

    /// Which rows it has, and the number that is another one whenever a row looks different.
    pub fn row_ids(&self, thing: ThingId) -> impl ExactSizeIterator<Item = (RowId, u32)> + DoubleEndedIterator {
        self.chat(thing).map_or(&[][..], Chat::rows).iter().map(|slot| (slot.id, slot.version))
    }

    /// All that was said and done after this one, also what waits to be read. None of it is made ready to be drawn, so it is
    /// quick.
    pub fn below(&self, thing: ThingId, id: ItemId) -> impl Iterator<Item = &nova_model::Item> {
        self.chat(thing).into_iter().flat_map(move |chat| chat.after(id))
    }

    /// The card that this answers, a message of the person: the last one above it that asks this. In which row it is, which card
    /// of that, and what it asks. None: that page of the talk is not here, or somebody wrote such a line by hand.
    pub fn form_of(&self, thing: ThingId, item: ItemId, back: &parts::Back) -> Option<(RowId, usize, parts::Form)> {
        let chat = self.chat(thing)?;
        let last = chat.stands_under(item);
        (0..self.rows(thing)).rev().find_map(|i| {
            let row = self.row(thing, i)?;
            let Is::Words { text, .. } = row.is else { return None };
            let (nth, form) = parts::forms(text).enumerate().find(|it| it.1.hears(back))?;
            (chat.item(row.id.item)?.n <= last).then_some((row.id, nth, form))
        })
    }

    /// The same for numbers of an answer that the person changed: in which row they are.
    pub fn sums_of(&self, thing: ThingId, item: ItemId, back: &parts::Back) -> Option<RowId> {
        let chat = self.chat(thing)?;
        let last = chat.stands_under(item);
        (0..self.rows(thing)).rev().find_map(|i| {
            let row = self.row(thing, i)?;
            let Is::Words { text, .. } = row.is else { return None };
            (sums::may_change(text) && Sums::of(text).hears(back).is_some()).then_some(())?;
            (chat.item(row.id.item)?.n <= last).then_some(row.id)
        })
    }

    /// The card with questions that waits while its agent works on, in which answer that is, which card of it, and the words of
    /// that answer. Whether it was answered stands `below` it. One that the person put aside waits there until they answer it.
    pub fn loose(&self, thing: ThingId) -> Option<(ItemId, usize, &str)> {
        let chat = self.chat(thing).filter(|_| !self.is_nova(thing))?;
        chat.loose().or_else(|| self.card_aside(thing, chat))
    }

    /// What this thread waits to be told, oldest first. It can be answered with the thread open nowhere. Nothing while
    /// its computer has not said it yet, or is away and never did.
    pub fn questions(&self, thing: ThingId) -> Vec<Question<'_>> {
        let all = self.asks_here(thing).filter(|_| !self.stopping(thing));
        all.map(|(_, ask)| row::question(ask, false)).collect()
    }

    /// Several things that an agent wants to know at once, in the order in which it asked, each with the place of the answer that
    /// it would take itself. They stand on one card, so none of them gives a right: that has one of its own. Empty when one
    /// stands there alone, or when one of another kind comes first. The last one that is left of several stays there when
    /// something is filled in for it.
    pub fn several(&self, thing: ThingId) -> Vec<(Question<'_>, Option<usize>)> {
        let plain = |ask: &nova_model::Ask| {
            ask.is_for_a_room() && !ask.is_given_there() && self.begins(thing, ask.id).is_none()
        };
        let all: Vec<_> = self.asks_here(thing).map(|it| it.1).collect();
        let first = all.first().filter(|it| plain(it) && !self.stopping(thing) && !self.is_nova(thing));
        let Some(by) = first.map(|it| it.helper) else { return vec![] };
        let all = all.into_iter().filter(|it| it.helper == by && plain(it));
        let all: Vec<_> = all.map(|it| (row::question(it, false), self.would_take(thing, it))).collect();
        let filled = |it: &Question<'_>| self.in_cards(thing, ItemId(it.id.0)).any(|it| it.0 == 0);
        if all.len() > 1 || all.iter().any(|it| filled(&it.0)) { all } else { vec![] }
    }

    /// The answer that it says it would take. With Nova's own tool, whose questions belong to no turn, that is the first.
    fn would_take(&self, thing: ThingId, ask: &nova_model::Ask) -> Option<usize> {
        let nova_model::AskKind::Choice { options, .. } = &ask.kind else { return None };
        let own = self.chat(thing)?.item(ItemId(ask.id.0))?.run.is_none() && !options.is_empty();
        options.iter().position(|it| words::advised(&it.label).is_some()).or(own.then_some(0))
    }

    /// The person has answered all it asked, and its computer has not said yet that it knows.
    pub fn is_answered(&self, need: Need) -> bool {
        let Need::Asks(thing) = need else { return false };
        let mut all = self.chat(thing).into_iter().flat_map(Chat::items);
        let open = |it: &nova_model::Item| matches!(&it.body, Body::Ask(ask) if ask.state == AskState::Open);
        all.any(open) && self.open_asks(thing).next().is_none()
    }

    /// What became of a question, as far as its thread is known here.
    pub fn asked(&self, thing: ThingId, ask: nova_model::AskId) -> Option<&AskState> {
        self.chat(thing)?.items().find_map(|i| match &i.body {
            Body::Ask(it) if it.id == ask => Some(&it.state),
            _ => None,
        })
    }

    /// What the agent said last, when that was not before `since`.
    pub fn last_words(&self, thing: ThingId, since: Ms) -> Option<&str> {
        let words = self.chat(thing)?.items().filter(|i| i.at >= since).filter_map(|i| match &i.body {
            Body::Words { text, done: true } => Some((i.n, &**text)),
            _ => None,
        });
        words.max_by_key(|it| it.0).map(|it| it.1)
    }

    /// Without what is answered only at another computer.
    fn asks_here(&self, thing: ThingId) -> impl Iterator<Item = (Ms, &nova_model::Ask)> {
        let there = self.is_yes_elsewhere(thing);
        self.open_asks(thing).filter(move |(_, ask)| !(there && ask.is_given_there()))
    }

    /// When it was asked, and what.
    pub(crate) fn open_asks(&self, thing: ThingId) -> impl Iterator<Item = (Ms, &nova_model::Ask)> {
        let items = self.chat(thing).into_iter().flat_map(Chat::items);
        let all = items.filter_map(|i| if let Body::Ask(ask) = &i.body { Some((i, ask)) } else { None });
        let all: Vec<_> = all.collect();
        let open = all.clone().into_iter();
        let open = open.filter(move |(i, ask)| ask.state == AskState::Open && !self.is_sending(thing, i.id));
        // One whose answer was taken back has waited since it was asked the first time.
        open.map(move |(i, ask)| {
            let (mut at, mut id) = (i.at, ask.id);
            while let Some((first, before)) = all.iter().find(|(_, before)| before.id.again() == id) {
                (at, id) = (first.at, before.id);
            }
            (at, ask)
        })
    }

    pub fn row(&self, thing: ThingId, at: usize) -> Option<Row<'_>> {
        let mut row = self.chat(thing)?.row(
            at,
            |item| self.is_sending(thing, item.id),
            row::Wall { now: self.now, ahead: self.ahead },
        )?;
        if let Is::Job { open, .. } = &mut row.is {
            *open = self.is_block_open(thing, row.id);
        }
        if let Is::Ask(q) = &mut row.is
            && !q.open
            && q.answer.is_none()
        {
            self.my_answer(thing, q);
        }
        if let Is::Said(it) = &mut row.is
            && let Some(says) = it.waits_for.and_then(|pick| self.answers_next(thing, pick))
        {
            it.note = Some(says);
        } else if let Is::Said(it) = &mut row.is {
            if let Some(name) = self.leaves_out(thing, row.id.item) {
                it.note = Some(words::left_out(name));
            }
            self.reads(thing, row.id.item, it);
            if it.note.is_none() && it.to.is_none() && self.chat(thing)?.steered(row.id.item) {
                it.note = Some(words::STEERED.into());
            }
        }
        Some(row)
    }

    /// All pictures of the turn in which this one was seen, oldest first: whoever looks at one goes on to the others.
    pub fn seen_with(&self, thing: ThingId, kept: &str) -> Vec<Shot<'_>> {
        self.chat(thing).map(|it| it.seen_with(kept)).unwrap_or_default()
    }

    /// Who was told to leave this message out.
    fn leaves_out(&self, thing: ThingId, item: ItemId) -> Option<&str> {
        let nova_model::Body::Said(said) = &self.chat(thing)?.item(item)?.body else { return None };
        if !said.left_out {
            return None;
        }
        let who = said.pick.clone().or_else(|| self.thing(thing)?.at_it.clone()).or_else(|| self.pick_of(thing))?;
        self.agents(thing)?.iter().find(|it| it.name == who.agent).map(|it| &*it.label)
    }

    /// What becomes of a message to one that works, from the press until it is read.
    fn reads(&self, thing: ThingId, item: ItemId, it: &mut row::Message) {
        let Some(chat) = self.chat(thing) else { return };
        let Some((reads, can)) = it.reads.zip(chat.hears.can) else { return };
        // Not sent is not on its way, and what is for its helpers waits for those.
        if it.again || it.to.is_some() || it.note.is_none() && self.is_first(thing, item) {
            return;
        }
        let mine = !matches!(it.by, nova_model::Who::Agent(_));
        let soon = match reads {
            row::Reads::There => true,
            row::Reads::Comes => can.steer && !matches!(it.by, nova_model::Who::Person(_)),
            row::Reads::Later => false,
        };
        let after = chat.keeps_waiting().filter(|_| soon);
        it.note = Some(match after {
            _ if soon && can.unseen => words::SENT.into(),
            Some(call) => words::reads_after(&words::short(&call.tool, &call.target)),
            None => if soon { words::READS_SOON } else { words::READS_DONE }.into(),
        });
        if reads == row::Reads::There {
            let free = mine && !self.wants_back.contains(&item) && !self.is_sending(thing, item);
            (it.back, it.now) = (free && (can.take_back || can.leaves_out), free);
        }
        it.now &= !soon || after.is_some();
    }

    /// A row says how it is read only as it was told here, so none changes without a word.
    fn hears_now(&mut self) {
        for at in 0..self.chats.len() {
            let thing = self.chats[at].thing;
            let session = self.thing(thing);
            let works = session.is_some_and(|it| it.busy() && !it.waits && !it.inside);
            // After a plan limit the host may still name the previous agent during
            // startup or shortening. Neither operation has claimed a message.
            let claimed = works
                && session.is_some_and(|it| {
                    it.at_it.is_some()
                        && it.limit.is_none()
                        && !matches!(it.line.as_str(), words::STARTING | words::SHORTENS)
                });
            let can = if works { self.can_at_work(thing) } else { None };
            let aside = |t: &&Thing| t.inside && t.from == Some(thing) && t.stands(Ms::MIN) == Fares::Aside;
            let aside = self.rows.kin(thing).filter(aside).map(|t| t.id).collect();
            let chat = &mut self.chats[at];
            chat.sets_aside(&aside);
            chat.holds_up(works, self.now);
            let after = chat.held.filter(|(_, since)| since + MOVES <= self.now).map(|it| it.0);
            chat.hears(chat::Hears { claimed, can, after });
            let waiting = self.thing(self.chats[at].thing).map(|it| it.waiting.clone()).unwrap_or_default();
            if self.chats[at].waits(&waiting) {
                self.show(Show::Box(self.chats[at].thing));
            }
        }
        self.read_meanwhile();
    }

    /// When a command has not made way for what was said, and that says so.
    pub(crate) fn held_until(&self) -> impl Iterator<Item = Ms> {
        self.chats
            .iter()
            .filter(|it| it.hears.can.is_some() && it.hears.after.is_none())
            .filter_map(|it| Some(it.held?.1 + MOVES))
    }

    /// It goes out now, and nothing runs that it would go into.
    fn is_first(&self, thing: ThingId, item: ItemId) -> bool {
        self.chat(thing).is_some_and(|chat| chat.goes == Some(item))
    }

    /// What the program can do that is at work there. Nothing: nobody has said so yet.
    fn can_at_work(&self, thing: ThingId) -> Option<nova_model::Can> {
        let who = self.thing(thing)?.at_it.clone().or_else(|| self.pick_of(thing))?;
        self.agents(thing)?.iter().find(|it| it.name == who.agent).map(|it| it.can)
    }

    /// All of them, from the first that is loaded.
    pub fn talk(&self, thing: ThingId) -> impl DoubleEndedIterator<Item = Row<'_>> {
        (0..self.rows(thing)).filter_map(move |at| self.row(thing, at))
    }

    /// Whether this row is a step, and then whether no other stands before it and none behind it.
    pub fn step(&self, thing: ThingId, at: usize) -> Option<[bool; 2]> {
        self.chat(thing)?.step(at)
    }

    /// A press on a sentence about finished work opens it, another closes it.
    pub fn unfold(&mut self, thing: ThingId, row: RowId) {
        if row.part == Part::Job {
            return self.chooses_block(thing, row);
        }
        if let Some(chat) = self.chats.iter_mut().find(|c| c.thing == thing) {
            chat.unfold(row);
            // For who reads further up the line over the box names the step that runs, and not when it is open.
            if chat.is_above() && row.part == Part::Live {
                self.show(Show::Thing(thing));
            }
        }
    }

    /// The line that was pressed last, when it had one step alone, and that step: it stands where the line stood. The row of the line
    /// can be there all the same, for another step of its part.
    pub fn gave_place(&self, thing: ThingId) -> Option<(RowId, RowId)> {
        self.chat(thing)?.gave_place()
    }

    /// When the program of this session made its memory shorter last, as far as that is here.
    pub fn shortened(&self, thing: ThingId) -> Option<Ms> {
        let is = |it: &&nova_model::Item| matches!(&it.body, Body::Compacted(_));
        self.chat(thing)?.newest().find(is).map(|it| it.at)
    }

    /// Who reads further up has this row on top. It is remembered when they leave the talk.
    pub fn on_top(&self, thing: ThingId, row: usize) -> Option<RowId> {
        self.chat(thing)?.on_top(row)
    }

    /// From where on the steps of this talk stand when somebody reads it from this row on, if that is another place than now.
    pub fn stands_from(&self, thing: ThingId, row: usize) -> Option<u64> {
        self.chat(thing)?.stands_from(row)
    }

    /// From where on they stand now.
    pub fn steps_from(&self, thing: ThingId) -> Option<u64> {
        Some(self.chat(thing)?.steps_from())
    }

    /// The steps before this place are put away. `u64::MAX`: all, and nobody reads there.
    pub fn stand(&mut self, thing: ThingId, from: u64) {
        if let Some(chat) = self.chats.iter_mut().find(|c| c.thing == thing) {
            chat.stand(from);
        }
    }

    /// What its computer has to tell of this talk is still on its way.
    pub fn catches_up(&self, thing: ThingId) -> bool {
        self.chat(thing).is_some_and(Chat::lacks)
    }

    /// Whether anything stands in this talk at that place or behind it.
    pub fn went_on(&self, thing: ThingId, from: u64) -> bool {
        self.chat(thing).is_some_and(|chat| chat.at(from).is_some())
    }

    /// It is another when something that is done went into the line over it.
    pub fn went_in(&self, thing: ThingId) -> [u64; 2] {
        self.chat(thing).map_or([0; 2], Chat::went_in)
    }

    /// Where somebody is in this talk now: nothing folds under a hand, and it does when that is gone.
    pub fn hand_at(&mut self, thing: ThingId, hand: Hand) {
        let chat = self.chats.iter_mut().find(|c| c.thing == thing);
        // Who went up does not see the step that runs, and the line over the box names it.
        if chat.is_some_and(|it| it.hand(hand)) {
            self.show(Show::Thing(thing));
        }
    }

    pub fn around(&self, thing: ThingId) -> Around {
        let h = self.rows.get(&thing.0).map(|r| r.h);
        let away = h.is_some_and(|h| self.hosts[h].reach != Reach::Here);
        let chat = self.chat(thing);
        let loaded = chat.is_some_and(Chat::loaded);
        let trouble = chat.and_then(|c| c.trouble.clone());
        let why = match self.thing(thing).map(|t| &t.kind) {
            Some(Kind::Unknown(_)) => Some(words::NEWER_THING.to_owned()),
            // While the line is being made nobody knows yet that it is away.
            _ => h
                .filter(|h| self.away(*h) && !loaded)
                .map(|h| format!("{}. {}.", self.who_is_away(h), words::SHOWS_LATER)),
        };
        let stopping = self.stopping(thing);
        let now = self.entry(thing).and_then(|e| match e.sign {
            Sign::Works(shape) => Some((shape, e.line)),
            // It goes on by itself once its plan is open, and can be stopped until then.
            Sign::Limit if self.thing(thing).is_some_and(Thing::waits_for_plan) => Some((Shape::Think, e.line)),
            // Its question counts no more.
            Sign::NeedsYou if stopping => Some((Shape::Think, String::new())),
            _ => None,
        });
        Around {
            loaded,
            older: chat.is_some_and(Chat::older),
            trouble: trouble.or(why),
            now: now
                .filter(|_| !away)
                .map(|(shape, line)| (shape, if stopping { words::STOPPING.into() } else { line })),
            memory: self.memory(thing),
        }
    }

    /// How full the memory of its agent is, as far as its program said so. Nobody makes one up. Nova sees to its own.
    pub fn memory(&self, thing: ThingId) -> Option<Fill> {
        if self.is_nova(thing) {
            return None;
        }
        let it = self.thing(thing)?;
        let agent = it.at_it.as_ref().or(it.answers.as_ref()).map(|it| &*it.agent);
        if self.begins_for(it).is_some_and(|next| agent != Some(&*next.agent)) {
            return None;
        }
        it.fill.or_else(|| self.chat(thing)?.memory(agent)).filter(|it| it.all > 0)
    }

    /// The plan it works by now, and the item that holds it.
    pub fn plan_now(&self, thing: ThingId) -> Option<(ItemId, &Plan)> {
        self.around(thing).now?;
        self.chat(thing)?.plan_now()
    }

    /// The list of a turn that is not over, also while that waits for an answer. It comes into the talk with the end.
    pub fn list_now(&self, thing: ThingId) -> Option<ItemId> {
        let goes_on = self.around(thing).now.is_some() || !self.questions(thing).is_empty();
        self.chat(thing).filter(|_| goes_on)?.plan_now().map(|it| it.0)
    }

    /// Who helps with what goes on there: threads it started for this and helpers of its own program, the oldest first.
    pub fn helping(&self, thing: ThingId) -> Vec<Helper> {
        let Some(chat) = self.chat(thing) else { return vec![] };
        // Of a computer that is away the last thing known stays in sight.
        let away = self.absent_from(thing).filter(|_| self.thing(thing).is_some_and(Thing::busy));
        let works = away.is_some() || self.around(thing).now.is_some();
        // When its turn is over and they go on it waits for them, and those that were sent with them stand there too.
        let goes_on = works || self.helpers(thing) > 0;
        let began = if works { chat.began().unwrap_or(Ms::MIN) } else { chat.wished().unwrap_or(Ms::MAX) };
        let one = |t: &Thing| {
            let took = t.over().then(|| t.touched - t.made);
            let copy = t.copy.clone().filter(|it| it.counts() || it.undoes());
            let asks = t.mark == Mark::Asks || took.is_some() && copy.as_ref().is_some_and(|it| it.stuck.is_some());
            let over = t.goal.as_ref().filter(|it| t.id == thing && it.over());
            let does = over.map_or_else(|| t.name.clone(), goals::came);
            let no_env = (asks || t.mark == Mark::Stopped) && copy.as_ref().is_some_and(|it| it.no_env);
            Helper {
                thing: Some(t.id),
                does,
                since: t.made,
                took,
                asks,
                copy,
                no_env,
                failed: t.mark == Mark::Stopped,
                ..Helper::default()
            }
        };
        // Of a plan only what goes on hangs there: what is done stands on its page.
        let rests = |t: &Thing| self.step_of(t.id).is_some_and(|(_, step)| !step.at_work());
        // One within its own program hangs there as the call that asked it.
        let threads = |t: &&Thing| t.is_thread() && !t.inside;
        let for_it = |t: &&Thing| t.from == Some(thing) && threads(t) && !rests(t);
        let now = |t: &&Thing| t.fares(Ms::MIN) == Fares::Waits || goes_on && (t.made >= began || t.busy());
        // What waits in a copy stays in sight when the turn is over, and in the talk of who made it.
        // What went into the project just now, too, until the next turn begins.
        let waits = |t: &&Thing| {
            let new = |it: &Copied| it.undoes() && it.taken >= chat.began();
            t.goal.as_ref().is_none_or(Goal::over)
                && t.copy.as_ref().is_some_and(|it| it.waits() || it.there() && it.changed > 0 || new(it))
        };
        // Who failed or was stopped stays until the person has decided, unless all of it was stopped.
        let halted = self.thing(thing).is_none_or(|t| matches!(t.fares(Ms::MIN), Fares::Stopped { .. }));
        let wished = chat.wished().unwrap_or(Ms::MIN);
        let rests_here = |t: &&Thing| !halted && t.made >= wished && t.undecided();
        let mut all = chat.asked_now(works);
        if self.is_nova(thing) {
            all.extend(self.errands().into_iter().filter(|it| !it.state.over()).map(|it| {
                let asks = self.errand_waits(it);
                Helper {
                    thing: it.thing,
                    asked: Some(it.id.0),
                    does: it.what.clone(),
                    since: it.made,
                    asks,
                    ..Helper::default()
                }
            }));
            // The same sign as in the talk.
            for it in &mut all {
                if let Some(t) = it.thing.and_then(|id| self.thing(id)) {
                    (it.agent, it.alone) = (self.provider(t.id).to_owned(), t.from != Some(thing));
                    it.model = self.runs_as(t.id);
                }
            }
            return all;
        }
        for it in &mut all {
            it.asks = it.thing.and_then(|id| self.thing(id)).is_some_and(|t| t.mark == Mark::Asks);
        }
        // One whose call is not loaded here is at work all the same.
        all.extend(
            self.rows
                .kin(thing)
                .filter(|t| t.inside && t.busy() && t.from == Some(thing) && !chat.sent_it(t.id))
                .map(one),
        );
        // When the turn is over its calls are not here any more, and who did not get to its end stays all the same.
        let inside = |t: &&Thing| {
            t.inside && t.from == Some(thing) && rests_here(t) && all.iter().all(|it| it.thing != Some(t.id))
        };
        let rest: Vec<_> = self.rows.kin(thing).filter(inside).filter_map(|t| self.helper(t.id)).collect();
        all.extend(rest);
        all.extend(
            self.rows
                .kin(thing)
                .filter(|t| t.id != thing)
                .chain(self.thing(thing))
                .filter(|t| for_it(t) && (now(t) || rests_here(t)) || (for_it(t) || t.id == thing) && waits(t))
                .map(one),
        );
        let decided = |t: &Thing| t.stands(Ms::MIN) == Fares::Aside;
        all.retain(|it| it.thing.filter(|id| *id != thing).and_then(|id| self.thing(id)).is_none_or(|t| !decided(t)));
        let asking = self.helpers_asking(thing);
        let own = self.provider(thing).to_owned();
        for it in &mut all {
            it.asks |= it.thing.is_some_and(|id| asking.contains(&id));
            // One without a row of its own runs within the program of this session.
            it.agent.clone_from(&own);
            it.model = self.agent_called(thing, &own);
            it.fresh = it.took.is_some_and(|took| self.new_for(thing, it.since + took));
            self.filled(it);
            // Also one that works on a computer of its own, which can be away while that of its session is there.
            let gone = || it.thing.and_then(|id| self.absent_from(id));
            it.away = if it.took.is_none() { away.clone().or_else(gone) } else { None };
            it.starts = it.thing.and_then(|id| self.starts_now(id));
            let may = it.starts.is_some() || it.away.is_some();
            it.elsewhere = it.thing.filter(|_| may).and_then(|id| self.goes_on_with(id));
        }
        all.sort_by_key(|h| (h.thing != Some(thing), !h.asks, !h.waits(), h.since, h.thing));
        all
    }

    /// Who of the helpers within its program waits for an answer. Their questions stand in its session.
    pub(crate) fn helpers_asking(&self, thing: ThingId) -> Vec<ThingId> {
        let asks = self.thing(thing).is_some_and(|t| t.mark == Mark::Asks);
        self.open_asks(thing).filter(|_| asks).filter_map(|(_, ask)| ask.helper).collect()
    }

    /// The helper who asks this, when it is not the session itself.
    pub fn asker(&self, thing: ThingId, ask: nova_model::AskId) -> Option<ThingId> {
        self.open_asks(thing).find(|(_, it)| it.id == ask)?.1.helper
    }

    /// One that helps, as it stands: for its own page.
    pub fn helper(&self, id: ThingId) -> Option<Helper> {
        let t = self.thing(id)?;
        let took = (!t.busy() && t.fares(Ms::MIN) != Fares::Waits).then(|| t.touched - t.made);
        let mut it = Helper {
            thing: Some(id),
            does: t.name.clone(),
            role: t.role.clone(),
            since: t.made,
            took,
            asks: t.mark == Mark::Asks
                || t.inside && t.busy() && t.from.is_some_and(|from| self.helpers_asking(from).contains(&id)),
            failed: t.mark == Mark::Stopped,
            fresh: self.is_unseen(id),
            ..Helper::default()
        };
        self.filled(&mut it);
        it.away = self.absent_from(id).filter(|_| it.took.is_none());
        it.elsewhere = self.goes_on_with(id);
        it.starts = self.starts_now(id);
        Some(it)
    }

    /// Whose question stands at the box of this session: its own, else that of one who helps it. Not of one whose page is in
    /// sight, which has it already. One has to know it here to say so.
    pub fn who_asks(&self, thing: ThingId) -> ThingId {
        if self.is_nova(thing) || self.open_asks(thing).next().is_some() {
            return thing;
        }
        let seen = self.in_sight();
        let asks = |t: &&Thing| {
            t.from == Some(thing) && t.is_thread() && t.mark == Mark::Asks && !seen.contains(&View::Thing(t.id))
        };
        let first =
            self.rows.kin(thing).filter(asks).filter_map(|t| Some((self.asks_here(t.id).next()?.0, t.id))).min();
        first.map_or(thing, |it| it.1)
    }

    /// It helped, did not get to its end, and that is decided.
    pub fn is_set_aside(&self, id: ThingId) -> bool {
        self.thing(id).is_some_and(|t| t.is_thread() && t.stands(Ms::MIN) == Fares::Aside)
    }

    /// Everybody whom this session ever sent, in that order, so that nobody changes place while one reads.
    pub fn helpers_of(&self, thing: ThingId) -> Vec<Helper> {
        let mut all: Vec<_> = self
            .rows
            .kin(thing)
            .filter(|t| t.from == Some(thing) && t.is_thread())
            .filter_map(|t| self.helper(t.id))
            .collect();
        all.sort_unstable_by_key(|it| (it.since, it.thing));
        all
    }

    /// Whether one that works, or waits for a command, can be ended by itself. What it left is not a guest's to end.
    pub fn can_stop(&self, id: ThingId) -> bool {
        let runs = |t: &Thing| t.busy() || t.fares(Ms::MIN) == Fares::Waits && !self.is_guest(id);
        !self.out_of_reach(id)
            && self.thing(id).is_some_and(|t| runs(t) && (!t.inside || self.stops_helper(id).is_some()))
    }

    /// The call that started this helper, when its program can end it by itself and it goes on.
    pub fn stops_helper(&self, id: ThingId) -> Option<ItemId> {
        let t = self.thing(id).filter(|t| t.inside && t.busy() && !self.out_of_reach(id))?;
        let Kind::Thread { pick: Some(pick) } = &t.kind else { return None };
        let ends = self
            .agents(t.from?)?
            .iter()
            .any(|it| it.name == nova_model::of_account(&pick.agent).0 && it.can.ends_helper);
        ends.then(|| self.chat(t.from?)?.asked(id)).flatten()
    }

    /// What was through then is new to the person: a moment ago, or whoever it helped is still at it, or nobody looked there
    /// since.
    fn new_for(&self, asker: ThingId, then: Ms) -> bool {
        if self.now - then < A_MOMENT {
            return true;
        }
        let at_it = |t: &&Thing| !t.over() || t.mark == Mark::Fresh || self.helpers(asker) > 0;
        let Some(t) = self.thing(asker).filter(at_it) else { return false };
        let began = || t.times.last.last().map(|it| it.from);
        then >= self.chat(asker).and_then(Chat::wished).or_else(began).unwrap_or(Ms::MAX)
    }

    /// One that helped is done, and the person has not seen that yet. What Nova gave away is a session of its own.
    pub fn is_unseen(&self, id: ThingId) -> bool {
        let Some((t, from)) = self.thing(id).and_then(|t| Some((t, t.from?))) else { return false };
        t.fares(Ms::MIN) == Fares::Done
            && (self.new_for(from, t.touched) || self.is_nova(from) && t.mark == Mark::Fresh)
    }

    /// The agent that this one runs in, whose icon is its sign where it helps. Nothing where no row says it.
    pub fn provider(&self, id: ThingId) -> &str {
        self.thing(id).and_then(|it| self.agent_in(it)).unwrap_or_default()
    }

    /// What the agent of this session wrote, with its helpers by their names.
    pub fn by_name<'a>(&self, thing: ThingId, text: &'a str) -> std::borrow::Cow<'a, str> {
        words::helpers_by_name(text, |id| self.helper_name(thing, id))
    }

    /// The sessions that stand by themselves under this row of Nova's own talk, for its words do not name them.
    pub fn unnamed(&self, thing: ThingId, row: usize) -> Vec<(ThingId, &str)> {
        let all = self.chat(thing).and_then(|c| Some(c.unnamed(c.slot_item(row)?.1.n))).unwrap_or_default();
        all.into_iter().filter_map(|it| self.thing(it)).map(|it| (it.id, &*it.name)).collect()
    }

    /// What only the person can let go on, of the sessions that the newest words of Nova name or stand over.
    pub fn asking(&self, thing: ThingId, row: usize) -> Vec<Asking<'_>> {
        let Some((chat, n)) = self.chat(thing).and_then(|c| Some((c, c.slot_item(row)?.1.n))) else {
            return vec![];
        };
        let mut all: Vec<&Thing> = vec![];
        let named = chat.links_last(n).into_iter().flatten().filter_map(|it| self.named_by(thing, it));
        let all_of_them = named.chain(chat.unnamed(n).into_iter().filter(|_| chat.links_last(n).is_some()));
        for it in all_of_them.filter_map(|id| self.thing(id)) {
            if it.mark == Mark::Asks && it.is_thread() && all.iter().all(|other| other.id != it.id) {
                all.push(it);
            }
        }
        all.into_iter().map(|it| Asking { thing: it.id, name: &it.name, asks: &it.line }).collect()
    }

    fn helper_name(&self, thing: ThingId, id: &str) -> Option<(String, String)> {
        let it = self
            .rows
            .kin(thing)
            .find(|t| t.from == Some(thing) && t.is_thread() && nova_model::tools::is(t.id.0, id))?;
        // It stands in an address, and what somebody called a program of their own has no icon here anyway.
        let safe = |it: &char| it.is_ascii_alphanumeric() || *it == '-';
        Some((it.name.clone(), self.provider(it.id).chars().filter(safe).collect()))
    }

    pub fn answer_copy(&self, thing: ThingId, text: &str, live: bool) -> String {
        words::answer_copy(text, live, |id| self.helper_name(thing, id))
    }

    /// Where it works, when whoever sent it is on another computer.
    fn far_from_sender(&self, it: &Thing) -> Option<(nova_model::computer::Kind, String)> {
        if let Some(on) = self.works_on(it) {
            return Some((on.made, on.name.into()));
        }
        let h = self.host_of(it.id.0)?;
        self.host_of(it.from?.0).filter(|from| *from != h)?;
        let on = self.computer(h);
        Some((on.made, on.name.into()))
    }

    /// What its own row says of it.
    fn filled(&self, it: &mut Helper) {
        {
            let Some(t) = it.thing.and_then(|id| self.thing(id)) else { return };
            // Who is at it stays that until its turn ends, also when another one is chosen by now.
            let picked = if let Kind::Thread { pick } = &t.kind { pick.as_ref() } else { None };
            let picked = t.at_it.as_ref().filter(|_| t.busy()).or(picked);
            let replied = t.answers.as_ref().filter(|it| picked.is_none_or(|who| who.agent == it.agent));
            let effort =
                replied.and_then(|it| it.effort.as_deref()).or_else(|| picked.and_then(|it| it.effort.as_deref()));
            let model = replied
                .and_then(|it| it.model.as_ref())
                .or_else(|| picked.and_then(|it| it.model.as_ref()))
                .map(|id| self.model_called(t.id, id));
            it.by = model.into_iter().chain(effort.map(words::effort)).collect::<Vec<_>>().join(" ");
            it.model = self.runs_as(t.id);
            it.full = t.fill.as_ref().map(Fill::part);
            // Its call is over: what it had in hand until then is not what came of it.
            if !t.line.is_empty() && (it.took.is_none() || !t.busy()) {
                it.line = if t.line == words::WAITS { words::AT_WORK.into() } else { t.line.clone() };
            }
            it.asked = t.call.map(|it| it.0).or(it.asked);
            it.limit = t.limit.is_some();
            (it.steps, it.busy) = (t.steps, matches!(t.mark, Mark::Working { work } if work != Work::Think));
            it.part = hops::part_of(t).unwrap_or_default().into();
            it.on = self.far_from_sender(t);
            it.agent = self.provider(t.id).to_owned();
            let stands = t.stands(Ms::MIN);
            it.stands = Some((stands, t.quiet_from()));
            match stands {
                Fares::Waits if !t.waits => {
                    it.took = None;
                    it.line = self.waits_on(t);
                }
                Fares::Stopped { failed } => it.failed = failed,
                Fares::Aside => it.failed = false,
                _ => {}
            }
            it.heard = t.did.or(Some(if t.inside { t.touched } else { t.times.heard })).filter(|at| *at > 0);
        }
    }

    /// A press on somebody who helps: its talk stands beside the one it helps. The keyboard goes along, also to one that
    /// hears only its session: its page has a box as well.
    pub fn look_beside(&mut self, from: ThingId, helper: ThingId) {
        self.view_beside(from, View::Thing(helper));
    }

    /// The same with anything that can stand there.
    pub fn view_beside(&mut self, from: ThingId, view: View) {
        self.stale = true;
        if self.apart.is_none() && self.places.tab_of(view).is_none() {
            self.stand_beside(from, view, true);
        }
        // Where there is room for one only, the one with the keyboard is seen.
        self.go(view);
    }

    /// The session at whose side the Inbox stands.
    pub fn inbox_beside(&self) -> Option<ThingId> {
        let of = |view| if let View::Inbox(of) = view { Some(of) } else { None };
        self.places.tabs.iter().find_map(|tab| tab.views().into_iter().find_map(of))
    }

    /// Under the last words of a turn: when it ended, how long it took, what it wrote and read, and who gave it.
    pub fn told(&self, thing: ThingId, row: usize) -> Option<Told> {
        let chat = self.chat(thing)?;
        let (end, it) = chat.ended_with(row)?;
        let spent = it.spent.unwrap_or_default();
        // Each step reads the whole talk again, mostly from the cache. Who does not say how much of it says too much.
        let read = spent.input.zip(spent.cached).map(|(all, cached)| all.saturating_sub(cached));
        let model = it.model.as_ref().map(|model| self.model_called(thing, model));
        let done = it.why == nova_model::Why::Done && it.gave_up.is_none();
        // What proves its work stands in that line instead.
        let plain = done && self.proof(thing, row).is_none();
        let ended = Some(end).filter(|end| plain && chat.worked(end)).and_then(|end| chat.outcome(end));
        Some(Told {
            at: end.at,
            took: chat.took(end),
            wrote: spent.output,
            read,
            model,
            newest: chat.last_end() == Some(end.id),
            says_took: !done || ended.is_some() || plain && chat.folds_away(end.n),
            end: ended,
        })
    }

    /// What proves the work on code that ends with this row.
    pub fn proof(&self, thing: ThingId, row: usize) -> Option<&Proof> {
        self.proof_at(thing, self.chat(thing)?.rows().get(row)?.id)
    }

    pub fn proof_at(&self, thing: ThingId, row: RowId) -> Option<&Proof> {
        match self.chat(thing)?.made(row)? {
            chat::Made::Files(_, proof) => proof.as_deref(),
            _ => None,
        }
    }

    /// The pages behind the answer that ends with this row, the row that `unfold` opens and shuts under it, and whether that is
    /// open. Nothing: this answer does not say where it comes from, or it ends work on code, and what proves that stands there.
    pub fn looked_up(&self, thing: ThingId, row: usize) -> Option<(&nova_model::sources::Read, RowId, bool)> {
        let chat = self.chat(thing)?;
        if self.proof(thing, row).is_some() {
            return None;
        }
        let (end, it) = chat.ended_with(row)?;
        let id = RowId { item: end.id, part: Part::Read };
        Some((chat::read_for(it)?, id, chat.is_open(id)))
    }

    /// The files that stand as made under the turn that ends here.
    pub fn made_files(&self, thing: ThingId, end: ItemId) -> Vec<String> {
        let Some(Body::Ended(ended)) = self.chat(thing).and_then(|it| it.item(end)).map(|it| &it.body) else {
            return vec![];
        };
        ended.came().filter_map(nova_model::files::file_path).collect()
    }

    /// The whole answer that ends with this item, as its agent wrote it.
    pub fn whole_answer(&self, thing: ThingId, ends: ItemId) -> Option<String> {
        self.chat(thing)?.whole_answer(ends, |text| self.answer_copy(thing, text, false))
    }

    /// The commands that run in the turn, each of which can be ended by itself. Those of a helper end with who asked for it.
    pub fn commands(&self, thing: ThingId) -> Vec<Runs<'_>> {
        if self.around(thing).now.is_none() || self.thing(thing).is_none_or(|it| it.inside) {
            return vec![];
        }
        self.chat(thing).map(Chat::commands).unwrap_or_default()
    }

    /// Whether these words over the box are a command of the turn as it is.
    pub fn is_command(&self, thing: ThingId, says: &str) -> bool {
        self.chat(thing).is_some_and(|it| it.is_command(says))
    }

    /// How a command of this session ended, and nothing while it runs.
    pub fn ended_command(&self, thing: ThingId, id: ItemId) -> Option<String> {
        self.chat(thing)?.ended_command(id)
    }

    /// This command as its agent wrote it, and the end of what it printed.
    pub fn command(&self, thing: ThingId, id: ItemId) -> Option<(&str, &str)> {
        match &self.chat(thing)?.item(id)?.body {
            Body::Call(it) => Some((&it.target, it.out.trim_end())),
            _ => None,
        }
    }

    /// So many lines of what this row tells are not here, and whether they could not be had. They come once it is open.
    pub fn lines_to_come(&self, thing: ThingId, row: RowId) -> (usize, bool) {
        self.chat(thing).map_or((0, false), |it| it.lines_to_come(row))
    }

    /// The same in words, and whether they are on their way.
    pub fn lacks_lines(&self, thing: ThingId, row: RowId) -> Option<(String, bool)> {
        let (lines, no) = Some(self.lines_to_come(thing, row)).filter(|it| it.0 > 0)?;
        let away = self.comes_when(thing);
        let comes = away.is_none() && !no;
        let why = away.unwrap_or_else(|| if no { "couldn't be loaded" } else { "are loading" }.into());
        Some((format!("{} {why}", words::many(lines, "more line", "more lines")), comes))
    }

    /// Its computer is away, so what of it is not here comes later: "come when Mini is back".
    pub fn comes_when(&self, thing: ThingId) -> Option<String> {
        let host = &self.hosts[self.host_of(thing.0)?];
        // While only its line is made anew nobody knows that it is away.
        (host.reach == Reach::Away).then(|| format!("load when {} is back online", host.called()))
    }

    /// The command that runs in a thread or what is thought there, and what it has printed until now.
    pub fn prints(&self, thing: ThingId) -> Option<(&str, &str)> {
        self.around(thing).now?;
        self.chat(thing)?.prints()
    }

    /// The talk itself says what this session does, right where its words come.
    pub fn is_at_now(&self, thing: ThingId) -> bool {
        self.chat(thing).is_some_and(Chat::is_at_now)
    }

    /// The list of this computer is heard up to there. What stands in it of the talks counts from now on.
    fn list_heard(&mut self, h: usize) {
        let since = self.hosts[h].since;
        let here = |id: Uuid| self.rows.get(&id).is_none_or(|it| it.h == h);
        self.chats.iter_mut().filter(|it| here(it.thing.0)).for_each(|it| it.list_heard(since));
    }

    /// From where on the steps stand when the newest turn is put away, once that is over.
    pub fn ends_from(&self, thing: ThingId) -> Option<u64> {
        self.chat(thing)?.ends_from()
    }

    /// Whether this row is in the turn whose end stands before `from`.
    pub fn is_of_turn(&self, thing: ThingId, from: u64, item: ItemId) -> bool {
        self.chat(thing).is_some_and(|chat| chat.is_of_turn(from, item))
    }

    /// The thought that streams in a session, or the last one until it speaks.
    pub fn thinks(&self, thing: ThingId) -> Option<Thinks<'_>> {
        self.chat(thing)?.thinks()
    }

    /// What came of the turn that goes on, until now.
    pub fn tally(&self, thing: ThingId) -> Option<Tally> {
        self.chat(thing).map(Chat::tally)
    }

    /// This row is a step of the part that goes on: so many lines of that part stand over it. And where its turn begins.
    pub fn goes_on_under(&self, thing: ThingId, row: usize) -> Option<(usize, u64)> {
        self.chat(thing)?.goes_on_under(row)
    }

    /// Whether the turn that did this is over.
    pub fn is_of_past(&self, thing: ThingId, item: ItemId) -> bool {
        self.chat(thing).is_some_and(|it| it.item(item).is_some_and(|item| it.is_over(item.n)))
    }

    /// The end of its last turn is still on its way here. Nothing comes from a computer that is away.
    pub fn lacks_end(&self, thing: ThingId) -> bool {
        let here = self.host_of(thing.0).is_some_and(|h| self.hosts[h].reach == Reach::Here);
        here && self.chat(thing).is_some_and(Chat::lacks_end)
    }

    /// Since when its turn goes on, without the time in which it waited for the person.
    pub fn began(&self, thing: ThingId) -> Option<Ms> {
        let times = self.thing(thing).map(|it| &it.times);
        let waited = times.and_then(|it| it.turn).map_or(0, |it| it.1);
        // Where nobody knows the beginning it stays so. Before the talk is here the list knows it.
        let began = self.chat(thing).and_then(Chat::began).map(|at| if at > 0 { at + waited } else { at });
        began.or_else(|| times?.works_since())
    }

    /// What the agent does this moment, and since when. The talk has what it did.
    pub fn at_work(&self, thing: ThingId) -> Option<(Ms, String)> {
        let chat = self.chat(thing)?;
        let Some((shape, line)) = self.around(thing).now else {
            // The line comes with what was sent, not when its engine has heard it.
            let helped =
                || self.helped(thing, chat).filter(|_| !self.is_nova(thing) && self.questions(thing).is_empty());
            return chat.sent().map(|at| (at, words::WAITS.into())).or_else(helped);
        };
        // A question stands open over the box.
        if !self.questions(thing).is_empty() {
            return None;
        }
        if let Some((until, ahead)) = self.waits_for_plan(thing) {
            return Some((self.thing(thing)?.touched, words::plan_opens(until, self.now, ahead)));
        }
        // Nothing in the talk stands for that until it is over.
        if line == words::SHORTENS {
            return Some((self.thing(thing)?.touched, line));
        }
        // Between two turns of a goal Nova is at work, and only its row says so.
        let goal = || self.thing(thing).filter(|it| it.goal.as_ref().is_some_and(|goal| goal.is == Stage::Works));
        let (since, words) = self
            .helped(thing, chat)
            .or_else(|| chat.now())
            // Its row can be here before its first message is.
            .or_else(|| Some((chat.sent()?, words::WAITS.into())))
            .or_else(|| {
                goal().map(|it| (it.goal.as_ref().and_then(|goal| goal.since).unwrap_or(it.touched), it.line.clone()))
            })
            .or_else(|| Some((chat.handed_on()?, self.thing(thing)?.line.clone())))?;
        // It has answered, and nothing says what it does. What it does then is to think.
        let nova = self.is_nova(thing);
        let words = match &*words {
            words::AT_WORK_BEFORE if nova => words::AT_WORK.into(),
            words::AT_WORK_BEFORE => words::THINKING.into(),
            _ => words,
        };
        // What the list says last can be of a call that has ended.
        Some(match line {
            // Of these nothing stands in the talk.
            line if line == words::LOOKS && [words::WAITS, words::THINKING].contains(&&*words) => (since, line),
            line if line == words::THINKING && (words == words::WAITS || nova && words::says_nothing(&words)) => {
                (since, line)
            }
            // What its last step was for stays between two of them, and not once it is known that it thinks.
            line if line == words::THINKING && !chat.has_in_hand() => (since, line),
            // The last step has ended, and what that was for says nothing of it.
            line if words::tries(&line) && !chat.has_in_hand() => (since, line),
            // It has the message, and nothing at all came back.
            line if words::is_silent(&line) && words == words::WAITS => (since, line),
            // Its program has not begun, so no model is at it.
            line if self.thing(thing).is_some_and(|it| it.waits) => (since, line),
            _ if !self.stopping(thing) => (since, words),
            line if line.is_empty() => (since, words::doing(shape).into()),
            line => (since, line),
        })
    }

    /// When something last came of what it does this moment, as far as anybody knows: of a command when it printed last. Not
    /// when that is as old as what it does, for how long that goes on is said already.
    pub fn heard(&self, thing: ThingId) -> Option<Ms> {
        let (since, says) = self.at_work(thing)?;
        let said = match &self.commands(thing)[..] {
            [] if words::is_its_own(&says) && (says != words::AT_WORK || self.is_nova(thing)) => self.thing(thing)?.did,
            all => all.iter().filter_map(|it| it.said).max(),
        };
        said.filter(|at| at - since >= 60_000)
    }

    /// It has nothing in hand itself but those that help it.
    pub fn waits_for_helpers(&self, thing: ThingId) -> bool {
        self.chat(thing).is_some_and(|chat| self.helped(thing, chat).is_some())
    }

    /// It has nothing in hand itself, and those it asked are at work: how many, and since when the first of them.
    fn helped(&self, thing: ThingId, chat: &Chat) -> Option<(Ms, String)> {
        let all = self.waits_for_all(thing, chat);
        let says = if chat.was_stopped() { words::help_goes_on(&all) } else { words::waits_for_help(&all) };
        Some((all.iter().map(|it| it.since).min()?, says))
    }

    /// Those that go on although the person stopped their session, and that can be ended from here.
    pub fn help_to_stop(&self, thing: ThingId) -> Vec<ThingId> {
        if !self.chat(thing).is_some_and(Chat::was_stopped) {
            return vec![];
        }
        let all = self.waits_for_help(thing);
        all.iter().filter_map(|it| it.thing).filter(|it| self.can_stop(*it)).collect()
    }

    /// Those at work while the session itself has nothing to do but wait for them, who needs the person first.
    pub fn waits_for_help(&self, thing: ThingId) -> Vec<Helper> {
        self.chat(thing).filter(|_| !self.stopping(thing)).map_or_else(Vec::new, |chat| self.waits_for_all(thing, chat))
    }

    fn waits_for_all(&self, thing: ThingId, chat: &Chat) -> Vec<Helper> {
        let rests = self.around(thing).now.is_none() && chat.sent().is_none();
        if chat.now().map_or(!rests, |(_, says)| {
            !chat.only_asks() && (![words::WAITS, words::AT_WORK_BEFORE].contains(&&*says) || chat.goes_on())
        }) {
            return vec![];
        }
        let mut all = self.helping(thing);
        all.retain(|it| it.runs.is_none() && it.took.is_none() && it.thing != Some(thing));
        all
    }

    /// The person stopped what runs here, and it has not ended yet.
    pub fn stopping(&self, thing: ThingId) -> bool {
        let Some((end, _, ok)) = self.stopped.get(&thing) else { return false };
        let Some(it) = self.thing(thing).filter(|t| t.busy()) else { return false };
        let chat = self.chat(thing);
        if *ok && end.is_none() && chat.is_none() && it.line != words::STOPPING {
            return false;
        }
        *end == chat.and_then(Chat::last_end)
    }

    /// How long it still may take to stop before the person is asked whether to end it. Nothing when that was not told, also
    /// while its computer has not heard of it.
    pub fn stops_in(&self, thing: ThingId) -> Option<Ms> {
        let heard = self.reaches(thing) && !self.stop_waits(thing);
        let (_, at, _) = self.stopped.get(&thing).filter(|_| heard && self.stopping(thing))?;
        Some(at + SLOW - self.now)
    }

    /// It is open, and nothing that was asked for between what is loaded of it and its end is still on its way.
    pub fn is_all_here(&self, thing: ThingId) -> bool {
        self.chat(thing).is_some_and(|c| c.open && c.loaded() && !c.lacks())
    }

    /// The person is near the first row.
    pub fn scrolled_up(&mut self, thing: ThingId) {
        self.uses(thing);
        self.hands_are_here();
        self.ask_older(thing, PAGE);
    }

    /// False: it was not asked, because its computer is away or an answer is still on its way.
    fn ask_older(&mut self, thing: ThingId, count: u32) -> bool {
        self.asks_older(thing, count, false)
    }

    fn asks_older(&mut self, thing: ThingId, count: u32, light: bool) -> bool {
        let Some(h) = self.host_of(thing.0).filter(|h| self.hosts[*h].reach == Reach::Here) else { return false };
        let ready = |c: &Chat| c.thing == thing && c.loaded() && c.older() && !c.paging;
        let Some(at) = self.chats.iter().position(ready) else { return false };
        let before = self.chats[at].from();
        self.chats[at].paging = true;
        self.ask(h, Asked::Older(thing), Get::Older { thing, before, count, light });
        true
    }

    /// The person went up in a talk to read there, or is at its end again. After a long break only the newest page of it
    /// comes. At the end that is what one sees, and who reads further up keeps the place until all between is there.
    pub fn reads_above(&mut self, thing: ThingId, above: bool) {
        if above {
            self.reads_no_more(thing);
        }
        let chat = self.chats.iter_mut().find(|c| c.thing == thing);
        if chat.is_some_and(|c| c.reads(above)) {
            self.retype(thing);
            self.show(Show::Chat(thing));
        }
    }

    fn fill_hole(&mut self, h: usize, thing: ThingId) {
        let Some(chat) = self.chats.iter_mut().find(|c| c.thing == thing && c.open && !c.filling) else { return };
        let count = if self.less { LIGHT } else { FILLS };
        let Some(before) = chat.hole(count) else { return };
        chat.filling = true;
        self.ask(h, Asked::Between(thing, before), Get::Older { thing, before, count, light: self.less });
    }

    /// How wide the person made the list at the left.
    pub fn left_wide(&self) -> Option<u16> {
        self.places.left_wide
    }

    pub fn make_left(&mut self, wide: Option<u16>) {
        self.places.left_wide = wide;
    }

    pub fn table(&self) -> &table::Table {
        &self.taste.table
    }

    pub fn make_table(&mut self, does: impl FnOnce(&mut table::Table)) {
        let was = self.taste.table.clone();
        does(&mut self.taste.table);
        self.table_is(&was);
    }

    /// It was that before.
    pub(crate) fn table_is(&mut self, was: &table::Table) {
        if self.taste.table != *was {
            self.stale = true;
            if was.is_by_time() && !self.taste.table.is_by_time() {
                self.look_at_came();
            }
            if was.sift != self.taste.table.sift {
                self.sifts_came();
            }
            self.show(Show::Control);
        }
    }

    /// The list at the left is one column of letters. How wide it was is kept.
    pub fn slim(&self) -> bool {
        self.places.slim
    }

    pub fn make_slim(&mut self, slim: bool) {
        if self.places.slim != slim {
            self.places.slim = slim;
            self.stale = true;
            self.show(Show::List);
            self.show(Show::Tabs);
        }
    }

    /// The one or two letters that stand for a session in the slim list.
    pub fn letters(&self, id: ThingId) -> &str {
        self.groups.letters.get(&id).map_or("", |it| it)
    }

    /// How wide the person made Nova's glass.
    pub fn nova_wide(&self) -> Option<u16> {
        self.places.nova_wide
    }

    pub fn make_nova(&mut self, wide: Option<u16>) {
        self.places.nova_wide = wide;
    }

    /// How wide what stands beside its talk, and 0 when it is shut.
    pub fn panel(&self) -> Option<u16> {
        self.places.panel
    }

    /// What Nova made stands there, and not what it does.
    pub fn at_library(&self) -> bool {
        self.places.library
    }

    /// In which order what was made stands.
    pub fn made_by(&self) -> table::MadeBy {
        self.places.made_by
    }

    pub fn sort_made(&mut self, by: table::MadeBy) {
        self.places.made_by = by;
    }

    /// What of it belongs together.
    pub fn made_in(&self) -> table::MadeIn {
        self.places.made_in
    }

    pub fn group_made(&mut self, by: table::MadeIn) {
        self.places.made_in = by;
    }

    pub fn memory_as(&self) -> table::MemoryAs {
        self.places.memory_as
    }

    pub fn show_memory_as(&mut self, it: table::MemoryAs) {
        self.places.memory_as = it;
    }

    pub fn show_library(&mut self, library: bool) {
        self.places.library = library;
    }

    pub fn make_panel(&mut self, wide: Option<u16>) {
        self.places.panel = wide;
    }

    /// It asks only that the person does something in a window. Its own turn is over, so there is nothing to stop.
    fn is_my_turn(&self, thing: ThingId) -> bool {
        let mut all = self.open_asks(thing).map(|(_, ask)| ask.needs == Some(nova_model::Needs::Turn)).peekable();
        all.peek().is_some() && all.all(|it| it)
    }

    /// What is written and laid into the box of it and did not go yet, whoever wrote it on whichever device.
    pub fn unsent(&self, thing: ThingId) -> Option<(&str, &[String])> {
        self.slips.get(&thing.0).map(|slip| (&*slip.text, &*slip.files))
    }

    /// The box under a thread, or on an empty page.
    pub fn paper(&self, thing: ThingId) -> Paper<'_> {
        let slip = self.slips.get(&thing.0);
        let (text, files) = slip.map_or(("", &[][..]), |s| (&*s.text, &*s.files));
        let (model, effort) = self.pick_words(thing);
        let row = self.thing(thing);
        let h = self.host_for(thing);
        let (computer, away) = self.hosts.get(h).map_or((None, false), |_| (self.computer_of(h), self.away(h)));
        // Nobody knows what goes on at a computer that is away, and nobody can end it there.
        let busy = !away
            && row.is_some_and(|t| match t.mark {
                Mark::Working { .. } => true,
                Mark::Asks => !self.is_my_turn(thing),
                _ => false,
            });
        let hint = match row {
            None => words::ASK_FIRST,
            Some(_) if busy => words::ADD_TO_IT,
            Some(_) => words::ASK_MORE,
        };
        let hint = if self.is_nova(thing) && !busy { words::ERRAND } else { hint };
        let hint = self.room_hint(thing).unwrap_or(hint);
        let project = row.map(|t| t.workspace).or_else(|| self.project_of(thing));
        let project = project.and_then(|id| self.project(id)).map(|p| p.name);
        let stops = busy && slip.is_none_or(Slip::is_empty);
        let stopping = self.stopping(thing);
        // Whoever chose another model is told who answers.
        let at_it = || row.and_then(|t| t.at_it.as_ref()).zip(self.pick_of(thing)).is_none_or(|it| *it.0 == it.1);
        let later = busy && self.can_at_work(thing).is_some_and(|can| !can.steer) && at_it();
        Paper { text, files, hint, project, computer, away, model, effort, stops, works: busy, stopping, later }
    }

    pub fn button(&self, thing: ThingId) -> Round {
        let paper = self.paper(thing);
        let empty = self.slips.get(&thing.0).is_none_or(Slip::is_empty);
        match paper {
            Paper { stopping: true, .. } => Round::Stopping,
            _ if !empty => Round::Send,
            // Nobody looks at what was said last before its plan opens, and that can be days.
            Paper { stops: true, .. } if self.waits_for_plan(thing).is_some() => Round::Stop,
            _ if self.chat(thing).is_some_and(|chat| chat.said_last(paper.works)) => Round::Waits,
            Paper { stops: true, .. } => Round::Stop,
            _ => Round::Rests,
        }
    }

    fn chat(&self, thing: ThingId) -> Option<&Chat> {
        self.chats.iter().find(|c| c.thing == thing)
    }

    // What has to be done.

    pub(crate) fn show(&mut self, show: Show) {
        self.outs.push(Out::Show(show));
    }

    pub(crate) fn say_note(&mut self, words: &str) {
        self.show(Show::Note(words.into()));
    }

    fn keep<T: Serialize>(&mut self, name: String, what: Option<&T>, now: bool) {
        // Nothing in it can fail to be written as JSON.
        let bytes = what.map(|w| serde_json::to_vec(w).unwrap_or_default());
        self.outs.push(Out::Keep { name, bytes, now });
    }

    pub(crate) fn keep_slip(&mut self, about: Uuid, now: bool) {
        self.typing.remove(&about);
        let slip = self.slips.get(&about).cloned();
        let edit = self.untold(ThingId(about)).cloned().map(|mut it| {
            it.chosen = self.chosen_in(ThingId(about), it.item, &it.words.text);
            it
        });
        let kept = slip.and_then(|mut slip| {
            slip.acts.retain(|s| !s.done && !acts::passes(&s.act));
            slip.edit = edit;
            let (host, road) = (self.hosts.get(slip.h)?.id, self.hosts[slip.h].road.clone());
            let empty = Slip { h: slip.h, ..Slip::default() } == slip;
            (!empty).then_some(Kept { host, road, slip })
        });
        self.keep(format!("slip-{about}"), kept.as_ref(), now);
    }

    fn keep_host(&mut self, h: usize) {
        let host = &mut self.hosts[h];
        if host.id.is_some()
            && std::mem::take(&mut host.changed)
            && let Some((name, bytes)) = self.list(h)
        {
            // The press goes from the disk with the answer, and at once. What came of it has to be there before that.
            let now = std::mem::take(&mut self.hosts[h].off);
            self.outs.push(Out::Keep { name, bytes: Some(bytes), now });
        }
    }

    /// What is known of each computer now, as it is kept. On the disk is what it was when that was reached last, or
    /// when a plan was put away.
    pub fn lists(&self) -> impl Iterator<Item = (String, Vec<u8>)> {
        (0..self.hosts.len()).filter_map(|h| self.list(h))
    }

    fn list(&self, h: usize) -> Option<(String, Vec<u8>)> {
        let host = &self.hosts[h];
        let id = host.id?;
        let last = Last {
            id: Some(id),
            road: host.road.clone(),
            name: host.name.clone(),
            laptop: host.laptop,
            made: host.made,
            version: host.version.clone(),
            system: host.system.clone(),
            nova: host.nova,
            seen: host.seen,
            whole: if host.listed() { self.now } else { host.whole },
            // Half a list is not worth going on from.
            since: host.since.filter(|_| host.known()),
            agents: host.agents.clone(),
            github: host.github,
            signed: host.signed.clone(),
            plugins: host.plugins.clone(),
            jobs: host.jobs.clone(),
        };
        let mut bytes = serde_json::to_vec(&last).unwrap_or_default();
        // What the host said, not what was asked of it: also a row that does not show because it is to be deleted.
        let plain = self.rows.iter().filter(|(id, r)| r.h == h && !self.under.contains_key(id)).map(|(_, r)| &r.row);
        let under = self.under.iter().filter(|(id, _)| self.host_of(**id) == Some(h)).filter_map(|(_, r)| r.as_ref());
        for row in plain.chain(under) {
            bytes.push(b'\n');
            bytes.append(&mut serde_json::to_vec(row).unwrap_or_default());
        }
        Some((format!("host-{id}"), bytes))
    }

    /// The window closes. After this the app writes everything `take` gives, and is done.
    pub fn leave(&mut self) {
        self.goes();
        self.keeps_where_one_reads(true);
        self.write_drafts(true);
        self.keeps_letters(true);
        self.letters_here(true);
        self.tell_uses(true);
        self.writes_came();
        (0..self.hosts.len()).for_each(|h| self.keep_host(h));
    }

    /// How many rows were gone through since this window began. Only for tests and `examples/many.rs`.
    #[doc(hidden)]
    pub fn rows_seen(&self) -> u64 {
        self.rows.seen()
    }

    /// How often the lists were made anew since this window began. Only for tests.
    #[doc(hidden)]
    pub fn lists_made(&self) -> u64 {
        self.listed
    }

    /// Everything there is to do since the last time. Call it after anything that happened, and before drawing.
    pub fn take(&mut self) -> Vec<Out> {
        self.still_here();
        if self.over.1 != self.front() {
            self.put_over(Over::Nothing);
        }
        self.look_at();
        self.settle_acts();
        self.carry();
        self.carry_library();
        // Some talks stand in no tab: Nova's on the glass, and that of a helper in the place of the list.
        let open = |it: &Soon| {
            let views = [View::New(it.thing), View::Thing(it.thing)];
            views.iter().any(|it| self.places.tab_of(*it).is_some()) || self.in_sight().contains(&views[1])
        };
        if self.soon.as_ref().is_some_and(|(_, it, _)| !open(it)) {
            self.not_soon();
        }
        // One that rests may begin again before anything ended in it.
        let still: Vec<ThingId> = self.stopped.keys().copied().filter(|it| self.stopping(*it)).collect();
        self.stopped.retain(|it, _| still.contains(it));
        self.tidies();
        self.told |= self.stale;
        if std::mem::take(&mut self.stale) {
            self.listed += 1;
            self.leaves_blank();
            self.follow_nova();
            self.two_sides();
            self.opened_away();
            self.relist();
            self.notes_done_with();
            self.regroup();
            // One that asks since just now.
            self.look_at();
            self.ask_first_slashes();
            if !self.finds.is_empty() {
                self.gather();
            }
        }
        self.write_drafts(false);
        self.tell_uses(false);
        let typing = std::mem::take(&mut self.typing);
        typing.into_iter().for_each(|about| self.keep_slip(about, false));
        self.look_at_places();
        self.look_at_letters();
        // The same pull on what was shown gives what is there now: so there was nothing else.
        let edge = self.pulled.take().is_some_and(|(mut was, divider, share)| {
            let shown = was == self.shown_places;
            was.share(divider, share);
            shown && was == self.places
        });
        self.keeps_where_one_reads(false);
        // This comes several times in a picture, and written down is only what changed.
        let taste = self.keep_taste();
        self.carry.news |= taste;
        self.tells_carried();
        self.carry_goes_on();
        if !std::mem::replace(&mut self.wrote_places, true) || self.shown_places != self.places {
            let places = serde_json::to_vec(&*self.places.kept()).unwrap_or_default();
            if places != self.kept_places {
                self.outs.push(Out::Keep { name: "places".into(), bytes: Some(places.clone()), now: false });
                self.kept_places = places;
            }
            self.shown_places = self.places.clone();
            self.show(if edge && !taste { Show::Edge } else { Show::Tabs });
        } else if taste {
            self.show(Show::Tabs);
        }
        self.hears_now();
        // What failed further up in the newest turn is looked for, one page after the other.
        let sight: Vec<_> = self.in_sight().into_iter().filter_map(View::thing).collect();
        let mut cut = vec![];
        for chat in &mut self.chats {
            if chat.loaded() && !chat.coming() && !chat.paging && sight.contains(&chat.thing) && chat.misses() {
                chat.sought = chat.from();
                cut.push((chat.thing, if chat.light { LIGHT } else { PAGE }));
            }
        }
        for (thing, count) in cut {
            self.asks_older(thing, count, self.less);
        }
        for at in 0..self.chats.len() {
            let thing = self.chats[at].thing;
            if (self.less || self.chats[at].is_cut && sight.contains(&thing))
                && let Some(h) = self.host_of(thing.0).filter(|h| self.hosts[*h].reach == Reach::Here)
                && let Some((before, count)) = self.chats[at].wants_whole(self.less)
            {
                self.ask(h, Asked::Whole(thing), Get::Older { thing, before, count, light: false });
            }
        }
        for chat in &mut self.chats {
            let thing = chat.thing;
            let splices = chat.splices();
            if !splices.is_empty() && self.list.asks().any(|t| t == thing) {
                self.outs.push(Out::Show(Show::Control));
            }
            self.outs.extend(splices.into_iter().map(|splice| Out::Show(Show::Rows { thing, splice })));
        }
        self.step_to();
        std::mem::take(&mut self.outs)
    }

    /// Opens the threads the person has in front of them, and those that ask something, so that it can be answered
    /// from anywhere. Closes the others, and says what was seen.
    fn look_at(&mut self) {
        let mut near: Vec<ThingId> = self.in_sight().into_iter().filter_map(View::thing).collect();
        let front = near.len();
        near.extend(self.list.asks().filter(|t| !near.contains(t)).collect::<Vec<_>>());
        near.extend(self.done_with_open().filter(|t| !near.contains(t)));
        // Removing each question from the front and appending it moves the whole list once per question.
        let mut order: HashMap<_, _> = near.iter().enumerate().map(|(i, &id)| (id, (i, None))).collect();
        for at in 0..self.chats.len() {
            let thing = self.chats[at].thing;
            // Who reads further up finds it as they left it. What is over folds where they read the end.
            if !near[..front].contains(&thing) && self.chats[at].reads_where().is_none() {
                self.chats[at].left();
                _ = self.chats[at].hand(Hand::Away);
            }
            if let Some((_, position)) = order.get_mut(&thing) {
                *position = Some(at);
                (self.chats[at].left, self.chats[at].keeps) = (None, Keeps::All);
            } else {
                self.chats[at].trouble = None;
                // Not while an answer is on its way: whoever comes back would get the end of it for a whole one.
                if self.may_close(&self.chats[at]) && std::mem::take(&mut self.chats[at].open) {
                    self.tell(self.host_of(thing.0).unwrap_or(0), Up::Close { thing });
                }
                self.chats[at].left.get_or_insert(self.now);
                while let Some((_, keeps)) = self.lets_go_of(&self.chats[at]).filter(|(when, _)| *when <= self.now) {
                    let mut chat = std::mem::take(&mut self.chats[at]);
                    if keeps == Keeps::End {
                        chat.lets_go(PAGE as usize, |it| self.thing(it).is_some_and(Thing::busy));
                    } else {
                        chat.lies_still();
                    }
                    chat.keeps = keeps;
                    self.chats[at] = chat;
                }
            }
        }
        for (at, &thing) in near.iter().enumerate() {
            let Some(it) = self.thing(thing).filter(|t| has_items(&t.kind)) else { continue };
            let (fresh, h) = (it.mark == Mark::Fresh, self.host_of(thing.0).unwrap_or(0));
            let here = self.hosts[h].reach == Reach::Here;
            let Some((_, position)) = order.get_mut(&thing) else { continue };
            let i = *position.get_or_insert_with(|| {
                self.chats.push(Chat::new(thing, self.is_nova(thing)));
                self.chats.len() - 1
            });
            let chat = &self.chats[i];
            let open = self.answers(h) && !chat.open && chat.trouble.is_none() && !self.is_forked_now(thing);
            let new = !chat.loaded();
            if open {
                self.open_chat(h, thing);
            }
            if new {
                self.retype(thing);
            }
            if fresh && here && self.focus && at < front {
                self.act(thing.0, nova_model::Act::Seen { id: thing });
            }
        }
        // Keep the older chats in their previous order, then those in sight, most recently looked at last.
        self.chats.sort_by_key(|c| order.get(&c.thing).map(|it| it.0));
        // An older open may still be waiting. Never evict the front or an inbox question in its place.
        // One that never came goes before one that is here: without a line it could not come again.
        let left = |c: &Chat| !c.open && !order.contains_key(&c.thing);
        let open: HashSet<_> = self.places.tabs.iter().flat_map(Tab::views).filter_map(View::thing).collect();
        for (tabs, most) in [(false, CHATS), (true, IN_TABS)] {
            let left = |c: &Chat| left(c) && open.contains(&c.thing) == tabs;
            while self.chats.iter().filter(|c| left(c)).count() > most
                && let Some(at) = (self.chats.iter().position(|c| left(c) && !c.loaded()))
                    .or_else(|| self.chats.iter().position(left))
            {
                let old = self.chats.remove(at);
                self.drop_chat(old, 0);
            }
        }
    }

    /// When a talk that nobody looks at lets go of its beginning and later of what no row says, and how much it keeps then.
    /// Not while its computer is away: nobody could bring it again.
    fn lets_go_of(&self, chat: &Chat) -> Option<(Ms, Keeps)> {
        let there = self.host_of(chat.thing.0).is_some_and(|h| self.hosts[h].reach == Reach::Here);
        let left = chat.left.filter(|_| there && !chat.open && !chat.has_hole())?;
        match chat.keeps {
            Keeps::All if chat.is_long(PAGE as usize) => Some((left + LEFT, Keeps::End)),
            Keeps::All | Keeps::End if chat.loaded() => Some((left + RESTS, Keeps::Seen)),
            _ => None,
        }
    }

    /// When the first of them does.
    pub(crate) fn lets_go_next(&self) -> Option<Ms> {
        self.chats.iter().filter_map(|it| self.lets_go_of(it)).map(|(when, _)| when).min()
    }

    /// After a break the link asks again by itself, and has the answer when the list is there. What the person did in it
    /// is heard in there before it is said to be done: closed by then, a question they answered would be asked again.
    fn may_close(&self, chat: &Chat) -> bool {
        let goes = |slip: &Slip| slip.waits().any(|it| !it.done);
        !chat.lacks()
            && !self.slips.get(&chat.thing.0).is_some_and(goes)
            && self.host_of(chat.thing.0).is_none_or(|h| self.hosts[h].listed())
    }

    /// Out of memory. Whoever draws it has no rows of it any more either.
    fn drop_chat(&mut self, mut chat: Chat, h: usize) {
        let thing = chat.thing;
        if chat.open {
            self.tell(h, Up::Close { thing });
        }
        chat.drop_rows();
        self.outs.extend(chat.splices().into_iter().map(|splice| Out::Show(Show::Rows { thing, splice })));
    }
}
/// What a program said of a request that failed may lie in an older file with an address, a key or an account in it. It stays
/// there as it is, and nobody sees it. Where a folder of the person is gone that line is Nova's own.
fn plainly(mut down: Down) -> Down {
    let plain = |words: &mut String| {
        if nova_model::folder_gone(words).is_none() {
            *words = nova_model::plainly(words);
        }
    };
    match &mut down {
        Down::Rows { rows, .. } => {
            for row in rows {
                match row {
                    Said::Decision(it) if it.source == "trouble" => plain(&mut it.why),
                    Said::Thing(it) if it.mark == Mark::Stopped => plain(&mut it.line),
                    _ => {}
                }
            }
        }
        Down::Items { items, .. } | Down::Got { got: Ok(Got::Older { items, .. }), .. } => {
            for item in items {
                match &mut item.body {
                    Body::Ended(nova_model::Ended { why: nova_model::Why::Failed(words), .. }) => plain(words),
                    // These end with what its program said.
                    Body::Note(words)
                        if words.starts_with("Couldn't compact memory: ") || words.contains(" couldn't start. ") =>
                    {
                        plain(words);
                    }
                    _ => {}
                }
            }
        }
        _ => {}
    }
    down
}
