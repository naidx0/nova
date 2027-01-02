//! The running engine. It owns one data folder, lets windows in, carries out their acts and runs their agents.
//!
//! `program` is all of it, as `nova host <folder>` runs it; `run` starts it inside another program. `acts` is what each
//! act changes, `turn` is one thread at work, `words` is what they write for the list. Terminals, pages, routines and MCP will each be another file with its own `Order`s and tasks beside `turn`.

// What keeps everything going is one future in another, deeper than the compiler looks by itself.
#![recursion_limit = "256"]

mod accounts;
mod acts;
mod again;
mod app;
mod awake;
mod batches;
mod brain;
mod bring;
mod browser;
mod can;
mod carry;
mod changes;
mod commands;
mod copies;
mod counts;
mod decisions;
mod disks;
mod door;
mod drafts;
mod errands;
mod follows;
mod foreign;
mod fork;
mod given;
mod goals;
mod guest;
mod health;
mod history;
mod holds;
mod inside;
mod jobs;
mod leads;
mod leave;
mod left;
mod library;
pub mod load;
mod log;
mod logs;
mod loops;
mod made;
mod memory;
mod mends;
mod newest;
mod opened;
mod own;
mod passwords;
mod picks;
mod pieces;
mod place;
mod plans;
#[cfg(feature = "pretend")]
mod pretend;
#[cfg(feature = "pretend")]
mod pretend_server;
mod prints;
mod program;
mod rooms;
mod routines;
mod running;
mod said;
mod servers;
mod show;
mod signed;
pub mod site;
mod skills;
mod sources;
mod stays;
mod swarm;
pub mod takes;
mod terminal;
mod there;
mod tidy;
mod tools;
mod turn;
mod unused;
mod updates;
mod uses;
mod visits;
mod waiting;
mod whereabouts;
mod windows;
mod words;
mod wrote;

use nova_agents::Agent;
use nova_link::{Accepted, Door, Ear, Line, Local, Out};
use nova_model::{
    Act, AgentInfo, Can, Decision, DecisionId, Do, Does, Down, Get, Gone, Got, Item, ItemId, Kind, Listed, MakeRoom,
    Mark, Ms, No, NoCode, Outcome, PROTOCOL, PersonId, Rev, Row, Soon, StartId, Thing, ThingId, Up, Way, Who,
    WorkspaceId, of_account,
};
use nova_model::{
    LIBRARY,
    files::Files,
    health::{Device, First, Span, Used},
    servers::{AskServer, Patience},
};
use nova_store::{Finder, Keep, News, Store, Write, no};
use std::{
    collections::{HashMap, HashSet},
    fs::{self, File, TryLockError},
    future::Future,
    path::PathBuf,
    pin::{Pin, pin},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, AtomicI64, Ordering},
    },
    time::Duration,
};
use tokio::{
    sync::{Notify, Semaphore, mpsc, oneshot, watch},
    task::{JoinSet, spawn_blocking},
    time::{Instant, sleep, timeout, timeout_at},
};
use turn::{Order, Worker};
use uuid::Uuid;

pub use awake::{Here as ThisComputer, Power};
#[cfg(feature = "pretend")]
pub use brain::BEFORE_SAID;
pub use decisions::Source;
#[cfg(feature = "pretend")]
pub use jobs::LOOKED;
pub use newest::Brings;
pub use nova_first::Turn;
pub use nova_model::CLOSED;
pub use nova_small::is_picture;
#[cfg(feature = "pretend")]
pub use pretend::{Pretend, PretendKeys, SENT, Within, agents as pretend_agents, fill as pretends};
pub use program::{CHECK, program, program_with, program_with_door};
pub use servers::{Keys, Looked, SystemKeys, forget, look_at};
pub use terminal::keep_places;
#[cfg(feature = "pretend")]
pub use updates::LOOKS;
pub use updates::Renews;

#[cfg(feature = "pretend")]
pub enum Written {
    State(ThingId, Mark),
    Word(ItemId, u64),
}

#[cfg(feature = "pretend")]
thread_local! {
    /// A single-threaded walk can time a write before any batching or encoding.
    pub static WRITTEN: std::cell::Cell<Option<fn(Written)>> = const { std::cell::Cell::new(None) };
}

/// So much that programs told came to the loops of the sessions.
#[cfg(feature = "pretend")]
pub static HEARD: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Whether words that go on may go right into the talk, for a test that compares both ways.
#[cfg(feature = "pretend")]
pub static STRAIGHT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

/// How often the loops for helpers elsewhere went round: the one for all, and that of each line.
#[cfg(feature = "pretend")]
pub static ROUNDS: [std::sync::atomic::AtomicUsize; 2] = [const { std::sync::atomic::AtomicUsize::new(0) }; 2];

pub struct Options {
    /// Everything this host keeps is in here. One host per folder.
    pub folder: PathBuf,
    /// What people call this computer.
    pub name: String,
    pub agents: Vec<Arc<dyn Agent>>,
    pub limits: Limits,
    /// The program that gives agents Nova's own tools, and its arguments. Without it they get none.
    pub tools: Option<(PathBuf, Vec<String>)>,
    /// Where decisions come from beside the agents.
    pub outside: Vec<Arc<dyn Source>>,
    /// Where secrets of servers lie. Without it none that has one can be added.
    pub keys: Option<Arc<dyn Keys>>,
}

/// How long an agent may take.
#[derive(Clone, Copy)]
pub struct Limits {
    /// To be there, and to take a message.
    pub start: Duration,
    /// To stop when asked. Then its program is ended.
    pub stop: Duration,
    /// To say nothing in the middle of a turn, while no call runs and no question waits.
    pub quiet: Duration,
    /// The same while it makes its memory shorter: then all of a long session is read and summed up at once.
    pub shortens: Duration,
    /// To say no word and begin nothing in a turn that nobody asked for, while a message waits.
    pub nobody: Duration,
    /// So many programs stay without work, ready for the next message.
    pub ready: usize,
    /// For so long.
    pub idle: Duration,
    /// The same while no window shows it. Windows lets nobody rename or delete a folder that a program works in.
    pub unseen: Duration,
    /// The same for one whose answer nobody has seen yet, where they come later than that to their answers. Whoever opens it has
    /// it back while they read.
    pub fresh: Duration,
    /// For so long after it came an answer is one that somebody opens to write on.
    pub news: Duration,
    /// Who goes through talks with the keys stays for less than this in each.
    pub passes: Duration,
    /// The same with a timer, a browser or a helper in it, which end with it. Whether they are over it may never say.
    pub inside: Duration,
    /// How long Nova may be silent when something is said while it is at something else.
    pub word: Duration,
    /// How long Nova has nothing to do before it makes its own memory shorter.
    pub tidy: Duration,
    /// How long a talk rests before Nova looks what the person wished there.
    pub rest: Duration,
    /// How long a call of Nova's own tools waits for an answer at most. Then the answer comes as the next message.
    pub hold: Duration,
    /// How long an agent's program may work on a page.
    pub page: Duration,
    /// How often it is looked whether a routine is due, at least.
    pub tick: Duration,
    /// How often new mail is looked for, while a window is open.
    pub mail: Duration,
    /// For so long a letter can be taken back after Send.
    pub undo: Duration,
    /// With the servers that agents use.
    pub servers: Patience,
    /// The program that brings this computer to the newest Nova, when it can do that by itself.
    pub newest: Option<Brings>,
    /// How long a use of a skill or a service is only in memory, at most.
    pub uses: Duration,
    /// For one part to say how it stands.
    pub check: Duration,
    /// How long a window waits at most for an agent that does not say how it is, before it hears about the others.
    pub looks: Duration,
    /// For so long it counts what an agent said about its sign-in, where Nova does something by itself.
    pub lately: Duration,
    /// How long the program for a tab without a thread waits for the next word that is written there.
    pub soon: Duration,
    /// How long a command that a session waited for has ended before nothing more is expected: most agents wake by themselves.
    /// It ends no work, only the wait for a program that says nothing any more: whoever asked hears "X is done.", and the
    /// program may be let go. What is lost is a last word that it would have said later than that.
    pub wakes: Duration,
    /// How often the logs of agents are read on while nobody looks at them.
    pub logs: Duration,
    /// Whether that may be now, while so much of the processors is busy.
    pub calm: fn(f32) -> bool,
    /// Whether there is room for such a program.
    pub spare: fn() -> bool,
    /// Whether this computer runs short of memory, when it did or did not at the last look. Then fewer programs stay ready.
    pub short: fn(bool) -> bool,
    /// And none of them stays without work for longer than this, unless somebody looks at it.
    pub tight: Duration,
    /// Something runs on for a program that does not say so itself: when the system is asked again. Each time all programs of
    /// this computer are read.
    pub again: Duration,
    /// How many more helpers there is room for beside so many. Two always work.
    pub helpers: fn(&mut load::Room, usize) -> Option<usize>,
    /// How the programs of the agents are kept up to date. Nothing: Nova never touches them.
    pub renews: Option<updates::Renews>,
    /// What keeps the computer awake while an agent works. Nothing: it sleeps when it wants to.
    pub awake: Option<&'static dyn awake::Power>,
    /// Where the list prices of models are, to be looked at once a day while somebody looks at what was used. Nothing: nobody
    /// asks, and those that ship with Nova count.
    pub prices: Option<&'static str>,
    /// So many bytes stay free on the disk before another copy of a project is made.
    pub room: u64,
    /// What the engine does by itself is well again after so long without a fault.
    pub well: Duration,
    /// All programs that run on this computer.
    pub programs: fn() -> Vec<takes::Program>,
    /// So long the command that decides a goal has the computer for itself. It goes on after that, beside the next one.
    pub place: Duration,
    /// And so long it has at all.
    pub check_ends: Duration,
    /// How often it is looked whether a computer that was taken away is paired again, while one has helpers of here.
    pub paired: Duration,
    /// How long the person has to say yes when another computer of theirs wants the passwords that are saved here.
    pub gives: Duration,
    /// How long a window has to say how many are saved here. It asks nobody.
    pub counts: Duration,
    /// How long the programs of an engine before this one may take to be gone.
    pub before: Duration,
}

impl Limits {
    /// How long a server of agents stays when nobody asks it for anything.
    fn unused(&self) -> Duration {
        (self.idle / 2).min(Duration::from_secs(5 * 60))
    }
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            start: Duration::from_secs(120),
            stop: Duration::from_secs(10),
            quiet: Duration::from_secs(15 * 60),
            shortens: Duration::from_secs(30 * 60),
            nobody: Duration::from_secs(60),
            // The made-up days in `tests/alive.rs` count it: the fewest that find nine of ten that five find.
            ready: 4,
            idle: Duration::from_secs(10 * 60),
            // Whoever starts to write has it back before they send, see `Host::soon`.
            unseen: Duration::from_secs(if cfg!(windows) { 60 } else { 2 * 60 }),
            fresh: Duration::from_secs(20),
            news: Duration::from_secs(30 * 60),
            passes: Duration::from_secs(1),
            inside: Duration::from_secs(4 * 60 * 60),
            word: Duration::from_millis(1_500),
            // What the vendors keep ready for five minutes is still there, so this costs a tenth.
            tidy: Duration::from_secs(4 * 60),
            rest: Duration::from_secs(30 * 60),
            hold: Duration::from_secs(4 * 60),
            page: Duration::from_secs(60),
            tick: Duration::from_secs(30),
            mail: Duration::from_secs(120),
            undo: Duration::from_millis(nova_model::wrote::HOLDS.unsigned_abs()),
            // The first start of one often fetches it from the network.
            servers: Patience { start: 60_000, silent: 300_000 },
            newest: None,
            uses: Duration::from_secs(60),
            check: health::PATIENCE,
            looks: Duration::from_secs(10),
            lately: Duration::from_secs(60 * 60),
            soon: Duration::from_secs(120),
            wakes: Duration::from_secs(30),
            logs: Duration::from_secs(10 * 60),
            calm: logs::calm,
            spare: load::spare,
            // Only the real engine asks: see `program`.
            short: |_| false,
            tight: Duration::from_secs(60),
            again: Duration::from_secs(60),
            helpers: load::Room::fits,
            renews: None,
            awake: None,
            prices: None,
            room: 20 << 30,
            well: Duration::from_secs(10 * 60),
            programs: takes::programs,
            place: Duration::from_secs(10 * 60),
            check_ends: Duration::from_secs(24 * 60 * 60),
            paired: Duration::from_secs(60),
            gives: Duration::from_secs(3 * 60),
            counts: Duration::from_secs(10),
            before: GONE,
        }
    }
}

type Task = Pin<Box<dyn Future<Output = ()> + Send>>;

/// Most of a list that goes into one frame, in bytes of words. What is lost of a frame when the line breaks comes again.
const PART: usize = 1 << 17;
const STARTS: usize = 4;
const HELLO: Duration = Duration::from_secs(10);
/// What an engine on Windows has outside of the jobs of its programs, in its folder.
#[cfg(windows)]
pub(crate) const LEFT: &str = "left.json";
const LOOK: Duration = Duration::from_secs(20);

/// Who wants to know how an agent is.
#[derive(Clone, Copy, PartialEq)]
enum By {
    /// They pressed for it, so a talk may be opened to hear whether somebody is signed in.
    Person,
    /// Something of the person went wrong or is over, and what the program says now decides what comes of it.
    Nova,
    /// A window came or is in front again, or Nova looks for somebody who can do a thing: what was said last will do.
    Passing,
    /// Nova brings a newer program, and that has to answer as the one before did.
    Update,
}

struct Last {
    at: Instant,
    signed_in: Option<bool>,
    /// Nothing when a talk said it before anybody looked.
    info: Option<AgentInfo>,
}

struct Host {
    me: nova_model::Host,
    start: StartId,
    nova: ThingId,
    folder: PathBuf,
    home: Option<PathBuf>,
    /// What the logs of other programs said when the person last looked.
    old: Mutex<bring::Found>,
    skill_site: Option<String>,
    /// Held while a skill is put aside or comes back.
    skills_move: Mutex<()>,
    counts: counts::Counts,
    skill_words: skills::facts::Read,
    agents: Vec<Arc<dyn Agent>>,
    limits: Limits,
    /// How many programs may start at the same time.
    starts: Semaphore,
    /// Who is at the program of each agent now, by its name.
    gates: Mutex<HashMap<String, Arc<updates::Gate>>>,
    swarm: swarm::Swarm,
    core: Mutex<Core>,
    /// The models that each agent named when it was last asked. Read while the core is held, so never the other way round.
    models: Mutex<HashMap<String, Vec<nova_model::ModelInfo>>>,
    /// Since when that holds, and whose list it is: a talk that is older than a look knows less. Asked while `models` is held.
    dated: Mutex<HashMap<String, (Instant, Listed)>>,
    /// The version that each had then.
    versions: Mutex<HashMap<String, String>>,
    /// What each said last, with the sign-in that is in use: what Nova does by itself starts no program to hear it again.
    lately: Mutex<HashMap<String, Last>>,
    /// Those that wanted a sign-in or gave no answer. They are asked again when the person does something, and not by a window
    /// that comes or is in front again.
    mute: Mutex<HashSet<String>>,
    /// The agents whose program becomes a newer one now.
    renewing: Mutex<HashSet<String>>,
    /// Held by whoever opens a talk only to hear what an agent says there, by its name.
    asks: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    finder: Mutex<Finder>,
    jobs: jobs::Jobs,
    titles: Mutex<running::Titles>,
    terminals: terminal::Terminals,
    tasks: mpsc::UnboundedSender<Task>,
    /// Words came that are not in their rows yet.
    grown: Notify,
    /// Something was deleted, and is still to be cleared away.
    deleted: Notify,
    /// Of sessions that did not come, what lies there and could not even be left to be cleared away.
    still_there: Mutex<Vec<nova_store::Coming>>,
    tools: Option<(PathBuf, Vec<String>)>,
    passes: tools::Passes,
    hands: tools::Hands,
    /// The agents with another sign-in than their first, once each: one of them asks for all what is used of the plan.
    accounts: Mutex<HashMap<String, Arc<dyn Agent>>>,
    lends: windows::Lends,
    /// Something came that a call of our tools may wait for.
    answers: Notify,
    moves: tools::moves::Moves,
    /// Something changed that a helper on another computer may be about.
    afar: Notify,
    /// There is one at all, so what a row says can matter to them.
    has_afar: AtomicBool,
    /// Another computer can have something done here, and nothing of it works now. What begins wakes who looks after it.
    may_serve: AtomicBool,
    /// The last use of each page and terminal that an agent opened, since this engine started.
    used: Mutex<HashMap<ThingId, opened::Last>>,
    changes: changes::Changes,
    /// Held by whoever makes, takes over or clears away a copy of a project: one after the other.
    copying: Mutex<()>,
    /// Held by whoever reads what the agents' programs wrote down: one after the other.
    /// How often somebody asked what the programs of agents wrote down. Whoever holds it reads there.
    logs: Mutex<u64>,
    prices: Mutex<logs::prices::Known>,
    servers: servers::Servers,
    passwords: passwords::Asked,
    /// One thing takes the place of another, one at a time.
    swaps: tokio::sync::Mutex<()>,
    /// Held by whoever looks what of that can go back: one after the other, so whoever else is at it there changes something.
    swaps_seen: Mutex<()>,
    /// What the other door knows of the way to it.
    outside: Option<Arc<dyn nova_link::Outside>>,
    /// A window waits for this engine to leave: see `leave`.
    wanted: watch::Sender<bool>,
    /// How far this computer is on its way to the newest Nova.
    newest: newest::Bringing,
    /// Whose programs are there without work, the longest first. Told also when a window looks at something else.
    ready: watch::Sender<Vec<ThingId>>,
    /// Memory was short at the last look, see `feels`.
    short: AtomicBool,
    left: Notify,
    /// The programs of an engine that was killed have ended, see `those_before_are_gone`.
    gone: tokio::sync::OnceCell<()>,
    /// The person stopped it, and nothing comes in its place.
    stops: AtomicBool,
    control: decisions::Control,
    pub(crate) inbox: brain::Inbox,
    letters: wrote::Letters,
    /// A routine may be due, or one of its runs has ended.
    routine: Notify,
    unused: unused::Unused,
    /// What the clock said when somebody last looked for routines. Before this start nothing worked, for as long as that was.
    routines_at: AtomicI64,
    loops: loops::Loops,
    /// Sessions whose worker broke before anybody had their message, and which one that was.
    broke: Mutex<HashMap<ThingId, turn::Attempt>>,
    /// The person wants the door for other programs open.
    door: watch::Sender<bool>,
    brought: door::Brought,
    /// A window shows how busy this computer is.
    looked_at: Notify,
    /// The person signed out of something.
    leaving: Notify,
    takes: takes::Seen,
    holding: left::Holding,
    /// Nova is at something, so a thread that rests may matter to that.
    errands: AtomicBool,
    /// Held as long as anything here can still write.
    _lock: File,
}

/// What changes. Everything goes through one lock, so every window hears everything in the same order.
struct Core {
    store: Store,
    windows: HashMap<u64, Window>,
    /// What the windows on other computers have of the sessions that work.
    told: nova_link::Told,
    steps: Steps,
    works: awake::Works,
    prints: prints::Prints,
    entered: u64,
    workers: HashMap<ThingId, mpsc::UnboundedSender<Order>>,
    receipts: HashSet<(ItemId, nova_model::RunId)>,
    /// These work on another computer: no program of this one is theirs.
    far: HashSet<ThingId>,
    /// What was kept while somebody still had to tell what they had kept before it. See `Host::after`.
    late: Vec<News>,
    /// Somebody tells it now.
    tells: Arc<AtomicBool>,
    /// One receiver per operation that must finish before an automatic handover.
    work: watch::Sender<()>,
    /// The window and the tab without a thread that a program waits for. Never more than one does.
    soon: Option<(u64, Soon)>,
    can: HashMap<String, Can>,
    /// The agents that were on this computer when they last said how they are.
    here: HashSet<String>,
    /// By the name of an agent, incremented whenever the person chooses or takes out its program, or somebody signs in or out
    /// there, so an older look never overwrites it.
    programs: HashMap<String, u64>,
    /// The same for each check of an agent by the person: a list that was begun before it knows less.
    checks: u64,
    /// The pages that the person has while Nova waits for them.
    yours: HashMap<ThingId, errands::Theirs>,
    /// The owner's phones and other computers that were ever here.
    devices: Vec<Device>,
    /// What is used of the plans, as the agents said it last.
    plans: Vec<Used>,
    /// Hears when something new is said of one: who waits for it may go now.
    plans_move: Arc<Notify>,
    /// When the programs were asked for that without a turn.
    /// When each of them was asked last, or will be.
    plans_asked: HashMap<String, Instant>,
    /// How often somebody else came to be signed in there, or nobody, by the key of the account. A session finds its next message by
    /// itself, and that can be quicker than `turn::Order::SignedOut`.
    others: HashMap<String, u64>,
    /// What a talk said of its plan while it is found out whose sign-in its program works with, by `Heard::run`.
    early: HashMap<Uuid, Option<(Vec<Span>, String)>>,
    /// See `Down::Freely`. Nothing of it is written down: it begins anew with the engine.
    freely: Vec<(ThingId, String)>,
    /// Who is at the door for other programs.
    door: door::Lines,
    /// The threads that a window showed a while ago or shows now.
    sight: HashMap<ThingId, Sight>,
    /// Those that came to rest last, the newest at the end, whether their program is still there or not. So many as may stay.
    rested: Vec<ThingId>,
    /// Its agent is back because somebody opened its new answer, and no message came yet.
    opened: Option<ThingId>,
    /// The last new answer that somebody opened had waited for longer than an agent rests out of sight. Then the next one does not
    /// wait for them either. Who is quick finds it there, and it need not begin for each of them.
    comes_late: bool,
    /// This engine ends now, so nothing begins here any more. What was kept goes on in the next one.
    leaves: bool,
    /// A window went that did not tell what was used there.
    untold: bool,
}

/// What helpers do right now, held back a moment, so that forty of them are not forty times the work for every window.
#[derive(Default)]
struct Steps {
    working: HashSet<ThingId>,
    held: Vec<Row>,
    /// Up to here the windows have heard everything once they have those.
    rev: Rev,
    told: Option<Instant>,
    more: Arc<Notify>,
}

struct Sight {
    /// When it came into sight, or went out of it.
    at: Instant,
    shows: bool,
    /// Somebody came back to it soon after they had left it.
    back: bool,
}

struct Window {
    line: Line,
    /// Somebody else than the owner sits there.
    guest: Option<guest::Guest>,
    /// Which of the owner's other devices it is on.
    device: Option<String>,
    /// The one over other programs, without pages.
    small: bool,
    /// No window, but a command that was typed in a terminal. It is gone in a moment.
    command: bool,
    /// When it came.
    came: Ms,
    watches: bool,
    short_times: bool,
    /// It gets only what changed in a row: see `Core::told`.
    changes: bool,
    /// On a page it leaves out what goes further than reading, for a run of a routine.
    leaves_out: bool,
    open: HashSet<ThingId>,
    /// Pages that are alive there.
    pages: Vec<ThingId>,
    /// Those of them that sleep, and nothing would be lost if they closed.
    rests: Vec<ThingId>,
    /// What may not go away there by itself, and the pages that the person took over. None: it never said the first.
    keeps: Option<Vec<ThingId>>,
    yours: Vec<ThingId>,
    /// It says what the person uses there. One from before that does not, and then nobody knows.
    tells_uses: bool,
    /// When the person last said something there.
    said: Ms,
    /// It shows how busy this computer is.
    busy: bool,
    /// The person wants to be offered what to say next there.
    offers: bool,
    /// What running commands print goes there only when it is asked for.
    quiet: bool,
    /// All agents are asked how they are, and so many of the answers it has heard.
    look: Option<(Arc<Look>, usize)>,
}

impl Window {
    /// The owner sits there, on this computer. The program of an agent is on a line as well, and no window.
    fn is_here(&self) -> bool {
        self.watches && self.guest.is_none() && self.device.is_none()
    }

    /// The owner sees their sessions there.
    fn shows(&self) -> bool {
        self.watches && self.guest.is_none() && !self.command
    }
}

/// One look at all agents. Each says how it is when it can.
struct Look {
    said: Mutex<Vec<Option<AgentInfo>>>,
    more: Notify,
}

/// How long the engine before this one may take to be gone.
const GONE: Duration = Duration::from_secs(2);

/// Runs a host until this is dropped. It comes back when it cannot start, with the reason for the person, and when it
/// made room for another version.
pub async fn run(options: Options) -> Result<(), String> {
    run_with_door(options, None).await
}

/// Alongside this computer's windows, accept streams checked by another door until it returns an error.
pub async fn run_with_door(options: Options, other: Option<Box<dyn Door>>) -> Result<(), String> {
    // Embedded engines have their own home. Only the installed program uses the person's.
    run_at(options, other, true).await
}

async fn run_at(options: Options, other: Option<Box<dyn Door>>, private: bool) -> Result<(), String> {
    leave::begins();
    let Options { folder, name, agents, limits, tools, mut outside, keys } = options;
    // Beside the log of the pretended agent, and `examples/fits` changes them from one session to the next.
    #[cfg(feature = "pretend")]
    nova_mcp::OTHERS.get_or_init(|| folder.join("words"));
    let cannot = |e: std::io::Error| format!("Nova can't use its folder {}: {e}", folder.display());
    fs::create_dir_all(&folder).map_err(cannot)?;
    #[cfg(unix)]
    fs::set_permissions(&folder, std::os::unix::fs::PermissionsExt::from_mode(0o700)).map_err(cannot)?;
    let lock = File::create(folder.join("host.lock")).map_err(cannot)?;
    // One that was killed a moment ago can still have it: a program that it was just starting holds it until it runs.
    let until = tokio::time::Instant::now() + GONE;
    let mut mine = lock.try_lock();
    while matches!(mine, Err(TryLockError::WouldBlock)) && tokio::time::Instant::now() < until {
        tokio::time::sleep(Duration::from_millis(20)).await;
        mine = lock.try_lock();
    }
    mine.map_err(|e| match e {
        TryLockError::WouldBlock => "Nova is already running for this folder.".to_owned(),
        TryLockError::Error(e) => cannot(e),
    })?;
    let mut store = Store::open(&folder.join("nova.db")).map_err(|e| e.to_string())?;
    tell_of_damage(&mut store).map_err(|e| e.to_string())?;
    // A test says with this file that a person begins here.
    let nova = nova_of(&mut store, !private || folder.join("first-start").exists()).map_err(|e| e.to_string())?;
    let far = store.write(Keep::Soon, |w| tools::afar::all(w)).map_err(|e| e.to_string())?.0;
    let mut door = Local::of(&folder).and_then(|l| l.listen()).map_err(cannot)?;
    let swarm = swarm::Swarm::default();
    let moves = swarm.moves.clone();

    let is_open = store.write(Keep::Soon, |w| door::is_open(w)).map_err(|e| e.to_string())?.0;
    let (tasks, mut wanted) = mpsc::unbounded_channel();
    let host = Arc::new(Host {
        me: nova_model::Host {
            id: store.host(),
            name,
            system: std::env::consts::OS.into(),
            laptop: private || program::laptop(),
            made: if private { None } else { program::made() },
            version: env!("CARGO_PKG_VERSION").into(),
        },
        start: store.start(),
        nova,
        folder: folder.clone(),
        old: Mutex::default(),
        home: if private { Some(folder.clone()) } else { std::env::home_dir() },
        skill_site: if private {
            fs::read_to_string(folder.join("skill-port"))
                .ok()
                .and_then(|s| s.parse::<u16>().ok())
                .map(|port| format!("http://127.0.0.1:{port}"))
        } else {
            Some("https://api.github.com".into())
        },
        skills_move: Mutex::default(),
        counts: Default::default(),
        skill_words: Default::default(),
        agents,
        limits,
        starts: Semaphore::new(STARTS),
        gates: Mutex::default(),
        swarm,
        finder: Mutex::new(store.finder().map_err(|e| e.to_string())?),
        models: Mutex::default(),
        dated: Mutex::default(),
        versions: Mutex::default(),
        lately: Mutex::default(),
        mute: Mutex::default(),
        renewing: Mutex::default(),
        asks: Mutex::default(),
        core: Mutex::new(Core {
            store,
            windows: HashMap::new(),
            told: nova_link::Told::default(),
            steps: Steps::default(),
            works: Default::default(),
            prints: prints::Prints::default(),
            entered: 0,
            workers: HashMap::new(),
            receipts: HashSet::new(),
            far,
            late: vec![],
            tells: Default::default(),
            work: watch::Sender::default(),
            soon: None,
            can: HashMap::new(),
            here: HashSet::new(),
            programs: HashMap::new(),
            checks: 0,
            yours: HashMap::new(),
            devices: vec![],
            plans: vec![],
            plans_move: moves,
            plans_asked: HashMap::new(),
            others: HashMap::new(),
            early: HashMap::new(),
            freely: vec![],
            door: door::Lines::default(),
            sight: HashMap::new(),
            rested: vec![],
            opened: None,
            comes_late: false,
            leaves: false,
            untold: false,
        }),
        terminals: terminal::Terminals::default(),
        jobs: jobs::Jobs::default(),
        titles: Mutex::default(),
        tasks,
        grown: Notify::new(),
        deleted: Notify::new(),
        still_there: Mutex::default(),
        tools,
        passes: tools::Passes::default(),
        hands: tools::Hands::default(),
        logs: Mutex::default(),
        prices: Mutex::default(),
        accounts: Mutex::default(),
        lends: windows::Lends::default(),
        answers: Notify::new(),
        moves: tools::moves::Moves::default(),
        afar: Notify::new(),
        has_afar: AtomicBool::new(false),
        may_serve: AtomicBool::new(false),
        used: Mutex::default(),
        changes: changes::Changes::new(&folder, private),
        copying: Mutex::default(),
        wanted: watch::Sender::new(false),
        newest: Default::default(),
        ready: watch::Sender::default(),
        short: AtomicBool::new(false),
        left: Notify::new(),
        gone: Default::default(),
        stops: AtomicBool::new(false),
        control: decisions::Control::default(),
        inbox: brain::Inbox::open(&folder),
        letters: wrote::Letters::default(),
        routine: Notify::new(),
        unused: Default::default(),
        routines_at: AtomicI64::new(0),
        loops: Default::default(),
        broke: Default::default(),
        door: watch::Sender::new(is_open),
        brought: door::Brought::default(),
        looked_at: Notify::new(),
        leaving: Notify::new(),
        takes: takes::Seen::default(),
        holding: left::Holding::default(),
        servers: servers::Servers::new(keys, limits.servers),
        passwords: passwords::Asked::default(),
        swaps: tokio::sync::Mutex::default(),
        swaps_seen: Mutex::default(),
        outside: other.as_ref().and_then(|door| door.outside()),
        errands: AtomicBool::new(true),
        _lock: lock,
    });
    let mut running = JoinSet::new();
    {
        let host = host.clone();
        running.spawn(async move { host.those_before_are_gone().await });
    }
    host.clean_plugins();
    host.settle_skills();
    host.settle_swaps();
    host.write(Keep::Soon, counts::begins).map_err(|e| e.to_string())?;
    host.programs();
    host.core().read_devices();
    host.core().read_plans();
    // Before anyone looks: what was cut off says so, and what waits goes on.
    host.pick_up(there::before(&host.folder)).map_err(|e| e.to_string())?;
    there::says(&host.folder);

    servers::cut(&host);
    awake::tells(&host);

    running.spawn(loops::keeps(host.clone(), "saved words", save_words));
    running.spawn(loops::keeps(host.clone(), "steps", tell_steps));
    running.spawn(loops::keeps(host.clone(), "cleaning up", clear_away));
    running.spawn(loops::keeps(host.clone(), "old files", tidy::keep));
    running.spawn(loops::keeps(host.clone(), "background commands", jobs::keep));
    running.spawn(loops::keeps(host.clone(), "updates", updates::keep));
    running.spawn(loops::keeps(host.clone(), "staying awake", awake::keep));
    running.spawn(loops::keeps(host.clone(), "memory", holds::keep));
    running.spawn(loops::keeps(host.clone(), "being there", there::keep));
    running.spawn(loops::keeps(host.clone(), "the library", library::fill));
    running.spawn(loops::keeps(host.clone(), "letters", brain::keep));
    running.spawn(loops::keeps(host.clone(), "meetings", brain::hears));
    running.spawn(loops::keeps(host.clone(), "sending", wrote::sends));
    running.spawn(brain::sorts_old(host.clone()));
    running.spawn(health::whose_plans(host.clone()));
    running.spawn(loops::keeps(host.clone(), "helpers from before", batches::from_before));
    outside.push(Arc::new(decisions::Mailbox::new(Arc::downgrade(&host), limits.mail)));
    for which in decisions::SERVICES {
        outside.push(Arc::new(decisions::Service::new(Arc::downgrade(&host), limits.mail, which)));
    }
    crate::lock(&host.control.sources).clone_from(&outside);
    running.spawn(loops::keeps(host.clone(), "questions", decisions::errands));
    running.spawn(loops::keeps(host.clone(), "routines", routines::keep));
    running.spawn(loops::keeps(host.clone(), "tidying", unused::keep));
    running.spawn(loops::keeps(host.clone(), "helpers", swarm::keep));
    running.spawn(loops::keeps(host.clone(), "helpers elsewhere", tools::afar::keep));
    running.spawn(loops::keeps(host.clone(), "sessions that go elsewhere", tools::moves::keep));
    running.spawn(loops::keeps(host.clone(), "connections", servers::keep));
    running.spawn(loops::keeps(host.clone(), "the load", load::tell));
    running.spawn(loops::keeps(host.clone(), "usage", logs::keep));
    running.spawn(loops::keeps(host.clone(), "signing out", signed::leaves));
    running.spawn(loops::keeps(host.clone(), "the door for programs", door::keep));
    running.spawn(loops::keeps(host.clone(), "files of programs", door::clears));
    running.spawn(loops::keeps(host.clone(), "skills put aside", skills::gone::keep));
    for source in outside {
        let name = format!("news of {}", source.name());
        running.spawn(loops::keeps(host.clone(), name, move |host| decisions::watch(host, source.clone())));
    }
    // An accept can already have taken a connection when another door or a worker wakes up.
    let (give, mut windows) = mpsc::channel(8);
    if let Some(mut other) = other {
        other.logs_to(Arc::new(log::says));
        let give = give.clone();
        running.spawn(async move {
            let why = loop {
                match other.admit().await {
                    Ok(stream) => {
                        if give.send((stream, false)).await.is_err() {
                            return;
                        }
                    }
                    Err(why) => break why,
                }
            };
            log::says(&format!("Other computers can't connect until Nova restarts: {why}."));
        });
    }
    running.spawn(async move {
        let mut well = true;
        loop {
            match door.admit().await {
                Ok(stream) => {
                    well = true;
                    if give.send((stream, true)).await.is_err() {
                        break;
                    }
                }
                Err(why) => {
                    if std::mem::take(&mut well) {
                        log::says(&format!("Nova's windows can't connect right now: {why}."));
                    }
                    sleep(Duration::from_millis(100)).await;
                }
            }
        }
    });
    loop {
        tokio::select! {
            Some((stream, near)) = windows.recv() => drop(running.spawn(serve(host.clone(), stream, near))),
            Some(task) = wanted.recv() => drop(running.spawn(task)),
            Some(_) = running.join_next() => {}
            () = host.left.notified() => {
                // The last words to the windows get a moment to arrive.
                tokio::join!(sleep(Duration::from_millis(50)), host.terminals.finish());
                // One that makes room for the next version is back in a moment, so that says no goodbye.
                if host.stops.load(Ordering::Relaxed)
                    && let Some(outside) = &host.outside
                {
                    outside.leaves();
                    sleep(Duration::from_millis(50)).await;
                }
                return Ok(());
            }
        }
    }
}

fn tell_of_damage(store: &mut Store) -> nova_store::Result<()> {
    let Some(aside) = store.aside().map(|p| p.display().to_string()) else { return Ok(()) };
    store.write(Keep::Disk, |w| {
        let title = "Nova couldn't read its data and started fresh";
        let why = format!("The old file was damaged. It wasn't changed and is now at {aside}");
        let mut it = Decision::new(DecisionId::new(), "nova", title, why, w.now);
        it.choices = vec![Way::new("All right", Does::Back)];
        w.put_decision(it)
    })?;
    Ok(())
}

/// The main agent of this host. It is made at the first start, always under the same id. With `first` a person begins here:
/// the check of each agent's own maker decides, and where one has none it asks. The first page offers another choice once.
/// Whoever worked here before keeps what holds, also when they never chose it.
fn nova_of(store: &mut Store, first: bool) -> nova_store::Result<ThingId> {
    let id = ThingId(Uuid::new_v5(&store.host().0, b"nova"));
    store.write(Keep::Disk, |w| {
        if w.row(id.0)?.is_some() {
            return health::shows_differs(w, id);
        }
        if first {
            health::let_agents(w, nova_model::Rights::Auto)?;
        }
        // A project that is not there: it is in no list.
        let nova = Thing::new(id, WorkspaceId(id.0), Kind::Thread { pick: None }, "Nova".into(), w.now);
        w.put_thing(Thing { renews: true, asks_may: first, ..nova })
    })?;
    Ok(id)
}

/// Auto and one offer since 28 December. Before, a new store asked before commands and a page of its own said so.
#[test]
fn who_begins_has_auto_and_one_offer_and_who_worked_here_keeps_what_holds() {
    use nova_model::Rights;
    let folder = tempfile::tempdir().expect("a folder");
    let open = |name: &str| Store::open(&folder.path().join(name)).expect("a store");
    let holds = |store: &mut Store, nova| {
        let all = store.write(Keep::Soon, |w| Ok((health::rights(w)?, w.thing(nova)?.is_some_and(|it| it.asks_may))));
        all.expect("what holds").0
    };

    let mut new = open("new.db");
    let nova = nova_of(&mut new, true).expect("a first start");
    assert_eq!(holds(&mut new, nova), (Rights::Auto, true));
    drop(new);
    let mut again = open("new.db");
    nova_of(&mut again, true).expect("a second start");
    assert_eq!(holds(&mut again, nova), (Rights::Auto, true), "nobody has chosen or said anything yet");
    // What they choose is not written over, and nothing is offered again.
    let chooses = |w: &mut Write| {
        health::let_agents(w, Rights::All)?;
        health::may_is_known(w, nova)
    };
    again.write(Keep::Disk, chooses).expect("a choice");
    nova_of(&mut again, true).expect("a third start");
    assert_eq!(holds(&mut again, nova), (Rights::All, false));

    // From older versions: one wrote nothing at its first start, and agents worked without asking. The next one asked.
    for chose in [None, Some(Rights::Asks)] {
        let name = format!("old-{}.db", chose.is_some());
        let mut old = open(&name);
        let nova = nova_of(&mut old, false).expect("an old start");
        if let Some(rights) = chose {
            old.write(Keep::Disk, |w| health::let_agents(w, rights)).expect("what it wrote");
        }
        drop(old);
        let mut old = open(&name);
        nova_of(&mut old, true).expect("the first start of this version");
        assert_eq!(holds(&mut old, nova), (chose.unwrap_or(Rights::All), false));
    }
}

/// So long words that stream may be in the small file alone.
const ALONE: Duration = Duration::from_secs(10);

/// Puts streamed words into their rows now and then while there are any, and right behind the last ones. Does nothing at rest.
async fn save_words(host: Arc<Host>) {
    loop {
        host.grown.notified().await;
        let until = Instant::now() + ALONE;
        loop {
            sleep(Duration::from_secs(1)).await;
            let mut core = host.core();
            if !core.store.grows() || Instant::now() >= until {
                // What cannot be saved now stays beside them and is tried again with the next words.
                let _ = core.store.save_words();
                break;
            }
        }
    }
}

/// The steps of all helpers together reach the windows four times a second at most.
const STEPS: Duration = Duration::from_millis(250);

/// Tells the steps that were held back, and does nothing while there are none.
async fn tell_steps(host: Arc<Host>) {
    let more = host.core().steps.more.clone();
    loop {
        more.notified().await;
        loop {
            let left = {
                let mut core = host.core();
                // Others may have told them while this slept, and then the next ones have their own time.
                let left = core.steps.told.map_or(Duration::ZERO, |told| STEPS.saturating_sub(told.elapsed()));
                if left.is_zero() || core.steps.held.is_empty() {
                    core.tell_held(vec![]);
                    break;
                }
                left
            };
            sleep(left).await;
        }
    }
}

/// After so many steps the log is moved into the file. More often is no quicker, and then others wait for the disk.
const EVERY: u64 = 8;

/// Takes what was deleted out of the file, a little at a time, so that everybody else gets their turn in between.
async fn clear_away(host: Arc<Host>) {
    let mut step = 0;
    loop {
        step = (step + 1) % EVERY;
        while !host.leaves_old() {
            sleep(Duration::from_secs(2)).await;
        }
        let began = Instant::now();
        // The step is over before the pause begins: the lock is not held.
        let (more, read) = {
            let store = &mut host.core().store;
            (store.clear(), store.is_read())
        };
        if step == 0 {
            let moves = host.core().store.moves();
            let _ = tokio::task::spawn_blocking(moves).await;
        }
        match more {
            // Whoever reads there is through with it soon.
            Ok(true) if read => sleep(Duration::from_secs(1)).await,
            Ok(true) => sleep(began.elapsed().max(Duration::from_millis(2))).await,
            Ok(false) => {
                let own = host.clone();
                let clears = move || {
                    let there = |it| own.write(Keep::Soon, |w| w.thing(it)).map_or(true, |it| it.is_some());
                    tools::long::clear(&own.folder, there);
                };
                let _ = spawn_blocking(clears).await;
                host.deleted.notified().await;
            }
            // A full disk, say. It is only about space, so it can wait.
            Err(_) => sleep(Duration::from_secs(60)).await,
        }
    }
}

/// One window, from hello to goodbye. `near`: it is on this computer and of the same person.
async fn serve(host: Arc<Host>, Accepted { stream, thread, who, active }: Accepted, near: bool) {
    // The door calls it a thread; it is the invitation that this key came in with.
    let device = who.filter(|_| thread.is_none());
    let guest = thread.map(|t| (PersonId(t.0), guest::Shut::default()));
    let stream = if let Some((_, shut)) = &guest { shut.gate(stream) } else { stream };
    let (mut ear, line, send) = nova_link::open(stream);
    let id = {
        let mut core = host.core();
        core.entered += 1;
        core.entered
    };
    {
        let mut send = pin!(send);
        tokio::select! {
            _ = &mut send => {}
            () = first(&host, id, &mut ear, &line, (guest, device.clone()), &active, near) => {
                line.end(None);
                let _ = send.await;
            }
        }
    }
    {
        let mut core = host.core();
        let was = core.windows.remove(&id);
        was.iter().flat_map(|it| &it.open).for_each(|it| core.sees(*it, host.limits.idle));
        core.not_soon(id);
        // Nobody knows what the person used there.
        core.untold |= was.as_ref().is_some_and(|it| it.shows() && !it.tells_uses);
        // What waited for the person there still says so.
        core.yours.retain(|_, it| it.window != id);
        if let Some(device) = was.and_then(|w| w.device) {
            core.device(&device, None);
        }
    }
    host.left(id);
    host.hands.window_gone(id);
    host.lent(id, vec![]);
    host.lends.forget(id);
    host.passwords.window_gone(id);
    host.ready.send_modify(|_| {});
    // A pipe forgets what was not read yet when it closes, so the last words get a moment to arrive.
    let _ = timeout(Duration::from_secs(2), async { while ear.frame().await.is_ok() {} }).await;
}

/// Somebody else, or one of the owner's other devices. Neither: a window on this computer.
type From = (Option<(PersonId, guest::Shut)>, Option<String>);

/// The first word says what this line is for.
async fn first(
    host: &Arc<Host>,
    id: u64,
    ear: &mut Ear,
    line: &Line,
    from: From,
    active: &(dyn Fn() -> bool + Send + Sync),
    near: bool,
) {
    let Ok(Ok(first)) = timeout(HELLO, ear.frame()).await else { return };
    if near && let Ok(room) = serde_json::from_slice::<MakeRoom>(&first) {
        return host.asked_to_leave(room, ear, line).await;
    }
    // Another computer of the same person.
    if !near && from.0.is_none() && from.1.is_some() {
        if let Ok(request) = serde_json::from_slice::<nova_model::servers::Across>(&first) {
            return host.serve_tools(request, ear, line, active).await;
        }
        if let Ok(what) = serde_json::from_slice::<nova_model::carry::Carry>(&first) {
            return host.serves_carry(what, ear, line, active).await;
        }
        if let Some(device) = &from.1
            && let Ok(what) = serde_json::from_slice::<nova_model::passwords::Passwords>(&first)
        {
            return host.serves_passwords(what, device, ear, line, active).await;
        }
        if let Ok(nova_model::afar::Between::Helpers(what)) = serde_json::from_slice(&first) {
            return host.serve_helpers(what, ear, line, (from.1.as_deref().unwrap_or_default(), active)).await;
        }
        // Before any question of versions, so that two that no longer understand each other still get to the same one.
        if let Ok(ask) = serde_json::from_slice::<nova_model::Newest>(&first) {
            return host.asked_for_newest(ask, ear, line, (from.1.as_deref().unwrap_or_default(), active)).await;
        }
    }
    if let Ok(hello) = serde_json::from_slice(&first) {
        listen(host, id, hello, ear, line, from, active).await;
    }
}

async fn listen(
    host: &Arc<Host>,
    id: u64,
    nova_link::Greeting::Hello { protocol, window: name, short_times, changes, leaves_out }: nova_link::Greeting,
    ear: &mut Ear,
    line: &Line,
    (guest, device): From,
    active: &(dyn Fn() -> bool + Send + Sync),
) {
    if !active() {
        return;
    }
    if protocol != PROTOCOL {
        line.end(Out::words(&Down::Bye { words: nova_model::STRANGE.into() }).ok());
        return std::future::pending().await;
    }
    let guest = match guest {
        None => None,
        Some((person, shut)) => {
            let Some(guest) = guest::enter(host, person, shut) else {
                line.end(Out::words(&Down::Bye { words: CLOSED.into() }).ok());
                return std::future::pending().await;
            };
            Some(guest)
        }
    };
    let own = Down::Welcome { protocol: PROTOCOL, host: host.me.clone(), start: host.start, nova: host.nova };
    say(line, &guest.as_ref().map_or(own, |g| g.welcome(host)));
    let person = guest.as_ref().map(|g| g.id);
    let mut window = Window {
        guest,
        line: line.clone(),
        device: None,
        small: name == nova_model::SMALL,
        command: nova_model::COMMANDS.contains(&&*name),
        came: nova_store::now(),
        watches: false,
        short_times: short_times && device.is_some() && person.is_none(),
        changes: changes && device.is_some() && person.is_none(),
        leaves_out,
        open: HashSet::new(),
        pages: vec![],
        rests: vec![],
        keeps: None,
        yours: vec![],
        tells_uses: false,
        said: 0,
        busy: false,
        offers: false,
        quiet: false,
        look: None,
    };
    window.device.clone_from(&device);
    {
        let mut core = host.core();
        core.windows.insert(id, window);
        host.inbox.named.notify_one();
        if person.is_some() {
            // The owner may have changed their mind since `enter`.
            guest::look_again(&mut core);
        }
        if let Some(device) = &device {
            core.device(device, Some(&name));
        }
    }
    host.control.look_again();
    let mut opened = false;
    while let Ok(words) = ear.frame().await {
        // What this version has no words for asks for nothing that it could do.
        let Ok(up) = serde_json::from_slice(&words) else { continue };
        if !active() {
            return;
        }
        if let Some(device) = &device {
            host.core().device_said(device);
        }
        // Asked right behind a talk it is only about that: whether the list is there has a question behind the list.
        if std::mem::replace(&mut opened, matches!(up, Up::Open { .. }))
            && let Up::Get { id, get: Get::Older { thing, before: 0, count: 0, .. } } = up
            && thing.0.is_nil()
        {
            say_ahead(line, &Down::Got { id, got: Ok(Got::Older { items: vec![], older: false }) });
            continue;
        }
        let watches = matches!(up, Up::Watch { .. });
        if watches {
            line.listed().await;
        }
        if person.is_none_or(|who| guest::pass(host, id, who, line, &up))
            && let Err(e) = host.hear(id, line, up, person.is_some()).await
        {
            line.end(Out::words(&Down::Bye { words: e.to_string() }).ok());
            return std::future::pending().await;
        }
        if watches {
            host.hands_newest(Some(id));
        }
        line.room().await;
    }
}

/// Why a file of this computer does not go to another one.
fn unread(e: std::io::Error) -> No {
    match e.kind() {
        std::io::ErrorKind::NotFound => no(NoCode::Missing, "The file no longer exists."),
        std::io::ErrorKind::PermissionDenied => no(NoCode::Failed, "Nova doesn't have permission to read this file."),
        std::io::ErrorKind::IsADirectory => no(NoCode::Failed, "This is a folder on another computer."),
        _ => no(NoCode::Failed, format!("Couldn't read the file: {e}")),
    }
}

fn failed(e: nova_store::Error) -> No {
    no(NoCode::Failed, e.to_string())
}

fn say(line: &Line, words: &impl serde::Serialize) {
    put(line, Out::words(words));
}

/// The same for what a person asked for, or watches now: it does not wait behind a long list. Never for a row, for what
/// says that something is done, or for the answer to the question behind the list: heard before a part of it they would
/// say that the window has what it lacks.
fn say_ahead(line: &Line, words: &Down) {
    put(line, Out::words(words).map(Out::ahead));
}

/// That it did not go says nothing about any row. A clash does: that it is there already.
fn say_done(line: &Line, id: nova_model::ActId, outcome: Outcome) {
    let ahead = matches!(&outcome, Outcome::No(no) if no.code != NoCode::Clash);
    let done = Down::Done { id, outcome };
    if ahead { say_ahead(line, &done) } else { say(line, &done) }
}

fn put(line: &Line, out: std::io::Result<Out>) {
    match out {
        Ok(out) => line.send(out),
        // The limits in `acts` and `turn` are there so that this never happens. If it does, it must not be in silence.
        Err(_) => {
            let words = "Something here is too large to show. Nothing is lost.";
            line.end(Out::words(&Down::Bye { words: words.into() }).ok());
        }
    }
}

/// How many rows go in one frame.
const BATCH: usize = 200;

/// Nothing goes past a list of one frame: nobody waits for that, and whoever hears words knows whose they are.
fn say_rows(line: &Line, since: Rev, rev: Rev, rows: Vec<Row>, anew: bool) {
    let put = if rows.len() > BATCH { Line::part } else { Line::send };
    say_parts(line, put, since, rev, rows, anew);
}

/// In as many frames as it takes. Only the last one can say that everything up to `rev` is there; after a break before
/// it the window asks from where it did, and says what it has of this.
fn say_parts(line: &Line, put: fn(&Line, Out), since: Rev, rev: Rev, mut rows: Vec<Row>, mut anew: bool) {
    if rows.len() > 3 * BATCH {
        // Moving every tail copies more than the whole list above three frames, all under the store lock.
        let mut left = rows.into_iter();
        while left.len() > BATCH {
            // Keep the last two frames balanced. A short connection can still deliver the first of them.
            let take = left.len().div_ceil(2).min(BATCH);
            say_parts(line, put, since, since, left.by_ref().take(take).collect(), anew);
            anew = false;
        }
        return say_parts(line, put, since, rev, left.collect(), anew);
    }
    if rows.len() <= BATCH {
        let all = Down::Rows { rev, rows, anew };
        match Out::words(&all) {
            Ok(out) => return put(line, out),
            Err(_) => match all {
                Down::Rows { rows: too_many, .. } if too_many.len() > 1 => rows = too_many,
                one => return say(line, &one),
            },
        }
    }
    let rest = rows.split_off(rows.len().div_ceil(2).min(BATCH));
    say_parts(line, put, since, since, rows, anew);
    say_parts(line, put, since, rev, rest, false);
}

/// For a window that has nothing yet and waits for a long list: the newest sessions and their projects, which stand at its
/// end. They come again in their place. Until then their `rev` is 0, so that no window, an older one either, counts them
/// as a part of the list that it has, and each later word about them replaces them.
fn newest(rows: &[Row]) -> Vec<Row> {
    let mut all: Vec<&Thing> = rows
        .iter()
        .filter_map(|row| if let Row::Thing(it) = row { Some(it) } else { None })
        .filter(|it| it.is_thread() && !it.settled && !it.inside)
        .collect();
    all.sort_unstable_by_key(|it| (std::cmp::Reverse(it.touched), it.id));
    all.truncate(40);
    let projects: HashSet<_> = all.iter().map(|it| it.workspace).collect();
    let projects = rows.iter().filter_map(|row| match row {
        Row::Workspace(it) if projects.contains(&it.id) => {
            Some(Row::Workspace(nova_model::Workspace { rev: 0, ..it.clone() }))
        }
        _ => None,
    });
    projects.chain(all.into_iter().map(|it| Row::Thing(Thing { rev: 0, ..it.clone() }))).collect()
}

#[tokio::test]
async fn a_long_list_keeps_its_frame_boundaries_order_and_revision() {
    let (host, window) = tokio::io::duplex(4096);
    let (_from, line, send) = nova_link::open(Box::new(host));
    let (mut ear, _back, _send) = nova_link::open(Box::new(window));
    let writer = tokio::spawn(send);
    let before = std::time::Instant::now();
    // A 201-row tail must still be split in half so that a reconnect can make progress.
    let long = [vec![200; 24], vec![101, 100]].concat();
    let year = [vec![200; 99], vec![101, 100]].concat();
    for (n, new, frames) in [
        (0_usize, true, &[0][..]),
        (200, false, &[200]),
        (201, true, &[101, 100]),
        (600, false, &[200, 200, 200]),
        (601, true, &[200, 200, 101, 100]),
        (5001, false, &long),
        (20_001, true, &year),
    ] {
        let row = |i| Row::Unknown(serde_json::json!({"future": i}));
        let since = if new { 0 } else { 15 };
        let start = std::time::Instant::now();
        say_rows(&line, since, 22, (0..n).map(row).collect(), new);
        eprintln!("{n} rows of {} bytes in {:?}", std::mem::size_of::<Row>(), start.elapsed());
        let mut seen = 0;
        for &count in frames {
            let reply = tokio::time::timeout(std::time::Duration::from_secs(5), ear.next::<Down>()).await;
            let Down::Rows { rev, rows, anew } = reply.expect("next frame").expect("read it") else {
                panic!("expected a list");
            };
            assert_eq!(anew, new && seen == 0);
            assert_eq!(rows.len(), count);
            for it in rows {
                let Row::Unknown(value) = it else { panic!("a different row") };
                assert_eq!(value["future"], seen);
                seen += 1;
            }
            assert_eq!(rev, if seen == n { 22 } else { since });
        }
        assert_eq!(seen, n);
    }
    eprintln!("all rows and checks in {:?}", before.elapsed());
    writer.abort();
}

#[tokio::test]
async fn large_drafts_keep_their_frame_sizes_across_the_send_limit() {
    let (host, window) = tokio::io::duplex(64 << 10);
    let (_from, line, send) = nova_link::open(Box::new(host));
    let (mut ear, _back, _send) = nova_link::open(Box::new(window));
    let writer = tokio::spawn(send);
    for size in [60_000, 90_000] {
        let rows = (1..=201)
            .map(|rev| {
                Row::Draft(nova_model::Draft {
                    id: nova_model::DraftId::new(),
                    rev,
                    thing: ThingId::new(),
                    on: "home".into(),
                    text: "x".repeat(size),
                    at: 1,
                })
            })
            .collect();
        say_rows(&line, 0, 201, rows, false);
        for (first, count) in [(1, 101), (102, 100)] {
            let frame = tokio::time::timeout(Duration::from_secs(10), ear.frame()).await.unwrap().unwrap();
            if size == 60_000 {
                assert!(frame.len() < 8 << 20, "the window must get a whole frame before the line breaks");
            }
            let Down::Rows { rev, rows, anew } = serde_json::from_slice(&frame).unwrap() else {
                panic!("expected drafts");
            };
            assert_eq!(rows.len(), count);
            assert_eq!(rev, if first == 1 { 0 } else { 201 });
            assert!(!anew);
            for (i, row) in rows.into_iter().enumerate() {
                let Row::Draft(draft) = row else { panic!("a different row") };
                assert_eq!(draft.rev, first + i as u64);
                assert_eq!(draft.text.len(), size);
            }
        }
    }
    writer.abort();
}

/// How many of these go into one frame.
fn that_fit(items: &[Item], most: usize) -> usize {
    let mut size = 0;
    let fits = items.iter().take_while(|i| {
        size += words::size(i);
        size < most
    });
    fits.count().max(1).min(items.len())
}

impl Host {
    /// Never within `write`: that holds it, and this would wait for ever, and all of Nova with it.
    #[track_caller]
    fn core(&self) -> MutexGuard<'_, Core> {
        debug_assert!(!WRITES.get(), "the core is held here already, by `write`");
        lock(&self.core)
    }

    /// Looks whenever something may have changed, until there is something to say. Nobody polls. What happens during a
    /// look is not missed: tokio promises that for `notify_waiters`, which is all that `answers` is told with.
    async fn once<T>(&self, mut look: impl FnMut() -> Option<T>) -> T {
        loop {
            let news = self.answers.notified();
            if let Some(come) = look() {
                return come;
            }
            news.await;
        }
    }

    /// For whoever looks for words: what was said until now is in the index.
    fn searches(&self) -> MutexGuard<'_, Finder> {
        self.core().indexes(1);
        lock(&self.finder)
    }

    /// Its own way into the file. Nobody waits for the engine meanwhile, and the engine for nobody.
    fn finds(&self) -> nova_store::Result<Finder> {
        let file = self.core().store.file().to_owned();
        Finder::open(&file)
    }

    /// Changes something and tells the windows. What the file did not take stands in the log, also when nobody asks.
    #[track_caller]
    fn write<T>(
        self: &Arc<Self>,
        keep: Keep,
        change: impl FnOnce(&mut Write) -> nova_store::Result<T>,
    ) -> nova_store::Result<T> {
        self.write_then(keep, change, |_| {})
    }

    /// The same, and `then` once it is kept, before anybody can change anything else.
    #[track_caller]
    fn write_then<T>(
        self: &Arc<Self>,
        keep: Keep,
        change: impl FnOnce(&mut Write) -> nova_store::Result<T>,
        then: impl FnOnce(&T),
    ) -> nova_store::Result<T> {
        // Within the closure below this would be the closure's own place.
        let at = std::panic::Location::caller();
        let mut core = self.core();
        let writes = Writes::begin();
        let done = core.store.write(keep, change);
        drop(writes);
        let (value, news) = done.inspect_err(|e| {
            if let Some(why) = e.fault() {
                // On a full disk the log takes nothing either.
                _ = std::io::Write::write_fmt(&mut std::io::stderr(), format_args!("not written, {at}: {why}\n"));
            }
        })?;
        then(&value);
        self.after(&mut core, news);
        Ok(value)
    }

    /// More words for an item that streams. Gives how long it is now, or nothing when it does not stream.
    fn grow(&self, thing: ThingId, item: ItemId, more: &str) -> nova_store::Result<Option<usize>> {
        let mut core = self.core();
        let Some(at) = core.store.grow(item, more)? else { return Ok(None) };
        #[cfg(feature = "pretend")]
        if let Some(record) = WRITTEN.get() {
            record(Written::Word(item, at));
        }
        let place = core.store.place(item).unwrap_or(0);
        let to = |w: &Window| w.open.contains(&thing) && w.guest.as_ref().is_none_or(|g| g.sees(thing, place));
        core.send(&Down::Grow { thing, item, at, text: more.into() }, to);
        self.grown.notify_one();
        Ok(Some(at as usize + more.len()))
    }

    async fn hear(self: &Arc<Self>, id: u64, line: &Line, up: Up, guest: bool) -> nova_store::Result<()> {
        match up {
            Up::Watch { since } => {
                // Before the lock: whoever has the jobs may wait for it.
                let jobs = self.all_jobs();
                // Held until this window watches: what waits for the person cannot change unheard in between.
                let waits = self.inbox.waits();
                let core = &mut *self.core();
                let Some(window) = core.windows.get_mut(&id) else { return Ok(()) };
                // A guest's numbers are only good for one connection, and there is little to say again.
                // Who has only the newest begins again: from 0 nobody hears what was deleted since.
                let half = if guest { None } else { core.store.half(since).filter(|it| it.rev > 0) };
                let since = if guest { 0 } else { core.store.from(since)? };
                let mut rows = core.store.rows(half.map_or(since, |it| it.rev.max(since)))?;
                let mut rev = core.store.rev();
                if let Some(guest) = &mut window.guest {
                    (rev, rows) = guest.rows(&rows);
                }
                let mut anew = since == 0 && half.is_none();
                // One of a single part has them all at once.
                if anew && !guest && rows.len() > BATCH {
                    say_rows(line, since, since, newest(&rows), true);
                    anew = false;
                }
                say_rows(line, since, rev, rows, anew);
                window.watches = true;
                if window.changes {
                    core.told.forget();
                }
                if !guest {
                    // While nobody was there it looked seldom.
                    self.look_at_jobs();
                    say(line, &Down::Devices(core.devices.clone()));
                    say(line, &Down::Plans(core.plans.clone()));
                    say(line, &Down::Jobs(jobs));
                    say(line, &Down::Waits(waits.clone()));
                    say(line, &Down::Signed(core.store.write(Keep::Soon, |w| signed::kept(w))?.0));
                    say(line, &Down::Rights(core.store.write(Keep::Soon, |w| health::rights(w))?.0));
                    say(line, &Down::Freely(core.freely.clone()));
                    say(line, &Down::Door(core.the_door()?));
                    say(line, &Down::Clock(nova_store::now()));
                    core.says_unheard();
                    // A routine can wait for a window.
                    self.routine.notify_one();
                }
            }
            Up::Open { thing, since, last } => {
                let core = &mut *self.core();
                // The heading must catch up before an owner sees the command already running below it.
                if !guest && core.steps.held.iter().any(|r| matches!(r, Row::Thing(t) if t.id == thing)) {
                    core.tell_held(vec![]);
                }
                let Some(window) = core.windows.get_mut(&id) else { return Ok(()) };
                let half = if guest { None } else { core.store.half(since) };
                let tail = since.and_then(|it| it.tail);
                let since = if guest { 0 } else { core.store.from(since)? };
                if window.guest.as_ref().is_some_and(|g| g.grant.cutoff(thing).is_none()) {
                    say_ahead(line, &Down::NotOpen { thing, no: guest::forbidden() });
                    return Ok(());
                }
                let mut anew = since == 0 && half.is_none();
                let mut items = match core.store.open_from(thing, since, half, tail, last) {
                    Ok(items) => items,
                    Err(e) => {
                        say_ahead(line, &Down::NotOpen { thing, no: failed(e) });
                        return Ok(());
                    }
                };
                let mut end = core.store.rev();
                if let Some(guest) = &mut window.guest {
                    (end, items) = guest.items(items);
                }
                if window.quiet {
                    items.iter_mut().for_each(prints::hush);
                }
                // Of the page: what stands apart from it does not count.
                let older = Some(items.last().is_some_and(|i| i.n > u64::from(last.max(1))));
                loop {
                    let rest = items.split_off(that_fit(&items, PART));
                    // Only the last part can say that everything up to now is there.
                    let rev = if rest.is_empty() { end } else { since };
                    say_ahead(line, &Down::Items { thing, rev, items, older, anew });
                    anew = false;
                    items = rest;
                    if items.is_empty() {
                        break;
                    }
                }
                window.open.insert(thing);
                core.sees(thing, self.limits.idle);
                if !guest {
                    self.notes_branch(thing);
                }
            }
            Up::Close { thing } => {
                let core = &mut *self.core();
                if core.windows.get_mut(&id).is_some_and(|it| it.open.remove(&thing)) {
                    core.sees(thing, self.limits.idle);
                }
                self.ready.send_modify(|_| {});
            }
            Up::Do(it)
                if matches!(
                    it.act,
                    Act::Changes(_) | Act::AddSkill { .. } | Act::RemoveSkill { .. } | Act::BringSkill { .. }
                ) =>
            {
                self.do_changes(it, line.clone())
            }
            Up::Do(it) if matches!(it.act, Act::Room(nova_model::rooms::DoRoom::Share { .. })) => {
                self.share(it, line.clone())
            }
            Up::Do(it) if matches!(it.act, Act::Door(_)) => {
                let outcome = self.do_door(&it, id);
                say(line, &Down::Done { id: it.id, outcome });
            }
            // A long log is read beside everything else. It is of this computer, so only who sits here brings it.
            Up::Do(it) if matches!(it.act, Act::Bring { .. }) => {
                let here = |w: &Window| w.guest.is_none() && w.device.is_none() && !w.command;
                let here = self.core().windows.get(&id).is_some_and(here);
                let (host, line) = (self.clone(), line.clone());
                spawn_blocking(move || say_done(&line, it.id, host.act(&it, here, None)));
            }
            // So is a long talk.
            Up::Do(it) if matches!(it.act, Act::Fork { .. }) => {
                let (host, line) = (self.clone(), line.clone());
                spawn_blocking(move || say_done(&line, it.id, host.act(&it, true, None)));
            }
            // What lies in a copy is counted first. Whatever this window says next comes after it.
            Up::Do(it) if matches!(it.act, Act::InCopy { on: false, .. } | Act::Move { .. }) => {
                let (host, line) = (self.clone(), line.clone());
                _ = spawn_blocking(move || say_done(&line, it.id, host.act(&it, true, None))).await;
            }
            Up::Do(it) => {
                let from_afar = self.core().windows.get(&id).is_some_and(|w| w.device.is_some());
                if from_afar
                    && let Err(nova_store::Error::No(no)) =
                        self.write(Keep::Soon, |w| tools::afar::is_given_here(w, &self.me, &it.act))
                {
                    say_done(line, it.id, Outcome::No(no));
                    return Ok(());
                }
                if let (Act::Say { .. }, Some(window)) = (&it.act, self.core().windows.get_mut(&id)) {
                    window.said = nova_store::now();
                }
                let there = acts::there(&it.act).await;
                let outcome = self.act(&it, there, None);
                say_done(line, it.id, outcome);
            }
            Up::Get { id, get: Get::Changes(ask) } => self.see(id, ask, line.clone()),
            Up::Get { id: ask, get } => self.get(ask, get, line, id),
            Up::Terminal { thing, up } => self.terminal(id, line, thing, up),
            Up::Pages(pages) => {
                if let Some(window) = self.core().windows.get_mut(&id) {
                    window.pages = pages;
                }
                self.answers.notify_waiters();
            }
            Up::Keeps(keeps) => self.kept(id, keeps),
            Up::Rests(rests) => {
                if let Some(window) = self.core().windows.get_mut(&id) {
                    window.rests = rests;
                }
            }
            Up::Yours(all) => {
                if let Some(window) = self.core().windows.get_mut(&id) {
                    window.yours = all.iter().map(|it| it.page).collect();
                }
                self.waits_for_you(id, all)
            }
            Up::Lent(lent) => {
                self.lent(id, lent);
                self.answers.notify_waiters();
            }
            Up::Paged { answer: nova_model::PageAnswer { tells: Some(it), .. }, .. } => self.signs_in_still(id, it),
            Up::Paged { id: ask, answer } => self.hands.came(id, ask, answer),
            Up::Busy(busy) => {
                if let Some(window) = self.core().windows.get_mut(&id) {
                    window.busy = busy;
                }
                if busy {
                    self.looked_at.notify_one();
                }
            }
            Up::Offers(offers) => self.core().windows.get_mut(&id).into_iter().for_each(|it| it.offers = offers),
            Up::Soon(soon) => self.soon(id, soon),
            Up::Uses(uses) => self.used_in(id, &uses),
            Up::Newest(far) => self.heard_newest(id, far),
            Up::Prints(prints) => self.core().windows.get_mut(&id).into_iter().for_each(|it| it.quiet = !prints),
            Up::Hello { .. } => {}
        }
        Ok(())
    }

    /// Somebody writes in a tab of this window that has no thread yet, or in a session whose agent has gone, or nobody does
    /// any more.
    fn soon(self: &Arc<Self>, window: u64, soon: Option<Soon>) {
        let Some(soon) = soon else { return self.core().not_soon(window) };
        // Between the old account and the new one a program would begin with neither. And with a plan that is used up the
        // message waits, so its program would, too.
        let out = self.is_out(&soon.pick.agent) || self.at_its_limit(&soon.pick);
        let core = &mut *self.core();
        let unseen = |a: &Arc<dyn Agent>| a.name() == soon.pick.agent && a.waits_unseen() && a.hears_anew();
        // Its message can have been quicker.
        let begins = match core.store.write(Keep::Soon, |w| turn::comes_back(w, &soon)) {
            Ok((None, _)) => self.agents.iter().any(unseen),
            // Where memory is short a program is there for who sends, and not for who may.
            Ok((Some(back), _)) => back && !self.is_short(),
            Err(_) => false,
        } && !out;
        let other = |(at, it): &&(u64, Soon)| if begins { it.thing != soon.thing } else { *at == window };
        if let Some(window) = core.soon.as_ref().filter(other).map(|(at, _)| *at) {
            core.not_soon(window);
        }
        if !begins {
            return;
        }
        core.soon = Some((window, soon.clone()));
        if core.workers.contains_key(&soon.thing) {
            return self.order(core, soon.thing, Order::Soon(soon));
        }
        core.opened.take_if(|it| *it == soon.thing);
        // Whether there is room can take a while to tell. Nobody waits for that, and the message may be here before.
        let host = self.clone();
        self.spawn(async move {
            let room = spawn_blocking(host.limits.spare).await.unwrap_or(false);
            let core = &mut *host.core();
            if room && core.soon.as_ref().is_some_and(|(at, it)| (*at, it) == (window, &soon)) {
                host.order(core, soon.thing, Order::Soon(soon));
            }
        });
    }

    /// Somebody opens an answer that nobody had seen yet, and most write then. So its agent is back while they read, and rests from
    /// there on like one that never went. Whoever goes through them with the keys starts none that they pass, and only one waits
    /// like that. It is nobody's wish yet, so where it cannot be nothing is said.
    fn brings_back(self: &Arc<Self>, soon: Soon) {
        let host = self.clone();
        self.spawn(async move {
            sleep(host.limits.passes).await;
            let agent = &soon.pick.agent;
            let out = host.is_out(agent) || host.wants_a_sign_in(&host.key_in_use(agent));
            let cannot = out || host.at_its_limit(&soon.pick) || host.is_short();
            if cannot || !host.shows(soon.thing) || !spawn_blocking(host.limits.spare).await.unwrap_or(false) {
                return;
            }
            let core = &mut *host.core();
            if core.workers.contains_key(&soon.thing) {
                return;
            }
            if let Some(other) = core.opened.replace(soon.thing).and_then(|it| core.workers.get(&it)) {
                let _ = other.send(Order::Goes(oneshot::channel().0));
            }
            host.order(core, soon.thing, Order::Soon(soon));
        });
    }

    fn act(self: &Arc<Self>, it: &Do, there: bool, guest: Option<PersonId>) -> Outcome {
        // Not noted: after an update the same act may be done.
        if matches!(it.act, Act::Unknown(_)) {
            return Outcome::No(no(NoCode::Invalid, acts::OLD));
        }
        let agent_is_here = |name: &str| self.agents.iter().any(|a| a.name() == name);
        // Before the lock: whoever looks at what runs holds these two the other way round.
        let over =
            matches!(it.act, Act::Job { thing, job, .. } | Act::KeepJob { thing, job } if !self.has_job(thing, job));
        let other = matches!(it.act, Act::Job { job, on: false, since: Some(seen), .. } if self.began_since(job, seen));
        if matches!(it.act, Act::Clear) && guest.is_none() {
            self.clear();
        }
        // Before the lock too: it takes as long as the log is long.
        let mut read = match &it.act {
            Act::Bring { .. } if there && guest.is_none() => Some(self.read_old(&it.act)),
            _ => None,
        };
        let mut forked = match it.act {
            Act::Fork { id, from } if guest.is_none() => Some(self.lays_fork(id, from)),
            _ => None,
        };
        let holds = match it.act {
            Act::InCopy { thing, on: false } | Act::Move { id: thing, .. } if guest.is_none() => {
                self.holds_changes(thing)
            }
            _ => false,
        };
        // Goes after the lock, however this ends.
        let _lies = match (&read, &forked) {
            (Some(Ok(bring::Old::Lies { at, .. })), _) => Some(bring::Lies(self.clone(), *at)),
            (_, Some(Ok(it))) => Some(bring::Lies(self.clone(), it.at)),
            _ => None,
        };
        let (mut begins, mut opened, mut signed) = (false, None, None);
        let mut core = self.core();
        if let Some(who) = guest
            && !rooms::allows(&mut core.store, who, &it.act)
        {
            return rooms::refused();
        }
        match core.store.act(it, |w| match guest {
            Some(who) => rooms::does(w, who, &it.act, self.nova, agent_is_here).map(Vec::from_iter),
            None if over => tools::refuse(NoCode::Late, "This is no longer running here."),
            None if other => tools::refuse(NoCode::Late, nova_model::BEGAN_SINCE),
            None => {
                if let Act::Batch { batch, things, does, tasks, with, at } = &it.act {
                    return batches::press(w, (*batch, things, *does), (tasks, with), *at, self.nova, agent_is_here);
                }
                if let Act::Say { thing, text, .. } = &it.act {
                    goals::wished(self, w, *thing, text)?;
                }
                match it.act {
                    Act::Seen { id } => opened = turn::news(w, id, self.limits.news)?,
                    Act::Rights(_) => health::chosen(w, it.id, None)?,
                    Act::RightsHere { thing, .. } => health::chosen(w, it.id, Some(thing))?,
                    Act::AgentMay { ref agent, .. } => health::chosen(w, it.id, Some(health::about_agent(agent)))?,
                    _ => {}
                }
                if let Act::GoOn { thing, new, on } = it.act {
                    return tools::relay::goes_on(w, self, (thing, new, on));
                }
                if let Act::GoElsewhere { thing, new, on } = it.act {
                    return tools::moves::wants(w, self, (thing, new, on));
                }
                if let Some((thing, _)) = it.act.halts()
                    && tools::moves::hurries(w, self, thing)?
                {
                    return Ok(vec![]);
                }
                if let Act::StartNow { thing, at } = it.act {
                    if let Some(at) = at {
                        return tools::relay::begins_at(w, self, thing, at);
                    }
                    if !tools::afar::is_far(w, thing)? {
                        begins = swarm::starts_now(w, thing)?;
                        return Ok(vec![]);
                    }
                }
                if matches!(it.act, Act::Bring { .. }) {
                    let Some(read) = read.take() else { return tools::refuse(NoCode::Forbidden, bring::ELSEWHERE) };
                    bring::comes(w, &it.act, read?)?;
                    return Ok(vec![]);
                }
                if let Act::SignOuts(all) = &it.act {
                    signed = signed::outs(w, self, all)?;
                    return Ok(vec![]);
                }
                if let Some(forked) = forked.take() {
                    return fork::begins(w, self, forked?).map(|()| vec![]);
                }
                tools::relay::refuses(w, &it.act)?;
                if let Act::InCopy { thing, on } = it.act {
                    return fork::works(w, self, thing, on, holds).map(|()| vec![]);
                }
                let fresh = fork::chooses(w, &it.act)?;
                let moved = match it.act {
                    Act::Move { id, workspace } => copies::moves(w, self, id, workspace, holds)?.then_some(id),
                    _ => None,
                };
                let then = acts::perform(w, &it.act, Who::Me, self.nova, there, agent_is_here)?;
                if let Some(fork) = fresh {
                    fork::says(w, self, fork)?;
                }
                if matches!(it.act, Act::Rights(_) | Act::RightsHere { .. } | Act::AgentMay { .. }) {
                    door::holds_back(w)?;
                }
                Ok(then.into_iter().chain(moved.map(|it| (it, Order::Leave))).collect())
            }
        }) {
            Ok((outcome, done)) => {
                if let Some((mut orders, news)) = done {
                    if let Act::Program { agent, .. } = &it.act {
                        self.program_chosen(&mut core, agent);
                        core.changed(agent);
                        self.forgets();
                        core.windows.values_mut().for_each(|w| w.look = None);
                    }
                    if let Act::Account(it) = &it.act {
                        self.account_done(&mut core, it);
                    }
                    if let Act::Rights(_) = it.act {
                        core.say_rights();
                    }
                    if let Some(signed) = signed {
                        core.say_signed(signed);
                        self.leaving.notify_one();
                    }
                    // A workspace without a session has no room whose change would say it.
                    if matches!(it.act, Act::Room(nova_model::rooms::DoRoom::End { .. })) {
                        guest::look_again(&mut core);
                    }
                    if let Act::Delete { id } = it.act {
                        self.deleted.notify_one();
                        self.end_terminal(id);
                    }
                    match it.act {
                        Act::Job { thing, job, .. } if job.0 == thing.0 => self.ends_command(thing),
                        Act::Job { job, on, .. } => self.job(job, on),
                        Act::KeepJob { job, .. } => self.keeps_job(job),
                        Act::Settle { .. } | Act::With { .. } | Act::Batch { .. } => self.look_at_jobs(),
                        Act::Tidy { .. } => self.unused.chosen.notify_one(),
                        // Now, and not with its first message: the project goes on meanwhile. Whatever fails here is tried
                        // again with that, and said then.
                        Act::Fork { id: thing, .. } | Act::InCopy { thing, on: true } => {
                            let host = self.clone();
                            spawn_blocking(move || host.makes_copy(thing));
                        }
                        Act::InCopy { on: false, .. } => self.sees_to_copies(&core),
                        // That of the old project goes. The new one of a fork that has not begun is made now.
                        Act::Move { id: thing, .. } => {
                            self.sees_to_copies(&core);
                            let host = self.clone();
                            spawn_blocking(
                                move || if host.is_new_fork(thing) { host.makes_copy(thing) } else { Ok(()) },
                            );
                        }
                        _ => {}
                    }
                    if let Act::Say { thing, .. } = it.act
                        && thing == self.nova
                    {
                        self.has_heard();
                    }
                    if let Some((soon, waited)) = opened {
                        // What came while they looked at it says nothing of that.
                        if waited > self.limits.passes {
                            core.comes_late = waited > self.limits.unseen;
                        }
                        self.brings_back(soon);
                    }
                    if let (Act::StartNow { thing, .. }, true) = (&it.act, begins) {
                        self.swarm.begins(*thing);
                        orders.push((*thing, Order::Look));
                    }
                    for (thing, order) in orders {
                        self.order(&mut core, thing, order);
                    }
                    self.after(&mut core, news);
                    if matches!(it.act, Act::GoOn { .. } | Act::StartNow { .. }) {
                        self.answers.notify_waiters();
                    }
                    if let Act::Answer { ask, answer } = &it.act {
                        self.heard_of_sign_ins(&mut core, *ask, answer);
                    }
                    if let Act::Rename { id, .. } = it.act
                        && let Some(news) = follows::follows(&mut core.store, id)
                    {
                        self.after(&mut core, news);
                    }
                    core.ends_free();
                    // Whoever did it hears next that it is done, and goes by the rows from then on.
                    core.tell_held(vec![]);
                }
                outcome
            }
            Err(e) => {
                // It may have stepped out of the line already. It asks for a place again, unless it has one.
                if let Act::StartNow { thing, at: Some(_) } = it.act {
                    self.order(&mut core, thing, Order::Look);
                }
                Outcome::No(failed(e))
            }
        }
    }

    fn get(self: &Arc<Self>, id: u64, get: Get, line: &Line, window: u64) {
        // These are asked again and again while somebody looks at the page about it.
        if !matches!(get, Get::Takes { .. } | Get::Agents | Get::Plans | Get::Paces) {
            self.core().works.over.notify_one();
        }
        let (host, to) = (self.clone(), line.clone());
        // What only reads and stands for itself. The rest changes rows, comes unasked as well, or is what a window goes on
        // from with the list: when it may send what was typed before, for example.
        let ahead = match &get {
            Get::Older { thing, .. } => !thing.0.is_nil(),
            Get::Find { .. }
            | Get::Shared { .. }
            | Get::Names { .. }
            | Get::Slashes { .. }
            | Get::Skills(_)
            | Get::SkillWays(_)
            | Get::SkillLinks { .. }
            | Get::Online
            | Get::Hops { .. }
            | Get::Prints { .. }
            | Get::Seen { .. }
            | Get::Picture { .. }
            | Get::File { .. }
            | Get::Folders(_)
            | Get::Places(_)
            | Get::Elsewhere(_)
            | Get::Show { .. }
            | Get::Bring { .. }
            | Get::Paces
            | Get::Spent { .. }
            | Get::Logged { .. }
            | Get::Takes { .. }
            | Get::Held
            | Get::Library
            | Get::Made(_) => true,
            _ => false,
        };
        let give = move |got| {
            let got = Down::Got { id, got };
            if ahead { say_ahead(&to, &got) } else { say(&to, &got) }
        };
        // Of the owner alone. Not either for a window that has gone meanwhile: nobody knows whose it was.
        let theirs = matches!(
            get,
            Get::Online
                | Get::Hops { .. }
                | Get::Prints { .. }
                | Get::Seen { .. }
                | Get::Picture { .. }
                | Get::Plans
                | Get::Paces
                | Get::Running
                | Get::OwnSkills(_)
                | Get::Holds
                | Get::Spent { .. }
                | Get::Logged { .. }
                | Get::Takes { .. }
                | Get::Held
                | Get::Library
                | Get::Made(_)
                | Get::MadeSince(_)
                | Get::Showed { .. }
                | Get::LibraryAfter(..)
                | Get::Given
                | Get::Moments(_)
                | Get::Shelve { .. }
                | Get::Inbox(_)
                | Get::Renew(_)
                | Get::Places(_)
                | Get::Elsewhere(_)
                | Get::Show { .. }
                | Get::Sessions
                | Get::SessionsThere
        );
        let here = |w: &Window| w.is_here() && !w.command;
        if matches!(get, Get::Sessions | Get::SessionsThere) && !self.core().windows.get(&window).is_some_and(here) {
            return give(Err(no(NoCode::Forbidden, bring::ELSEWHERE)));
        }
        if theirs && self.core().windows.get(&window).is_none_or(|w| w.guest.is_some()) {
            return give(Err(guest::forbidden()));
        }
        match get {
            Get::Older { thing, before, count, light } => {
                // Under the lock until it is on its way, or newer words could overtake it.
                let core = &mut *self.core();
                let quiet = core.windows.get(&window).is_some_and(|w| w.quiet);
                let mut guest = core.windows.get_mut(&window).and_then(|w| w.guest.as_mut());
                let Some(hidden) = guest.as_ref().map_or(Some(0), |g| g.grant.cutoff(thing)) else {
                    return give(Err(guest::forbidden()));
                };
                let items = core.store.older(thing, before.saturating_add(hidden), count.min(500));
                let got = items.map(|mut items| {
                    // A guest gets nothing of that at all.
                    if light && guest.is_none() {
                        // Of these only the last line stays, and a number can stand in any.
                        nova_model::proof::fill(&mut items);
                        items.iter_mut().for_each(Item::cut);
                    }
                    // The window asks on from the last one it gets.
                    items.truncate(that_fit(&items, 4 * PART));
                    if let Some(guest) = &mut guest {
                        items = guest.items(items).1;
                    }
                    if quiet {
                        items.iter_mut().for_each(prints::hush);
                    }
                    Got::Older { older: items.last().is_some_and(|i| i.n > 1), items }
                });
                give(got.map_err(failed));
            }
            Get::Find { text, count } => {
                tokio::task::spawn_blocking(move || {
                    give(host.searches().find(&text, count.min(500)).map(Got::Find).map_err(failed));
                });
            }
            Get::Shared { thing, id: item } => {
                let mut core = self.core();
                let guest = core.windows.get(&window).and_then(|w| w.guest.as_ref()).map(|g| g.id);
                let got = rooms::shared(&mut core.store, guest, thing, item);
                // A guest does not hear whether it ever was.
                give(got.map(Got::Shared).map_err(|why| if guest.is_some() { guest::forbidden() } else { why }));
            }
            Get::Names { workspace, thing } => {
                tokio::task::spawn_blocking(move || {
                    let folder = host.write(Keep::Soon, |w| {
                        let it = w.thing(thing)?;
                        it.as_ref().map_or(Ok(()), tools::afar::lies_here)?;
                        match it.and_then(|it| it.works) {
                            Some(works) => Ok(works.into()),
                            None => tools::folder_of(&host, w, workspace),
                        }
                    });
                    let names = |at: PathBuf| Got::Names(Files::bare(at.display().to_string(), tools::names(&at)));
                    give(folder.map(names).map_err(failed));
                });
            }
            Get::Slashes { workspace, agent, typed } => self.spawn(async move {
                let folder = host.write(Keep::Soon, |w| tools::folder_of(&host, w, workspace));
                let agent = host.agents.iter().find(|it| it.name() == agent).map(|it| host.in_use(it));
                give(match (folder, agent) {
                    (Ok(folder), Some(agent)) if folder.is_dir() => {
                        Ok(Got::Slashes(host.behind(&*agent, folder, typed).await))
                    }
                    _ => Ok(Got::Slashes(vec![])),
                });
            }),
            Get::Server(it) => {
                // Browser returns and relay credentials belong to this computer alone. Another one of the person hears which
                // plugins are here.
                let (own, device) =
                    self.core().windows.get(&window).map_or((false, true), |w| (w.guest.is_none(), w.device.is_some()));
                if own && !device || matches!(it, AskServer::Add { .. }) {
                    self.spawn(async move { give(host.asked_of_servers(it).await) });
                } else if own && it == AskServer::Uses {
                    // It names no address and no sign-in, so the owner may ask that from any of their computers.
                    self.spawn(async move { give(host.asked_of_servers(it).await) });
                } else if own && it == AskServer::Plugins {
                    self.spawn(async move { give(host.plugins_there()) });
                } else {
                    give(Err(no(NoCode::Forbidden, "Open Nova on the computer with this service.")));
                }
            }
            Get::Carry(ask) => {
                // It says what comes onto this computer, so only a window of it may.
                if !self.core().windows.get(&window).is_some_and(Window::is_here) {
                    return give(Err(no(NoCode::Forbidden, "Open Nova on that computer itself.")));
                }
                self.spawn(async move { give(host.asked_to_carry(ask).await.map(Got::Carry)) });
            }
            Get::Signed(all) => {
                // The browser that it is about is only in those.
                if !self.core().windows.get(&window).is_some_and(Window::is_here) {
                    return give(Err(no(NoCode::Forbidden, "Open Nova on that computer itself.")));
                }
                give(self.says_signed(all).map(|()| Got::Signed));
            }
            Get::Passwords(ask) => {
                // The yes to it is worth something only from who sits here.
                if !self.core().windows.get(&window).is_some_and(Window::is_here) {
                    return give(Err(no(NoCode::Forbidden, "Open Nova on that computer itself.")));
                }
                let comes = self.asked_for_passwords(window, ask);
                self.spawn(async move { give(comes.await.map(Got::Passwords)) });
            }
            Get::Check(part) => self.spawn(async move {
                // Only a person asks here. What an agent asks for must not bring up a question of the system.
                if let nova_model::health::Part::Server(id) = part {
                    host.opens_older(id).await;
                }
                give(Ok(Got::Checked(host.check(part, By::Person).await)));
            }),
            Get::Renew(agent) => {
                give(Ok(Got::Runs));
                self.spawn(async move { host.wants_newer(&agent).await });
            }
            Get::Runs { thing, id, command } => give(self.runs_in_terminal(window, line, thing, id, command)),
            Get::Use(it) => self.spawn(async move { give(host.used(it).await) }),
            // See `hear`.
            Get::Hops { thing, before } => {
                tokio::task::spawn_blocking(move || {
                    let finder = host.finds();
                    let got = finder.and_then(|it| it.hops(thing, before, 200));
                    give(got.map(|(hops, older)| Got::Hops { hops, older }).map_err(failed));
                });
            }
            Get::Prints { thing, item, had } => self.spawn(async move {
                if let Some(got) = host.prints(window, (thing, item), had).await {
                    give(got.map_err(failed));
                }
            }),
            Get::Unknown(_) | Get::Changes(_) => give(Err(no(NoCode::Invalid, acts::OLD))),
            Get::SkillLinks { workspace, link } => self.spawn(async move {
                give(host.skill_links(workspace, &link).await.map(Got::SkillLinks));
            }),
            Get::Sessions => {
                spawn_blocking(move || give(Ok(Got::Sessions(host.old_sessions()))));
            }
            Get::SessionsThere => {
                spawn_blocking(move || give(Ok(Got::SessionsThere(host.old_ones_are_there()))));
            }
            Get::Skills(workspace) => {
                tokio::task::spawn_blocking(move || give(host.skills(workspace).map(Got::Skills)));
            }
            Get::SkillWays(workspace) => {
                tokio::task::spawn_blocking(move || give(host.skill_ways(workspace).map(Got::SkillWays)));
            }
            Get::OwnSkills(bring) => {
                tokio::task::spawn_blocking(move || give(host.own_skills(&bring).map(Got::OwnSkills)));
            }
            Get::Inbox(it) => {
                let turn = host.inbox_turn(&it);
                self.spawn(async move {
                    // Until its answer is known the next thing that is done with the same waits.
                    let _next = if let Some((before, next)) = turn {
                        if let Some(before) = before {
                            _ = before.await;
                        }
                        Some(next)
                    } else {
                        None
                    };
                    give(host.asked_of_inbox(it).await.map(Got::Inbox));
                });
            }
            Get::Plans => self.spawn(async move {
                give(Ok(Got::Plans(host.ask_plans().await)));
            }),
            Get::Paces => {
                let got = self.core().paces();
                give(got.map(Got::Paces).map_err(failed));
            }
            Get::Running => self.spawn(async move { give(Ok(Got::Running(host.running().await))) }),
            Get::Holds => _ = tokio::task::spawn_blocking(move || give(Ok(Got::Holds(host.holds())))),
            Get::Spent { since } => {
                tokio::task::spawn_blocking(move || {
                    // Its own way into the file: a search meanwhile does not wait for it.
                    let spent = host.finds().and_then(|it| {
                        host.all_ends(&it)?;
                        it.spent(since, &host.price())
                    });
                    let spent = spent.map(|all| [all, host.letters_took(since)].concat());
                    give(spent.map(Got::Spent).map_err(failed));
                });
            }
            Get::Logged { since } => {
                tokio::task::spawn_blocking(move || give(host.logged(since).map(Got::Logged).map_err(failed)));
            }
            Get::Held => {
                tokio::task::spawn_blocking(move || give(Ok(Got::Held(host.held()))));
            }
            Get::Given => {
                tokio::task::spawn_blocking(move || {
                    let got = host.finds().and_then(|it| it.given(routines::day_here(nova_store::now())));
                    give(got.map(Got::Given).map_err(failed));
                });
            }
            Get::Moments(it) => {
                let folder = it.folder.as_deref().map(memory::folder);
                let got = self.core().store.write(Keep::Soon, |w| w.moments(folder.as_deref(), it.before, it.count));
                give(got.map(|(all, _)| Got::Moments(all)).map_err(failed));
            }
            Get::Takes { disk } => {
                let here = self.core().windows.get(&window).is_some_and(|w| w.device.is_none());
                tokio::task::spawn_blocking(move || {
                    give(Ok(Got::Takes(if disk { host.folders() } else { host.takes(here) })))
                });
            }
            Get::Showed { thing, id: item } => {
                tokio::task::spawn_blocking(move || {
                    let it = host.write(Keep::Soon, |w| w.item_in(thing, item)).map_err(failed);
                    let words = it
                        .and_then(|it| library::showed(it).ok_or_else(|| no(NoCode::Missing, "It no longer exists.")));
                    give(words.map(Got::Shared));
                });
            }
            it @ (Get::Library | Get::LibraryAfter(..) | Get::Made(_) | Get::MadeSince(_) | Get::Shelve { .. }) => {
                tokio::task::spawn_blocking(move || {
                    let finder = || host.finds();
                    let got = match it {
                        Get::Made(words) => {
                            // Programs are many, and take no place from what else there is.
                            let code = std::cell::Cell::new(0);
                            let shows = |it: &nova_model::Piece| {
                                let has_place = !library::is_code(it) || code.get() < LIBRARY;
                                let shows = has_place && library::lies(it);
                                code.set(code.get() + usize::from(shows && library::is_code(it)));
                                shows
                            };
                            let found = finder().and_then(|it| it.searches_made(&words, host.nova, 6 * LIBRARY, shows));
                            found.map(Got::Library)
                        }
                        Get::MadeSince(since) => {
                            finder().and_then(|it| it.changed_since(since, host.nova)).map(Got::Library)
                        }
                        Get::Shelve { on, name, pieces } => {
                            host.write(Keep::Soon, |w| w.shelves(&(on, name), pieces)).map(Got::Shelved)
                        }
                        Get::LibraryAfter(at, id) => host.library(Some((at, id)), 5 * LIBRARY).map(Got::Library),
                        _ => host.library(None, LIBRARY).map(Got::Library),
                    };
                    give(got.map_err(failed));
                });
            }
            Get::Bring { id, name, at, piece, last } => {
                tokio::task::spawn_blocking(move || {
                    let got = given::piece(&host.folder, id, &name, at, &piece, last);
                    let why = |e: std::io::Error| no(NoCode::Failed, format!("The file {name} didn't arrive: {e}"));
                    give(got.map(Got::Brought).map_err(why));
                });
            }
            Get::Places(thing) => self.spawn(async move {
                give(host.places_for(thing).await.map(Got::Places).map_err(failed));
            }),
            Get::Elsewhere(thing) => self.spawn(async move {
                give(host.elsewhere_for(thing).await.map(Got::Places).map_err(failed));
            }),
            Get::Show { thing, what } => self.spawn(async move {
                give(host.shows_there(thing, what).await.map(Got::Shown).map_err(|e| match e {
                    nova_store::Error::No(no) => no,
                    e => failed(e),
                }));
            }),
            Get::Agents => self.spawn(async move { give(Ok(Got::Agents(host.look_at_all(window).await))) }),
            Get::Folders(at) => {
                tokio::task::spawn_blocking(move || {
                    let why = |e: std::io::Error| match e.kind() {
                        std::io::ErrorKind::PermissionDenied => {
                            no(NoCode::Failed, "Nova doesn't have permission to open this folder.")
                        }
                        _ => no(NoCode::Failed, "This folder doesn't exist."),
                    };
                    give(place::folders(&at).map(Got::Folders).map_err(why));
                });
            }
            Get::File { thing, name, at } => {
                tokio::task::spawn_blocking(move || {
                    let all = host.files_of(thing);
                    give(all.and_then(|all| place::file(&all, &name, at).map(Got::File).map_err(unread)));
                });
            }
            Get::Seen { thing, item } => {
                tokio::task::spawn_blocking(move || give(host.seen_small(thing, item).map(Got::File)));
            }
            Get::Online => self.spawn(async move {
                let online = if let Some(it) = &host.outside { it.online().await } else { true };
                give(Ok(Got::Online(online)));
            }),
            Get::Picture { thing, name, dots } => {
                tokio::task::spawn_blocking(move || {
                    let none = || no(NoCode::Failed, "This isn't an image.");
                    let made = host.files_of(thing).and_then(|all| place::picture(&all, &name, dots).map_err(unread));
                    give(made.and_then(|it| it.map(Got::File).ok_or_else(none)));
                });
            }
            Get::Join { link, digits } => self.spawn(async move {
                let joins = async { host.outside.as_ref()?.join(link, digits).await.ok() };
                let joined = joins.await.map(|()| Got::Joined);
                if joined.is_some() {
                    // The windows here look again at who there is.
                    host.core().say_devices();
                }
                give(joined.ok_or_else(|| no(NoCode::Failed, "Couldn't reach the computer you're using. Try again.")));
            }),
        }
    }

    /// Where a file lies that somebody named in this: beside the file that it is, or where the session works.
    fn files_of(self: &Arc<Self>, thing: ThingId) -> Result<Vec<PathBuf>, No> {
        let folders = self.write(Keep::Soon, |w| {
            let Some(it) = w.thing(thing)? else { return Ok(vec![]) };
            tools::afar::lies_here(&it)?;
            let beside = it.kind.file().and_then(|it| Some(PathBuf::from(it).parent()?.to_owned()));
            let works = it.works.clone().map(PathBuf::from);
            // The files of letters belong to the person, and Nova itself is only theirs.
            let letters = (thing == self.nova).then(|| self.folder.join(brain::LETTERS_AT));
            let near = beside.into_iter().chain(works).chain(letters);
            Ok(near.chain([tools::works_in(self, w, &it)?]).collect())
        });
        folders.map_err(failed)
    }

    /// How every agent is. The answer waits for a slow one only while that could be the one that answers, and not longer
    /// than `looks`. The window asks again when one has said nothing, and gets what came of the same look since then.
    async fn look_at_all(self: &Arc<Self>, window: u64) -> Vec<AgentInfo> {
        let (now, look, heard) = {
            let mut core = self.core();
            let Some(it) = core.windows.get_mut(&window) else { return vec![] };
            let (look, heard) = it.look.get_or_insert_with(|| (self.begin_look(), 0)).clone();
            ((core.programs.clone(), core.checks), look, heard)
        };
        let until = Instant::now() + self.limits.looks;
        loop {
            let more = look.more.notified();
            let all = lock(&look.said).clone();
            let (count, said) = (all.len(), all.iter().flatten().count());
            let all = all.into_iter().zip(&self.agents);
            let all = all.map(|(it, agent)| it.unwrap_or_else(|| self.says_nothing(&**agent, true)));
            let all: Vec<_> = all.collect();
            // That nobody can is not clear before all have spoken: where a program is, perhaps only it can say.
            let clear = said > heard && matches!(nova_model::health::first(&all), First::Is(_));
            if clear || said == count || Instant::now() >= until {
                let mut core = self.core();
                if (&core.programs, core.checks) == (&now.0, now.1)
                    && let Some(it) = core.windows.get_mut(&window)
                {
                    it.look = (said < count).then(|| (look.clone(), said));
                }
                return all;
            }
            let _ = timeout_at(until, more).await;
        }
    }

    fn begin_look(self: &Arc<Self>) -> Arc<Look> {
        let look = Arc::new(Look { said: Mutex::new(vec![None; self.agents.len()]), more: Notify::new() });
        for (at, agent) in self.agents.iter().cloned().enumerate() {
            let (host, look) = (self.clone(), look.clone());
            self.spawn(async move {
                let info = host.look(&*host.in_use(&agent), By::Passing).await;
                let info = host.with_accounts(info).await;
                lock(&look.said)[at] = Some(info);
                look.more.notify_waiters();
            });
        }
        look
    }

    /// Whether somebody is signed in to it, for what Nova does by itself. It is asked again when that is long ago.
    async fn is_signed_in(self: &Arc<Self>, agent: &dyn Agent) -> bool {
        let known = lock(&self.lately).get(agent.name()).map(|it| (it.at, it.signed_in));
        match known.filter(|(at, _)| at.elapsed() < self.limits.lately) {
            Some((_, is)) => is == Some(true),
            None => self.look(agent, By::Passing).await.signed_in == Some(true),
        }
    }

    /// Another program or another sign-in is in use, so nothing that was said counts any more.
    fn forgets(&self) {
        lock(&self.lately).clear();
        lock(&self.mute).clear();
    }

    /// Asks an agent what it can do. One that does not answer is listed as not known. Each is asked by one at a time: who comes
    /// meanwhile hears what that one heard.
    async fn look(self: &Arc<Self>, agent: &dyn Agent, by: By) -> AgentInfo {
        let (asked, name) = (Instant::now(), agent.name());
        let gate = self.gate(name);
        let _asks = gate.asks.read().await;
        let one = self.one_asks(name);
        let _one = one.lock().await;
        // What is kept is about the sign-in in use, and an errand may be about another.
        let in_use = self.agent_of(&self.key_in_use(name)).is_some_and(|it| std::ptr::addr_eq(&*it, agent));
        if by == By::Person {
            lock(&self.mute).remove(name);
        } else if in_use && by == By::Passing {
            let mute = lock(&self.mute).contains(name);
            let last = lock(&self.lately).get(name).filter(|it| mute || it.at >= asked).and_then(|it| it.info.clone());
            if let Some(info) = last {
                return info;
            }
        }
        let programs = self.core().changes(name);
        let was = lock(&self.versions).get(name).cloned().unwrap_or_default();
        let info = self.asks_itself(agent, by).await;
        let info = self.notes_version(info);
        // Its maker or the person brought another one, perhaps with other models.
        if in_use && !was.is_empty() && info.version.as_ref().is_some_and(|it| !it.is_empty() && *it != was) {
            self.tells_renewal(name);
        }
        let lies = |it: &std::path::Path| nova_agents::process::is_out(it) && nova_agents::process::lies_here(it);
        let waits = agent.waits_to_be_added() && agent.program().is_some_and(lies);
        let out = agent.program().is_some_and(nova_agents::process::is_out);
        let info = AgentInfo { waits: waits || info.waits, out, ..info };
        if in_use && self.core().changes(name) == programs {
            if let Some(is) = info.signed_in {
                let key = self.key_in_use(name);
                let _ = self.write(Keep::Soon, |w| signed::is_in(w, &key, is));
                if !is {
                    self.core().plan_of_nobody(&key);
                }
            }
            let silent = info.version.as_ref().is_some_and(String::is_empty);
            if !silent && agent.help().no_model {
                let mut core = self.core();
                let news = core.store.write(Keep::Soon, |w| {
                    signed::plans_in(w, &info)?;
                    signed::outs(w, self, &[])
                });
                if let Ok((Some(news), _)) = news {
                    core.say_signed(news);
                    self.leaving.notify_one();
                }
            }
            if silent || !info.says_who && info.signed_in == Some(false) {
                lock(&self.mute).insert(name.into());
            }
            let last = Last { at: Instant::now(), signed_in: info.signed_in, info: Some(info.clone()) };
            lock(&self.lately).insert(name.into(), last);
        }
        info
    }

    async fn asks_itself(self: &Arc<Self>, agent: &dyn Agent, by: By) -> AgentInfo {
        let programs = self.core().changes(agent.name());
        let sign_in = agent.help().sign_in.unwrap_or_default();
        let began = Instant::now();
        match timeout(LOOK, agent.look()).await {
            Ok(info) => {
                // One that is asked in a talk without a project may name others in one.
                let own = !info.models.is_empty() && !agent.efforts_one_at_a_time();
                let listed = if own { Listed::Program } else { Listed::Unknown };
                let mut info = self.with_said(agent, AgentInfo { listed, ..info }, by, programs).await;
                info.can = nova_agents::can(agent, info.can);
                let same = agent.efforts_one_at_a_time()
                    && info.version.as_ref().is_some_and(|v| lock(&self.versions).get(agent.name()) == Some(v));
                {
                    let (mut known, mut dated) = (lock(&self.models), lock(&self.dated));
                    let (old, date) = (known.get(agent.name()), dated.get(agent.name()));
                    let newer = date.filter(|it| agent.efforts_one_at_a_time() && it.0 > began);
                    if let Some(((_, listed), old)) = newer.zip(old) {
                        // A talk opened after this look began and has already named its models.
                        (info.models, info.listed) = (old.clone(), *listed);
                    } else {
                        if same && let Some(old) = old {
                            let selected = info.models.first().map(|it| it.id.clone());
                            said::learned(&mut info.models, old, selected.as_deref());
                        }
                        known.insert(agent.name().into(), info.models.clone());
                        dated.insert(agent.name().into(), (began, info.listed));
                    }
                }
                lock(&self.versions).insert(agent.name().into(), info.version.clone().unwrap_or_default());
                {
                    let (mut core, name) = (self.core(), agent.name());
                    core.can.insert(name.into(), info.can);
                    if core.changes(name) == programs {
                        core.here.retain(|it| it != name);
                        core.here.extend(info.version.is_some().then(|| name.into()));
                    }
                }
                // Its own words know where its program is: one that has just come here is not on the way of a shell yet.
                let sign_in = if info.sign_in.is_empty() { sign_in } else { info.sign_in };
                AgentInfo { sign_in, ..info }
            }
            Err(_) => self.says_nothing(agent, false),
        }
    }

    /// An agent that has not said how it is. While it is still being asked it stays silent rather than missing, so an
    /// incomplete list never wipes a fresher check or overwrites what was already known about it.
    fn says_nothing(&self, agent: &dyn Agent, waiting: bool) -> AgentInfo {
        let found = || agent.program().and_then(nova_agents::process::find).is_some();
        AgentInfo {
            name: agent.name().into(),
            label: agent.name().into(),
            version: (waiting || self.core().here.contains(agent.name()) || found()).then(String::new),
            says_who: true,
            sign_in: agent.help().sign_in.unwrap_or_default(),
            ..AgentInfo::default()
        }
    }

    fn spawn(&self, task: impl Future<Output = ()> + Send + 'static) {
        // Fails only when the host is ending.
        let _ = self.tasks.send(Box::pin(task));
    }

    /// Until the programs of an engine that was killed have ended. Each session waits for it before it has one of its own, else a
    /// talk would run twice for a moment. Nobody else has to.
    #[cfg(unix)]
    async fn those_before_are_gone(self: &Arc<Self>) {
        let look = async || {
            let until = Instant::now() + self.limits.before;
            loop {
                // Another engine on this computer has sessions of its own.
                let left = tokio::task::spawn_blocking(nova_agents::runs::left).await.unwrap_or_default();
                let ours =
                    |w: &mut Write| left.iter().try_fold(false, |is, it| Ok(is || w.thing(ThingId(*it))?.is_some()));
                if !self.write(Keep::Soon, ours).unwrap_or(false) || Instant::now() > until {
                    return;
                }
                sleep(Duration::from_millis(10)).await;
            }
        };
        self.gone.get_or_init(look).await;
    }

    /// The programs of an engine that was killed ended with it, but for what Windows had in jobs of its own. That engine has
    /// written down which those are. Once, and before a session has a program of its own: from then on this engine writes there.
    #[cfg(windows)]
    async fn those_before_are_gone(self: &Arc<Self>) {
        let ends = async || {
            let file = self.folder.join(LEFT);
            let left =
                fs::read(&file).ok().and_then(|it| serde_json::from_slice::<(PathBuf, Vec<(u32, i64)>)>(&it).ok());
            if let Some((_, left)) = left.filter(|it| it.0 == self.folder && !it.1.is_empty()) {
                _ = tokio::task::spawn_blocking(move || nova_agents::runs::end_those(&left)).await;
                _ = fs::remove_file(file);
            }
        };
        self.gone.get_or_init(ends).await;
    }

    fn pick_up(self: &Arc<Self>, end: there::End) -> nova_store::Result<()> {
        let mut core = self.core();
        let plans = core.plans.clone();
        let ((busy, orders), news) = core.store.write(Keep::Disk, |w| {
            again::starts(w, end)?;
            tools::sleep_after(w, end == there::End::LongAgo)?;
            let mut busy = w.busy()?;
            let far = tools::afar::all(w)?;
            busy.retain(|it| !far.contains(it));
            // Between two turns a goal has no open item or turn to wake its worker.
            for it in w.copied()? {
                if it.goal.is_some_and(|goal| goal.is == nova_model::Stage::Works) && !busy.contains(&it.id) {
                    busy.push(it.id);
                }
            }
            let lost = if end == there::End::Wanted {
                crate::commands::forgets_timers(w)?;
                vec![]
            } else {
                crate::commands::lost(w, &busy)?
            };
            // All of them first: what one thread waited for may be another one that was cut off, too.
            for thing in &busy {
                windows::over(w, *thing, true)?;
                again::cut_off(self, w, *thing, end)?;
            }
            turn::pick_up(w)?;
            // Before anybody hears of one that goes on that it is done.
            let mut orders = vec![];
            crate::commands::tells_lost(w, lost, end == there::End::JustNow, &mut orders)?;
            tools::pick_up(w)?;
            self.swarm.lines_up(w, &busy, &plans)?;
            orders.extend(plans::pick_up(w, self)?);
            crate::commands::restart(w, &mut orders)?;
            Ok((busy, orders))
        })?;
        self.after(&mut core, news);
        for (thing, order) in busy.into_iter().map(|thing| (thing, Order::Look)).chain(orders) {
            self.order(&mut core, thing, order);
        }
        self.sees_to_copies(&core);
        self.makes_missing_copies();
        Ok(())
    }

    /// Hands something to the worker of a thread, and starts one when there is none.
    fn order(self: &Arc<Self>, core: &mut Core, thing: ThingId, order: Order) {
        if core.far.contains(&thing) {
            return;
        }
        if matches!(order, Order::Stop) {
            self.answers.notify_waiters();
        }
        // Its message is here, so what waited for that is its own from now on. That somebody signed in or out is none.
        let its_own = !matches!(order, Order::Soon(_) | Order::SignedOut(_));
        core.soon.take_if(|(_, it)| it.thing == thing && its_own);
        core.opened.take_if(|it| *it == thing && its_own);
        let order = match core.workers.get(&thing) {
            Some(worker) => match worker.send(order) {
                Ok(()) => return,
                Err(back) => back.0,
            },
            None => order,
        };
        if matches!(order, Order::Leave) || core.leaves {
            return;
        }
        // A turn that nobody runs was cut off by the end of the last host, or its worker broke and nobody could say so yet.
        let broke = core.workers.contains_key(&thing);
        if broke {
            self.swarm.broke(thing);
        }
        let over = core.store.write(Keep::Disk, |w| {
            if broke { turn::broke(w, self.nova, thing, None).map(drop) } else { turn::cut_off(w, thing) }
        });
        let (orders, worker) = Worker::new(self.clone(), thing);
        let _ = orders.send(order);
        core.workers.insert(thing, orders);
        let works = self.clone().runs_worker(thing, worker);
        holds::WORKER.store(size_of_val(&works), std::sync::atomic::Ordering::Relaxed);
        self.spawn(works);
        // Whoever gives the order may not have told yet what they kept before.
        if let Ok(((), news)) = over {
            core.late.push(news);
            let host = self.clone();
            self.spawn(async move { host.tells_late(&mut host.core()) });
        }
    }
}

impl Host {
    /// One session at work. When that breaks its program is gone with it. The session says so, or begins again once with a
    /// message that nobody has had, and it holds no place and no engine any more.
    async fn runs_worker(self: Arc<Self>, thing: ThingId, worker: Worker) {
        self.those_before_are_gone().await;
        if loops::whole(worker.work()).await.is_none() {
            // On a full disk, for example.
            while self.goes_on_after(thing).is_err() {
                sleep(Duration::from_secs(2)).await;
            }
        }
    }

    fn goes_on_after(self: &Arc<Self>, thing: ThingId) -> nova_store::Result<()> {
        let mut core = self.core();
        // Somebody wrote meanwhile, so another one is at it.
        if core.workers.get(&thing).is_none_or(|it| !it.is_closed()) {
            return Ok(());
        }
        self.swarm.broke(thing);
        self.rests(thing, false);
        let before = lock(&self.broke).get(&thing).copied();
        let ((next, tried), news) = core.store.write(Keep::Disk, |w| turn::broke(w, self.nova, thing, before))?;
        core.workers.remove(&thing);
        match next.filter(|_| tried) {
            Some(it) => _ = lock(&self.broke).insert(thing, it),
            None => _ = lock(&self.broke).remove(&thing),
        }
        self.after(&mut core, news);
        if next.is_some() {
            self.order(&mut core, thing, Order::Look);
        }
        Ok(())
    }
}

/// Both are about the same thing, so the later one is enough.
fn same(held: &Row, row: &Row) -> bool {
    let of = |row: &Row| match row {
        Row::Thing(thing) => Some(thing.id),
        Row::Gone(Gone::Thing(thing)) => Some(*thing),
        _ => None,
    };
    of(held) == of(row)
}

thread_local! {
    /// This thread is within `Host::write`.
    static WRITES: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// As long as this is there, `Host::core` is held by `Host::write`.
struct Writes;

impl Writes {
    fn begin() -> Self {
        WRITES.set(true);
        Self
    }
}

impl Drop for Writes {
    fn drop(&mut self) {
        WRITES.set(false);
    }
}

/// Also when somebody panicked while they held it.
pub(crate) fn lock<T>(it: &Mutex<T>) -> MutexGuard<'_, T> {
    it.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The same for what somebody can hold for long, as while a whole talk is written. On a thread of the engine nothing else
/// waits with who waits here: what they woke right before stands where no other thread takes it from.
pub(crate) fn lock_long<T>(it: &Mutex<T>) -> MutexGuard<'_, T> {
    if let Ok(free) = it.try_lock() {
        return free;
    }
    let many = tokio::runtime::Handle::try_current()
        .is_ok_and(|it| it.runtime_flavor() == tokio::runtime::RuntimeFlavor::MultiThread);
    if many { tokio::task::block_in_place(|| lock(it)) } else { lock(it) }
}

impl Core {
    /// A window shows a thread now, or one shows it no more. What nobody comes back to within `soon` is forgotten.
    fn sees(&mut self, thing: ThingId, soon: Duration) {
        let shows = self.windows.values().any(|it| it.open.contains(&thing));
        self.sight.retain(|_, it| it.shows || it.at.elapsed() < soon);
        let was = self.sight.get(&thing).map(|it| (it.shows, it.back));
        if was.is_none_or(|(was, _)| was != shows) {
            // Shown again it is still there only when that was soon. And where as many others came to rest after it as may stay,
            // they push it out before anybody comes back the next time, so it does not rest for that.
            let back = was.is_some_and(|(_, back)| if shows { self.rested.contains(&thing) } else { back });
            self.sight.insert(thing, Sight { at: Instant::now(), shows, back });
        }
    }

    /// Somebody has a window of Nova open on this computer. Pages live only there.
    fn has_window(&self) -> bool {
        self.windows.values().any(Window::is_here)
    }

    /// What this agent was asked before is about another program, or about somebody who is not in there any more.
    fn changed(&mut self, agent: &str) {
        *self.programs.entry(of_account(agent).0.into()).or_default() += 1;
    }

    fn changes(&self, agent: &str) -> u64 {
        self.programs.get(of_account(agent).0).copied().unwrap_or_default()
    }

    /// The program that waits for a tab of this window is not needed any more.
    fn not_soon(&mut self, window: u64) {
        let soon = self.soon.take_if(|(it, _)| *it == window);
        if let Some(worker) = soon.and_then(|(_, it)| self.workers.get(&it.thing)) {
            let _ = worker.send(Order::NotSoon);
        }
    }

    /// Gives every window what it watches. One that is too far behind has to start again: it must not hold up others.
    fn tell(&mut self, news: News) {
        let News { rev, mut rows, mut items, .. } = news;
        self.works.hear(&rows);
        self.door.hear(&rows, &items);
        let waits = |w: &Window| w.guest.as_ref().is_some_and(|g| g.grant.waits());
        if rows.iter().any(|row| matches!(row, Row::Room(_) | Row::Gone(Gone::Thing(_))))
            || self.windows.values().any(waits)
        {
            guest::look_again(self);
        }
        // An open helper shows its command as soon as the item arrives. Its heading must be there too.
        if let [Row::Thing(t)] = rows.as_slice()
            && t.inside
            && matches!(t.mark, Mark::Working { .. })
            && items.iter().any(|item| item.thing == t.id && matches!(item.body, nova_model::Body::Call(_)))
            && self.windows.values().any(|w| w.open.contains(&t.id))
        {
            self.steps.rev = rev;
            self.tell_held(std::mem::take(&mut rows));
        }
        while let Some(thing) = items.first().map(|i| i.thing) {
            let (mine, others) = items.into_iter().partition(|i| i.thing == thing);
            items = others;
            // The usual: nobody has a slow line, so there is nothing to leave out and nothing to copy.
            let slow = self.windows.values().any(|w| w.quiet);
            let quiet = slow.then(|| self.prints.quiet(&mine)).flatten();
            if let Some(items) = quiet {
                self.send(&Down::Items { thing, rev, items: mine, older: None, anew: false }, |w| {
                    !w.quiet && w.open.contains(&thing)
                });
                if !items.is_empty() {
                    self.send(&Down::Items { thing, rev, items, older: None, anew: false }, |w| {
                        w.quiet && w.open.contains(&thing)
                    });
                }
            } else {
                self.send(&Down::Items { thing, rev, items: mine, older: None, anew: false }, |w| {
                    w.open.contains(&thing)
                });
            }
        }
        // After the items: when the list says that something is done, the words are there.
        if !rows.is_empty() {
            for row in &rows {
                if let Row::Gone(Gone::Thing(thing)) = row {
                    for window in self.windows.values_mut() {
                        window.open.remove(thing);
                    }
                }
            }
            self.steps.rev = rev;
            // Only progress may wait. A short job could otherwise end before its start was shown.
            let mut progress = true;
            for row in &rows {
                match row {
                    Row::Thing(t) if t.from.is_some() && !t.waits && matches!(t.mark, Mark::Working { .. }) => {
                        progress &= !self.steps.working.insert(t.id);
                    }
                    Row::Thing(Thing { id, .. }) | Row::Gone(Gone::Thing(id)) => {
                        self.steps.working.remove(id);
                        progress = false;
                    }
                    _ => progress = false,
                }
            }
            if progress && self.steps.told.is_some_and(|told| told.elapsed() < STEPS) {
                self.steps.held.retain(|held| !rows.iter().any(|row| same(held, row)));
                self.steps.held.extend(rows);
                self.steps.more.notify_one();
            } else {
                self.tell_held(rows);
            }
        }
        // Everybody has heard of it by now, so nobody waits for this.
        self.indexes(nova_store::PAGE);
    }

    /// See `Store::indexes`. What cannot go in now comes again the next time.
    fn indexes(&mut self, least: usize) {
        if let Some(why) = self.store.indexes(least).err().and_then(|e| e.fault()) {
            _ = std::io::Write::write_fmt(&mut std::io::stderr(), format_args!("not in the index: {why}\n"));
        }
    }

    /// These rows now, and before them the steps that were held. Never one without the other: a window asks after a break
    /// from the last `rev` it heard.
    fn tell_held(&mut self, rows: Vec<Row>) {
        let mut all = std::mem::take(&mut self.steps.held);
        all.retain(|held| !rows.iter().any(|row| same(held, row)));
        all.extend(rows);
        if !all.is_empty() {
            self.steps.told = Some(Instant::now());
            self.send(&Down::Rows { rev: self.steps.rev, rows: all, anew: false }, |w| w.watches);
        }
    }

    fn send(&mut self, down: &Down, to: impl Fn(&Window) -> bool) {
        if !self.windows.values().any(&to) {
            return;
        }
        let (mut full, mut short, mut changed) = (None, None, None);
        let told = &mut self.told;
        // What is said in a talk goes past a long list. What its row says stays behind it: see `say_ahead`.
        let talk = matches!(down, Down::Items { .. } | Down::Grow { .. });
        let words = |down| Out::words(down).map(|out| if talk { out.ahead() } else { out });
        self.windows.retain(|_, window| {
            let behind = if !to(window) {
                window.line.behind()
            } else if let Some(guest) = &mut window.guest {
                guest.news(&window.line, down)
            } else {
                let small = if window.changes {
                    changed.get_or_insert_with(|| told.tell(down)).as_ref()
                } else if window.short_times {
                    short.get_or_insert_with(|| Out::short_times(down)).as_ref()
                } else {
                    None
                };
                match small.unwrap_or_else(|| full.get_or_insert_with(|| words(down))) {
                    Ok(out) => {
                        window.line.news(out.clone());
                        window.line.behind()
                    }
                    Err(_) => true,
                }
            };
            if behind {
                let words = "This window fell too far behind and needs to reload.";
                window.line.end(Out::words(&Down::Bye { words: words.into() }).ok());
            }
            !behind
        });
    }
}
