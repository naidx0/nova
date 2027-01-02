//! One thread at work. A worker takes the oldest message that waits, hands it to the agent's program, writes down what
//! comes back and goes on with the next. It is the only one that writes about its turn; people reach it with `Order`s.

use crate::{
    Host,
    accounts::{self, May},
    acts::{self, rests},
    again,
    browser::{self, Goes},
    changes::{self, Diary},
    counts, decisions, errands, foreign, fork, goals, health, inside,
    inside::Inside,
    jobs, library, made, memory,
    mends::{self, Came, Mend},
    own,
    pieces::Pieces,
    place, rooms, routines, skills, sources,
    swarm::{self, Tries},
    tools, waiting, whereabouts, windows, words,
};
use nova_agents::{Event, Session, SkillFile, Start, Tell, process::by_shell};
use nova_model::{
    Answer, Ask, AskId, AskKind, AskState, AtLimit, Background, Body, Call, CallState, Compacted, Copying, Ended, Fill,
    HELPER, Item, ItemId, Kind, Mark, Ms, NOT_BACK, NoCode, Pick, Profile, Ran, Reason, Rev, Rights, Row, RunId, Said,
    Sent, Soon, Spent, Thing, ThingId, Tool, WORDS, Who, Why, Work, given_name, of_account,
    proof::{self, Measured},
    says_nothing,
    times::BEAT,
    tools::{NAMED, is_for},
};
use nova_store::{Error, Finder, Keep, News, Result, Turn, Write, now};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap, HashSet, VecDeque},
    io,
    path::{Path, PathBuf},
    pin::pin,
    sync::Arc,
    time::Duration,
};
use tokio::{
    sync::mpsc,
    task::spawn_blocking,
    time::{Instant, sleep, sleep_until, timeout, timeout_at},
};

/// The most words in one item. More goes on in a new one, so a flood never makes a frame or a save too big.
pub const LONG: usize = 256 << 10;
/// The command of a goal that ends at once has no time that one could read.
const SHOWS: Duration = Duration::from_millis(1_500);
const RESULT: usize = 2_000;
const OUT: usize = 6_000;
/// So many programs stay ready where memory is short, and then none longer than `Limits::tight`.
const READY_WHERE_SHORT: usize = 2;
/// Before the names of what went with a program that had nothing to do. Only talks from before have it.
pub const WITH_IT: &str = "Ended with it: ";
pub const LEFT: &str = "The agent closed, and everything it had left running stopped. Send a message to continue.";
/// The same before the names of what ended.
pub const LEFT_NOW: &str = "The agent closed. This stopped with it: ";
/// The same after `Limits::inside`, before the names of what ended.
pub const LEFT_LONG: &str = "The agent closed after 4 hours without activity. This stopped with it: ";
/// Kept while a thread makes the memory of its agent shorter: that is no turn, and who starts next has to know.
const SHORTENS: &str = "shortens";
/// Below so many tokens a talk with Nova is not worth shortening: that costs a reading of all of it.
const WORTH: u64 = 60_000;

/// What a person's act asks of a worker, once it is kept.
pub enum Order {
    /// Something waits.
    Look,
    /// This message should go into the running turn, if it can.
    Steer(Attempt),
    /// The same, and when it cannot, what runs is stopped for it.
    Now(Attempt),
    /// Its memory is to become shorter, as soon as it rests.
    Shorten,
    /// Its agent is to give it a name, as soon as it rests.
    Name,
    /// Look which run is marked to stop. One that comes late finds no mark, so it never ends what began since.
    Stop,
    /// This command is to end, and nothing else.
    StopCall(ItemId),
    /// Its turn is over, and these commands and terminals that it waited for are to end.
    Ends(Vec<uuid::Uuid>),
    /// This message is in the running turn and not read yet. It is not to be.
    TakeBack(ItemId),
    /// It does not stop, so its program has to end.
    End,
    /// Its program may not go on with what was allowed for always.
    Disallow,
    Answer(AskId, Answer),
    /// To this question of its program: no, and what its agent is to do in its place.
    Instead(String, String),
    /// Somebody writes in a tab that is to become this thread.
    Soon(Soon),
    /// Nobody does any more.
    NotSoon,
    /// The session is put away: its program ends, and nobody has to be told.
    Settles(tokio::sync::oneshot::Sender<()>),
    /// A newer program is to take the place of its own. When nothing works in that it lets go of it, and then says so.
    Goes(tokio::sync::oneshot::Sender<bool>),
    /// Another account takes the place of the only one of this agent. No program of it has the next message, whatever runs on
    /// in it.
    SignedOut(String),
    /// The thread is gone.
    Leave,
}

impl Order {
    /// Whether there is something to do for a worker that rests, and what it is beside the messages.
    fn wakes(&self, wants: &mut Wants) -> bool {
        match self {
            Order::Look | Order::Steer(_) => {}
            Order::Now(it) => wants.now = Some(*it),
            Order::Shorten => wants.shortens = true,
            Order::Name => wants.name = true,
            Order::Soon(it) => wants.soon = Some(it.clone()),
            _ => return false,
        }
        true
    }
}

/// What a worker is to do beside the messages, once it rests.
#[derive(Default)]
struct Wants {
    shortens: bool,
    name: bool,
    soon: Option<Soon>,
    /// The person sent this one now, whatever it waits for.
    now: Option<Attempt>,
}

pub struct Worker {
    host: Arc<Host>,
    thing: ThingId,
    orders: mpsc::UnboundedReceiver<Order>,
    live: Option<Live>,
    wants: Wants,
    /// The talk with Nova was shortened by itself, or that failed, since the last message.
    tidied: bool,
    /// The message that it begins for is a command of its program.
    slash: bool,
    /// This message goes before the others that wait.
    first: Option<Attempt>,
    /// The message that its program is made ready for, and who is to answer it.
    begins: Option<(Attempt, Pick)>,
    /// What came for the running turn before there was one: its program was still starting.
    early: Vec<Attempt>,
    /// Programs of those who worked here before, as long as something runs on in them.
    aside: Vec<Live>,
    /// How many timers its programs hold, as it stands on the disk for the next engine.
    timers: usize,
    /// Its program begins because somebody writes, and not for a message. What goes wrong is then no news.
    ahead: bool,
    /// Its program ends now after all the time that it had for what still goes on in it.
    over: bool,
    /// Messages waited for their plan as the turn began that runs now, so its end says nothing of them.
    stood: bool,
    /// Its memory was compacted there, and how small it got its program did not say yet.
    compacted: Option<ItemId>,
    /// Whether the stored fill reflects a reading received since the last compaction.
    fill_fresh: bool,
    /// What was done for the answer to the question that it is at.
    work: sources::Work,
}

struct Steering {
    attempt: Attempt,
    run: RunId,
    until: Option<Instant>,
    /// The person wants it back.
    back: bool,
    /// The person wants it read now.
    now: bool,
    /// It went to a helper, and not to the session.
    helper: bool,
}

/// After a sleep of so long nobody is at the other end of what a program had open.
const SLEPT: Duration = Duration::from_secs(60);

/// When a program last worked, by the clock on the wall and by the one that stands still while the computer sleeps.
struct Worked(Ms, Duration);

impl Worked {
    fn now() -> Self {
        Self(now(), nova_first::awake_for())
    }

    /// How long the computer slept since then, when both clocks stand so.
    fn slept(&self, now: Ms, awake: Duration) -> Duration {
        let all = Duration::from_millis((now - self.0).max(0) as u64);
        all.saturating_sub(awake.saturating_sub(self.1))
    }
}

/// An agent's program that is there.
struct Live {
    session: Session,
    /// A later look at the program may have removed a provider.
    opened: Instant,
    agent: String,
    /// Who has its turn, or had it last.
    pick: Pick,
    folder: PathBuf,
    /// How many commands and helpers run on after its turn. Nothing when it started some and does not say.
    left: Option<usize>,
    /// Calls of one that does not say, of which something may go on where the system cannot see it: helpers, and tools of its
    /// own, say a timer.
    hides: HashSet<String>,
    /// What goes on in it as far as its calls said, the oldest first. No agent counts its timers and its browser as left.
    opens: Vec<Opens>,
    /// The same, as the row of its thread says it.
    runs: Background,
    /// Others can have spoken here meanwhile, and it did not hear them.
    missed: bool,
    /// Nothing runs on in it any more, and nobody works with it: then it goes.
    until: Option<Instant>,
    says_left: bool,
    says_commands: bool,
    /// The driver can say whether a message reached the turn after it has reported the end.
    steering: HashMap<String, Steering>,
    /// A late receipt may precede the next Began or just confirm the previous turn.
    accepted: Option<Instant>,
    /// What it may know of the talk, when others are in the room. When that changes it starts over.
    table: Option<u64>,
    skill_revision: Option<uuid::Uuid>,
    skills: Arc<[SkillFile]>,
    rights: Rights,
    /// As it was when it began, see `TAKEN_BACK`.
    taken_back: u64,
    /// The account that it began with has gone, see `Order::SignedOut`.
    signed_out: bool,
    /// As it was when it began, see `Core::others`.
    others: u64,
    /// Lets it use Nova's own tools, as long as it is there.
    pass: Option<tools::Pass>,
    /// The name that Nova made of the first words, as long as its program may have a better one.
    named: Option<Naming>,
    /// The last call that said where it works, and where that was. See `works`.
    at: Option<(String, Option<String>)>,
    /// Its helpers, and what runs on behind.
    inside: Inside,
    worked: Worked,
    /// It was there before its thread, and no message came yet.
    early: Option<Early>,
    /// It may still be at something of its own that Nova waits for no longer, and takes the next message when it is done.
    late: bool,
    /// It came back because somebody writes, and no message came yet.
    ahead: bool,
    /// Something else than a timer has ended since its last turn, and it may wake for that.
    ended: bool,
}

const TIMER: &str = "timer";
const BROWSER: &str = "browser";

/// What a call began that goes on after it.
struct Opens {
    part: String,
    /// "" when that has no name.
    what: &'static str,
    /// It rings once.
    once: bool,
}

impl Live {
    /// What it says of its plan. Is somebody else in there by now, it is the plan of the one before.
    fn says_used(&self, host: &Arc<Host>, thing: ThingId, spans: Vec<nova_model::health::Span>, plan: String) {
        if !self.signed_out {
            host.says_used(thing, &self.agent, spans, plan);
        }
    }

    /// What this call began, or what of it has ended.
    fn notes(&mut self, part: &str, call: &Call) {
        let running = call.state == CallState::Running;
        if !self.says_left {
            let hides = match &call.tool {
                Tool::Other(name) => !crate::foreign::leaves_nothing(name),
                tool => *tool == Tool::Agent || call.titled,
            };
            // Many say what a call is only a moment after it began.
            if hides {
                self.hides.insert(part.into());
            } else {
                self.hides.remove(part);
            }
            if matches!(call.tool, Tool::Run | Tool::Agent | Tool::Other(_)) {
                self.left = None;
            }
        }
        self.opens.retain(|it| it.part != part);
        let still = running && self.hides.contains(part);
        let what = match &call.tool {
            _ if call.state == CallState::Done && crate::foreign::closes(call) => {
                return self.opens.retain(|it| it.what != BROWSER);
            }
            // A tool of a server cannot wake it, so that sets no timer. Of those that say what they left the name says so.
            Tool::Other(name) if self.says_left && name.contains(' ') => {
                crate::foreign::goes_on(call).filter(|it| *it == BROWSER)
            }
            Tool::Agent if still => Some("helper"),
            Tool::Other(_) if still => Some(""),
            _ if still => Some("command"),
            _ => crate::foreign::goes_on(call),
        };
        // However often it uses its browser, it has one.
        if let Some(what) = what.filter(|it| *it != BROWSER || self.opens.iter().all(|it| it.what != BROWSER)) {
            let once = matches!(&call.tool, Tool::Other(name) if crate::foreign::rings_once(name));
            self.opens.push(Opens { part: part.into(), what, once });
        }
    }

    /// Somebody counts on it: it is to wake by itself.
    fn awaits(&self) -> bool {
        self.opens.iter().any(|it| it.what == TIMER)
    }

    /// It woke by itself. Where nothing else has ended that was its timer.
    fn rang(&mut self) {
        let quiet = self.left.is_none_or(|left| left == 0) && !self.inside.any();
        let first = self.opens.iter().position(|it| it.once);
        if let Some(at) = first.filter(|_| quiet && !std::mem::take(&mut self.ended)) {
            self.opens.remove(at);
        }
        self.ended = false;
    }

    /// As far as it said this still goes on in it and ends with it: "a browser and 2 timers".
    fn holds_open(&self) -> Option<String> {
        let mut all: BTreeMap<&str, usize> = BTreeMap::new();
        // Some are known in both ways. One that says that nothing runs on knows it of these.
        let known = |part: &String| self.left != Some(0) && self.opens.iter().all(|it| it.part != *part);
        let inside = self.inside.kinds().filter(|(part, _)| known(part)).map(|it| it.1);
        inside.chain(self.opens.iter().map(|it| it.what)).for_each(|it| *all.entry(it).or_default() += 1);
        let nameless = all.remove("").map(|_| "something that was still running".to_owned());
        let named = all.into_iter().map(|(it, n)| if n == 1 { format!("a {it}") } else { format!("{n} {it}s") });
        let mut all: Vec<_> = named.chain(nameless).collect();
        let last = all.pop()?;
        Some(if all.is_empty() { last } else { format!("{} and {last}", all.join(", ")) })
    }

    /// Who it is, for the skills that it takes.
    fn works(&self, thing: ThingId) -> counts::Works<'_> {
        counts::Works { thing, agent: &self.agent, folder: &self.folder, skills: &self.skills }
    }

    fn serving(&mut self, host: &Arc<Host>, serves: bool) -> Result<()> {
        if serves {
            host.write(Keep::Disk, |w| self.inside.servers(w))?;
        }
        self.runs.serves = serves;
        Ok(())
    }

    /// So many things run on in it.
    fn runs(&mut self, count: usize, names: &[String]) {
        self.ended |= count < self.runs.count;
        // "Nothing" says nothing of a command that it does not tell of.
        self.left = (count > 0 || self.says_commands).then_some(count);
        let names = names.iter().take(count.min(32)).map(|it| words::line(it)).filter(|it| !it.is_empty()).collect();
        // Said once more it is what it was.
        let serves = self.runs.serves && self.runs.count == count && self.runs.names == names;
        self.runs = Background { count, names, serves };
    }
}

/// The next that one of them says, and which one. Nothing: it is gone, or has said all.
async fn hears(all: &mut [Live]) -> (usize, Option<Event>) {
    let until = all.iter().enumerate().filter_map(|(at, live)| Some((live.until?, at))).min();
    let next = std::future::poll_fn(|cx| {
        let heard = |(at, live): (usize, &mut Live)| match live.session.events.poll_recv(cx) {
            std::task::Poll::Ready(event) => Some((at, event)),
            std::task::Poll::Pending => None,
        };
        all.iter_mut().enumerate().find_map(heard).map_or(std::task::Poll::Pending, std::task::Poll::Ready)
    });
    match until {
        Some((until, at)) => tokio::time::timeout_at(until, next).await.unwrap_or((at, None)),
        None => next.await,
    }
}

/// So long a program has to say how the last thing ended that ran on in it.
const SAYS: Duration = Duration::from_secs(2);

/// A name that Nova made of the first words.
struct Naming {
    was: String,
    /// Words that say nothing. Its program is asked when there is an answer to them, too.
    vague: Option<String>,
    /// The person wants another name than this. When its program has none it is this one.
    anew: Option<String>,
}

/// What is written down once there is a thread.
struct Early {
    soon: Soon,
    /// What it was told before anything else.
    about: String,
    resume: Option<String>,
    model: Option<String>,
    /// Who was signed in as it began. Nothing was said to it yet, so that counts from its first message on.
    who: tokio::sync::oneshot::Receiver<Option<nova_model::health::Who>>,
}

/// Sending again keeps the message id, even when the same agent is chosen.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Attempt {
    pub(super) id: ItemId,
    rev: Rev,
}

impl Attempt {
    pub fn of(item: &Item) -> Self {
        Self { id: item.id, rev: item.rev }
    }

    /// The same one, when nothing but whom it is for has changed since: "Send now" and a switch can come at the same moment.
    fn follows(self, w: &Write) -> Result<Self> {
        let moved = w.kept::<(Rev, Rev)>(MOVED, self.id.0)?.filter(|it| (it.0..=it.1).contains(&self.rev));
        let Some((_, rev)) = moved else { return Ok(self) };
        Ok(w.item(self.id)?.filter(|it| it.rev == rev).map_or(self, |it| Self::of(&it)))
    }

    fn waiting(self, w: &Write, pick: &Pick) -> Result<Option<Item>> {
        let Some(item) = w.item(self.id)?.filter(|it| it.rev == self.rev) else { return Ok(None) };
        let Body::Said(Said { sent: Sent::Waiting, pick: Some(who), .. }) = &item.body else { return Ok(None) };
        Ok((accounts::resolve(w, item.thing, who)? == *pick).then_some(item))
    }
}

/// What the program is to do now, or does by itself.
enum What {
    Message(Attempt, Box<Said>, Pick),
    Shorten,
    Own,
}

/// What came of starting a program.
enum Started {
    Yes,
    No(Why),
    /// The thread is gone.
    Leave,
}

/// What a running turn has to deal with.
enum Next {
    Event(Option<Event>),
    /// From a program that worked here before, by its place.
    Aside(usize, Option<Event>),
    Order(Order),
    Late,
    /// A turn that nobody asked for has said nothing for a while.
    Nobody,
    /// What was to be read now was handed over, and had its time.
    Unread,
    /// It has the message, and not a sign came for a while.
    Unheard,
}

/// Whose turn runs in the program, as far as it said.
#[derive(Clone, Copy, PartialEq)]
enum Runs {
    Nothing,
    /// The agent woke by itself.
    Own,
    Message,
}

/// The turn in memory. What must outlive the host is in the store.
struct Running {
    run: RunId,
    agent: String,
    /// The one that was chosen for it, or the one that the agent says it is.
    model: Option<String>,
    at: Ms,
    /// What was handed over and has no end yet, and the turn that is kept for it.
    message: Option<(ItemId, RunId)>,
    /// No message: it makes its memory shorter, under this name. That is no turn, for nothing is said in it.
    shortens: Option<RunId>,
    runs: Runs,
    /// Only the first event after an unsolicited start can identify it as a replay.
    first_event: bool,
    /// The program rejected the prompt before acknowledging it.
    refused_version: bool,
    /// When the person stopped it.
    stopped: Option<Ms>,
    /// It is stopped for this message, which somebody else gets.
    goes_on: Option<ItemId>,
    /// It said or did something, so who has it stands in the talk.
    speaks: bool,
    pick: Option<Pick>,
    /// When something last happened: the program spoke, or was asked to do something.
    heard: Instant,
    /// Until then its program waits by its own word, whatever else is told meanwhile.
    waits: Option<Instant>,
    /// When that was last written down for the windows.
    beat: Ms,
    tell: VecDeque<(Tell, Option<Attempt>)>,
    diary: Option<Diary>,
    steers: Vec<Attempt>,
    /// The person wants this message to go now, and whether it is on its way into the turn.
    now: Option<(Attempt, bool)>,
    /// Until when each of those may be read without leaving the step that runs. Another one that is to go now, or somebody who
    /// is to take over, changes nothing about that.
    reads: Vec<(Attempt, Instant)>,
    /// The turn is stopped so that this is read, and not by the person.
    cut_for: Option<ItemId>,
    /// In a turn that nobody asked for and that said no word: since when nothing new began, and whether a message may wait
    /// for its end.
    silent: Option<(Instant, bool)>,
    /// The person was told that nothing comes from its program.
    unheard: bool,
    /// The last that its program said is that it thinks.
    thinks: bool,
    /// When it began to think. Its first words may come long after that.
    thought: Option<Ms>,
    /// Stretches of words and calls by the program's own names for them.
    parts: HashMap<(char, String), ItemId>,
    /// The words that came just now belong to it, and it has so many bytes with them.
    grown: Option<(ItemId, usize)>,
    /// The steps whose page the person was asked about, for another browser.
    theirs: HashSet<String>,
    /// What runs, the newest last, each with its line in the list.
    calls: Vec<(String, Work, String)>,
    /// Which of them are tools of Nova.
    ours: HashMap<String, String>,
    asks: HashMap<AskId, String>,
    plan: Option<ItemId>,
    spent: Option<Spent>,
    /// The limit that it is about to end with is no everyday one.
    pays: bool,
    /// Why its request failed, when its driver knows.
    reason: Option<Reason>,
    done: mends::Done,
    /// It makes its memory shorter now.
    shortening: bool,
    /// How long only the model was at work, up to that moment.
    writes: (Duration, Instant),
    /// How it sends, where somebody wants to know.
    pieces: Option<Pieces>,
}

/// Keep the queue boundary until the worker or a restarted host ends this run.
const STOP_RUN: &str = "stop_run";
/// The first and the last version of a message that waits, between which only whom it is for has changed. Kept at it.
const MOVED: &str = "moved";

pub(super) fn stopping(w: &Write, run: RunId) -> Result<bool> {
    Ok(stop_boundary(w, run)?.is_some())
}

pub(super) fn stop_boundary(w: &Write, run: RunId) -> Result<Option<u64>> {
    w.kept::<u64>(STOP_RUN, run.0)
}

/// What waits up to `last` does not go out after it.
pub(super) fn stop_run(w: &mut Write, run: RunId, last: u64) -> Result<()> {
    crate::commands::cancel_run(w, run)?;
    w.keep(STOP_RUN, run.0, Some(&last))
}

/// All that is at the agent: what runs, and a message behind a turn of its own.
pub(super) fn stops(w: &mut Write, thing: ThingId) -> Result<()> {
    crate::commands::cancel_for(w, thing, crate::commands::STOPPED)?;
    let handed = |it: Item| match &it.body {
        Body::Said(said) if said.sent == Sent::Starting => it.run,
        _ => None,
    };
    let handed: Vec<_> = w.unfinished(thing)?.into_iter().filter_map(handed).collect();
    let (runs, last) = (w.turn(thing)?.map(|turn| turn.run), w.last(thing)?);
    runs.into_iter().chain(handed).try_for_each(|run| stop_run(w, run, last))
}

/// Ends the turn that runs in a thread, and everything in it that is still open. `next` is already at the agent and has
/// its own turn after this one. `stop` is when the person stopped it. `rows` when they were read already.
fn end_turn(
    w: &mut Write,
    thing: ThingId,
    mut ended: Ended,
    next: Option<ItemId>,
    stop: Option<Ms>,
    prompt: Option<(ItemId, RunId, &Pick)>,
    rows: Option<&sources::Rows>,
) -> Result<()> {
    let Some(turn) = w.turn(thing)? else { return Ok(()) };
    let boundary = w.kept::<u64>(STOP_RUN, turn.run.0)?;
    if boundary.is_some() {
        w.keep::<u64>(STOP_RUN, turn.run.0, None)?;
        (ended.why, ended.steered) = (Why::Stopped, None);
    }
    if let Why::Failed(words) = &mut ended.why {
        *words = words::clip(words, RESULT);
    }
    let answers = w.thing(thing)?.and_then(|it| it.answers).filter(|it| it.agent == of_account(&turn.agent).0);
    // The one that was chosen for it, unless its program said another name.
    ended.model = ended.model.or(answers.and_then(|it| it.model));
    ended.agent = of_account(&turn.agent).0.into();
    let end = turn.at + ended.took;
    // It worked only until it asked, and from the answer on. All else of it lies between the same two moments.
    ended.took = (ended.took - w.thing(thing)?.map_or(0, |it| it.times.waited(end))).max(ended.took.min(1));
    w.keep::<Stood>(STOOD, thing.0, None)?;
    // Somebody else was to go on with it, so it does not matter how this one came to its end, unless it was through.
    if ended.why == Why::Done {
        nobody_goes_on(w, thing)?;
    } else if let Some(item) = w.unfinished(thing)?.into_iter().find(takes_over) {
        ended.goes_on = Some(item.id);
    }
    // What waits was written for after a turn that went well. After one that did not, and after a stop, the person
    // decides: a message that began by itself would need a stop of its own. What was written after the stop goes out.
    let goes_on = ended.why == Why::Done || next.is_some() || ended.goes_on.is_some();
    let goes_on =
        |n: u64, at: Ms| goes_on || boundary.map_or_else(|| stop.is_some_and(|stop| at >= stop), |last| n > last);
    let hands_on = ended.goes_on.is_some();
    // It goes on by itself, see `cut_off_by_start`, or as soon as its plan opens again, see `waits_again`.
    let next_waits = next.map_or(Ok(None), |id| w.item(id))?.is_some_and(|it| waiting::is_waiting(&it));
    let by_itself = next_waits && matches!(ended.why, Why::Limit { .. } | Why::CutOff | Why::Failed(_));
    let at_limit = by_itself && matches!(ended.why, Why::Limit { .. });
    if matches!(ended.why, Why::Failed(_) | Why::Limit { .. } | Why::CutOff) && !hands_on && !by_itself {
        crate::commands::defer(w, thing, true)?;
    }
    let stopped = ended.why == Why::Stopped && !hands_on;
    let mut waits = next.is_some();
    let behind = w.last(thing)?;
    for mut item in w.unfinished(thing)? {
        match &mut item.body {
            Body::Said(_) if Some(item.id) == next => continue,
            Body::Said(said) if said.sent == Sent::Starting => {
                said.sent = Sent::Unsure;
                item.stands = item.stands.map(|_| behind);
                item.run.map_or(Ok(()), |run| w.keep::<u64>(STOP_RUN, run.0, None))?;
            }
            Body::Said(_) if goes_on(item.n, item.at) => {
                waits = true;
                continue;
            }
            Body::Said(said) => said.sent = Sent::NotSent,
            Body::Words { done, .. } => *done = true,
            Body::Thought { took, .. } => *took = Some((end - item.at).max(0)),
            Body::Call(call) if call.behind => continue,
            Body::Call(call) => {
                call.state = CallState::CutOff;
                // Who stopped all of it stopped those too.
                let stopped = stopped || hands_on || call.result == inside::STOPPING;
                if hands_on && call.result.is_empty() {
                    call.result = nova_model::LEFT_OFF.into();
                }
                call.helper.map_or(Ok(()), |helper| inside::over(w, helper, call, stopped))?;
            }
            // Asked with our own tool: it stays open, and the answer is the next message.
            Body::Ask(_) if item.run.is_none() && !stopped => continue,
            Body::Ask(ask) => ask.state = AskState::Over,
            Body::Did(_)
            | Body::Plan(_)
            | Body::Ended(_)
            | Body::Note(_)
            | Body::Compacted(_)
            | Body::Shared(_)
            | Body::Speaks(_)
            | Body::Unknown(_) => {
                continue;
            }
        }
        w.put_item(item)?;
    }
    let came = words::came_of(w, thing, Some(turn.run), &ended)?;
    if let Some(row) = w.thing(thing)? {
        let read = match rows {
            Some(_) => None,
            None => Some(sources::rows(&w.newest(thing, 0, sources::BACK)?, turn.run)),
        };
        if let Some(rows) = rows.or(read.as_ref()) {
            sources::ends(w, &row, &turn, rows, &mut ended)?;
        }
    }
    let (why, reason) = (ended.why.clone(), ended.reason);
    mends::over(w, thing, prompt.map(|it| it.0), why == Why::Done)?;
    let last = w.add(thing, ItemId::new(), Some(turn.run), Body::Ended(ended.clone()))?.n;
    let (resume, _) = w.talk(thing, &turn.agent)?;
    w.set_talk(thing, &turn.agent, resume.as_deref(), last)?;
    w.set_turn(thing, None)?;
    again::no_yes(w, thing)?;
    again::uses(w, thing, &[])?;
    if stopped {
        tools::let_go(w, thing)?;
    } else if !matches!(why, Why::Done | Why::CutOff) && !hands_on && !at_limit {
        goals::stop(w, thing)?;
    }
    if why == Why::Done && w.thing(thing)?.as_ref().is_some_and(errands::is_nova) {
        errands::turn_ends(w, thing, turn.run, turn.at)?;
    }
    let queued = waits;
    waits |= tools::over(w, thing)?;
    let own = tools::waiting(w, thing)?;
    let Some(mut thing) = w.thing(thing)? else { return Ok(()) };
    (thing.mark, thing.line, thing.again) = (came.0, came.1, None);
    thing.limit = words::limit(&why).filter(|_| !hands_on);
    // It stands there with its task, which another one can go on with.
    thing.at_it = thing.at_it.filter(|_| thing.limit.is_some());
    if waits {
        thing.mark = Mark::Working { work: Work::Think };
    }
    // A message that stood behind it is new work. The same task with another agent is not, nor the same message once more, nor
    // the next turn of a goal.
    if queued && !hands_on && (!by_itself || why == Why::CutOff) && !goals::is_on(&thing) {
        thing.next_task();
    }
    if hands_on || by_itself && !at_limit {
        thing.line = words::STARTING.into();
    } else if at_limit {
        (thing.waits, thing.line) = (true, words::WAITS_LIMIT.into());
    }
    if let Some(own) = own.filter(|(mark, _)| !waits || *mark == Mark::Asks) {
        (thing.mark, thing.line) = own;
    }
    thing.commands = if why == Why::Done { crate::commands::pending(w, thing.id)? } else { vec![] };
    if !hands_on && !at_limit {
        tools::answers_on(w, &thing, turn.run, &ended)?;
    }
    thing.touched = w.now;
    // Said with all else of it. By itself it would go to every window as one that still works.
    thing.times.next_turn(w.now);
    let (id, rests) = (thing.id, thing.mark == Mark::Stopped && !hands_on);
    if stopped {
        tools::stopped_summary(w, &thing)?;
    }
    w.put_thing(thing)?;
    rooms::begins(w, id)?;
    let prompt = prompt.filter(|(_, run, pick)| *run == turn.run && pick.agent == turn.agent);
    match why {
        Why::Done => {
            let model = prompt.and_then(|(_, _, pick)| pick.model.as_deref()).or(ended.model.as_deref());
            decisions::went_well(w, &turn.agent, model, turn.at)
        }
        Why::Stopped => Ok(()),
        why if rests => decisions::stopped(w, id, &turn, (&why, reason), prompt.map(|(id, _, pick)| (id, pick))),
        _ => Ok(()),
    }
}

/// Of a turn with more commands and changes than this nothing is said of what it measured.
const MANY: usize = 5_000;

/// What the commands of this turn measured before and after it changed the code. `since`: when it began. All of it is read, or
/// the first change could be one from its middle, and beside the writer, for a turn of hours has thousands of rows.
fn measured(finder: &Finder, thing: ThingId, run: RunId, since: Ms, ended: &Ended) -> Result<Vec<Measured>> {
    let mut items = vec![];
    finder.changed(thing, 0, since, |item| {
        let counts = matches!(&item.body, Body::Call(it) if matches!(it.tool, Tool::Run | Tool::Write));
        if counts && item.run == Some(run) && items.len() <= MANY {
            items.push(item);
        }
    })?;
    Ok(if items.len() > MANY { vec![] } else { proof::measured(items.iter(), ended) })
}

/// What the agent left running has ended with its program. It may have promised to come back when that is done.
/// `over`: what is to be said of that, and whether the session stands there for it.
fn left_ended(w: &mut Write, thing: ThingId, over: Option<(&str, bool)>) -> Result<()> {
    // Of each command that it waited for that is said by itself.
    let runs = |it: Item| matches!(it.body, Body::Call(call) if call.behind && call.tool == Tool::Run && call.state == CallState::Running);
    let answered = w.turn(thing)?.is_none()
        && w.thing(thing)?.is_some_and(|it| !it.commands.is_empty())
        && w.unfinished(thing).unwrap_or_default().into_iter().any(runs);
    // Of a damaged thread nobody can read what ran. Its worker says so, and the others start all the same.
    let _ = inside::cut(w, thing, |call| call.behind);
    // Words that went to one of its helpers between two turns: no end of a turn says what became of them.
    if w.turn(thing)?.is_none() {
        for item in w.unfinished(thing).unwrap_or_default() {
            take(w, Some(item.id), Sent::Unsure)?;
        }
    }
    let left = w.left(thing)?;
    if left {
        w.set_left(thing, false)?;
        w.change_thing(thing, |it| it.background = None)?;
    }
    // The person has deleted it.
    let over = if w.thing(thing)?.is_some() { over } else { None };
    let Some((says, stops)) = over.or((left && !answered).then_some((LEFT, true))) else { return Ok(()) };
    w.add(thing, ItemId::new(), None, Body::Note(says.into()))?;
    // It stands there with a message that waits for its plan, and that goes all the same.
    if !stops || w.thing(thing)?.is_some_and(|it| it.waits_for_plan()) {
        return Ok(());
    }
    show(w, thing, Mark::Stopped, Some(words::line(says)))
}

/// It is at work from the press on, so a second press is refused: it is done once.
pub fn shortens(w: &mut Write, thing: ThingId) -> Result<()> {
    w.keep(SHORTENS, thing.0, Some(&true))?;
    show(w, thing, Mark::Working { work: Work::Think }, Some(words::SHORTENS.into()))
}

/// One whose program is dead says so at once.
const GONE: Duration = Duration::from_secs(1);
/// So long a program has to read what it is to read now, from when it has it or from when the person says so. An agent that can
/// move a long command behind its turn needs about a second for that, and then the command goes on. After it the turn is
/// stopped, also when no step holds the words up and the model only thinks or writes: now means now.
const READS: Duration = Duration::from_millis(1500);
pub const RECEIPT: Duration = Duration::from_secs(5);

const ANSWER: &str = "The answer to that begins:";

/// The first message of a thread.
pub fn first(w: &Write, thing: ThingId) -> Result<Option<Said>> {
    let said = |it: Item| if let Body::Said(said) = it.body { Some(said) } else { None };
    Ok(w.oldest(thing, 64)?.into_iter().find_map(said))
}

/// How the newest answer in a thread begins, or that of this turn.
fn answer(w: &Write, thing: ThingId, run: Option<RunId>) -> Result<Option<String>> {
    let words = |it: Item| match it.body {
        Body::Words { text, .. } if run.is_none_or(|run| it.run == Some(run)) => {
            Some(text).filter(|it| !it.trim().is_empty())
        }
        _ => None,
    };
    Ok(w.newest(thing, 0, 64)?.into_iter().find_map(words).map(|text| words::clip(text.trim(), 1_000)))
}

/// Whether agents here name their sessions.
fn names(host: &Host, w: &Write) -> bool {
    w.thing(host.nova).ok().flatten().is_none_or(|it| !it.unnamed)
}

/// What was made shorter when the last host ended is as it was, and those threads rest.
pub fn pick_up(w: &mut Write) -> Result<()> {
    for (id, _) in w.all_kept::<bool>(SHORTENS)? {
        w.keep::<bool>(SHORTENS, id, None)?;
        if w.thing(ThingId(id))?.is_some() {
            rests(w, ThingId(id))?;
        }
    }
    Ok(())
}

/// What the person could say next belongs to the turn that is over, as long as it is the last thing in the thread.
fn offers(w: &mut Write, thing: ThingId, words: &str) -> Result<()> {
    let Some(mut item) = w.newest(thing, 0, 1)?.pop() else { return Ok(()) };
    // Whoever wants a command types it: one press on what an agent wrote must not be one.
    let is = |it: &String| !it.is_empty() && !rooms::asked(it).trim_start().starts_with('/');
    match &mut item.body {
        Body::Ended(end) if end.why == Why::Done => end.offers = Some(words.to_owned()).filter(is),
        _ => return Ok(()),
    }
    w.put_item(item)
}

/// Ends a turn that nobody runs any more, at the time of the last thing that is known of it.
pub fn cut_off(w: &mut Write, thing: ThingId) -> Result<()> {
    nobody_runs(w, thing, Why::CutOff, None)
}

/// The same, and this is what goes on after it.
pub fn cut_off_for(w: &mut Write, thing: ThingId, goes_on: ItemId) -> Result<()> {
    left_ended(w, thing, None)?;
    cuts(w, thing, Ended { why: Why::CutOff, goes_on: Some(goes_on), ..Ended::default() }, None)
}

/// It was stopped, handed over, or was no turn at all.
pub fn has_other_end(w: &Write, thing: ThingId, run: RunId) -> Result<bool> {
    Ok(stopping(w, run)? || is_handed_over(w, thing)? || w.kept::<bool>(SHORTENS, thing.0)?.is_some())
}

/// Who spoke last here.
pub fn spoke(w: &Write, thing: ThingId) -> Result<Option<Pick>> {
    w.kept(SPOKE, thing.0)
}

/// Whether a person wrote it.
pub fn by_person(it: &Item) -> bool {
    matches!(&it.body, Body::Said(said) if matches!(said.by, Who::Me | Who::Person(_)))
}

/// The same after a start of the engine. What a person wrote behind that turn was never sent, and it goes by itself, unless
/// nobody knows whether the one before it was read.
pub fn cut_off_by_start(w: &mut Write, thing: ThingId) -> Result<()> {
    // One that nobody can read stops its own thread only, and not the start.
    let Some(turn) = w.turn(thing)? else { return cut_off(w, thing) };
    let unsure = |it: &Item| matches!(&it.body, Body::Said(said) if said.sent == Sent::Starting);
    let stays = w.unfinished(thing)?.iter().any(unsure) || stopping(w, turn.run)?;
    let next = waiting::in_order(w, thing)?.into_iter().next().filter(|it| !stays && by_person(it));
    nobody_runs(w, thing, Why::CutOff, next.map(|it| it.id))
}

fn nobody_runs(w: &mut Write, thing: ThingId, why: Why, next: Option<ItemId>) -> Result<()> {
    left_ended(w, thing, None)?;
    cuts(w, thing, Ended { why, ..Ended::default() }, next)
}

fn cuts(w: &mut Write, thing: ThingId, ended: Ended, next: Option<ItemId>) -> Result<()> {
    let Some(turn) = w.turn(thing)? else { return Ok(()) };
    let last = w.newest(thing, 0, 1)?.first().map_or(turn.at, |i| i.at);
    // What it did since then nobody knows, and the computer may have been off.
    w.change_thing(thing, |it| it.times.end(last.max(it.touched)))?;
    end_turn(w, thing, Ended { took: (last - turn.at).max(0), ..ended }, next, None, None, None)
}

/// The one who was at work here broke. Gives what is to go on by itself, and whether that is what it broke at before anybody
/// had it. `before`: with that it went on already, and this was the second time.
pub fn broke(w: &mut Write, nova: ThingId, thing: ThingId, before: Option<Attempt>) -> Result<(Option<Attempt>, bool)> {
    let why = Why::Failed(words::BROKE.into());
    let runs = w.turn(thing)?.is_some();
    windows::over(w, thing, true)?;
    if w.kept::<bool>(SHORTENS, thing.0)?.is_some() {
        w.keep::<bool>(SHORTENS, thing.0, None)?;
        if thing != nova {
            not_shorter(w, thing, words::BROKEN)?;
        }
    }
    nobody_runs(w, thing, why.clone(), None)?;
    // As `Worker::next` takes them, but for one that was to go now: that stands where it was written.
    let next = |w: &Write| -> Result<Option<Item>> {
        let mut all = w.unfinished(thing)?;
        all.retain(|it| matches!(&it.body, Body::Said(said) if said.sent == Sent::Waiting));
        let at = all.iter().position(takes_over).unwrap_or(0);
        Ok(if all.is_empty() { None } else { Some(all.swap_remove(at)) })
    };
    let Some(item) = next(w)? else {
        if goals::waiting(w, thing)?.is_some() {
            goals::fails(w, thing, words::BROKEN)?;
        } else if w.thing(thing)?.is_some_and(|it| it.busy()) {
            goals::stop(w, thing)?;
            rests(w, thing)?;
        }
        return Ok((None, false));
    };
    let it = Attempt::of(&item);
    if runs || before != Some(it) {
        return Ok((Some(it), !runs));
    }
    if let Body::Said(Said { pick: Some(pick), .. }) = &item.body {
        let pick = accounts::resolve(w, thing, pick)?;
        not_sent(w, item, &pick, "", &why)?;
    }
    Ok((next(w)?.map(|it| Attempt::of(&it)).filter(|next| *next != it), false))
}

/// What the person allowed for always in a thread, and to which agent. A program forgets it when it ends.
type Allowed = Vec<(String, Tool, String)>;
const ALLOWED: &str = "allowed";
const MOST: usize = 500;
/// How often the person took that back in a thread. A program can know a yes itself, so one that began before the last time
/// begins no turn any more. Words into a turn that it does already still reach it.
const TAKEN_BACK: &str = "taken-back";

fn taken_back(w: &Write, thing: ThingId) -> Result<u64> {
    Ok(w.kept(TAKEN_BACK, thing.0)?.unwrap_or_default())
}

pub fn allow(w: &mut Write, thing: ThingId, tool: &Tool, target: &str, wants: nova_model::Wants) -> Result<()> {
    // Its program keeps also what Nova cannot.
    w.change_thing(thing, |it| it.allowed = true)?;
    let holds = wants != nova_model::Wants::Title && tool.can_hold(target);
    let agent = w.turn(thing)?.map(|turn| of_account(&turn.agent).0.to_owned());
    let Some(agent) = agent.or(again::asked_by(w, thing)?).filter(|_| holds) else { return Ok(()) };
    let mut all = w.kept::<Allowed>(ALLOWED, thing.0)?.unwrap_or_default();
    let new = (agent, tool.clone(), target.to_owned());
    all.retain(|one| *one != new);
    all.push(new);
    let old = all.len().saturating_sub(MOST);
    w.keep(ALLOWED, thing.0, Some(&all.split_off(old)))
}

pub fn disallow(w: &mut Write, thing: ThingId) -> Result<()> {
    w.change_thing(thing, |it| it.allowed = false)?;
    let times = taken_back(w, thing)? + 1;
    w.keep(TAKEN_BACK, thing.0, Some(&times))?;
    again::no_yes(w, thing)?;
    w.keep::<Allowed>(ALLOWED, thing.0, None)
}

/// Bypass: nobody is asked whether its agent may do something. A room and a routine keep a rule of their own. `agent`: the
/// one that asks, when another one can be at work there.
pub fn is_free(w: &mut Write, thing: ThingId, agent: Option<&str>) -> Result<bool> {
    Ok(health::rights_with(w, thing, agent)? == Rights::All
        && !routines::alone(w, thing)?
        && rooms::table(w, thing)?.is_none())
}

fn allowed(w: &Write, thing: ThingId, agent: &str, tool: &Tool, target: &str) -> Result<bool> {
    if !tool.can_hold(target) || health::rights_of(w, thing)? == Rights::Reads {
        return Ok(false);
    }
    let all = w.kept::<Allowed>(ALLOWED, thing.0)?.unwrap_or_default();
    Ok(all.iter().any(|(by, what, of)| by == agent && what == tool && of == target))
}

/// Takes a message that still waits, for this turn. From here on it is never sent again by itself.
/// `into`: a turn that runs.
fn claim(w: &mut Write, mut item: Item, run: RunId, into: bool) -> Result<bool> {
    match &mut item.body {
        Body::Said(said) if said.sent == Sent::Waiting => {
            said.sent = Sent::Starting;
        }
        _ => return Ok(false),
    }
    item.run = Some(run);
    item.stands = into.then_some(item.n);
    crate::batches::took(w, &item)?;
    w.put_item(item)?;
    Ok(true)
}

/// This message was handed to nobody, and why is how its turn ends. `name`: of the agent that was to have it.
fn not_sent(w: &mut Write, item: Item, pick: &Pick, name: &str, why: &Why) -> Result<()> {
    not_sent_for(w, item, pick, name, why, (None, None))
}

/// The same when what its agent was asked for before this message failed. `known`: the reason, and when its plan is tried
/// again.
fn not_sent_for(
    w: &mut Write,
    mut item: Item,
    pick: &Pick,
    name: &str,
    why: &Why,
    known: (Option<Reason>, Option<Tries>),
) -> Result<()> {
    let Body::Said(said) = &mut item.body else { return Ok(()) };
    if said.sent != Sent::Waiting {
        return Ok(());
    }
    let (thing, run) = (item.thing, RunId::new());
    let (why, reason) = &decisions::told(name, why.clone(), known.0);
    if let Some(it) = stood_before(w, thing, pick, why)? {
        return stands_again(w, thing, it, not_begun(name, why));
    }
    let back = back_to(w, thing, pick, why)?;
    let tries = known.1.filter(|_| back.is_none());
    // At the limit of its plan it may wait, and that is decided below.
    said.sent = if tries.is_some() { Sent::Starting } else { Sent::NotSent };
    let goes_on = back.is_some() && said.takes_over(thing);
    (item.run, item.stands) = (Some(run), None);
    tools::helper_order(w, &item)?;
    w.put_item(item.clone())?;
    rooms::asks(w, thing, true)?;
    w.set_turn(thing, Some(&Turn { run, agent: pick.agent.clone(), at: w.now }))?;
    let (resume, knows) = w.talk(thing, &pick.agent)?;
    let goes_on = goes_on.then_some(item.id);
    let ended = Ended { why: why.clone(), took: 0, goes_on, reason: *reason, ..Ended::default() };
    let mut next = None;
    if let (Why::Limit { until }, Some(_)) = (why, tries) {
        let waits = waits_again(w, item.id, run, &pick.agent, *until, tries)? == AtPlan::Waits;
        next = waits.then_some(item.id);
    }
    take(w, Some(item.id), Sent::NotSent)?;
    end_turn(w, thing, ended, next, None, Some((item.id, run, pick)), None)?;
    // One that never started has heard no more than before.
    w.set_talk(thing, &pick.agent, resume.as_deref(), knows)?;
    back.map_or(Ok(()), |back| falls_back(w, item.id, pick, back, why))
}

/// Whether this message can wait for the plan of its agent: a person wrote it. What comes from others says on a card that it
/// could not go, and so does one in a room, where what is for the next agent would wait behind it.
fn can_wait(w: &Write, item: &Item) -> Result<bool> {
    let thing = item.thing;
    Ok(by_person(item)
        && matches!(&item.body, Body::Said(said) if !said.takes_over(thing))
        && w.thing(thing)?.is_some_and(|it| it.routine.is_none())
        && rooms::table(w, thing)?.is_none())
}

/// Messages that the limit of a plan sent back, and nobody has answered yet.
const REFUSED: &str = "refused-by-plan";
/// So long after its plan was to be open a message is tried again.
const TRIED: Ms = 3 * 60 * 60_000;

#[derive(Serialize, Deserialize)]
struct Refused {
    run: RunId,
    agent: String,
    /// Since when it is refused though the first time that was said is over, whatever short time is said then.
    since: Option<Ms>,
    /// See `Swarm::limit`.
    tries: Tries,
}

/// What becomes of a message whose turn met the limit of a plan.
#[derive(PartialEq)]
enum AtPlan {
    Waits,
    /// It did, and nobody waits for it any more.
    GivenUp,
    /// Something came of it, or it is none that waits.
    Ends,
}

/// The person sends it by hand, so it counts as new.
pub fn refused_no_more(w: &mut Write, item: ItemId) -> Result<()> {
    w.keep::<Refused>(REFUSED, item.0, None)
}

/// When the plan of this one is tried again, if that refused this message.
pub fn tried(w: &Write, item: ItemId, agent: &str) -> Result<Option<Tries>> {
    Ok(w.kept::<Refused>(REFUSED, item.0)?.filter(|it| it.agent == agent).map(|it| it.tries))
}

/// The turn of this message met the limit of a plan before anything came of it, so it waits for that like one that is written
/// later. Refused again after that it is tried for three hours more, and then the person decides on a card. `tries`: when
/// that plan is tried next.
fn waits_again(
    w: &mut Write,
    item: ItemId,
    run: RunId,
    agent: &str,
    until: Option<Ms>,
    tries: Option<Tries>,
) -> Result<AtPlan> {
    let before = w.kept::<Refused>(REFUSED, item.0)?;
    refused_no_more(w, item)?;
    let Some(mut item) = w.item(item)?.filter(|it| it.run == Some(run)) else { return Ok(AtPlan::Ends) };
    let newest = w.newest(item.thing, 0, 100)?;
    let came = |it: &Item| {
        it.run == Some(run)
            && it.id != item.id
            && !matches!(it.body, Body::Note(_) | Body::Compacted(_) | Body::Speaks(_) | Body::Ended(_))
    };
    if !can_wait(w, &item)? || newest.iter().any(came) {
        return Ok(AtPlan::Ends);
    }
    let Body::Said(said) = &mut item.body else { return Ok(AtPlan::Ends) };
    if !matches!(said.sent, Sent::Starting | Sent::Taken | Sent::Waiting) || said.left_out {
        return Ok(AtPlan::Ends);
    }
    // One line in the talk says that its plan is used up, and not one for each time that it was tried.
    let old = |it: &Item| before.as_ref().is_some_and(|before| it.run == Some(before.run));
    for mut end in newest.into_iter().filter(old) {
        if let Body::Ended(ended) = &mut end.body {
            ended.goes_on = Some(item.id);
            w.put_item(end)?;
        }
    }
    let here = before.as_ref().filter(|it| it.agent == agent);
    let since = match until {
        // This is another limit.
        Some(until) if until - w.now >= swarm::LATER => None,
        _ if here.is_some() || tries.is_some_and(|it| it.1 > 0) => here.and_then(|it| it.since).or(Some(w.now)),
        _ => None,
    };
    let tries = tries.filter(|it| until.is_some() && since.is_none_or(|since| it.0 <= since + TRIED));
    said.sent = match tries {
        Some(_) => Sent::Waiting,
        None if before.is_some() => Sent::NotSent,
        None => return Ok(AtPlan::Ends),
    };
    if let Some(tries) = tries {
        w.keep(REFUSED, item.id.0, Some(&Refused { run, agent: agent.into(), since, tries }))?;
    }
    w.put_item(item)?;
    Ok(if tries.is_some() { AtPlan::Waits } else { AtPlan::GivenUp })
}

/// Who spoke last in a thread. Kept there.
const SPOKE: &str = "spoke";

/// Where a session stood at the limit of a plan when the person gave it to another agent. Kept until that one has begun.
const STOOD: &str = "stood-at-limit";

#[derive(Serialize, Deserialize)]
struct Stood {
    who: Pick,
    limit: AtLimit,
    /// Its message waited there, and nothing had come of that yet.
    waits: bool,
    /// What the talk says when the other one begins, where nobody pressed anything. Empty: the person did.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    alone: String,
}

/// With which message, and which agent, a session came back to the limit where it stood. That one is not tried by itself again.
const CAME_BACK: &str = "came-back-to-limit";

/// Where it stands again, now that this one could not begin.
fn stood_before(w: &Write, thing: ThingId, pick: &Pick, why: &Why) -> Result<Option<Stood>> {
    let own = |it: &Stood| it.who.agent != of_account(&pick.agent).0;
    Ok(if not_its_own(why) { None } else { w.kept::<Stood>(STOOD, thing.0)?.filter(own) })
}

/// The other one had this message, or nearly, and it waits again.
fn waits_anew(w: &mut Write, item: ItemId) -> Result<bool> {
    let Some(mut item) = w.item(item)? else { return Ok(false) };
    let Body::Said(said) = &mut item.body else { return Ok(false) };
    if said.left_out || !matches!(said.sent, Sent::Starting | Sent::Taken) {
        return Ok(false);
    }
    said.sent = Sent::Waiting;
    w.put_item(item)?;
    Ok(true)
}

/// The one line that says why it stands there again. `name`: of the agent that could not begin.
fn not_begun(name: &str, why: &Why) -> String {
    match why {
        Why::Failed(words) => {
            // It waits and goes by itself, so nobody has to send it again.
            let asks = |it: &str| ["send again", "send it again"].iter().any(|say| it.contains(say));
            let says = words.split_inclusive(". ").filter(|it| !asks(it)).collect::<String>();
            format!("{name} couldn't start. {}", words::clip(says.trim_end(), RESULT)).trim_end().into()
        }
        _ => format!("{name} has also reached its limit."),
    }
}

/// All of it is as before the press: what waits there waits for that plan again, and a task stands at its limit with its card.
/// The one of that plan is not asked for it, for it would only say its limit once more.
fn stands_again(w: &mut Write, thing: ThingId, it: Stood, says: String) -> Result<()> {
    if let Some((item, other)) = swarm::begins_with(w, thing)? {
        w.keep(CAME_BACK, thing.0, Some(&(item, of_account(&other.agent).0)))?;
    }
    w.change_thing(thing, |row| row.kind = Kind::Thread { pick: Some(it.who.clone()) })?;
    waits_for(w, thing, &it.who)?;
    w.add(thing, ItemId::new(), None, Body::Note(says))?;
    if it.waits {
        w.keep::<Stood>(STOOD, thing.0, None)?;
        return w.change_thing(thing, |row| {
            (row.mark, row.line) = (Mark::Working { work: Work::Think }, words::WAITS_LIMIT.into());
            (row.limit, row.waits) = (Some(it.limit), true);
        });
    }
    nobody_goes_on(w, thing)?;
    w.change_thing(thing, |row| (row.at_it, row.waits) = (Some(it.who.clone()), false))?;
    let agent = accounts::resolve(w, thing, &it.who)?.agent;
    w.set_turn(thing, Some(&Turn { run: RunId::new(), agent, at: w.now }))?;
    let ended = Ended { why: Why::Limit { until: it.limit.until }, ..Ended::default() };
    end_turn(w, thing, ended, None, None, None, None)
}

/// That Nova broke is nobody's fault but its own.
fn not_its_own(why: &Why) -> bool {
    // The second is from before 0.0.15, in sessions that are kept.
    let broke = |it: &String| it == words::BROKE || it == "Nova broke here. Send again.";
    !matches!(why, Why::Failed(_) | Why::Limit { .. }) || matches!(why, Why::Failed(it) if broke(it))
}

/// Who works in a thread now, as far as it has said or done something.
pub fn speaks_now(w: &Write, thing: ThingId) -> Result<Option<Pick>> {
    let chosen = || Ok(w.thing(thing)?.and_then(|it| if let Kind::Thread { pick } = it.kind { pick } else { None }));
    w.kept::<Pick>(SPOKE, thing.0)?.map_or_else(chosen, |it| Ok(Some(it)))
}

/// Who spoke here before, when it is this one's own fault that nothing came of it. With another account it is the same one:
/// only the person goes back to that.
fn back_to(w: &Write, thing: ThingId, pick: &Pick, why: &Why) -> Result<Option<Pick>> {
    if not_its_own(why) {
        return Ok(None);
    }
    let same_account = |it: &Pick| {
        it.agent == pick.agent || of_account(&it.agent).1.is_empty() && of_account(&pick.agent).1.is_empty()
    };
    Ok(w.kept::<Pick>(SPOKE, thing.0)?.filter(same_account).filter(|it| it != pick).map(|it| accounts::plain(&it)))
}

/// This one could not begin, so the one before stays chosen. The message is for that one now, when the person sends it
/// again. A task that was handed over goes back by itself.
fn falls_back(w: &mut Write, item: ItemId, pick: &Pick, before: Pick, why: &Why) -> Result<()> {
    let Some(mut item) = w.item(item)? else { return Ok(()) };
    let thing = item.thing;
    let Body::Said(said) = &mut item.body else { return Ok(()) };
    let goes_on = said.takes_over(thing) && said.sent != Sent::TakenBack;
    match said.sent {
        Sent::NotSent | Sent::Taken if goes_on => said.sent = Sent::Waiting,
        Sent::Taken if !said.left_out => said.sent = Sent::NotSent,
        _ => {}
    }
    said.pick = Some(before.clone());
    w.put_item(item)?;
    if goes_on {
        let words =
            if let Why::Failed(words) = why { words::clip(words, RESULT) } else { "Plan limit reached.".into() };
        w.add(thing, ItemId::new(), None, Body::Note(words))?;
    }
    w.change_thing(thing, |it| {
        if let Kind::Thread { pick: chosen } = &mut it.kind
            && *chosen == Some(accounts::plain(pick))
        {
            *chosen = Some(before);
        }
    })?;
    if goes_on { goes_on_there(w, thing) } else { Ok(()) }
}

fn goes_on_there(w: &mut Write, thing: ThingId) -> Result<()> {
    let goes = |it: &mut Thing| {
        (it.mark, it.line, it.limit) = (Mark::Working { work: Work::Think }, words::STARTING.into(), None)
    };
    crate::acts::by_itself(w, thing, |w| w.change_thing(thing, goes))
}

/// The agents of which the talk has said it.
const INSTEAD: &str = "asks_instead";

/// The person chose Auto, and this one has no such check. Its talk says so once.
fn asks_instead(w: &mut Write, thing: ThingId, agent: &str, label: &str) -> Result<()> {
    let mut said = w.kept::<Vec<String>>(INSTEAD, thing.0)?.unwrap_or_default();
    let agent = of_account(agent).0;
    if said.iter().any(|it| it == agent) {
        return Ok(());
    }
    said.push(agent.into());
    w.keep(INSTEAD, thing.0, Some(&said))?;
    w.add(thing, ItemId::new(), None, Body::Note(format!("{label} doesn't support Auto, so it asks first."))).map(drop)
}

/// This one says or does something in a thread. When it was somebody else before, the talk says so first.
fn speaks(w: &mut Write, thing: ThingId, run: RunId, who: Pick) -> Result<()> {
    let alone = w.kept::<Stood>(STOOD, thing.0)?.map(|it| it.alone).filter(|it| !it.is_empty());
    w.keep::<Stood>(STOOD, thing.0, None)?;
    let got = w.kept::<String>(GOT, thing.0)?;
    if got.is_some() {
        w.keep::<String>(GOT, thing.0, None)?;
    }
    if let Some(says) = alone {
        w.keep(SPOKE, thing.0, Some(&who))?;
        return w.add(thing, ItemId::new(), Some(run), Body::Note(says)).map(|_| ());
    }
    let before = w.kept::<Pick>(SPOKE, thing.0)?;
    if before.as_ref() == Some(&who) {
        return Ok(());
    }
    w.keep(SPOKE, thing.0, Some(&who))?;
    let other = before.as_ref().is_some_and(|it| of_account(&it.agent).0 != of_account(&who.agent).0);
    if let Some(label) = got.filter(|_| other) {
        w.add(thing, ItemId::new(), Some(run), Body::Note(words::got_summary(&label)))?;
    }
    if before.is_some_and(|before| before.agent != who.agent || before.model != who.model) {
        w.add(thing, ItemId::new(), Some(run), Body::Speaks(who))?;
    }
    Ok(())
}

/// What waits in a thread is for this one now.
pub fn waits_for(w: &mut Write, thing: ThingId, who: &Pick) -> Result<bool> {
    let mut any = false;
    for mut item in w.unfinished(thing)? {
        if let Body::Said(Said { sent: Sent::Waiting, pick: Some(pick), .. }) = &mut item.body
            && pick != who
        {
            pick.clone_from(who);
            any = true;
            let (id, had) = (item.id, item.rev);
            let from = w.kept::<(Rev, Rev)>(MOVED, id.0)?.filter(|it| it.1 == had).map_or(had, |it| it.0);
            w.put_item(item)?;
            if let Some(now) = w.item(id)? {
                w.keep(MOVED, id.0, Some(&(from, now.rev)))?;
            }
        }
    }
    Ok(any)
}

fn takes_over(item: &Item) -> bool {
    matches!(&item.body, Body::Said(said) if said.sent == Sent::Waiting && said.takes_over(item.thing))
}

/// Somebody else is to go on with what is at work here.
pub fn is_handed_over(w: &Write, thing: ThingId) -> Result<bool> {
    Ok(w.unfinished(thing)?.iter().any(takes_over))
}

/// Another one goes on with the task that is at work in a thread, or that stands still at the limit of a plan. It is one
/// message that nobody sees: kept before anything ends, so also a dead engine loses nothing, and taken once like any other.
pub fn hands_over(w: &mut Write, thing: ThingId, who: &Pick) -> Result<acts::Then> {
    let Some(it) = w.thing(thing)?.filter(|it| it.is_thread() && !it.inside) else {
        return tools::refuse(NoCode::Invalid, "No agent is working here.");
    };
    let runs = w.turn(thing)?.is_some();
    let chosen = if let Kind::Thread { pick } = &it.kind { pick.clone() } else { None };
    let from = it.at_it.clone().or(chosen).filter(|from| from.agent != who.agent);
    if let Some((from, limit)) = from.zip(it.limit).filter(|_| !runs)
        && w.kept::<Stood>(STOOD, thing.0)?.is_none()
    {
        w.keep(STOOD, thing.0, Some(&Stood { who: from, limit, waits: it.waits, alone: String::new() }))?;
    }
    w.change_thing(thing, |it| it.kind = Kind::Thread { pick: Some(who.clone()) })?;
    waits_for(w, thing, who)?;
    // What waits for its plan has not begun, so there is nothing to hand over but the message.
    if !runs && (it.limit.is_none() || it.waits) {
        // It may have asked for another account.
        crate::decisions::chose(w, thing, &nova_model::Does::Model)?;
        return Ok(Some((thing, Order::Look)));
    }
    let item = match w.unfinished(thing)?.into_iter().find(takes_over) {
        Some(item) => item,
        None => {
            let (by, text, pick) = (Who::Agent(thing), nova_model::TAKES_OVER.into(), Some(who.clone()));
            let said = Said {
                by,
                text,
                files: vec![],
                pick,
                sent: Sent::Waiting,
                answers: vec![],
                left_out: false,
                chosen: vec![],
            };
            w.add(thing, ItemId::new(), None, Body::Said(said))?
        }
    };
    if !runs {
        // It stood at the limit. That is over in the same moment, in its row and in the talk.
        let last = w.newest(thing, 0, 50)?.into_iter().filter(|i| matches!(i.body, Body::Ended(_))).max_by_key(|i| i.n);
        if let Some(mut last) = last
            && let Body::Ended(ended) = &mut last.body
        {
            ended.goes_on = Some(item.id);
            w.put_item(last)?;
        }
        w.change_thing(thing, |it| it.limit = None)?;
    }
    acts::goes_on(w, thing)?;
    Ok(Some((thing, if runs { Order::Now(Attempt::of(&item)) } else { Order::Look })))
}

/// It stands at the limit of its plan, and the person chose once who goes on then. True: that one has it now. Never one that
/// has nothing left either, and none that could not begin with this very message.
pub fn goes_on_alone(
    w: &mut Write,
    thing: ThingId,
    used_up: impl Fn(&Pick) -> bool,
    name: impl Fn(&str) -> String,
) -> Result<bool> {
    let at_limit = |it: &Thing| it.is_thread() && !it.inside && it.on.is_none() && it.limit.is_some();
    let Some(it) = w.thing(thing)?.filter(at_limit) else { return Ok(false) };
    let chosen = if let Kind::Thread { pick } = it.kind { pick } else { None };
    let Some(from) = it.at_it.or(chosen).map(|it| of_account(&it.agent).0.to_owned()) else { return Ok(false) };
    let Some(to) = accounts::then(w, &from)?.filter(|to| to.agent != from) else { return Ok(false) };
    if used_up(&accounts::resolve(w, thing, &to)?) {
        return Ok(false);
    }
    let first = swarm::begins_with(w, thing)?.map(|it| it.0);
    if first.is_some() && w.kept::<(ItemId, String)>(CAME_BACK, thing.0)? == first.map(|it| (it, to.agent.clone())) {
        return Ok(false);
    }
    hands_over(w, thing, &to)?;
    if let Some(mut stood) = w.kept::<Stood>(STOOD, thing.0)? {
        stood.alone = format!("{} reached its plan limit. {} continues.", name(&from), name(&to.agent));
        w.keep(STOOD, thing.0, Some(&stood))?;
    }
    Ok(true)
}

/// The person stops all of it, so nobody takes it over.
pub fn nobody_goes_on(w: &mut Write, thing: ThingId) -> Result<()> {
    for mut item in w.unfinished(thing)?.into_iter().filter(takes_over) {
        if let Body::Said(said) = &mut item.body {
            said.sent = Sent::TakenBack;
            w.put_item(item)?;
        }
    }
    Ok(())
}

/// The same with the oldest message that waits, while nobody is at it.
pub fn never_sent(w: &mut Write, thing: ThingId, why: &Why) -> Result<()> {
    let waits = |item: Item| match &item.body {
        Body::Said(Said { sent: Sent::Waiting, pick: Some(pick), .. }) => Some((pick.clone(), item)),
        _ => None,
    };
    let Some((pick, item)) = w.unfinished(thing)?.into_iter().find_map(waits) else { return Ok(()) };
    let pick = accounts::resolve(w, thing, &pick)?;
    not_sent(w, item, &pick, "", why)
}

/// The same with this one.
pub fn is_not_sent(w: &mut Write, item: Item, why: &Why) -> Result<()> {
    let Body::Said(Said { pick: Some(pick), .. }) = &item.body else { return Ok(()) };
    let pick = accounts::resolve(w, item.thing, pick)?;
    not_sent(w, item, &pick, "", why)
}

/// Changes the thread's row, if it is still there.
fn show(w: &mut Write, thing: ThingId, mark: Mark, line: Option<String>) -> Result<()> {
    if matches!(mark, Mark::Working { .. }) && tools::asks(w, thing)? {
        return Ok(());
    }
    let now = w.now;
    w.change_thing(thing, |it| showing(it, now, mark, line))
}

fn showing(it: &mut Thing, now: Ms, mark: Mark, line: Option<String>) {
    (it.mark, it.limit, it.again, it.waits) = (mark, None, None, false);
    it.does(now);
    if let Some(line) = line {
        it.line = line;
    }
}

/// The program says how full its memory is. How often it was shortened only we know.
fn fills(w: &mut Write, thing: ThingId, agent: &str, fill: Fill) -> Result<()> {
    mends::fills(w, thing, agent, &fill)?;
    w.change_thing(thing, |it| {
        it.fill = Some(Fill { shortened: it.fill.map_or(0, |before| before.shortened), ..fill });
    })
}

/// How small its memory got that time, which its program says only after that.
fn got_small(w: &mut Write, compacted: Option<ItemId>, used: u64) -> Result<()> {
    if let Some(mut item) = compacted.map_or(Ok(None), |id| w.item(id))?
        && let Body::Compacted(it) = &mut item.body
        && it.was.is_some_and(|was| used < was)
    {
        it.now = Some(used);
        w.put_item(item)?;
    }
    Ok(())
}

/// Which model it really is: the person may have left that to the program. In a room there are many.
pub fn answers(w: &mut Write, thing: ThingId, who: Pick) -> Result<()> {
    let Some(is) = w.thing(thing)?.filter(Thing::is_thread) else { return Ok(()) };
    let mut it = is.clone();
    // One that just started says it for the turn that comes, and what ran before was another.
    if let Some(model) = who.model.as_ref().filter(|it| !it.is_empty())
        && (it.inside || w.turn(thing)?.is_some())
    {
        it.runs_with(model, w.now);
    }
    it.answers = Some(who);
    if it == is { Ok(()) } else { w.put_thing(it) }
}

/// The model that this one runs with now.
fn runs_as(live: Option<&Live>, agent: &str) -> Pick {
    let (model, effort) = live.map(|it| (it.pick.model.clone(), it.pick.effort.clone())).unwrap_or_default();
    Pick { agent: agent.into(), model, effort }
}

/// Where that stands if its size is still to come. Nova does that by itself all the time, and says nothing of it.
fn shortened(host: &Arc<Host>, thing: ThingId, agent: &str, mut it: Compacted, fresh: bool) -> Result<Option<ItemId>> {
    host.passes.forgets(thing);
    host.write(Keep::Soon, |w| {
        // Before it counts as not told any more what its words can hold.
        if !it.says.trim().is_empty() {
            words::sums_up(w, thing, it.says.trim().into())?;
        }
        tools::says_again(w, thing)?;
        mends::shortened(w, thing, agent)?;
        w.change_thing(thing, |row| {
            if let Some(fill) = &mut row.fill {
                fill.shortened += 1;
                // Its program may have said the new size already. Only a fresh reading may become `was`.
                it.was = it.was.or(fresh.then_some(fill.used).filter(|was| it.now.is_none_or(|now| now < *was)));
            }
        })?;
        memory::forgot(w, thing)?;
        whereabouts::forgot(w, thing)?;
        if thing == host.nova {
            return own::forgot(w, thing).map(|()| None);
        }
        let (id, open) = (ItemId::new(), it.now.is_none());
        w.add(thing, id, None, Body::Compacted(it))?;
        Ok(open.then_some(id))
    })
}

/// What an agent is told before anything else.
#[derive(Default)]
struct About {
    says: String,
    /// What was said here before it is in there, or goes with its first message.
    tells: bool,
    later: bool,
}

/// By thread: the name of the one that was told what was said before it. Its talk says so once it speaks.
const GOT: &str = "got-summary";

fn got_summary(w: &mut Write, thing: ThingId, label: &str) -> Result<()> {
    let says = rooms::table(w, thing)?.is_none().then(|| label.to_owned());
    w.keep(GOT, thing.0, says.as_ref())
}

/// Its program had the old talk no more, and nobody can say whether the same one is signed in.
const TOLD_ANEW: &str = "The agent's session was missing, so Nova sent it a summary.";

fn not_shorter(w: &mut Write, thing: ThingId, why: &str) -> Result<()> {
    let note = Body::Note(format!("Couldn't compact memory: {why}"));
    w.add(thing, ItemId::new(), None, note).map(drop)
}

/// Closes the words and thoughts that still stream, but not `but`.
fn hush(w: &mut Write, thing: ThingId, but: Option<ItemId>) -> Result<()> {
    for mut item in w.unfinished(thing)? {
        match &mut item.body {
            _ if Some(item.id) == but => continue,
            Body::Words { done, .. } => *done = true,
            Body::Thought { took, .. } => *took = Some((w.now - item.at).max(0)),
            _ => continue,
        }
        w.put_item(item)?;
    }
    Ok(())
}

/// Its program is to copy the first and calls its talk by the second, and that is no copy: what is said next would go into a
/// session that Nova did not begin. As long as it says the mark back it does not know yet.
fn is_original(original: Option<&str>, now: Option<&str>) -> bool {
    let (Some(original), Some(now)) = (original, now) else { return false };
    nova_agents::original(now) != Some(original) && !nova_agents::is_copy(original, now)
}

impl Worker {
    pub fn new(host: Arc<Host>, thing: ThingId) -> (mpsc::UnboundedSender<Order>, Self) {
        let (send, orders) = mpsc::unbounded_channel();
        let wants = Wants::default();
        (
            send,
            Self {
                host,
                thing,
                orders,
                live: None,
                wants,
                tidied: false,
                slash: false,
                first: None,
                begins: None,
                early: vec![],
                aside: vec![],
                timers: 0,
                ahead: false,
                over: false,
                stood: false,
                compacted: None,
                fill_fresh: true,
                work: sources::Work::default(),
            },
        )
    }

    pub async fn work(mut self) {
        loop {
            // The others go on waiting for their plan, if they do.
            self.first = self.wants.now.or(self.first);
            let on = match self.next() {
                Ok(Some((item, ..))) if self.goes_to_helper(Attempt::of(&item), RunId::new()) => true,
                Ok(Some((item, said, _))) if self.owes_receipt(&item, &said) => self.rest(Some((&item, &said))).await,
                Ok(Some((item, said, folder))) if self.may_begin(&item, &said) => {
                    self.message(item, said, folder).await
                }
                // Whoever gives it a place wakes it again.
                Ok(Some(_)) => self.rest(None).await,
                Ok(None) if self.goes_elsewhere() => {
                    self.wants = Wants::default();
                    self.rest(None).await
                }
                Ok(None) if std::mem::take(&mut self.wants.shortens) => self.shorten(None).await,
                Ok(None) if std::mem::take(&mut self.wants.name) => self.names().await,
                Ok(None) if let Some(soon) = self.wants.soon.take() => self.early(soon).await,
                Ok(None) if self.host.goal_is_due(self.thing) => {
                    if let Err(e) = self.checks().await
                        && self.host.goal_fails(self.thing, &e.to_string()).is_err()
                    {
                        sleep(Duration::from_secs(2)).await;
                    }
                    true
                }
                Ok(None) => {
                    self.host.rests(self.thing, self.live.is_some());
                    let on = self.rest(None).await;
                    self.host.rests(self.thing, false);
                    on
                }
                Err(e) => self.cannot(e).await,
            };
            if !on {
                return;
            }
        }
    }

    /// Runs the command that decides the goal, as long as nobody wants anything else.
    async fn checks(&mut self) -> Result<()> {
        // Also when an engine before this one ended while it ran.
        self.host.goal_runs(self.thing, None)?;
        let came = self.measures().await;
        came.and(self.host.goal_runs(self.thing, None))
    }

    async fn measures(&mut self) -> Result<()> {
        let (host, thing) = (self.host.clone(), self.thing);
        let looks = spawn_blocking(move || host.goal_looks(thing)).await.map_err(io::Error::other)??;
        let Some((command, folder)) = looks else { return Ok(()) };
        crate::loops::point(&self.host, "goals");
        // Two at once would measure each other. But one that takes long, or hangs, holds no other goal up.
        static ONE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
        let host = self.host.clone();
        // Keep waiting interruptible, and charge only the command for its time.
        let mut run = pin!(async {
            let one = ONE.lock().await;
            let (began, since) = (Instant::now(), nova_store::now());
            let beside = async {
                sleep(SHOWS).await;
                let _ = host.goal_runs(thing, Some(since));
                sleep_until(began + host.limits.place).await;
                drop(one);
                std::future::pending::<std::convert::Infallible>().await
            };
            let came = tokio::select! {
                came = timeout(host.limits.check_ends, by_shell(&command, Path::new(&folder))) => came,
                never = beside => match never {},
            };
            (came, began.elapsed().as_millis() as Ms)
        });
        let (came, took) = loop {
            tokio::select! {
                came = &mut run => break came,
                order = self.orders.recv() => match order {
                    None | Some(Order::Leave) => {
                        self.leaves();
                        return Ok(());
                    }
                    Some(Order::SignedOut(agent)) => self.signed_out(&agent),
                    Some(Order::Goes(done)) => _ = done.send(false),
                    Some(_) if !self.host.goal_is_due(thing) => return Ok(()),
                    Some(_) => {}
                },
            }
        };
        let (said, code) = match came {
            Ok(came) => came.unwrap_or_else(|e| (e.to_string(), None)),
            Err(_) => ("It ran for 24 hours, so Nova stopped it.".into(), None),
        };
        let host = self.host.clone();
        spawn_blocking(move || host.goal_came(thing, said, code, took)).await.map_err(io::Error::other)?
    }

    /// Ends the program, and with it all that it started.
    fn let_go(&mut self) {
        drop(self.lets_go());
        self.host.core().works.over.notify_one();
    }

    /// Ends a program that rests, unless something that it does not tell of runs on for it. Gives when to look again. `ran`:
    /// something may have run until now. When that has ended the agent may wake and say what came of it, so it has a while.
    async fn goes_if_free(&mut self, ran: &mut bool) -> Instant {
        let (host, thing) = (self.host.clone(), self.thing);
        if self.live.as_ref().is_some_and(|live| live.left.is_none()) {
            // What the last look at all that runs found is there already. Only when it knows of nothing the system is asked.
            if host.has_jobs(thing) || host.goes_on(thing).await {
                *ran = true;
                return Instant::now() + host.limits.again;
            }
            if std::mem::take(ran) {
                return Instant::now() + host.limits.wakes;
            }
        }
        if self.live.is_some() && !self.is_wanted() {
            self.let_go();
        }
        Instant::now()
    }

    /// To ask the system takes a moment, and meanwhile somebody can have come, or the program can have begun by itself.
    fn is_wanted(&self) -> bool {
        crate::loops::held(&self.host, "rests", || self.thing.to_string());
        !self.orders.is_empty() || self.live.as_ref().is_some_and(|live| !live.session.events.is_empty())
    }

    /// The same for somebody who waits until it is gone: see `Session::ends`.
    fn lets_go(&mut self) -> Option<Session> {
        self.compacted = None;
        let gone = self.live.take()?;
        let _ = self.keeps_timers();
        // What it left running has a line of its own, unless there is more to say.
        let names = gone.holds_open().filter(|_| self.over || !gone.opens.is_empty());
        let before = if self.over { LEFT_LONG } else { LEFT_NOW };
        let over = names.map(|it| format!("{before}{it}. Send a message to continue."));
        // Nobody waits for a browser.
        let alone = gone.left.is_none_or(|left| left == 0) && !gone.inside.any();
        let stops = !(alone && gone.opens.iter().all(|it| it.what == BROWSER));
        if self.aside.is_empty() {
            let _ = self.host.write(Keep::Soon, |w| {
                gone.inside.forget_unknown(w)?;
                left_ended(w, self.thing, over.as_deref().map(|it| (it, stops)))
            });
            self.host.nothing_comes(self.thing);
        } else {
            self.lost(&gone);
        }
        Some(gone.session)
    }

    fn signed_out(&mut self, agent: &str) {
        let all = self.live.iter_mut().chain(&mut self.aside);
        all.filter(|live| live.agent == agent).for_each(|live| live.signed_out = true);
    }

    /// The thread is gone, and so is all that anybody started in it.
    fn leaves(&mut self) {
        self.aside.clear();
        self.let_go();
    }

    /// The same of one program while others stay.
    fn lost(&self, gone: &Live) {
        let names = gone.holds_open().filter(|_| !gone.opens.is_empty());
        let over = names.map(|it| format!("{LEFT_NOW}{it}. Send a message to continue."));
        let _ = self.host.write(Keep::Soon, |w| {
            // Whether its helper has read them, nobody hears any more.
            for it in gone.steering.values().filter(|it| it.helper) {
                if w.item(it.attempt.id)?.is_some_and(|item| item.run == Some(it.run)) {
                    take(w, Some(it.attempt.id), Sent::Unsure)?;
                }
            }
            if gone.inside.cut(w)? | over.is_some() {
                let says = over.unwrap_or_else(|| LEFT.into());
                w.add(self.thing, ItemId::new(), None, Body::Note(says))?;
            }
            Ok(())
        });
        let _ = self.runs_on();
    }

    /// Somebody else works here now. What this one left running belongs to the session and goes on.
    fn set_aside(&mut self) {
        match self.live.take_if(|live| live.left.is_some_and(|left| left > 0)) {
            Some(live) => self.aside.push(Live { missed: true, ..live }),
            None => self.let_go(),
        }
    }

    /// What a program says that has no turn here any more. It only tells of what runs on in it.
    /// True: words of the person did not reach its helper, and wait again.
    fn aside_says(&mut self, at: usize, event: Option<Event>) -> bool {
        let thing = self.thing;
        let event = match event {
            Some(Event::Steered { key, taken }) => {
                return self.steered(&key, Got::of(taken), None, None).unwrap_or(false) && !taken;
            }
            Some(Event::NotBack(key)) => {
                let _ = self.not_back(&key, None);
                return false;
            }
            event => event,
        };
        let live = &mut self.aside[at];
        if let Some(event) = &event {
            self.host.uses_by(&live.works(thing), event);
        }
        let over = match event {
            Some(Event::Helper { part, event }) => {
                let _ = self.host.write(Keep::Soon, |w| live.inside.hear(w, &part, *event));
                false
            }
            Some(Event::Call { part, call }) => {
                let _ = background_call(&self.host, live, thing, &part, call);
                false
            }
            Some(Event::Left(count, names)) => {
                live.runs(count, &names);
                live.until = (count == 0).then(|| Instant::now() + SAYS);
                false
            }
            Some(Event::Serves(serves)) => {
                let _ = live.serving(&self.host, serves);
                false
            }
            // Something has ended, and it would say what came of it. That is not its talk now.
            Some(Event::Began(_)) => live.session.tell.try_send(Tell::Stop).is_err(),
            Some(Event::Ask { key, kind, wants, site, .. }) => {
                let (tell, agent) = (live.session.tell.clone(), live.agent.clone());
                let answer = self.unseen(&agent, &key, (&kind, wants), site.is_some());
                let _ = tell.try_send(Tell::Answer { key, answer });
                false
            }
            Some(Event::Used(spans, plan)) => {
                live.says_used(&self.host, self.thing, spans, plan);
                false
            }
            Some(Event::Gone(_)) | None => true,
            Some(_) => false,
        };
        if over {
            let gone = self.aside.remove(at);
            self.lost(&gone);
        } else {
            let _ = self.runs_on();
        }
        false
    }

    /// Ends one command, whoever of them runs it.
    fn stops_call(&self, call: ItemId) {
        let send = || {
            self.live.iter().chain(&self.aside).any(|live| {
                live.inside.part(call).is_some_and(|part| live.session.tell.try_send(Tell::StopCall(part)).is_ok())
            })
        };
        let _ = self.host.write(Keep::Soon, |w| inside::stopping(w, call, send));
    }

    fn ends(&self, all: Vec<uuid::Uuid>) {
        all.iter().for_each(|id| self.stops_call(ItemId(*id)));
        let (host, all) = (self.host.clone(), all.into_iter().map(ThingId).collect::<Vec<_>>());
        self.host.spawn(async move { drop(host.stops_in(&all).await) });
    }

    /// Said for the running turn while the program of that turn still starts.
    fn comes_early(&mut self, it: Attempt) {
        if !self.early.contains(&it) {
            self.early.push(it);
        }
    }

    /// It comes while the turn that others were said for has not begun, so it is for that one too.
    fn joins_early(&mut self, order: &Order) {
        if let Order::Steer(it) | Order::Now(it) = order
            && !self.early.is_empty()
        {
            self.comes_early(*it);
        }
    }

    /// Some of that waits behind a message that a person is changing.
    fn keeps_early(&self) -> bool {
        let held = |w: &mut Write| {
            for it in &self.early {
                if w.item(it.id)?.is_some_and(|item| item.rev == it.rev) && waiting::is_held(w, self.thing, it.id)? {
                    return Ok(true);
                }
            }
            Ok(false)
        };
        !self.early.is_empty() && self.host.write(Keep::Soon, held).unwrap_or(false)
    }

    /// The message was withdrawn, retried or given to somebody else during startup.
    fn superseded(&self) -> bool {
        let Some((attempt, pick)) = &self.begins else { return false };
        !matches!(self.host.write(Keep::Soon, |w| attempt.waiting(w, pick)), Ok(Some(_)))
    }

    /// Somebody writes in a session whose program has gone: it begins again, with what it knew. When it cannot, nothing is
    /// said, and the message begins as it always did.
    async fn comes_back(&mut self, soon: Soon, folder: PathBuf) {
        let pick = self.resolved(&soon.pick);
        if self.live.is_some() || self.aside.iter().any(|it| it.agent == pick.agent) {
            return;
        }
        self.ahead = true;
        let came = self.ready(&pick, folder, None).await;
        self.ahead = false;
        let reads = self.host.core().opened == Some(self.thing);
        match &mut self.live {
            Some(live) if matches!(came, Started::Yes) => live.ahead = !reads,
            _ => self.let_go(),
        }
    }

    /// The program starts before there is a thread. Why it cannot, the message says that comes then.
    async fn early(&mut self, soon: Soon) -> bool {
        let host = self.host.clone();
        let back = host.write(Keep::Soon, |w| {
            let there = if comes_back(w, &soon)? == Some(true) { w.thing(self.thing)? } else { None };
            there.map(|it| tools::works_in(&host, w, &it)).transpose()
        });
        if let Ok(Some(folder)) = back {
            self.comes_back(soon, folder).await;
            return true;
        }
        if self.host.has_hooks() {
            return true;
        }
        let folder = host.write(Keep::Soon, |w| {
            Ok(if w.thing(self.thing)?.is_none() { Some(tools::folder_of(&host, w, soon.workspace)?) } else { None })
        });
        let Ok(Some(folder)) = folder else { return true };
        if self.live.as_ref().and_then(|l| l.early.as_ref()).is_some_and(|it| it.soon != soon) {
            self.let_go();
        }
        if !matches!(self.ready(&self.resolved(&soon.pick), folder, Some(&soon)).await, Started::Yes) {
            self.let_go();
        }
        true
    }

    /// What the agent is told before anything else: about Nova, when it hears that anew or for the first time, and, when it
    /// is new here, what was said after this place.
    fn about(&self, pick: &Pick, after: Option<u64>, goes_on: Option<bool>) -> About {
        let (host, agent) = (&self.host, &pick.agent);
        let around = goes_on.map(|_| host.around(pick)).unwrap_or_default();
        let about = host.write(Keep::Soon, |w| {
            let before = match after {
                Some(after) if host.tools.is_some() => self.told_before(w, pick, after)?,
                Some(after) => words::before(w, self.thing, after)?,
                None => String::new(),
            };
            let about = match goes_on.filter(|_| host.tools.is_some()) {
                Some(goes_on) => tools::about(host, w, self.thing, agent, goes_on, &around)?,
                None => {
                    memory::gives_nothing(w, self.thing)?;
                    memory::Text::default()
                }
            };
            Ok((about, before))
        });
        let (about, before) = about.unwrap_or_default();
        let tells = !before.is_empty();
        // So much is too long for a command line, and goes with the message.
        let later = before.len() > words::BEFORE + words::AROUND;
        let before = if later { String::new() } else { before };
        let all = [about.now(), memory::Text::of(before).now()].into_iter().filter(|t| !t.is_empty());
        About { says: nova_model::explained(all.collect::<Vec<_>>().join("\n\n")), tells, later }
    }

    /// What was said here after this place, as much as the model of this one can take.
    fn told_before(&self, w: &Write, pick: &Pick, after: u64) -> Result<String> {
        let room = words::room(words::window(w, pick)?);
        // Behind `/` a program takes all of a message for its own words, and nothing can go before it.
        words::before_with_tools(w, self.thing, after, if self.slash { room.min(words::BEFORE) } else { room })
    }

    /// The same before there is a thread: it is made, asked about and taken back, so nothing of it is written down.
    fn about_soon(&self, soon: &Soon) -> String {
        let mut about = memory::Text::default();
        let around = self.host.around(&self.resolved(&soon.pick));
        let _ = self.host.write(Keep::Soon, |w| {
            let kind = Kind::Thread { pick: Some(soon.pick.clone()) };
            w.put_thing(Thing::new(soon.thing, soon.workspace, kind, String::new(), w.now))?;
            if self.host.tools.is_some() {
                about = tools::about(&self.host, w, soon.thing, &soon.pick.agent, false, &around)?;
            }
            tools::refuse::<()>(NoCode::Missing, "")
        });
        about.now()
    }

    /// So many things run on without a turn.
    fn left(&mut self, count: usize, names: Vec<String>) -> Result<()> {
        let Some(live) = &mut self.live else { return Ok(()) };
        live.runs(count, &names);
        self.runs_on()
    }

    /// A timer is in its program and nowhere else, so when all of them end at once only this is left of it.
    fn keeps_timers(&mut self) -> Result<()> {
        let all = self.live.iter().chain(&self.aside).flat_map(|live| &live.opens);
        let now = all.filter(|it| it.what == TIMER).count();
        if now != self.timers {
            self.host.write(Keep::Soon, |w| crate::commands::timers(w, self.thing, now))?;
            self.timers = now;
        }
        Ok(())
    }

    /// Tells what all programs of this thread left running.
    fn runs_on(&self) -> Result<()> {
        let mut all = self.live.iter().chain(&self.aside).map(|live| &live.runs).filter(|it| it.count > 0).cloned();
        let sum = all.next().map(|first| {
            all.fold(first, |mut sum, it| {
                (sum.count, sum.serves) = (sum.count + it.count, sum.serves && it.serves);
                sum.names.extend(it.names);
                sum.names.truncate(32);
                sum
            })
        });
        self.host.write(Keep::Soon, |w| {
            w.set_left(self.thing, sum.is_some())?;
            w.change_thing(self.thing, |it| it.background = sum)
        })
    }

    /// Whether all that runs on are servers.
    fn serves(&mut self, serves: bool) -> Result<()> {
        if let Some(live) = &mut self.live {
            live.serving(&self.host, serves)?;
        }
        self.runs_on()
    }

    /// The oldest message that waits, and the folder to work in.
    fn next(&self) -> Result<Option<(Item, Said, PathBuf)>> {
        self.host.write(Keep::Soon, |w| {
            let Some(thing) = w.thing(self.thing)? else { return Ok(None) };
            // It goes on at another computer, and what waits goes along.
            if tools::moves::holds(w, self.thing)? {
                if thing.busy() {
                    rests(w, self.thing)?;
                }
                return Ok(None);
            }
            let folder = tools::works_in(&self.host, w, &thing)?;
            let waits = |item: Item| match &item.body {
                Body::Said(said) => Some((said.clone(), item)),
                _ => None,
            };
            let mut all: Vec<_> = waiting::in_order(w, self.thing)?.into_iter().filter_map(waits).collect();
            let first = all.iter().position(|(_, item)| Some(Attempt::of(item)) == self.first);
            let over = all.iter().position(|(said, _)| said.takes_over(self.thing));
            // What goes again stands first in there already. Only one that takes over comes before it.
            let mended = mends::is_first(w, self.thing)?;
            let mended = all.iter().position(|(_, item)| Some(item.id) == mended);
            let at = if mended.is_some() { over.or(mended) } else { first.or(over) };
            let changes = |(_, item): &(Said, Item)| thing.waiting.holds(item.id);
            let again = again::last(w, self.thing)?;
            let at = at.or_else(|| all.iter().position(|(_, item)| Some(item.id) == again));
            // Somebody changes the one that is next, and those behind it wait for that.
            let held = match at {
                None => all.first().is_some_and(changes),
                _ => at == mended && mended.is_some_and(|at| changes(&all[at])),
            };
            let mut next = if all.is_empty() || held { None } else { Some(all.swap_remove(at.unwrap_or(0))) };
            // It was to be passed on to helpers that are all done by now.
            if let Some((said, item)) = next.as_mut().filter(|it| it.0.by == Who::Me) {
                let helpers: Vec<_> = w.started_by(self.thing)?.into_iter().filter(|it| it.inside).collect();
                let any =
                    |names: &[&str], busy| helpers.iter().any(|it| it.busy() == busy && is_for(&said.files, names, it));
                let told =
                    nova_model::passes_on(&said.text).filter(|(names, _)| any(names, false) && !any(names, true));
                let about = told.map(|(names, text)| nova_model::for_helpers(&names, false, text));
                if let Some(text) = about {
                    said.becomes(text);
                    item.body = Body::Said(said.clone());
                    w.put_item(item.clone())?;
                    // put_item assigns the revision to the stored copy.
                    let Some(saved) = w.item(item.id)? else { return Ok(None) };
                    item.rev = saved.rev;
                }
            }
            // The message that it was about may be one that this version cannot read. Making its memory shorter is no message.
            let works = thing.busy();
            if next.is_none() && works && w.kept::<bool>(SHORTENS, self.thing.0)?.is_none() {
                rests(w, self.thing)?;
            }
            Ok(next.map(|(said, item)| (item, said, folder)))
        })
    }

    fn goes_elsewhere(&self) -> bool {
        self.host.write(Keep::Soon, |w| tools::moves::holds(w, self.thing)).unwrap_or(false)
    }

    /// Whether another session started this one to help it.
    fn helps(&self) -> bool {
        self.host.write(Keep::Soon, |w| w.thing(self.thing)).ok().flatten().is_some_and(|it| it.from.is_some())
    }

    /// A helper that is to start, or that an agent wants more of, needs a place when it has no program. The person never
    /// waits for one that they talk with.
    fn may_begin(&mut self, item: &Item, said: &Said) -> bool {
        let Some(pick) = &said.pick else { return true };
        let pick = &self.resolved(pick);
        let now = self.wants.now.take().is_some_and(|it| it.id == item.id);
        let stood = self.host.write(Keep::Soon, |w| {
            let stood = w.thing(self.thing)?.is_some_and(|it| it.waits);
            Ok((stood, can_wait(w, item)?, tried(w, item.id, &pick.agent)?.is_some()))
        });
        let (stood, can, refused) = stood.unwrap_or_default();
        if can && self.host.waits_for_plan(self.thing, pick, stood, now, refused) {
            // Whoever can go meanwhile is not held up by it.
            let _ = self.host.write(Keep::Soon, |w| mends::steps_back(w, self.thing, item.id));
            // Nor has this one anything left, so it waits on where it did.
            let why = Why::Limit { until: None };
            let back = self.host.write(Keep::Disk, |w| match stood_before(w, self.thing, pick, &why)? {
                Some(it) => {
                    stands_again(w, self.thing, it, not_begun(&self.host.label_of(&pick.agent), &why)).map(|()| true)
                }
                None => Ok(false),
            });
            if back.unwrap_or(false) {
                self.host.swarm.looks();
            }
            return false;
        }
        self.stood = stood;
        if !self.helps() {
            return true;
        }
        let knows = |w: &mut Write| w.talk(self.thing, &pick.agent);
        let new = || self.host.write(Keep::Soon, knows).is_ok_and(|(resume, _)| resume.is_none());
        if self.live.is_none() && (matches!(said.by, Who::Agent(_)) || new()) {
            return self.host.takes_place(self.thing, item.id, pick);
        }
        self.host.swarm.has_place(self.thing);
        true
    }

    /// This thread cannot be read. It says why, and is tried again when somebody does something in it.
    async fn cannot(&mut self, e: Error) -> bool {
        self.let_go();
        let line = words::line(&e.to_string());
        if let Err(e) = self.host.write(Keep::Soon, |w| show(w, self.thing, Mark::Stopped, Some(line))) {
            self.says(&e);
        }
        sleep(Duration::from_secs(2)).await;
        self.stays() && self.orders.try_recv().is_ok()
    }

    /// Why something cannot be kept, on a full disk for example. That cannot be kept either, so only the windows that are
    /// open hear it, and the next thing that is kept takes its place.
    fn says(&self, e: &Error) {
        let mut core = self.host.core();
        let Ok((Some(mut thing), _)) = core.store.write(Keep::Soon, |w| w.thing(self.thing)) else { return };
        thing.fails(words::line(&e.to_string()));
        let rev = core.store.rev();
        core.tell(News { rev, rows: vec![Row::Thing(thing)], ..News::default() });
    }

    /// Under the lock that hands out orders, so none can slip in between.
    fn stays(&self) -> bool {
        let mut core = self.host.core();
        if self.orders.is_empty() {
            core.workers.remove(&self.thing);
        }
        !self.orders.is_empty()
    }

    /// The next message is for another agent, and the program here has not said yet what became of words that it got right before
    /// its end. It may not have read them, or begin a turn of its own with them now. Once it is gone nobody knows. One that is
    /// sent now, or takes over, waits for nothing: the turn here was stopped for it.
    fn owes_receipt(&self, item: &Item, next: &Said) -> bool {
        if self.first.is_some_and(|it| it.id == item.id) || next.takes_over(self.thing) {
            return false;
        }
        let Some((live, pick)) = self.live.as_ref().zip(next.pick.as_ref()) else { return false };
        let open = |until: Option<Instant>| until.is_none_or(|at| at > Instant::now());
        let owes = live.steering.values().any(|it| !it.helper && open(it.until))
            || live.accepted.is_some_and(|at| open(Some(at)));
        owes && self.resolved(pick).agent != live.agent
    }

    /// Nothing waits, or only for what the program owes to it. Keeps the program for a while, so the next message starts at once.
    /// False: this worker is done.
    async fn rest(&mut self, next: Option<(&Item, &Said)>) -> bool {
        let host = self.host.clone();
        let early = self.live.as_ref().is_some_and(|l| l.early.is_some() || l.ahead);
        let mut until = Instant::now() + if early { host.limits.soon } else { host.limits.idle };
        let inside = Instant::now() + host.limits.inside;
        let (rests, mut unseen) = (Instant::now(), Instant::now() + host.limits.unseen.min(host.limits.fresh));
        let rest_services = Instant::now() + host.limits.unused();
        let answers = Instant::now() + RECEIPT;
        let tidy = Instant::now() + host.limits.tidy;
        let tidies = self.would_tidy();
        let mut closed = false;
        let (mut wanted, mut ready, thing) = (host.wanted.subscribe(), host.ready.subscribe(), self.thing);
        let helps = self.helps();
        let mut wakes = Instant::now() + host.limits.wakes;
        // Nobody knows whether something that ran behind its turn has ended just now.
        let (mut looks, mut ran) = (Instant::now(), true);
        let enough = |all: &Vec<ThingId>| {
            let most = if host.is_short() { READY_WHERE_SHORT.min(host.limits.ready) } else { host.limits.ready };
            all.iter().rev().skip(most).any(|it| *it == thing) || host.swarm.is_to_go(thing)
        };
        // Somebody may still write to one that was started early.
        let mut tight =
            Instant::now() + if early { host.limits.tight.max(host.limits.soon) } else { host.limits.tight };
        loop {
            if next.is_some_and(|(item, said)| !self.owes_receipt(item, said)) {
                return true;
            }
            // The one that worked here last is gone, and something runs on in one from before.
            if self.live.is_none() {
                self.live = self.aside.pop();
            }
            // One that is done keeps no program: what it said stands there, and its place is for the next.
            let over = |live: &Live| {
                live.left.is_none_or(|left| left == 0)
                    && !live.awaits()
                    && live.steering.values().all(|s| s.until.is_some_and(|at| at <= Instant::now()))
                    && live.accepted.is_none_or(|at| at <= Instant::now())
            };
            // Somebody was told that it waits for a command. That has ended, and it may wake now with what came of it.
            // Something else may run on, say a server.
            let none = self.live.as_ref().is_some_and(|live| live.left.is_none_or(|left| left == 0));
            let owes = |w: &mut Write| {
                let over = none || w.thing(thing)?.is_some_and(|it| it.commands.is_empty());
                Ok(over && tools::owes(w, thing)?)
            };
            let owes = self.live.is_some() && Instant::now() < wakes && host.write(Keep::Soon, owes).unwrap_or(false);
            // Whoever writes to it had it begin for their next message.
            if helps && !early && !owes && self.live.as_ref().is_some_and(over) && self.orders.is_empty() {
                // It is done with its browser, too.
                self.live.iter_mut().for_each(|live| live.opens.retain(|it| it.what != BROWSER));
                self.let_go();
            }
            // Also one that was deleted: nobody can say any more that it helped. Who has no place leaves none.
            if owes || self.live.as_ref().is_none_or(|live| live.awaits() || live.left.is_some_and(|left| left > 0)) {
                host.swarm.leaves(thing);
            }
            if self.live.is_none() {
                let mut order = self.orders.try_recv().ok();
                // What came for the turn that was to begin is known only here, until its message is no longer being changed.
                if order.is_none() && self.keeps_early() {
                    order = self.orders.recv().await;
                }
                match order {
                    Some(order) if order.wakes(&mut self.wants) => {
                        self.joins_early(&order);
                        return true;
                    }
                    Some(Order::Leave) => {
                        self.aside.clear();
                        self.early.clear();
                    }
                    Some(Order::Stop | Order::End) => self.early.clear(),
                    Some(Order::Ends(all)) => self.ends(all),
                    Some(_) => {}
                    None if self.stays() => {}
                    None => {
                        host.nothing_comes(thing);
                        return false;
                    }
                }
                continue;
            }
            let Some(live) = &mut self.live else { continue };
            let now = Instant::now();
            // The deadline stops us waiting. A program that stays may still answer.
            let pending = live.steering.values_mut().map(|s| *s.until.get_or_insert(answers));
            let last = pending.chain(live.accepted).filter(|at| *at > now).max();
            // One that does not say what it left may go, too, once the system says that nothing runs on, if that can see it.
            let sees = live.hides.is_empty() && !live.inside.any();
            let free = last.is_none() && live.left.map_or(sees && looks <= now, |left| left == 0);
            let (idle, makes_room) = (free && live.opens.is_empty(), free && !live.awaits());
            tokio::select! {
                (at, event) = hears(&mut self.aside), if !self.aside.is_empty() => {
                    if self.aside_says(at, event) {
                        return true;
                    }
                    if !owes {
                        wakes = Instant::now() + host.limits.wakes;
                    }
                }
                () = sleep_until(last.unwrap_or(now)), if last.is_some() => continue,
                () = sleep_until(looks), if live.left.is_none() && looks > now => continue,
                () = sleep_until(wakes), if owes => {
                    host.nothing_comes(thing);
                }
                () = sleep_until(rest_services), if !closed => {
                    if let Some(pass) = &live.pass {
                        pass.close_services();
                    }
                    closed = true;
                }
                // What it left running goes on meanwhile.
                () = sleep_until(tidy), if tidies && last.is_none() => {
                    self.wants.shortens = true;
                    return true;
                }
                order = self.orders.recv() => match order {
                    Some(order) if order.wakes(&mut self.wants) => {
                        self.joins_early(&order);
                        return true;
                    }
                    Some(Order::StopCall(call)) => self.stops_call(call),
                    Some(Order::Ends(all)) => self.ends(all),
                    // Its turn is over, and nobody knows yet whether it was read.
                    Some(Order::TakeBack(item)) => {
                        if let Some((tell, live)) = self.takes_back(item).zip(self.live.as_ref()) {
                            let _ = live.session.tell.try_send(tell);
                        }
                    }
                    Some(Order::NotSoon) if live.early.is_some() || live.ahead => self.let_go(),
                    Some(Order::Goes(done)) => {
                        let goes = last.is_none() && self.aside.is_empty() && !live.awaits() && match live.left {
                            Some(left) => left == 0,
                            // Its program does not say what it left. The system knows it.
                            None => !host.goes_on(thing).await,
                        };
                        if goes && let Some(session) = self.lets_go() {
                            session.ends().await;
                        }
                        let _ = done.send(goes);
                    }
                    // One that rests could write the old sign-in back over the new one.
                    Some(Order::SignedOut(agent)) => {
                        let goes = live.agent == agent && last.is_none() && match live.left {
                            Some(left) => left == 0,
                            None => !host.goes_on(thing).await,
                        };
                        self.signed_out(&agent);
                        if goes && let Some(session) = self.lets_go() {
                            session.ends().await;
                        }
                    }
                    Some(Order::Settles(done)) => {
                        self.live = None;
                        self.aside.clear();
                        let _ = self.keeps_timers();
                        let _ = host.write(Keep::Soon, |w| jobs::put_away(w, thing));
                        let _ = done.send(());
                    }
                    // Else what it left running goes on, until the next message.
                    Some(Order::Disallow) if live.left == Some(0) => self.let_go(),
                    Some(Order::Leave) | None => self.leaves(),
                    Some(_) => {}
                },
                event = live.session.events.recv() => match event {
                    // Nobody asked it anything, and there is no thread to write that in.
                    Some(Event::Began(_)) if live.early.is_some() => self.let_go(),
                    // It woke by itself, say because a command it left running has ended.
                    Some(Event::Began(None)) => {
                        live.rang();
                        let _ = self.keeps_timers();
                        let stood = |w: &mut Write| Ok(w.thing(self.thing)?.is_some_and(|it| it.waits));
                        self.stood = host.write(Keep::Soon, stood).unwrap_or(false);
                        return self.turn(What::Own).await;
                    }
                    // There is no turn it could belong to, so nobody will see it.
                    Some(Event::Ask { key, kind, wants, site, .. }) => {
                        let (tell, agent) = (live.session.tell.clone(), live.agent.clone());
                        let answer = self.unseen(&agent, &key, (&kind, wants), site.is_some());
                        drop(tell.try_send(Tell::Answer { key, answer }));
                    }
                    Some(Event::Ready { resume, model }) => match &mut live.early {
                        Some(early) => (early.resume, early.model) = (resume, model),
                        None => {
                            let agent = live.agent.clone();
                            let _ = self.know(&agent, resume, model, false);
                        }
                    },
                    Some(Event::Steered { key, taken }) => {
                        if self.steered(&key, Got::of(taken), None, None).unwrap_or(false) && taken {
                            self.live.iter_mut().for_each(|live| live.accepted = Some(answers));
                        }
                        return true;
                    }
                    Some(Event::LeftOut(key)) => {
                        let _ = self.steered(&key, Got::LeftOut, None, None);
                        return true;
                    }
                    Some(Event::NotBack(key)) => drop(self.not_back(&key, None)),
                    Some(Event::Left(count, names)) => {
                        let _ = self.left(count, names);
                        // It may wake now and say what came of it.
                        until = Instant::now() + host.limits.idle;
                        tight = Instant::now() + host.limits.tight;
                        unseen = unseen.max(Instant::now() + host.limits.wakes);
                        if !owes {
                            wakes = Instant::now() + host.limits.wakes;
                        }
                        host.rests(thing, true);
                    }
                    Some(Event::Serves(serves)) => drop(self.serves(serves)),
                    Some(Event::Who { signed_in, models, selected }) => {
                        host.hears_who(self.thing, &live.agent, signed_in, models, selected.as_deref(), live.opened)
                    }
                    Some(Event::Efforts { model, efforts }) => host.hears_efforts(&live.agent, &model, efforts),
                    Some(Event::Used(spans, plan)) => live.says_used(&host, self.thing, spans, plan),
                    Some(Event::Fill(fill)) => {
                        self.fill_fresh = true;
                        drop(host.write(Keep::Soon, |w| fills(w, self.thing, &live.agent, fill)));
                    }
                    Some(Event::Shortened(it)) => {
                        let fresh = std::mem::replace(&mut self.fill_fresh, false);
                        self.compacted = shortened(&host, self.thing, &live.agent, it, fresh).unwrap_or_default();
                    }
                    Some(Event::Measured(used)) => {
                        drop(host.write(Keep::Soon, |w| got_small(w, self.compacted.take(), used)))
                    }
                    Some(Event::Named(name)) => drop(self.called(&name)),
                    Some(Event::Offers(words)) => drop(host.write(Keep::Soon, |w| offers(w, self.thing, &words))),
                    Some(Event::Gone(_)) | None => self.let_go(),
                    // A helper, the end of a command, or late words of a turn that has ended.
                    Some(event) => {
                        // Once it is over nothing else, say a server that prints, puts that off.
                        if !owes {
                            wakes = Instant::now() + host.limits.wakes;
                        }
                        let held = live.holds_open().is_some();
                        drop(self.behind(event));
                        // What it stayed for is over.
                        if held && self.live.as_ref().is_some_and(|live| live.holds_open().is_none()) {
                            until = Instant::now() + host.limits.idle;
                        }
                    }
                },
                // The engine makes room for another version, and nothing would be cut off here.
                () = async { drop(wanted.wait_for(|wanted| *wanted).await) }, if makes_room => {
                    looks = self.goes_if_free(&mut ran).await;
                }
                // Nobody looks at it, and enough others came to rest after it, one that waits needs its memory, or it rested
                // long enough where memory is short.
                () = async {
                    loop {
                        let (all, over) = (enough(&ready.borrow_and_update()), tight <= Instant::now());
                        let short = host.is_short();
                        if (all || short && over) && !host.shows(thing) {
                            break;
                        }
                        tokio::select! {
                            // The engine goes, and ends this with it.
                            changed = ready.changed() => if changed.is_err() { std::future::pending().await },
                            () = sleep_until(tight), if short && !over => {}
                        }
                    }
                }, if idle => looks = self.goes_if_free(&mut ran).await,
                // Nobody looks at it, so nobody waits for it, and its folder is free again.
                () = sleep_until(unseen), if idle && thing != host.nova => {
                    let stays = host.stays_unseen(thing, rests).await;
                    unseen = if stays > Instant::now() {
                        stays
                    } else {
                        looks = self.goes_if_free(&mut ran).await;
                        looks
                    };
                }
                // What it left running is work, however long that takes.
                () = sleep_until(until), if last.is_none() && live.left.is_none_or(|count| count == 0) => {
                    // What it started may end with it, and nobody wants to find their server or their long test gone. Nor
                    // the timer that they wait for, of which the system knows nothing.
                    let holds = live.holds_open();
                    // One that was started for a message that nobody sent has had its time.
                    let stays =
                        host.stays_for_who_comes_back(thing, rests).filter(|it| !early && *it > Instant::now());
                    until = if holds.is_some() && Instant::now() < inside {
                        inside
                    } else if let Some(stays) = stays {
                        stays
                    } else {
                        // Somebody counts on it: "look again in an hour".
                        self.over = holds.is_some();
                        self.goes_if_free(&mut ran).await
                    };
                    self.over = false;
                }
            }
        }
    }

    /// Nova's own talk gets shorter while nobody waits, once after each message at most.
    fn would_tidy(&self) -> bool {
        let Some(live) = self.live.as_ref().filter(|_| self.thing == self.host.nova && !self.tidied) else {
            return false;
        };
        let can = self.host.core().can.get(of_account(&live.agent).0).is_some_and(|can| can.shorten);
        let used = |w: &mut Write| Ok(w.thing(self.thing)?.and_then(|it| it.fill).map_or(0, |fill| fill.used));
        can && self.host.write(Keep::Soon, used).is_ok_and(|used| used >= WORTH)
    }

    /// Makes the memory of its agent shorter, because the person wants it, or Nova by itself. Nothing of it is left after a kill: the thread
    /// rests as before, and one presses again.
    /// `whose`: a message waits for it, and is for this one.
    async fn shorten(&mut self, whose: Option<Pick>) -> bool {
        let host = self.host.clone();
        let who = host.write(Keep::Soon, |w| {
            let Some(it) = w.thing(self.thing)? else { return Ok(None) };
            let folder = tools::works_in(&host, w, &it)?;
            let Kind::Thread { pick: Some(pick) } = it.kind else { return Ok(None) };
            // A message may have been first, and its end has taken this away.
            if self.thing != host.nova {
                shortens(w, self.thing)?;
            }
            Ok(Some((pick, folder)))
        });
        let Ok(Some((pick, folder))) = who else {
            // Nobody can be asked for it, and the message does not wait for that.
            if let Some(pick) = &whose {
                let _ = host.write(Keep::Soon, |w| {
                    mends::was_due(w, self.thing, &pick.agent, Came::Shorter, mends::Can::default())
                });
            }
            return true;
        };
        let pick = whose.unwrap_or_else(|| self.resolved(&pick));
        self.tidied = true;
        let on = match self.ready(&pick, folder, None).await {
            Started::Yes => self.turn(What::Shorten).await,
            Started::No(why) => {
                self.shorter(&pick, &why, None, Came::NotNow).await;
                true
            }
            Started::Leave => {
                self.let_go();
                true
            }
        };
        let _ = host.write(Keep::Soon, |w| w.keep::<bool>(SHORTENS, self.thing.0, None));
        on
    }

    /// That is over. When it did not work, the talk says why. `came`: and what that means for a message that waits for it.
    async fn shorter(&mut self, pick: &Pick, why: &Why, reason: Option<Reason>, came: Came) {
        let host = self.host.clone();
        let says = self.thing != host.nova;
        let waits = host.write(Keep::Soon, |w| mends::waits(w, self.thing, &pick.agent)).unwrap_or(None);
        let goes = |w: &mut Write| Ok(mends::is_first(w, self.thing)?.is_some());
        if waits.as_ref().is_some_and(|it| it.1.is_none())
            || waits.is_none() && *why == Why::Done && host.write(Keep::Soon, goes).unwrap_or(false)
        {
            // The message is for another one by now, or it got shorter and the message goes. Neither waits for this one.
            if *why != Why::Stopped {
                let _ =
                    host.write(Keep::Soon, |w| mends::was_due(w, self.thing, &pick.agent, came, mends::Can::default()));
            }
            return;
        }
        // A stop takes the message back as well. Whoever sends it again wants all of this again.
        if let Some((item, Some(pick))) = waits.filter(|_| *why != Why::Stopped) {
            // With the model that the message is for: that is whose plan it waits for.
            let pick = &pick;
            let can = self.can_begin_anew(pick, false).await;
            let name = host.label_of(&pick.agent);
            let plans = host.core().plans.clone();
            let tries = match why {
                Why::Limit { until: Some(until) } => {
                    Some(host.swarm.limit(&pick.agent, pick.model.clone(), *until, now(), &plans))
                }
                _ => None,
            };
            let goes = |w: &mut Write| {
                let goes = mends::was_due(w, self.thing, &pick.agent, came, can)?;
                match goes {
                    mends::Next::Goes => {}
                    mends::Next::Anew => mends::anew(w, self.thing, &pick.agent, &name, says)?,
                    mends::Next::Ends => {
                        if let Some(item) = w.item(item)? {
                            not_sent_for(w, item, pick, &name, why, (reason, tries))?;
                        }
                    }
                }
                Ok(goes)
            };
            let goes = loop {
                match host.write(Keep::Disk, goes) {
                    Ok(it) => break it,
                    Err(e) => self.says(&e),
                }
                sleep(Duration::from_secs(2)).await;
            };
            match goes {
                mends::Next::Goes => {}
                mends::Next::Anew => self.let_go(),
                mends::Next::Ends => self.waits_again_at_its_plan(),
            }
            return;
        }
        if !says {
            return;
        }
        let words = match why {
            Why::Done => None,
            Why::Stopped => Some("you stopped it".into()),
            Why::CutOff => Some("the agent closed".into()),
            Why::Limit { .. } => Some("the plan limit was reached".into()),
            Why::Failed(words) => Some(words::clip(words, RESULT)),
        };
        let _ = self.host.write(Keep::Soon, |w| {
            if let Some(words) = &words {
                not_shorter(w, self.thing, words)?;
            }
            rests(w, self.thing)
        });
    }

    /// One message: the program is made ready, then the message is handed over, once.
    async fn message(&mut self, item: Item, said: Said, folder: PathBuf) -> bool {
        let Some(pick) = said.pick.as_ref().map(|pick| self.resolved(pick)) else { return true };
        if self.host.write(Keep::Soon, |w| mends::is_due(w, &item, &pick.agent)).unwrap_or(false) {
            return self.shorten(Some(pick)).await;
        }
        crate::loops::point(&self.host, "messages");
        self.tidied = false;
        self.slash = said.text.starts_with('/');
        let wanted = self.host.write(Keep::Disk, |w| mends::is_wanted(w, self.thing, &pick.agent)).unwrap_or(false);
        if wanted || self.is_worn(&pick).await {
            let (label, says) = (self.host.label_of(&pick.agent), self.thing != self.host.nova);
            if self.host.write(Keep::Disk, |w| mends::anew(w, self.thing, &pick.agent, &label, says)).is_ok() {
                self.let_go();
            }
        }
        let attempt = Attempt::of(&item);
        self.begins = Some((attempt, pick.clone()));
        let ready = self.ready(&pick, folder, None).await;
        self.begins = None;
        match ready {
            Started::Yes => self.turn(What::Message(attempt, Box::new(said), pick)).await,
            Started::Leave => {
                self.let_go();
                true
            }
            Started::No(why) => {
                // Nothing was handed over, so this is certain: it was not sent.
                let name = self.host.label_of(&pick.agent);
                let not_sent = |w: &mut Write| {
                    let Some(item) = attempt.waiting(w, &pick)? else { return Ok(()) };
                    fork::never_ran(w, self.thing)?;
                    not_sent(w, item, &pick, &name, &why)
                };
                while let Err(e) = self.host.write(Keep::Disk, not_sent) {
                    self.says(&e);
                    sleep(Duration::from_secs(2)).await;
                }
                self.waits_again_at_its_plan();
                true
            }
        }
    }

    /// The place that it had for another agent is free while it waits for its plan again.
    fn waits_again_at_its_plan(&self) {
        let row = self.host.write(Keep::Soon, |w| w.thing(self.thing));
        if row.is_ok_and(|it| it.is_some_and(|it| it.waits_for_plan())) {
            self.host.swarm.leaves(self.thing);
        }
    }

    /// With the sign-in that it runs with from now on.
    fn resolved(&self, pick: &Pick) -> Pick {
        self.host.write(Keep::Soon, |w| accounts::resolve(w, self.thing, pick)).unwrap_or_else(|_| pick.clone())
    }

    /// What was said here may be told again to whoever is signed in now. Else one that begins without its memory would know
    /// less than before, and could only say that.
    async fn may_tell(&self, pick: &Pick) -> bool {
        match self.host.agent_of(&pick.agent) {
            Some(agent) => self.host.withholds(self.thing, &pick.agent, &*agent).await.is_none(),
            None => false,
        }
    }

    /// Its memory got slow, and nothing is lost when it begins fresh now.
    async fn is_worn(&self, pick: &Pick) -> bool {
        let host = &self.host;
        // Behind `/` stands something for the memory that it has.
        let Some(agent) = host.agent_of(&pick.agent).filter(|_| !self.slash) else { return false };
        let wear = host.write(Keep::Soon, |w| {
            let stays = rooms::table(w, self.thing)?.is_some() || !crate::commands::pending(w, self.thing)?.is_empty();
            let resume = w.talk(self.thing, &pick.agent)?.0.filter(|_| !stays);
            resume.map(|it| Ok((mends::wear(w, self.thing, &pick.agent)?, it))).transpose()
        });
        let Ok(Some((wear, resume))) = wear else { return false };
        // Its program reads that file only when it starts.
        let weighs = if self.live.is_none() && !wear.is_out(None) {
            let agent = agent.clone();
            spawn_blocking(move || agent.weighs(&resume)).await.ok().flatten()
        } else {
            None
        };
        if !wear.is_out(weighs) {
            return false;
        }
        !self.runs_behind().await && self.may_tell(pick).await
    }

    async fn can_begin_anew(&self, pick: &Pick, shorten: bool) -> mends::Can {
        mends::Can { shorten, tell: self.may_tell(pick).await, behind: self.runs_behind().await }
    }

    /// A server, a helper or a timer that it started would end with its program.
    async fn runs_behind(&self) -> bool {
        let holds =
            |live: &Live| live.holds_open().is_some() || live.inside.any() || live.left.is_some_and(|it| it > 0);
        self.live.iter().chain(&self.aside).any(holds)
            || self.host.has_jobs(self.thing)
            || self.host.goes_on(self.thing).await
    }

    /// The computer slept since its program worked, so the lines to its maker are dead, and some never notice that. Another one
    /// opens the same talk, unless this one would take something with it.
    async fn is_stale(&self) -> bool {
        let Some(live) = &self.live else { return false };
        let slept = live.worked.slept(now(), nova_first::awake_for());
        let limits = &self.host.limits;
        let most = if live.opens.iter().any(|it| it.what != BROWSER) {
            limits.inside
        } else if !live.hides.is_empty() || !live.opens.is_empty() {
            limits.idle
        } else {
            SLEPT
        };
        if slept <= most.max(SLEPT) {
            return false;
        }
        match live.left {
            Some(left) => left == 0,
            // Its own helpers run within it, and the system does not see them.
            None => !live.inside.any() && !self.host.goes_on(self.thing).await,
        }
    }

    /// Makes sure the right program runs in the right folder. `soon`: there is no thread yet.
    async fn ready(&mut self, pick: &Pick, folder: PathBuf, soon: Option<&Soon>) -> Started {
        let (host, name) = (self.host.clone(), self.host.label_of(&pick.agent));
        host.wait_for_switch(&folder).await;
        let no = |words: String| Started::No(Why::Failed(words));
        let Some(agent) = host.agent_of(&pick.agent) else {
            return no(match nova_model::gone(&pick.agent) {
                Some(label) => nova_model::no_longer(label),
                None => format!("{name} is no longer installed on this computer."),
            });
        };
        if agent.program().is_some_and(nova_agents::process::is_out) {
            return no(format!("{name} isn't set up in Nova here. Add it in Connections, or choose another agent."));
        }
        let Ok((table, (skill_revision, off), chosen, alone, taken_back)) = host.write(Keep::Soon, |w| {
            let (table, skills) = (rooms::table(w, self.thing)?, skills::settings(w, self.thing)?);
            health::shows_here(w, self.thing)?;
            let rights = health::rights_with(w, self.thing, Some(&pick.agent))?;
            Ok((table, skills, rights, routines::alone(w, self.thing)?, taken_back(w, self.thing)?))
        }) else {
            return no("Nova couldn't read its data.".into());
        };
        let guarded = table.is_some() || alone;
        let rights = nova_agents::told(&*agent, chosen, guarded);
        // Where it is guarded, or in Nova's own talk, nobody chose that for it. One that cannot even ask does not begin.
        if chosen != rights && agent.holds(rights) && !guarded && soon.is_none() && self.thing != host.nova {
            let _ = host.write(Keep::Soon, |w| asks_instead(w, self.thing, &pick.agent, &name));
        }
        let to_come = |it: Thing| it.copy.is_some_and(|copy| copy.is != Copying::There);
        if host.write(Keep::Soon, |w| w.thing(self.thing)).ok().flatten().is_some_and(to_come) {
            // Its program would stand in a folder that is gone.
            self.let_go();
            let (host, thing) = (host.clone(), self.thing);
            if let Ok(Err(e)) = spawn_blocking(move || host.makes_copy(thing)).await {
                return no(e.to_string());
            }
        }
        // What the person made Nova forget it may not go on knowing.
        let outdated = host.write(Keep::Soon, |w| memory::outdated(&host, w, self.thing, &pick.agent));
        let (began, since) = outdated.unwrap_or_default();
        // Something runs on in its program since it worked here before: that one goes on.
        let there = self.aside.iter().position(|live| live.agent == pick.agent);
        if let Some(at) = there.filter(|_| self.live.as_ref().is_none_or(|live| live.agent != pick.agent)) {
            self.set_aside();
            self.live = Some(Live { until: None, ..self.aside.remove(at) });
        }
        // Its program can read that again at any turn.
        if table.is_some() && agent.tells_own() {
            self.let_go();
            return no(nova_model::rooms::tells_own(&name));
        }
        let others = host.core().others.get(&pick.agent).copied().unwrap_or_default();
        let same = |l: &Live| {
            l.agent == pick.agent
                && l.folder == folder
                && l.table == table
                && l.skill_revision == skill_revision
                && l.rights == rights
                && l.taken_back == taken_back
                && !l.signed_out
                && l.others == others
        };
        if !began && !since && self.live.as_ref().is_some_and(same) && !self.is_stale().await {
            let early = self.live.as_mut().and_then(|l| {
                l.ahead = false;
                if soon.is_none() { l.early.take() } else { None }
            });
            let Some(early) = early else { return Started::Yes };
            // Its thread is there now. What is remembered can be something else than when it was told.
            if self.about(pick, Some(0), Some(false)).says == early.about {
                let _ = self.know(&pick.agent, early.resume, early.model, true);
                host.talks_as(self.thing, &pick.agent, &agent, early.who, false);
                return Started::Yes;
            }
        }
        if table.is_some() && !agent.keeps_to_the_folder() {
            return no(format!("{name} can't be limited to one folder yet, so it doesn't work in shared sessions."));
        }
        if !agent.holds(rights) {
            let what = if rights == Rights::Reads { "only read" } else { "ask before commands" };
            let instead = "Choose another agent, or set Agent permissions to Bypass in Settings.";
            return no(format!("{name} can't be set to {what}. {instead}"));
        }
        if alone && !agent.keeps_to_the_folder() {
            return no(format!("{name} can't be set to ask first, so it can't run automatically."));
        }
        if self.live.as_ref().is_some_and(|live| live.agent != pick.agent) {
            self.set_aside()
        } else {
            self.let_go()
        }
        let (path, ours) = (folder.clone(), folder.starts_with(&host.folder));
        let home = host.home.clone();
        let plugins = host.clone();
        let run = soon.is_none() && rights == Rights::All && !alone;
        // A disk that is away takes long to say so.
        let look = move || {
            if ours {
                let _ = std::fs::create_dir_all(&path);
            }
            if !path.is_dir() {
                return None;
            }
            // As with remembered words, no private instructions in a room with others.
            let mut files = if table.is_some() { vec![] } else { skills::list(home.as_deref(), &path, &off) };
            files.retain(|s| s.skill.switchable());
            let hooks = if table.is_none() { plugins.plugin_skills(&mut files, &off) } else { Ok(vec![]) };
            Some(hooks.map(|hooks| (files, hooks)))
        };
        let Some(files) = spawn_blocking(look).await.ok().flatten() else {
            return no(nova_model::no_folder(&folder.to_string_lossy()));
        };
        let (files, hooks) = match files {
            Ok(pair) => pair,
            Err(e) => return no(e.words),
        };
        let skills: Arc<[SkillFile]> = files.into();
        if !host.core().can.contains_key(agent.name()) {
            let (host, agent, thing) = (host.clone(), agent.clone(), self.thing);
            self.host.spawn(async move {
                host.look(&*agent, crate::By::Nova).await;
                // Words for the running turn may wait for this.
                if let Some(worker) = host.core().workers.get(&thing) {
                    let _ = worker.send(Order::Look);
                }
            });
        }
        let hears_anew = agent.hears_anew();
        let Ok((mut resume, _)) = host.write(Keep::Soon, |w| {
            accounts::had(w, self.thing, &pick.agent)?;
            if soon.is_none() {
                w.prepare_talk(self.thing, &pick.agent, table)?;
                fork::looks(w, &host, self.thing, &pick.agent, since || began && !hears_anew)?;
            }
            if !hears_anew {
                skills::prepare(w, self.thing, &pick.agent, &skills)?;
            }
            w.talk(self.thing, &pick.agent)
        }) else {
            return no("Nova couldn't read its data.".into());
        };
        // A copy. Of a session that Nova did not begin: nothing of Nova was told there yet, so nothing in it can be outdated.
        // Of a fork: `looks` has just seen to that.
        let mut original = resume.as_deref().and_then(nova_agents::original).map(str::to_owned);
        if (since || began && !hears_anew) && original.is_none() {
            resume = None;
            // It may stand in there, too.
            if host.write(Keep::Soon, |w| words::forgets_summary(w, self.thing)).is_err() {
                return no("Nova could not read its file.".into());
            }
        }
        // Without its own talk it begins with a message, or not at all. Else each start would leave a copy that nobody needs.
        if self.ahead && (resume.is_none() || original.is_some()) {
            return Started::Leave;
        }
        // It would be told all of it again, and by now somebody else may be signed in.
        if resume.is_none()
            && let Some((why, now)) = host.withholds(self.thing, &pick.agent, &*agent).await
        {
            self.refused(&pick.agent, now);
            return no(why.into());
        }
        let startup = if run && resume.is_none() && !hooks.is_empty() {
            let (worker, thing) = (host.clone(), self.thing);
            spawn_blocking(move || worker.startup(thing, hooks)).await.unwrap_or_default()
        } else {
            String::new()
        };
        let gate = host.gate(agent.name());
        let (mut until, mut told_anew) = (None, false);
        // Its words are here too, so nobody waits as long for a copy of all that its program kept of a talk.
        let (most, mut slow, mut late) = (fork::waits(&host, self.thing, original.is_some()), false, false);
        loop {
            if std::mem::take(&mut slow) {
                until = None;
            }
            // Without its own memory of the talk the agent gets all of it. Else it hears with its next message what it missed:
            // Claude Code keeps to what it was told at the beginning of the talk, the protocol of others has no place for
            // more, and for the rest one other letter there makes their provider read all of the talk anew.
            let after = resume.is_none().then_some(table.unwrap_or(0));
            let (pass, tools) = host.pass(self.thing).unzip();
            let about = match soon {
                Some(soon) => About { says: self.about_soon(soon), ..About::default() },
                None => {
                    let goes_on = resume.is_some() && original.is_none();
                    self.about(pick, after, (hears_anew || !goes_on).then_some(goes_on))
                }
            };
            let About { says: about, tells, later } = about;
            let start = Start {
                folder: folder.clone(),
                pick: pick.clone(),
                resume: resume.clone(),
                about: about.clone() + &startup,
                tools,
                skills: skills.clone(),
                guarded,
                others: table.is_some(),
                rights,
                // It costs, so only where somebody could take it up. In Nova's own talk no window shows it.
                offers: !alone && self.thing != host.nova && host.core().windows.values().any(|it| it.offers),
            };
            let before = host.who_begins(&agent);
            let (thing, anew, held) = (self.thing, start.resume.is_none(), std::sync::OnceLock::new());
            let copies = original.clone();
            let first = async {
                // A newer program may just take the place of this one.
                let _stays = gate.starts.read().await;
                // After a restart many may wait. All at once they would hold up the whole computer.
                let _turn = host.starts.acquire().await;
                // Neither is the fault of this one, so its time begins here.
                let until = *until.get_or_insert_with(|| Instant::now() + if anew { host.limits.start } else { most });
                host.look_ahead(start.folder.clone());
                let begins = async {
                    // It may have waited for long, and what it is told goes to whoever is signed in now.
                    if anew && let Some((why, now)) = host.withholds(thing, &pick.agent, &*agent).await {
                        _ = held.set(now);
                        return Err(Why::Failed(why.into()));
                    }
                    let opened = Instant::now();
                    let mut session = agent.start(start).await;
                    #[cfg(feature = "pretend")]
                    let straight = crate::STRAIGHT.load(std::sync::atomic::Ordering::SeqCst);
                    #[cfg(not(feature = "pretend"))]
                    let straight = true;
                    if straight {
                        session.straight.wants();
                    }
                    loop {
                        match session.events.recv().await {
                            Some(Event::Ready { resume, model }) => {
                                if is_original(copies.as_deref(), resume.as_deref()) {
                                    return Err(Why::Failed(nova_agents::no_copy(&name)));
                                }
                                return Ok((session, resume, model, opened));
                            }
                            Some(Event::Gone(why)) => return Err(why),
                            Some(Event::Who { signed_in, models, selected }) => {
                                host.hears_who(thing, &pick.agent, signed_in, models, selected.as_deref(), opened)
                            }
                            Some(Event::Efforts { model, efforts }) => host.hears_efforts(&pick.agent, &model, efforts),
                            None => return Err(Why::CutOff),
                            Some(_) => {}
                        }
                    }
                };
                timeout_at(until, begins).await.ok()
            };
            tokio::pin!(first);
            // Perhaps it has read the old sign-in already.
            let mut signed_out = false;
            let came = loop {
                tokio::select! {
                    came = &mut first => break came,
                    order = self.orders.recv() => match order {
                        Some(Order::End) => return Started::No(Why::Stopped),
                        Some(Order::Stop) => {
                            if self.begins.is_none() {
                                return Started::No(Why::Stopped);
                            }
                            if self.superseded() {
                                return Started::Leave;
                            }
                        }
                        Some(Order::Leave) | None => return Started::Leave,
                        Some(Order::Shorten) => self.wants.shortens = true,
                        Some(Order::Name) => self.wants.name = true,
                        // Another choice, before this one was even there.
                        Some(Order::Soon(it)) if soon.is_some_and(|soon| *soon != it) => {
                            self.wants.soon = Some(it);
                            return Started::Leave;
                        }
                        Some(Order::NotSoon | Order::Goes(_)) if soon.is_some() || self.ahead => return Started::Leave,
                        Some(Order::Goes(done)) => _ = done.send(false),
                        Some(Order::SignedOut(agent)) => {
                            signed_out |= agent == pick.agent;
                            self.signed_out(&agent);
                        }
                        Some(Order::Steer(it)) => self.comes_early(it),
                        // It goes first, also when this start is let go.
                        Some(Order::Now(it)) => {
                            self.comes_early(it);
                            self.first = Some(it);
                            if self.superseded() {
                                return Started::Leave;
                            }
                        }
                        Some(Order::Look) if self.superseded() => return Started::Leave,
                        // It has heard of nothing yet.
                        Some(Order::Ends(all)) => self.ends(all),
                        Some(Order::Look | Order::TakeBack(_) | Order::StopCall(_) | Order::Disallow | Order::Answer(..) | Order::Instead(..) | Order::Soon(_) | Order::NotSoon | Order::Settles(_)) => {}
                    },
                }
            };
            let Some(came) = came else {
                // Perhaps it was not the copy, so that stays until its agent is there without it.
                if original.is_some() && fork::is_one(&host, self.thing) {
                    (resume, original, slow, late) = (None, None, true, true);
                    continue;
                }
                return no(format!("{name} didn't start in time."));
            };
            match came {
                Ok((session, found, model, opened)) => {
                    if late {
                        fork::is_told(&host, self.thing, &pick.agent);
                    }
                    if agent.opens_without_sign_in() {
                        host.lifts_refusal(&pick.agent);
                    }
                    if resume.is_none() {
                        // A new talk, or another agent: what is known is about the one before.
                        let _ = host.write(Keep::Soon, |w| w.change_thing(self.thing, |it| it.fill = None));
                    }
                    let early = match soon {
                        Some(soon) => Some(Early { soon: soon.clone(), about, resume: found, model, who: before }),
                        None => {
                            let _ = self.know(&pick.agent, found, model, resume.is_none());
                            host.talks_as(self.thing, &pick.agent, &agent, before, resume.is_some());
                            None
                        }
                    };
                    if told_anew && tells {
                        let note = Body::Note(TOLD_ANEW.into());
                        let _ = host.write(Keep::Soon, |w| w.add(self.thing, ItemId::new(), None, note));
                    }
                    if resume.is_none() && tells && !told_anew {
                        let _ = host.write(Keep::Soon, |w| got_summary(w, self.thing, &name));
                    }
                    let (says_left, says_commands) = (agent.says_what_it_left(), agent.says_its_commands());
                    let agent = pick.agent.clone();
                    // Taken back while it started counts as before it: nobody has asked it anything yet.
                    let taken_back = host.write(Keep::Soon, |w| self::taken_back(w, self.thing)).unwrap_or(taken_back);
                    self.live = Some(Live {
                        session,
                        opened,
                        agent,
                        pick: pick.clone(),
                        folder,
                        left: Some(0),
                        hides: HashSet::new(),
                        opens: vec![],
                        runs: Background { count: 0, names: vec![], serves: false },
                        missed: resume.is_some() || later,
                        until: None,
                        says_left,
                        says_commands,
                        steering: HashMap::new(),
                        accepted: None,
                        table,
                        skill_revision,
                        skills,
                        rights,
                        taken_back,
                        signed_out,
                        others,
                        pass,
                        named: None,
                        at: None,
                        inside: Inside::default(),
                        worked: Worked::now(),
                        early,
                        late: false,
                        ahead: self.ahead,
                        ended: false,
                    });
                    return Started::Yes;
                }
                // It may be the old talk that it cannot open. Nothing was sent yet, so trying without it is safe.
                Err(_) if resume.is_some() && (self.ahead || self.superseded()) => return Started::Leave,
                // Of a fork everything that was said is here, and nobody waits for the person to say so.
                Err(Why::Failed(words))
                    if original.is_some()
                        && nova_agents::opens_no_copy(&words)
                        && fork::is_told(&host, self.thing, &pick.agent) =>
                {
                    (resume, original) = (None, None);
                }
                // It is to go on with all that its agent knew. To begin without that is for the person to say.
                Err(why) if original.is_some() => {
                    self.refused(&pick.agent, None);
                    return match why {
                        Why::Done | Why::CutOff => no(format!("{name} closed before it was ready.")),
                        why => Started::No(why),
                    };
                }
                Err(why) if resume.is_some() => {
                    let words = if let Why::Failed(words) = &why { &**words } else { "" };
                    let (may, now) = host.may_tell(self.thing, &pick.agent, &*agent).await;
                    let another = matches!(may, May::Another) || nova_model::other_account(words);
                    // Whoever has one sign-in at most is told it anew when only the talk is gone, and the talk says so.
                    told_anew = matches!(may, May::Single) && nova_agents::talk_is_gone(words);
                    if another || !told_anew && !matches!(may, May::Yes) {
                        self.refused(&pick.agent, now);
                        return match why {
                            Why::Done | Why::CutOff => no(format!("{name} closed before it was ready.")),
                            _ if another => no(nova_model::ANOTHER_ACCOUNT.into()),
                            why => Started::No(why),
                        };
                    }
                    resume = None;
                }
                Err(Why::Done | Why::CutOff | Why::Stopped) => {
                    return no(format!("{name} closed before it was ready."));
                }
                Err(why) => {
                    if let Some(now) = held.get().copied() {
                        self.refused(&pick.agent, now);
                    }
                    return Started::No(why);
                }
            }
        }
    }

    /// Its program has a name for the talk. It counts instead of the first words, but not instead of the person's own, and
    /// one that only says those words again is none.
    fn called(&mut self, name: &str) -> Result<()> {
        let Some(Naming { was, anew, .. }) = self.live.as_mut().and_then(|live| live.named.as_mut()) else {
            return Ok(());
        };
        let anew = anew.take();
        self.host.write(Keep::Soon, |w| {
            let Some(it) = w.thing(self.thing)?.filter(|it| it.name == *was) else { return Ok(()) };
            let most = if it.from.is_some() { HELPER } else { WORDS };
            match (given_name(name, most).filter(|is| is != was).or(anew), it.from) {
                (Some(name), Some(of)) => w.put_thing(Thing { name: words::unlike(w, of, Some(it.id), name)?, ..it }),
                (Some(name), None) => w.put_thing(Thing { name, ..it }),
                (None, _) => Ok(()),
            }
        })
    }

    /// The person wants its agent to name it once more, by what was said first and last.
    async fn names(&mut self) -> bool {
        let host = self.host.clone();
        let who = host.write(Keep::Soon, |w| {
            let (Some(it), Some(said)) = (w.thing(self.thing)?, first(w, self.thing)?) else { return Ok(None) };
            let folder = tools::works_in(&host, w, &it)?;
            let pick = if let Kind::Thread { pick } = it.kind { pick.filter(|_| names(&host, w)) } else { None };
            let plain = it
                .from
                .and_then(|_| given_name(&said.text, HELPER))
                .unwrap_or_else(|| words::name(&said.text, &said.files));
            Ok(Some((it.name, plain, said, answer(w, self.thing, None)?, folder, pick)))
        });
        let Ok(Some((was, plain, said, answer, folder, pick))) = who else { return true };
        let named = Naming { was: was.clone(), vague: None, anew: Some(plain.clone()) };
        let on = match pick {
            Some(pick) => self.ready(&self.resolved(&pick), folder, None).await,
            None => Started::No(Why::Done),
        };
        match (&mut self.live, on) {
            (_, Started::Leave) => self.let_go(),
            (Some(live), Started::Yes) => {
                let text = said.text + &answer.map_or(String::new(), |answer| format!("\n\n{ANSWER}\n{answer}"));
                live.named = Some(named);
                _ = live.session.tell.try_send(Tell::Name(text));
            }
            _ => {
                _ = host.write(Keep::Soon, |w| {
                    w.change_thing(self.thing, |it| {
                        if it.name == was {
                            it.name = plain
                        }
                    })
                })
            }
        }
        true
    }

    /// What it was about nobody could know from the first words. Now there is an answer, and its first lines say more.
    fn asks_name(&mut self, run: RunId) {
        let Some(live) = &mut self.live else { return };
        let Some((was, said)) = live.named.as_mut().and_then(|it| Some((&it.was, it.vague.take()?))) else { return };
        let answer = self.host.write(Keep::Soon, |w| {
            let same = w.thing(self.thing)?.is_some_and(|it| it.name == *was);
            if same { answer(w, self.thing, Some(run)) } else { Ok(None) }
        });
        if let Ok(Some(answer)) = answer {
            let text = format!("{said}\n\n{ANSWER}\n{answer}");
            _ = live.session.tell.try_send(Tell::Name(text));
        }
    }

    /// Its program did not open the old talk, and nobody else is told what was said in it before the person says so.
    fn refused(&self, agent: &str, now: Option<nova_model::health::Who>) {
        _ = self.host.write(Keep::Disk, |w| decisions::refuses(w, self.thing, agent, now));
    }

    /// `anew`: it began without its memory of this talk, so it knows nothing of it that it was not told since.
    fn know(&self, agent: &str, resume: Option<String>, model: Option<String>, anew: bool) -> Result<()> {
        self.host.write(Keep::Soon, |w| {
            decisions::refuses_no_more(w, self.thing)?;
            memory::began(w, self.thing, agent)?;
            if anew {
                w.set_talk(self.thing, agent, None, 0)?;
            }
            if let Some(resume) = &resume {
                let (before, n) = w.talk(self.thing, agent)?;
                let original = before.as_deref().and_then(nova_agents::original);
                if before.is_none() {
                    mends::began(w, self.thing)?;
                }
                if before.as_ref() != Some(resume) && !is_original(original, Some(resume)) {
                    w.set_talk(self.thing, agent, Some(resume), n)?;
                }
            }
            if model.as_ref().is_some_and(|name| !name.is_empty()) {
                answers(w, self.thing, Pick { agent: of_account(agent).0.into(), model: model.clone(), effort: None })?;
            }
            Ok(())
        })
    }

    /// What stands before a message because of the skills in it, and its files.
    fn goes_along(&self, said: &Said) -> (String, Vec<PathBuf>) {
        // A guest or another program calls none, and neither does what somebody else is quoted with.
        let own: Vec<_> = said.text.lines().filter(|it| !it.trim_start().starts_with('>')).collect();
        let own = if matches!(said.by, Who::Person(_) | Who::Caller(_)) { String::new() } else { own.join("\n") };
        let skills = self.live.as_ref().map_or_else(String::new, |it| {
            let named = skills::named_in(&it.skills, &own);
            self.host.uses_skills(&it.works(self.thing), named.iter().copied());
            skills::asked_for(&named)
        });
        (skills, said.files.iter().filter(|it| !it.starts_with(NAMED)).map(Into::into).collect())
    }

    /// From handing the message over to the end. False: this worker is done.
    async fn turn(&mut self, what: What) -> bool {
        let goes_on = self.turns(what).await;
        self.host.ends_uses(self.thing);
        goes_on
    }

    async fn turns(&mut self, what: What) -> bool {
        let host = self.host.clone();
        let Some(agent) = self.live.as_ref().map(|l| l.agent.clone()) else { return true };
        let turn = Turn { run: RunId::new(), agent: agent.clone(), at: now() };
        let shortens = matches!(what, What::Shorten).then_some(turn.run);
        let own = matches!(what, What::Own);
        let message = if let What::Message(item, said, pick) = what { Some((item, *said, pick)) } else { None };
        let folder = self.live.as_ref().map(|it| it.folder.display().to_string()).unwrap_or_default();
        let rights = self.live.as_ref().map(|it| it.rights);
        // Git looks while the turn goes to the disk: the message waits for both.
        let place = self.live.as_ref().map(|it| it.folder.clone()).unwrap_or_default();
        let mut diary = shortens.is_none().then(|| host.begins(self.thing, turn.run, place));
        crate::loops::held(&host, "claims", || self.thing.to_string());
        let claimed = host.write(Keep::Disk, |w| {
            if shortens.is_some() {
                return Ok(true);
            }
            if let Some((attempt, _, pick)) = &message {
                let Some(item) = attempt.waiting(w, pick)? else { return Ok(false) };
                tools::helper_order(w, &item)?;
                if !claim(w, item, turn.run, false)? {
                    return Ok(false);
                }
            }
            w.set_turn(self.thing, Some(&turn))?;
            tools::wakes(w, self.thing)?;
            let who = message.as_ref().map(|(.., pick)| pick).or(self.live.as_ref().map(|live| &live.pick)).cloned();
            // What is known of its memory is about the one before.
            let before = w.kept::<Pick>(SPOKE, self.thing.0)?;
            let other = before.as_ref().is_some_and(|before| before.agent != agent);
            let switched =
                |who: &Pick| before.as_ref().is_some_and(|it| (&it.agent, &it.model) != (&who.agent, &who.model));
            windows::over(w, self.thing, false)?;
            if let Some(mut it) = w.thing(self.thing)? {
                it.at_it = who.as_ref().map(accounts::plain);
                let answered = it.answers.clone();
                if who.as_ref().is_some_and(switched) {
                    it.answers = None;
                }
                if other {
                    it.fill = None;
                }
                let account = it.account.clone();
                accounts::begins(w, &mut it, &turn.agent)?;
                if it.account != account {
                    // Its helpers that wait for the plan of the one before have this one now.
                    host.swarm.moves.notify_one();
                }
                let lies = tools::lies(w, &it)?;
                if let Some(pick) = it.at_it.clone() {
                    // What its program said since the last turn counts for this one. What was known before may be of another.
                    let said = answered.filter(|said| said.agent == pick.agent).and_then(|it| it.model.clone());
                    let known = it.ran.iter().rev().find_map(|it| it.model.clone());
                    it.runs(Ran {
                        at: w.now,
                        host: host.me.clone(),
                        pick,
                        model: None,
                        folder: folder.clone(),
                        lies: Some(lies),
                        rights,
                        account: it.account.clone(),
                    });
                    if let Some(model) = said.filter(|said| !said.is_empty() && known.as_ref() != Some(said)) {
                        it.runs_with(&model, w.now);
                    }
                }
                if !tools::asks(w, self.thing)? {
                    showing(&mut it, w.now, Mark::Working { work: Work::Think }, Some(words::WAITS.into()));
                }
                // A message was counted when it came or when its turn was next. Without one something that it left has ended,
                // or it wanted to look again: nobody gave it anything new.
                crate::acts::by_itself(w, self.thing, |w| w.put_thing(it))?;
            }
            Ok(true)
        });
        if !matches!(claimed, Ok(true)) {
            diary.take().into_iter().for_each(changes::Diary::never_was);
        }
        match claimed {
            Ok(true) => {}
            // Taken back while the program started.
            Ok(false) => return true,
            Err(_) => {
                sleep(Duration::from_secs(2)).await;
                return true;
            }
        }
        let message = message.map(|(attempt, said, pick)| (attempt.id, said, pick));
        let mut missed = None;
        if let Some(live) = &mut self.live {
            live.accepted = None;
            if let Some((.., pick)) = &message {
                live.pick.clone_from(pick);
                missed = std::mem::take(&mut live.missed).then_some(live.table.unwrap_or(0));
            }
        }
        // What was said while it was away, and from where on.
        let missed = missed.and_then(|table| {
            let said = |w: &mut Write| {
                let knows = w.talk(self.thing, &turn.agent)?.1.max(table);
                // It has its own talk and was told nothing in it yet: all of it is new.
                let new = message.as_ref().filter(|_| knows == table && host.tools.is_some());
                let says = match new {
                    Some((.., pick)) => match self.told_before(w, pick, table)? {
                        says if says.is_empty() => says,
                        says => says + words::FOR_NOW,
                    },
                    None => words::meanwhile(w, self.thing, knows, self.thing == host.nova)?,
                };
                Ok((knows, says))
            };
            host.write(Keep::Soon, said).ok().filter(|(_, said)| !said.is_empty())
        });
        let mut brings = false;
        if self.first.map(|it| it.id) == message.as_ref().map(|it| it.0) {
            self.first = None;
        }
        host.notes_branch(self.thing);
        let folder = self.live.as_ref().map(|l| l.folder.clone()).unwrap_or_default();
        // Its first words made its name, so this is the message that says what it is about.
        let first = message.as_ref().and_then(|(_, said, _)| {
            let is = host.write(Keep::Soon, |w| w.thing(self.thing)).ok()??;
            let asks = host.write(Keep::Soon, |w| Ok(names(&host, w))).unwrap_or_default();
            (asks && words::is_from(&is, said)).then(|| (is.name, said.text.clone()))
        });
        if let Some(diary) = &mut diary
            && !diary.is_noted(changes::QUIET).await
        {
            let says = |line: &str| {
                let it = Mark::Working { work: Work::Think };
                let _ = host.write(Keep::Soon, |w| show(w, self.thing, it, Some(line.into())));
            };
            says(words::LOOKS);
            diary.is_noted(changes::WAIT - changes::QUIET).await;
            says(words::WAITS);
        }
        let handed = message.as_ref().map(|(item, ..)| (*item, turn.run));
        let model = message.as_ref().and_then(|(.., pick)| pick.model.clone());
        // By the name that whoever waits for the same plan has chosen, too.
        let chosen = model.clone();
        let who = message.as_ref().map(|(.., pick)| pick.clone());
        let say = message.map(|(id, said, pick)| {
            let front = host.seen_with(self.thing);
            let around = host.around(&Pick { agent: turn.agent.clone(), ..pick.clone() });
            let told =
                host.write(Keep::Soon, |w| tools::told(&host, w, self.thing, id, &said, &turn.agent, &front, &around));
            let (skills, files) = self.goes_along(&said);
            let mut text = skills + &told.unwrap_or_else(|_| memory::Text::of(tools::as_words(said.text))).now();
            // Behind `/` a program takes all of it for its own words, and nothing for them that does not begin so.
            if let Some((_, said)) = missed.as_ref().filter(|_| !text.starts_with('/')) {
                (text, brings) = (memory::Text::of(said.clone()).now() + &text, true);
            }
            Tell::Say { key: turn.run.to_string(), text, files, pick }
        });
        let say = say.or(shortens.map(|run| Tell::Shorten { key: run.to_string() }));
        let name = first.and_then(|(was, text)| {
            let (vague, text) = if says_nothing(&text) { (Some(text), None) } else { (None, Some(text)) };
            self.live
                .iter_mut()
                .for_each(|live| live.named = Some(Naming { was: was.clone(), vague: vague.clone(), anew: None }));
            text.map(Tell::Name)
        });
        // Only a turn that answers takes them. One that shortens the memory leaves them for the next.
        let steers = if handed.is_some() { std::mem::take(&mut self.early) } else { vec![] };
        let first = self.first.filter(|it| steers.contains(it)).map(|it| (it, false));
        let pieces = Pieces::of(&host.folder, of_account(&agent).0);
        let mut t = Running {
            run: turn.run,
            agent,
            model,
            at: turn.at,
            message: handed,
            shortens,
            runs: if own { Runs::Own } else { Runs::Nothing },
            first_event: own,
            refused_version: false,
            stopped: None,
            goes_on: None,
            cut_for: None,
            speaks: false,
            pick: who.clone(),
            heard: Instant::now(),
            waits: None,
            beat: now(),
            tell: say.into_iter().chain(name).map(|tell| (tell, None)).collect(),
            diary,
            steers,
            now: first,
            reads: vec![],
            silent: own.then(|| (Instant::now(), true)),
            unheard: false,
            thinks: false,
            thought: None,
            parts: HashMap::new(),
            grown: None,
            theirs: HashSet::new(),
            calls: vec![],
            ours: HashMap::new(),
            asks: HashMap::new(),
            plan: None,
            spent: None,
            pays: false,
            reason: None,
            done: mends::Done::default(),
            shortening: shortens.is_some(),
            writes: (Duration::ZERO, Instant::now()),
            pieces,
        };
        crate::loops::held(&host, "hands", || self.thing.to_string());
        let why = loop {
            let Some(live) = &mut self.live else { break Why::CutOff };
            t.heard = t.heard.max(live.session.straight.heard().unwrap_or(t.heard));
            let limit = t.limit(&host, live.late);
            let nobody = t
                .silent
                .filter(|it| it.1 && t.stopped.is_none() && t.asks.is_empty())
                .map(|(since, _)| since + host.limits.nobody);
            let reads = t.reads.iter().map(|it| it.1).min();
            let waits =
                !t.unheard && t.runs == Runs::Nothing && t.message.is_some() && t.stopped.is_none() && !live.late;
            let unheard = t.heard + host.limits.start / 12;
            let mut next = tokio::select! {
                biased;
                order = self.orders.recv() => Next::Order(order.unwrap_or(Order::Leave)),
                room = live.session.tell.reserve(), if !t.tell.is_empty() => {
                    let mut leave = false;
                    match (room, t.tell.pop_front()) {
                        (Ok(room), Some((Tell::StopCall(part), _))) => {
                            if host.goes(self.thing, None, t.run, false, || {})
                                && let Some(call) = live.inside.item(&part).or(t.call(&part))
                            {
                                let send = || { room.send(Tell::StopCall(part)); true };
                                let _ = host.write(Keep::Soon, |w| inside::stopping(w, call, send));
                            }
                        }
                        // Somebody began to change it, or one before it, since it was put here.
                        (Ok(_), Some((Tell::Steer { .. }, Some(attempt))))
                            if host.write(Keep::Soon, |w| waiting::is_held(w, self.thing, attempt.id)).unwrap_or(false) =>
                        {
                            t.steers.push(attempt);
                        }
                        (Ok(room), Some((tell, attempt))) => {
                            let says = matches!(tell, Tell::Say { .. });
                            let run = t.message.filter(|_| says).map_or(t.run, |it| it.1);
                            let stops = matches!(tell, Tell::Stop)
                                || matches!(&tell, Tell::Answer { key, .. } if key == nova_agents::END_PROGRAM);
                            let goes = host.goes(self.thing, attempt.map(|it| (it, live.rights)), run, stops, || {
                                if let (Tell::Steer { key, .. }, Some(attempt)) = (&tell, attempt) {
                                    live.steering.insert(key.clone(), Steering { attempt, run: t.run, until: None, back: false, now: false, helper: false });
                                }
                                room.send(tell);
                            });
                            // One that did not go was changed since it was put here, and is looked at again at once.
                            let until = Instant::now() + if goes { READS } else { Duration::ZERO };
                            t.reads.iter_mut().filter(|it| Some(it.0) == attempt).for_each(|it| it.1 = until);
                            // Stop or Delete committed before its order arrived: never leave it as Starting.
                            if !goes && says && let Some((item, run)) = t.message.take() {
                                let gone = host
                                    .write(Keep::Disk, |w| {
                                        if w.thing(self.thing)?.is_none() {
                                            return Ok(true);
                                        }
                                        if run != t.run {
                                            w.keep::<u64>(STOP_RUN, run.0, None)?;
                                        }
                                        take(w, Some(item), Sent::NotSent)?;
                                        Ok(false)
                                    })
                                    .unwrap_or(false);
                                if gone {
                                    leave = true;
                                } else if t.runs == Runs::Nothing {
                                    break Why::Stopped;
                                }
                            }
                        }
                        (Ok(_), None) => {}
                        // It listens no more. Its last events say why.
                        (Err(_), _) => t.tell.clear(),
                    }
                    if !leave {
                        continue;
                    }
                    Next::Order(Order::Leave)
                }
                (at, event) = hears(&mut self.aside), if !self.aside.is_empty() => Next::Aside(at, event),
                event = live.session.events.recv() => Next::Event(event),
                () = sleep_until(limit) => Next::Late,
                () = sleep_until(nobody.unwrap_or(limit)), if nobody.is_some() => Next::Nobody,
                () = sleep_until(reads.unwrap_or(limit)), if reads.is_some() => Next::Unread,
                () = sleep_until(unheard), if waits => Next::Unheard,
            };
            t.passes();
            if !matches!(next, Next::Event(_)) {
                live.session.straight.closes();
            }
            if let Next::Order(Order::Now(attempt) | Order::Steer(attempt)) = &mut next {
                *attempt = host.write(Keep::Soon, |w| attempt.follows(w)).unwrap_or(*attempt);
            }
            if let Next::Order(Order::Now(attempt) | Order::Steer(attempt)) = &next
                && self.priority(*attempt).is_none()
                && !(matches!(next, Next::Order(Order::Now(_))) && self.has(*attempt).is_some())
            {
                continue;
            }
            if let Next::Order(Order::Look | Order::Steer(_) | Order::Now(_)) = &next {
                t.silent.iter_mut().for_each(|it| it.1 = true);
            }
            match next {
                Next::Aside(at, event) => _ = self.aside_says(at, event),
                Next::Event(event) => {
                    #[cfg(feature = "pretend")]
                    crate::HEARD.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    // One that was told to stop, or did not begin, gets no more time for talking.
                    if t.runs != Runs::Nothing && t.stopped.is_none() {
                        t.heard = Instant::now();
                    }
                    if t.runs != Runs::Nothing {
                        crate::loops::point(&host, "turns");
                    }
                    if event.is_none() {
                        // Nobody is there any more: what waits needs a new one.
                        self.let_go();
                    }
                    let calls = matches!(event, Some(Event::Call { .. } | Event::Ask { .. }));
                    match event.map_or(Ok(Some(Why::CutOff)), |event| self.event(&mut t, event)) {
                        // A switch may have waited for the tool that is through now.
                        Ok(None) if calls && t.now.is_some() => self.steer(&mut t),
                        Ok(None) => {}
                        Ok(Some(why)) => {
                            host.plan_after(&t.agent);
                            break why;
                        }
                        Err(e) => {
                            // What cannot be written down must not go on.
                            self.let_go();
                            break Why::Failed(e.to_string());
                        }
                    }
                }
                // Nobody waits for Nova because it makes its own memory shorter.
                Next::Order(Order::Look | Order::Steer(_))
                    if t.shortens.is_some()
                        && match host.write(Keep::Soon, |w| mends::waits(w, self.thing, &t.agent)) {
                            Ok(None) => self.thing == host.nova,
                            // That message is for another one now.
                            Ok(Some((_, whose))) => whose.is_none(),
                            Err(_) => false,
                        } =>
                {
                    if t.stopped.is_none() {
                        t.stopped = Some(now());
                        t.heard = Instant::now();
                        t.tell = [(Tell::Stop, None)].into();
                    }
                }
                Next::Order(Order::Stop) => {
                    let marked = |run| host.write(Keep::Soon, |w| stopping(w, run)).unwrap_or(true);
                    // A wake can hold up a message that was handed over. Each has its own mark.
                    let behind = t.message.filter(|(_, run)| *run != t.run);
                    let this = t.shortens.is_some() || marked(t.run);
                    let message = behind.map_or(this, |(_, run)| marked(run));
                    // It still lies here, so it is certain that nobody got it.
                    if message && let (Some((item, run)), Some((Tell::Say { .. }, _))) = (t.message, t.tell.front()) {
                        let _ = host.write(Keep::Disk, |w| {
                            behind.map_or(Ok(()), |_| w.keep::<u64>(STOP_RUN, run.0, None))?;
                            take(w, Some(item), Sent::NotSent)
                        });
                        t.message = None;
                        t.tell.pop_front();
                        if t.runs == Runs::Nothing {
                            break Why::Stopped;
                        }
                    }
                    if this && t.stopped.is_none() {
                        t.stopped = Some(now());
                        t.heard = Instant::now();
                        if message {
                            t.tell.clear();
                        }
                        t.tell.push_front((Tell::Stop, None));
                    } else if this && t.stopped == Some(Ms::MIN) {
                        // It was stopping already, for somebody else.
                        (t.goes_on, t.cut_for, t.stopped) = (None, None, Some(now()));
                    }
                }
                Next::Order(Order::Answer(ask, answer)) => {
                    if let Some(key) = t.asks.remove(&ask) {
                        t.heard = Instant::now();
                        let opens = key.starts_with(nova_agents::OPENS) && answer != Answer::Deny;
                        // What did not open would keep its program waiting for ever.
                        let target = || match host.write(Keep::Soon, |w| w.item(ItemId(ask.0))).ok()??.body {
                            Body::Ask(Ask { kind: AskKind::Permission { target, .. }, .. }) => Some(target),
                            _ => None,
                        };
                        let opened = || target().is_some_and(|it| self.opens(&it).unwrap_or(false));
                        let answer = if opens && !opened() { Answer::Deny } else { answer };
                        t.tell.push_back((Tell::Answer { key, answer }, None));
                    }
                }
                Next::Order(Order::Instead(key, words)) => {
                    t.heard = Instant::now();
                    t.tell.push_back((Tell::Instead { key, words }, None));
                }
                Next::Order(Order::Ends(all)) => self.ends(all),
                Next::Order(Order::StopCall(call)) => {
                    let part = self.live.as_ref().and_then(|live| live.inside.part(call)).or_else(|| t.part(call));
                    if part.is_some() {
                        t.tell.extend(part.map(|part| (Tell::StopCall(part), None)));
                    } else {
                        self.stops_call(call);
                    }
                }
                Next::Order(Order::TakeBack(item)) => {
                    let tell = self.takes_back(item);
                    t.tell.extend(tell.map(|tell| (tell, None)));
                }
                Next::Order(Order::Now(attempt)) => {
                    host.let_calls_go(self.thing);
                    self.goes_now(&mut t, attempt);
                }
                Next::Order(Order::Steer(attempt)) => {
                    host.let_calls_go(self.thing);
                    t.steers.push(attempt);
                    self.steer(&mut t);
                }
                Next::Order(Order::Look) => self.steer(&mut t),
                Next::Order(Order::Shorten) => self.wants.shortens = true,
                Next::Order(Order::Name) => self.wants.name = true,
                // Something began there meanwhile, so it is not put away yet.
                Next::Order(Order::Soon(_) | Order::NotSoon | Order::Settles(_)) => {}
                // It is a new one that gets the next message, see `TAKEN_BACK`.
                Next::Order(Order::Disallow) => {}
                Next::Order(Order::Goes(done)) => _ = done.send(false),
                Next::Order(Order::SignedOut(agent)) => self.signed_out(&agent),
                Next::Order(Order::End) => {
                    t.stopped.get_or_insert_with(now);
                    self.let_go();
                    break Why::Stopped;
                }
                Next::Order(Order::Leave) => {
                    self.leaves();
                    return true;
                }
                Next::Unheard => {
                    t.unheard = true;
                    let line = words::silent(host.limits.start);
                    let _ = host.write(Keep::Soon, |w| t.mark(w, self.thing, Work::Think, Some(line)));
                }
                Next::Unread => {
                    let had = t.reads.extract_if(.., |it| it.1 <= Instant::now()).collect::<Vec<_>>();
                    for (attempt, _) in had {
                        let is = host.write(Keep::Soon, |w| attempt.follows(w)).unwrap_or(attempt);
                        // It never got there, and still waits.
                        if !self.reads_now(&mut t, attempt) && self.priority(is).is_some() {
                            self.goes_now(&mut t, is);
                        }
                    }
                }
                Next::Nobody => {
                    let waits = |i: &Item| matches!(&i.body, Body::Said(said) if said.sent == Sent::Waiting);
                    let all = host.write(Keep::Soon, |w| w.unfinished(self.thing)).unwrap_or_default();
                    if t.message.is_some() || all.iter().any(waits) {
                        t.silent = None;
                        t.tell.push_back((Tell::Over, None));
                        self.live.iter_mut().for_each(|live| live.late = true);
                    } else {
                        t.silent.iter_mut().for_each(|it| it.1 = false);
                    }
                }
                // It spoke until just now, only not to this loop.
                Next::Late if self.live.as_ref().and_then(|it| it.session.straight.heard()) > Some(t.heard) => {}
                Next::Late => {
                    // Dropping it ends the program and all it started.
                    self.let_go();
                    break Why::Failed(if t.runs != Runs::Nothing {
                        t.reason = Some(Reason::Silent);
                        words::no_response(if t.shortening { host.limits.shortens } else { host.limits.quiet })
                    } else {
                        format!("{} didn't accept the message in time.", host.label_of(&t.agent))
                    });
                }
            }
        };
        self.live.iter_mut().for_each(|live| live.worked = Worked::now());
        // The turn loop is over, so no open agent question can receive an answer any more.
        if !t.asks.is_empty() {
            let asks: Vec<AskId> = t.asks.drain().map(|(id, _)| id).collect();
            let _ = host.write(Keep::Soon, |w| {
                for id in asks {
                    if let Some(mut item) = w.item(ItemId(id.0))?
                        && let Body::Ask(ask) = &mut item.body
                        && ask.state == AskState::Open
                    {
                        ask.state = AskState::Over;
                        w.put_item(item)?;
                    }
                }
                Ok(())
            });
        }
        // What was cut off says no more that it is over. A timer of an earlier turn goes on.
        if why != Why::Done {
            let of_this = |it: &Opens| t.parts.contains_key(&('c', it.part.clone()));
            self.live.iter_mut().for_each(|live| live.opens.retain(|it| !of_this(it)));
            let _ = self.keeps_timers();
        }
        // Its program is dead, and says so right after the end of the turn. What waits needs a new one.
        while why == Why::CutOff
            && let Some(live) = &mut self.live
        {
            match timeout(GONE, live.session.events.recv()).await {
                Ok(Some(event)) => drop(self.event(&mut t, event)),
                Ok(None) | Err(_) => self.let_go(),
            }
        }
        // A newer program can only take the place of one that nobody runs.
        // And one that would not go on with this account is not asked again.
        let ends = |words: &str| {
            let reason = t.reason.unwrap_or_else(|| Reason::of(None, words));
            matches!(reason, Reason::Newer | Reason::OtherAccount)
        };
        if matches!(&why, Why::Failed(words) if ends(words)) {
            self.let_go();
        }
        if t.shortens.is_some() && t.runs != Runs::Own {
            std::mem::take(&mut t.steers).into_iter().for_each(|it| self.comes_early(it));
            let pick = runs_as(self.live.as_ref(), &t.agent);
            let why = if t.stopped.is_some() { Why::Stopped } else { why };
            self.shorter(&pick, &why, t.reason, Came::of(&why, t.reason)).await;
            return true;
        }
        let (mut why, mut reason) = (why, t.reason);
        let label = host.label_of(&t.agent);
        let mut file = None;
        if reason == Some(Reason::File) {
            file = host.write(Keep::Soon, |w| mends::of_file(w, t.message.map(|it| it.0), t.run)).unwrap_or(None);
            if file.is_none() {
                reason = Some(Reason::History);
                why = Why::Failed(Reason::History.says(&label, ""));
            }
        }
        let mut ended = t.ended(why);
        (ended.why, ended.reason) = decisions::told(&label, ended.why, reason);
        if let Some(name) = file {
            ended.why = Why::Failed(format!("{label} couldn't read {name}."));
        }
        if let Some(pieces) = t.pieces.take() {
            pieces.ends();
        }
        if let Some(diary) = t.diary.take() {
            let told = diary.ends().await;
            (ended.wrote, ended.changed_at, ended.seen) = (told.wrote, told.changed_at, told.seen);
        }
        let mut seen: Vec<library::Seen> = vec![];
        let mut rows = None;
        let looks_back = |w: &mut Write| {
            let items = w.newest(self.thing, 0, sources::BACK)?;
            Ok((sources::rows(&items, t.run), made::told(w, self.thing, items, t.run)?))
        };
        if let Ok((mut all, mut told)) = host.write(Keep::Soon, looks_back) {
            told.changed |= !ended.wrote.is_empty();
            rows = Some(all.clone());
            let (thing, run, at, mut work) = (self.thing, t.run, t.at, std::mem::take(&mut self.work));
            let (engine, so_far) = (host.clone(), ended.clone());
            let looks = move || {
                // Without these nothing says where the answer comes from and what was measured, and the turn ends all the same.
                _ = all.reads_more(&engine, &mut work, thing, run, at);
                let numbers = engine.finds().and_then(|it| measured(&it, thing, run, at, &so_far)).unwrap_or_default();
                all.looks(&folder);
                let (made, mut sites, code, listed) = made::all(&told, &folder, t.at);
                let shown = made::shown(&told, &made, &mut sites, &folder);
                let seen = made.iter().chain(&code).filter_map(|url| library::look(url)).collect();
                (all, made, listed, sites, shown, seen, work, numbers)
            };
            if let Ok((all, made, listed, sites, shown, all_seen, work, numbers)) = spawn_blocking(looks).await {
                ended.listed = listed;
                (ended.made, ended.sites, ended.shown, seen, ended.numbers) = (made, sites, shown, all_seen, numbers);
                rows = Some(all);
                self.work = work;
            }
        }
        if let (Why::Done, Some(Spent { output: Some(tokens), .. })) = (&ended.why, ended.spent) {
            let ms = t.writes.0.as_millis() as u64;
            _ = host.write(Keep::Soon, |w| {
                health::paced(w, self.thing, (of_account(&t.agent).0, t.model.take()), tokens, ms)
            });
        }
        let mut tries = None;
        // Somebody signed in since it began, and perhaps neither of them has a name.
        let before = self.live.as_ref().is_some_and(|it| it.agent == t.agent && it.signed_out);
        let theirs = matches!(ended.why, Why::Limit { .. }) && (before || host.works_as_another(self.thing, &t.agent));
        match ended.why {
            // That is the plan of the account before, and the next program begins with the one of now.
            Why::Limit { .. } if theirs => {
                self.signed_out(&t.agent);
                tries = Some((now(), 0));
            }
            Why::Limit { until: Some(until) } => {
                let plans = host.core().plans.clone();
                tries = Some(host.swarm.limit(&t.agent, chosen.clone(), until, t.at, &plans));
            }
            Why::Done => host.swarm.went_well(&t.agent, chosen.clone(), t.at),
            _ => {}
        }
        let stood = std::mem::take(&mut self.stood) && ended.why != Why::Done && t.stopped.is_none();
        // It took the message and nothing came of it but why it cannot.
        let prompt = who.as_ref().zip(t.message).map(|(pick, (id, run))| (id, run, pick));
        let failed = who.as_ref().zip(handed).filter(|_| !t.speaks && ended.goes_on.is_none());
        let plans = host.core().plans.clone();
        let shorten = host.core().can.get(of_account(&t.agent).0).is_some_and(|can| can.shorten);
        let can = match &who {
            Some(pick) if matches!(ended.reason, Some(Reason::TooLong | Reason::History | Reason::File)) => {
                self.can_begin_anew(pick, shorten).await
            }
            _ => mends::Can { shorten, ..Default::default() },
        };
        let ends = |w: &mut Write| {
            let mut ended = ended.clone();
            // The one thing that helps, if there is one, and then the same message goes once more.
            if let Some(reason) = ended.reason.filter(|_| t.reason.is_some() && t.stopped.is_none())
                && let Some((id, run, pick)) = prompt.filter(|it| it.1 == t.run)
                && !stopping(w, run)?
                && let Some(item) = w.item(id)?
                && let Some(mend) = mends::next(w, &item, &pick.agent, t.done, reason, can)?
                && waits_anew(w, id)?
            {
                let says = self.thing != host.nova;
                let again = if let Why::Failed(words) = &ended.why {
                    format!("{words} Nova asked again.")
                } else {
                    String::new()
                };
                ended.goes_on = Some(id);
                end_turn(w, self.thing, ended, Some(id), None, prompt, rows.as_ref())?;
                match mend {
                    Mend::Shorter => {}
                    Mend::Anew => mends::anew(w, self.thing, &pick.agent, &host.label_of(&pick.agent), says)?,
                    Mend::Again if says => _ = w.add(self.thing, ItemId::new(), None, Body::Note(again))?,
                    Mend::Again => {}
                }
                library::ends(w, self.thing, t.run, &seen)?;
                return Ok((false, Some(mend)));
            }
            // Nothing came of it there, so it goes once more when the first plan is open.
            if let Some((pick, (item, _))) = failed
                && let Some(it) = stood_before(w, self.thing, pick, &ended.why)?
                && waits_anew(w, item)?
            {
                let says = not_begun(&host.label_of(&pick.agent), &ended.why);
                ended.goes_on = Some(item);
                end_turn(w, self.thing, ended, Some(item), None, prompt, rows.as_ref())?;
                stands_again(w, self.thing, it, says)?;
                library::ends(w, self.thing, t.run, &seen)?;
                return Ok((false, None));
            }
            let back = failed.map_or(Ok(None), |(pick, _)| back_to(w, self.thing, pick, &ended.why))?;
            let back = failed.zip(back);
            if let Some(((_, (item, _)), _)) = &back
                && let Some(Item { body: Body::Said(said), .. }) = w.item(*item)?
                && said.takes_over(self.thing)
                && said.sent == Sent::Taken
            {
                ended.goes_on = Some(*item);
            }
            // Nothing of its memory helps any more, so it lies with the person again, and says what is too much.
            if let Some((id, run, _)) = prompt.filter(|it| it.1 == t.run && back.is_none())
                && let Some(reason) = ended.reason.filter(|_| t.reason.is_some() && t.stopped.is_none())
                && !stopping(w, run)?
                && let Some(item) = w.item(id)?
            {
                if let Some(words) = mends::too_much(&item, reason, &label) {
                    ended.why = Why::Failed(words);
                }
                mends::goes_back(w, item, reason)?;
            }
            let why = ended.why.clone();
            if t.refused_version
                && let Some((id, run, _)) = prompt
                && run == t.run
            {
                take(w, Some(id), Sent::NotSent)?;
            }
            let (at_plan, next) = match (prompt, &ended.why) {
                (Some((id, run, _)), Why::Limit { until }) if run == t.run && back.is_none() && t.stopped.is_none() => {
                    let at_plan = waits_again(w, id, run, &t.agent, *until, tries)?;
                    if theirs && at_plan == AtPlan::Waits {
                        ended.goes_on = Some(id);
                    }
                    (at_plan, Some(id))
                }
                (Some((id, ..)), _) if w.kept::<Refused>(REFUSED, id.0)?.is_some() => {
                    refused_no_more(w, id)?;
                    (AtPlan::Ends, None)
                }
                _ => (AtPlan::Ends, None),
            };
            let next = match at_plan {
                AtPlan::Waits => next,
                // What was written behind it does not go past it.
                AtPlan::GivenUp => None,
                AtPlan::Ends if stood => waiting::in_order(w, self.thing)?.into_iter().find(by_person).map(|it| it.id),
                AtPlan::Ends => None,
            };
            end_turn(w, self.thing, ended, next, t.stopped, prompt, rows.as_ref())?;
            if let Some(((pick, (item, _)), before)) = back {
                falls_back(w, item, pick, before, &why)?;
            } else if matches!(why, Why::Limit { .. }) && t.stopped.is_none() && at_plan != AtPlan::Waits {
                host.goes_on_alone(w, self.thing, &plans)?;
            }
            library::ends(w, self.thing, t.run, &seen)?;
            Ok((at_plan == AtPlan::GivenUp, None))
        };
        let (given_up, mend) = loop {
            match host.write(Keep::Disk, ends) {
                Ok(it) => break it,
                Err(e) => self.says(&e),
            }
            sleep(Duration::from_secs(2)).await;
        };
        if given_up {
            host.swarm.gives_up(&t.agent, chosen);
        }
        if mend == Some(Mend::Anew) {
            self.let_go();
        }
        self.waits_again_at_its_plan();
        if let Some((knows, _)) = missed {
            // The message was one of its commands, or it never read it: it hears that with the next one.
            let waits = |w: &mut Write| {
                let item = handed.map_or(Ok(None), |(item, _)| w.item(item))?;
                let read = |it: &Item| matches!(&it.body, Body::Said(said) if said.sent == Sent::Taken);
                if brings && item.as_ref().is_some_and(read) {
                    return Ok(false);
                }
                let (resume, _) = w.talk(self.thing, &t.agent)?;
                w.set_talk(self.thing, &t.agent, resume.as_deref(), knows)?;
                Ok(true)
            };
            let waits = host.write(Keep::Soon, waits).unwrap_or(false);
            self.live.iter_mut().for_each(|live| live.missed |= waits);
        }
        if ended.why == Why::Done {
            self.asks_name(t.run);
        }
        host.puts_away(self.thing, t.run, ended.why == Why::Done);
        host.look_at_jobs();
        crate::loops::held(&host, "ends", || self.thing.to_string());
        true
    }

    /// What the program did. Gives the reason when that was the end of the turn.
    fn event(&mut self, t: &mut Running, event: Event) -> Result<Option<Why>> {
        let host = self.host.clone();
        let thing = self.thing;
        t.done = t.done.max(mends::Done::by(&event));
        let replay = std::mem::take(&mut t.first_event).then_some(t.run);
        let says = matches!(
            event,
            Event::Words { .. } | Event::Thought { .. } | Event::Thinks | Event::Call { .. } | Event::Plan(_)
        );
        if says && t.runs != Runs::Nothing && (now() - t.beat).abs() >= BEAT / 2 {
            t.beat = now();
            host.write(Keep::Soon, |w| {
                w.change_thing(thing, |it| {
                    it.times.heard = t.beat;
                    it.does(t.beat);
                })
            })?;
        }
        if let Event::Call { part, call: Call { behind: true, .. } } = &event {
            t.calls.retain(|(of, ..)| of != part);
        }
        if (says || matches!(event, Event::Ask { .. } | Event::Question { .. })) && t.runs == Runs::Message && !t.speaks
        {
            t.speaks = true;
            t.pick.take().map_or(Ok(()), |who| host.write(Keep::Soon, |w| speaks(w, thing, t.run, who)))?;
        }
        let did = if let Event::Helper { event, .. } = &event { event } else { &event };
        if let Event::Call { part, call } = did {
            self.works(part, call)?;
            if matches!(call.tool, Tool::Run | Tool::Write) && matches!(call.state, CallState::Done | CallState::Failed)
            {
                host.notes_branch(thing);
            }
        }
        let Some(event) = self.behind(event)? else { return Ok(None) };
        if !matches!(event, Event::Straight(_)) {
            t.grown = None;
        }
        match &event {
            Event::Words { .. } | Event::Thought { .. } | Event::Thinks => {
                t.silent = None;
                t.waits = None;
            }
            Event::Call { part, .. } if !t.parts.contains_key(&('c', part.clone())) => t.begins(),
            Event::Plan(_) | Event::Told { .. } => t.begins(),
            _ => {}
        }
        let thinks = std::mem::replace(&mut t.thinks, event == Event::Thinks);
        match event {
            Event::Thinks => _ = t.thought.get_or_insert_with(now),
            Event::Words { .. } | Event::Call { .. } | Event::Again { .. } => t.thought = None,
            _ => {}
        }
        match event {
            Event::Ready { resume, model } => {
                let was = host.write(Keep::Soon, |w| w.talk(thing, &t.agent))?.0;
                if is_original(was.as_deref().and_then(nova_agents::original), resume.as_deref()) {
                    self.let_go();
                    self.refused(&t.agent, None);
                    return Ok(Some(Why::Failed(nova_agents::no_copy(&host.label_of(&t.agent)))));
                }
                t.model = model.clone().filter(|name| !name.is_empty()).or(t.model.take());
                self.know(&t.agent, resume, model, false)?;
            }
            Event::Began(Some(key)) => {
                self.live.iter_mut().for_each(|live| live.late = false);
                if let Some((item, _)) = t.message.filter(|_| t.is_for(&key) && t.runs != Runs::Message) {
                    host.write(Keep::Soon, |w| take(w, Some(item), Sent::Taken))?;
                    t.runs = Runs::Message;
                    t.heard = Instant::now();
                    if std::mem::take(&mut t.unheard) {
                        host.write(Keep::Soon, |w| t.mark(w, thing, Work::Think, Some(words::WAITS.into())))?;
                    }
                    self.steer(t);
                } else if t.is_for(&key) && t.shortens.is_some() {
                    (t.runs, t.heard) = (Runs::Message, Instant::now());
                }
            }
            // It woke while the message was on its way. That one goes on being on its way.
            Event::Began(None) if t.runs == Runs::Nothing => {
                t.turns(Runs::Own, RunId::new());
                t.first_event = true;
                host.write(Keep::Soon, |w| {
                    w.set_turn(thing, Some(&t.turn()))?;
                    show(w, thing, Mark::Working { work: Work::Think }, Some(words::AT_WORK.into()))?;
                    let last = t.message.map_or(Ok(None), |(_, pending)| w.kept::<u64>(STOP_RUN, pending.0))?;
                    last.map_or(Ok(()), |last| w.keep(STOP_RUN, t.run.0, Some(&last)))
                })?;
                self.steer(t);
            }
            Event::Began(None) => {}
            Event::Steered { key, taken } => {
                self.steered(&key, Got::of(taken), replay, Some(t))?;
                if taken {
                    // What waited behind it, while its words were changed, waits for nobody now.
                    self.steer(t);
                }
            }
            Event::LeftOut(key) => {
                self.steered(&key, Got::LeftOut, replay, Some(t))?;
            }
            Event::NotBack(key) => self.not_back(&key, Some(t))?,
            Event::Spent(spent) => t.spent = Some(spent),
            Event::Pays => t.pays = true,
            Event::Place(place) => host.write(Keep::Soon, |w| fork::stands(w, thing, &t.agent, t.run, place))?,
            Event::Refused(reason) => t.reason = Some(reason),
            Event::Used(spans, plan) => {
                if let Some(live) = &self.live {
                    live.says_used(&host, thing, spans, plan);
                }
            }
            Event::Who { signed_in, models, selected } => {
                let opened = self.live.as_ref().map_or_else(Instant::now, |it| it.opened);
                host.hears_who(thing, &t.agent, signed_in, models, selected.as_deref(), opened)
            }
            Event::Efforts { model, efforts } => host.hears_efforts(&t.agent, &model, efforts),
            Event::Fill(fill) => {
                self.fill_fresh = true;
                let pick = t.pick.clone().or(self.live.as_ref().map(|live| live.pick.clone()));
                host.write(Keep::Soon, |w| {
                    pick.map_or(Ok(()), |pick| words::holds(w, &pick, fill.shortens_at.unwrap_or(fill.all)))?;
                    fills(w, thing, &t.agent, fill)
                })?
            }
            Event::Forbidden(is) => {
                let agent = is.then(|| of_account(&t.agent).0.to_owned());
                host.write(Keep::Soon, |w| w.change_thing(thing, |it| it.forbidden = agent))?;
            }
            // Nova's own talk says nothing of it.
            Event::Shortens(on) => {
                t.shortening = on || t.shortens.is_some();
                if thing != host.nova && t.runs != Runs::Nothing && t.shortens.is_none() {
                    let line = if on { words::SHORTENS } else { words::AT_WORK };
                    host.write(Keep::Soon, |w| t.mark(w, thing, Work::Think, Some(line.into())))?;
                }
            }
            Event::Shortened(it) => {
                let fresh = std::mem::replace(&mut self.fill_fresh, false);
                self.compacted = shortened(&host, thing, &t.agent, it, fresh)?;
            }
            Event::Measured(used) => host.write(Keep::Soon, |w| got_small(w, self.compacted.take(), used))?,
            Event::Named(name) => self.called(&name)?,
            Event::Note(words) => {
                host.write(Keep::Soon, |w| {
                    // Each start of its program says it anew.
                    let last = w.newest(thing, 0, 64)?.into_iter().find(|it| matches!(it.body, Body::Note(_)));
                    if last.is_some_and(|it| it.body == Body::Note(words.clone())) {
                        return Ok(());
                    }
                    w.add(thing, ItemId::new(), Some(t.run), Body::Note(words)).map(drop)
                })?
            }
            Event::Left(count, names) => self.left(count, names)?,
            Event::Serves(serves) => self.serves(serves)?,
            Event::Ended(Some(key), why) if t.is_for(&key) => {
                let newer = |words: &str| t.reason.unwrap_or_else(|| Reason::of(None, words)) == Reason::Newer;
                t.refused_version = t.runs == Runs::Nothing && matches!(&why, Why::Failed(words) if newer(words));
                return Ok(Some(why));
            }
            Event::Ended(None, why) if t.runs == Runs::Own => {
                let Some((item, run)) = t.message else { return Ok(Some(why)) };
                host.plan_after(&t.agent);
                let ended = t.ended(why);
                let (its, at) = (t.run, t.at);
                let last = host.write(Keep::Soon, |w| w.newest(thing, 0, sources::BACK))?;
                let mut rows = sources::rows(&last, its);
                _ = rows.reads_more(&host, &mut self.work, thing, its, at);
                t.turns(Runs::Nothing, run);
                let stops = host.write(Keep::Soon, |w| {
                    // The message that was on its way meanwhile is what the person sees at work all the time.
                    crate::acts::by_itself(w, thing, |w| {
                        end_turn(w, thing, ended, Some(item), None, None, Some(&rows))
                    })?;
                    w.set_turn(thing, Some(&t.turn()))?;
                    stopping(w, run)
                })?;
                host.ends_uses(thing);
                if stops && t.stopped.is_none() {
                    t.stopped = Some(now());
                    t.tell = [(Tell::Stop, None)].into();
                } else if !stops && t.stopped.is_some_and(|at| at != Ms::MIN) {
                    // Only its own turn was to stop.
                    t.stopped = None;
                    t.tell.retain(|(tell, _)| !matches!(tell, Tell::Stop));
                }
            }
            // The end of a turn that is over, said twice, and what was taken above.
            Event::Ended(..) | Event::Helper { .. } => {}
            // Something else was said meanwhile.
            Event::Offers(_) => {}
            Event::Gone(why) => {
                self.let_go();
                if matches!(&why, Why::Failed(words) if nova_agents::made_no_copy(words)) {
                    self.refused(&t.agent, None);
                }
                return Ok(Some(if why == Why::Done { Why::CutOff } else { why }));
            }
            // What comes before the turn began belongs to none, and neither does what it says about its own command.
            _ if t.runs == Runs::Nothing || t.shortens.is_some() && t.runs == Runs::Message => {}
            // Said once. After that it is only a sign that it still does.
            Event::Thinks if thinks => {}
            Event::Thinks => {
                host.write(Keep::Soon, |w| {
                    hush(w, thing, None)?;
                    t.mark(w, thing, Work::Think, Some(words::THINKING.into()))
                })?;
            }
            Event::Again { why, wait, nth } => {
                let line = words::again(&why, nth);
                t.waits = Some(Instant::now() + Duration::from_millis(wait as u64));
                host.write(Keep::Soon, |w| {
                    hush(w, thing, None)?;
                    t.mark(w, thing, Work::Think, Some(line.clone()))?;
                    let at = Some(w.now + wait).filter(|_| wait > 0);
                    w.change_thing(thing, |it| it.again = at.filter(|_| it.line == line))
                })?;
            }
            Event::Words { part, more } => {
                t.pieces.iter_mut().for_each(|it| it.comes("words", more.chars().count()));
                self.grow(t, ('w', part), &more)?
            }
            Event::Straight(line) => self.goes_straight(t, line),
            Event::Thought { part, more } => {
                t.pieces.iter_mut().for_each(|it| it.comes("thought", more.chars().count()));
                self.grow(t, ('t', part), &more)?
            }
            Event::Says(part) => {
                if let Some(id) = t.parts.remove(&('t', part)) {
                    host.write(Keep::Soon, |w| {
                        let Some(mut item) = w.item(id)? else { return Ok(()) };
                        if let Body::Thought { text, .. } = &mut item.body {
                            item.body = Body::Words { text: std::mem::take(text), done: true };
                            w.put_item(item)?;
                        }
                        Ok(())
                    })?;
                }
            }
            Event::Call { part, call } => {
                let call = clipped(call);
                if let Some(live) = self.live.as_mut().filter(|live| call.tool == Tool::Run && !live.says_commands) {
                    live.left = None;
                }
                let (work, line) = words::doing_for(&call);
                let at = t.calls.iter().position(|(of, ..)| *of == part);
                match at {
                    Some(at) if call.state == CallState::Running => (t.calls[at].1, t.calls[at].2) = (work, line),
                    Some(at) => _ = t.calls.remove(at),
                    None if call.state == CallState::Running && !call.behind => {
                        t.calls.push((part.clone(), work, line))
                    }
                    None => {}
                }
                match &call.tool {
                    Tool::Other(name) if let Some(name) = crate::foreign::of_nova(name) => {
                        t.ours.insert(part.clone(), name.into());
                    }
                    _ => _ = t.ours.remove(&part),
                }
                // The host writes its own line about what it was asked.
                if tools::is_ours(&call.tool) {
                    let name = |part: &String| t.ours.get(part).map(|it| format!("nova {it}"));
                    let ours: Vec<_> = t.calls.iter().filter_map(|it| name(&it.0)).collect();
                    host.write(Keep::Soon, |w| {
                        again::uses(w, thing, &ours)?;
                        hush(w, thing, None)
                    })?;
                    return Ok(None);
                }
                self.call(t, part, call)?;
            }
            Event::Plan(mut plan) => {
                if words::plan_size(&plan) < LONG {
                    t.plan = Some(host.write(Keep::Soon, |w| {
                        t.mark(w, thing, Work::Think, None)?;
                        // Another one may go on with this, and what came of a part stands before the moment it was done.
                        let was = tools::relay::last_list(w, thing)?;
                        nova_model::listed::mark(&mut plan, was.as_ref(), w.last(thing)?);
                        let item = put(w, thing, t.run, t.plan, Body::Plan(plan))?;
                        tools::relay::counts(w, thing)?;
                        Ok(item)
                    })?);
                }
            }
            Event::Ask { key, kind, text, mut why, wants, helper, site } => {
                if t.stopped.is_some() {
                    if key != nova_agents::END_PROGRAM {
                        return Ok(None);
                    }
                    // Stop was heard. The person decides whether to end the program.
                    t.stopped = None;
                }
                if let Some(away) = site.filter(|_| host.proof_of(thing).is_some())
                    && let AskKind::Permission { tool, .. } = &kind
                {
                    let item = t.parts.get(&('c', away.call.clone())).copied();
                    let item = item.or_else(|| self.live.as_ref()?.inside.item(&away.call));
                    let of = (tool, &away);
                    let who = (thing, host.nova, &*t.agent);
                    match host.write(Keep::Soon, |w| browser::goes(w, who, t.run, of))? {
                        Goes::Here => {
                            host.write(Keep::Soon, |w| browser::never_ran(w, thing, item, (tool, &away), true))?;
                            host.opens_here(thing, key, &away.at);
                            return Ok(None);
                        }
                        Goes::Never => {
                            host.write(Keep::Soon, |w| browser::never_ran(w, thing, item, (tool, &away), false))?;
                            t.tell.push_back((Tell::Instead { key, words: browser::NEVER.into() }, None));
                            return Ok(None);
                        }
                        // A page that is to be there does not come to Nova too.
                        Goes::Yes(_) if wants == nova_model::Wants::Outside => {
                            t.theirs.insert(away.call);
                            t.tell.push_back((Tell::Answer { key, answer: Answer::Allow }, None));
                            return Ok(None);
                        }
                        Goes::Yes(cannot) => {
                            t.theirs.insert(away.call);
                            if let Some(cannot) = cannot {
                                why = format!("{cannot} {why}").trim().into();
                            }
                        }
                        Goes::Asks => _ = t.theirs.insert(away.call),
                    }
                }
                if let Some(answer) = self.lets(&t.agent, &key, &kind, wants)? {
                    t.tell.push_back((Tell::Answer { key, answer }, None));
                    return Ok(None);
                }
                // Where a page is to be is no question of the program, and no yes to that one counts here.
                let routes = wants == nova_model::Wants::Outside;
                if let AskKind::Permission { tool, target, .. } = &kind
                    && !routes
                    && !key.starts_with(nova_agents::OPENS)
                    && wants != nova_model::Wants::Title
                    && host.write(Keep::Soon, |w| allowed(w, thing, of_account(&t.agent).0, tool, target))?
                {
                    t.tell.push_back((Tell::Answer { key, answer: Answer::AllowAlways }, None));
                    return Ok(None);
                }
                if let AskKind::Permission { tool, target, .. } = &kind
                    && !routes
                    && !key.starts_with(nova_agents::OPENS)
                    && wants != nova_model::Wants::Title
                    && host.write(Keep::Soon, |w| again::has_yes(w, thing, of_account(&t.agent).0, tool, target))?
                {
                    t.tell.push_back((Tell::Answer { key, answer: Answer::Allow }, None));
                    return Ok(None);
                }
                let helper = helper.and_then(|part| self.live.as_ref()?.inside.who(&part));
                let (kind, wants) = match kind {
                    // Who said "Ask me" is asked each time, and a yes there is none to the program.
                    AskKind::Permission { tool, target, .. } if routes => {
                        (AskKind::Permission { tool, target, always: false }, nova_model::Wants::Leave)
                    }
                    kind => (kind, wants),
                };
                self.ask(t, key, (kind, text, why), wants, helper)?;
            }
            Event::NotAsked(key) => {
                let Some(ask) = t.asks.iter().find(|(_, it)| **it == key).map(|(ask, _)| *ask) else { return Ok(None) };
                t.asks.remove(&ask);
                let waits = !t.asks.is_empty();
                host.write(Keep::Soon, |w| {
                    if let Some(mut item) = w.item(ItemId(ask.0))?
                        && let Body::Ask(asked) = &mut item.body
                        && asked.state == AskState::Open
                    {
                        asked.state = AskState::Over;
                        w.put_item(item)?;
                    }
                    if waits {
                        return Ok(());
                    }
                    w.change_thing(thing, |it| it.mark = Mark::Working { work: Work::Think })
                })?;
            }
            // Of a helper alone, and that is told before.
            Event::Heard(_) | Event::Cloud => {}
            Event::Told { helper, name, text, no } => {
                let to = helper.and_then(|part| self.live.as_ref()?.inside.who(&part));
                host.write(Keep::Soon, |w| {
                    hush(w, thing, None)?;
                    tools::told_itself(&host, w, thing, to, &name, &text, no)
                })?;
            }
            Event::Question { text, options } => {
                let asked = host.write(Keep::Soon, |w| {
                    hush(w, thing, None)?;
                    tools::asks_on(w, thing, ItemId::new(), &text, "", &options, false, nova_model::Wants::Word)
                });
                match asked {
                    Ok(()) => {}
                    // Too many or too long to be answered with a press. Then it is only said.
                    Err(Error::No(_)) => {
                        let all = options.iter().fold(text, |all, option| format!("{all}\n- {option}"));
                        self.grow(t, ('w', ItemId::new().to_string()), &all)?;
                    }
                    Err(error) => return Err(error),
                }
            }
        }
        Ok(None)
    }

    fn grow(&self, t: &mut Running, part: (char, String), more: &str) -> Result<()> {
        let mut more = more;
        while !more.is_empty() {
            let (piece, rest) = more.split_at(more.floor_char_boundary(LONG));
            more = rest;
            let known = t.parts.get(&part).copied();
            let full = match known.map_or(Ok(None), |item| self.host.grow(self.thing, item, piece))? {
                Some(length) => length,
                None => {
                    let item = self.host.write(Keep::Soon, |w| {
                        let known = known.map_or(Ok(None), |item| w.item(item))?;
                        let mut text = String::new();
                        // It goes on after something else came between.
                        if let Some(Item {
                            body: Body::Words { text: said, .. } | Body::Thought { text: said, .. },
                            ..
                        }) = &known
                        {
                            text.push_str(said);
                        }
                        text.push_str(piece);
                        let body = if part.0 == 'w' {
                            Body::Words { text, done: false }
                        } else {
                            Body::Thought { text, took: None }
                        };
                        hush(w, self.thing, known.as_ref().map(|i| i.id))?;
                        let line = if part.0 == 'w' { "Writing" } else { words::THINKING };
                        t.mark(w, self.thing, Work::Think, Some(line.into()))?;
                        let since = t.thought.take().filter(|_| known.is_none());
                        let id = put(w, self.thing, t.run, known.map(|i| i.id), body)?;
                        if let Some((since, mut item)) = since.zip(w.item(id)?) {
                            item.at = since.min(item.at);
                            w.put_item(item)?;
                        }
                        Ok(id)
                    })?;
                    t.parts.insert(part.clone(), item);
                    piece.len()
                }
            };
            if full > LONG {
                t.parts.remove(&part);
            }
            t.grown = t.parts.get(&part).map(|item| (*item, full));
        }
        Ok(())
    }

    /// Words that go on where these are go there from the one who reads them, at once and without this loop: with some agents at
    /// work, all that it does here for each few letters was most of what Nova did. What is not that alone comes here first.
    fn goes_straight(&self, t: &Running, line: u64) {
        let (Some((item, mut long)), Some(live)) = (t.grown, &self.live) else { return };
        if t.runs == Runs::Nothing || t.stopped.is_some() || t.pieces.is_some() {
            return;
        }
        let (host, thing, beat) = (self.host.clone(), self.thing, t.beat);
        live.session.straight.opens(line, move |more| {
            // Now and then it is written down that it still works, and what gets too long goes on in a new one.
            let here = (now() - beat).abs() < BEAT / 2 && long + more.len() <= LONG;
            let grown = here.then(|| host.grow(thing, item, more).ok().flatten()).flatten();
            long = grown.unwrap_or(long);
            grown.is_some()
        });
    }

    /// What no turn has to wait for: what a helper says and does, and a call that is known and runs on behind. Everything
    /// else comes back.
    fn behind(&mut self, event: Event) -> Result<Option<Event>> {
        let Some(live) = &mut self.live else { return Ok(Some(event)) };
        if let Event::Call { part, call } = &event {
            live.notes(part, call);
            self.keeps_timers()?;
        }
        let Some(live) = &mut self.live else { return Ok(Some(event)) };
        self.host.uses_by(&live.works(self.thing), &event);
        match event {
            Event::Helper { part, mut event } => {
                if let Event::Call { call, .. } = &mut *event {
                    self.host.sees(&live.folder, None, call);
                }
                self.host.write(Keep::Soon, |w| live.inside.hear(w, &part, *event))?;
            }
            Event::Call { part, call }
                if call.behind
                    && (call.report_exit.is_some() || call.exit_unknown || live.inside.item(&part).is_some()) =>
            {
                live.ended |= call.state != CallState::Running;
                background_call(&self.host, live, self.thing, &part, call)?;
            }
            event => return Ok(Some(event)),
        }
        Ok(None)
    }

    /// Notes where its agent works. A file that it changed says so at once. A command does in a session without a project,
    /// which has nothing better to say; in another one a single look somewhere else is no move, and the second one is.
    fn works(&mut self, part: &str, call: &Call) -> Result<()> {
        let over = call.behind || matches!(call.state, CallState::Done | CallState::Failed);
        let Some(live) = self.live.as_mut().filter(|_| over) else { return Ok(()) };
        let own = live.folder.starts_with(self.host.folder.join("work"));
        let Some(there) = place::of(call, &live.folder).filter(|it| !own || it.is_some()) else { return Ok(()) };
        let before = live.at.replace((part.into(), there.clone()));
        let again = before.is_some_and(|(of, at)| of != part && at == there);
        if call.tool != Tool::Write && !own && !again {
            return Ok(());
        }
        self.host.write(Keep::Soon, |w| match w.thing(self.thing)? {
            Some(it) => w.put_thing(Thing { works: there, ..it }),
            None => Ok(()),
        })
    }

    fn call(&mut self, t: &mut Running, part: String, mut call: Call) -> Result<()> {
        let known = t.parts.get(&('c', part.clone())).copied();
        if let Some(live) = &self.live {
            self.host.sees(&live.folder, known, &mut call);
        }
        let Some(live) = &mut self.live else { return Ok(()) };
        let starts = call.behind
            && matches!(call.tool, Tool::Run | Tool::Agent)
            && call.state == CallState::Running
            && live.inside.item(&part).is_none();
        let keep = if starts { Keep::Disk } else { Keep::Soon };
        let item = self.host.write(keep, |w| {
            // Of several the one that began last. When none runs, it thinks about what came of them.
            let (work, line) = t.calls.last().map_or((Work::Think, words::AT_WORK), |(_, work, line)| (*work, line));
            t.mark(w, self.thing, work, Some(line.into()))?;
            if known.is_none() {
                hush(w, self.thing, None)?;
            }
            let item = live.inside.call(w, (self.thing, t.run), known, &part, call.clone())?;
            if starts {
                crate::commands::begin(w, self.thing, item.0, Some(t.run), false)?;
            }
            Ok(item)
        })?;
        if let (Some(diary), Some(live)) = (&mut t.diary, &self.live) {
            diary.call(&self.host, &live.folder, self.thing, item, &call);
        }
        let asked = t.theirs.contains(&part);
        t.parts.insert(('c', part), item);
        if call.tool == Tool::Run
            && !asked
            && call.state == CallState::Done
            && let Some(what) = nova_agents::opens_outside(&call.target)
            && self.host.write(Keep::Soon, |w| browser::comes_too(w, self.thing, self.host.nova, &what.app))?
        {
            self.host.opened_outside(self.thing, item.0, &what.at);
        }
        Ok(())
    }

    /// What this agent hears before anybody is asked. A plan is there to be read first.
    fn lets(&self, agent: &str, key: &str, kind: &AskKind, wants: nova_model::Wants) -> Result<Option<Answer>> {
        let AskKind::Permission { target, .. } = kind else { return Ok(None) };
        if wants == nova_model::Wants::Plan || !self.host.write(Keep::Soon, |w| is_free(w, self.thing, Some(agent)))? {
            return Ok(None);
        }
        let shut = key.starts_with(nova_agents::OPENS) && !self.opens(target).unwrap_or(false);
        Ok(Some(if shut { Answer::Deny } else { Answer::Allow }))
    }

    /// The same for one that asks while nobody would see it: then it is a no.
    /// `away`: it is about another browser, and the page in Nova needs a turn.
    fn unseen(&self, agent: &str, key: &str, (kind, wants): (&AskKind, nova_model::Wants), away: bool) -> Answer {
        let nova = self.host.nova;
        if away && !self.host.write(Keep::Soon, |w| browser::any(w, nova)).unwrap_or(false) {
            return Answer::Deny;
        }
        self.lets(agent, key, kind, wants).ok().flatten().unwrap_or(Answer::Deny)
    }

    /// The person let this address open. It stands beside the session with their own sign-ins, so its agent has no right to it.
    fn opens(&self, target: &str) -> Result<bool> {
        self.host.write(Keep::Soon, |w| {
            let Some(session) = w.thing(self.thing)? else { return Ok(false) };
            if !["https://", "http://"].iter().any(|it| target.starts_with(it)) {
                return Ok(false);
            }
            let kind = Kind::Page { url: target.into(), profile: Profile::Mine };
            let page = Thing::new(ThingId::new(), session.workspace, kind, words::clip(target, 60), w.now);
            w.put_thing(Thing { with: Some(self.thing), wanted: true, ..page })?;
            Ok(true)
        })
    }

    fn ask(
        &self,
        t: &mut Running,
        key: String,
        (kind, text, why): (AskKind, String, String),
        wants: nova_model::Wants,
        helper: Option<ThingId>,
    ) -> Result<()> {
        let id = AskId::new();
        let mut is =
            Ask { id, kind, text, why, window: None, needs: None, would: None, helper, wants, state: AskState::Open };
        // Nobody may allow what they cannot see all of.
        let too_long = words::text_size(&Body::Ask(is.clone())) > LONG;
        if too_long {
            is.kind = AskKind::Choice { options: vec![], many: false, free: false };
            is.text = "The agent asked something too long to show, so Nova declined it.".into();
            (is.why, is.state) = (String::new(), AskState::Answered(Answer::Deny));
        }
        let before = t.asks.iter().find(|(_, k)| **k == key).map(|(ask, _)| *ask);
        let new = self.host.write(Keep::Soon, |w| {
            if let Some(mut old) = before.map_or(Ok(None), |ask| w.item(ItemId(ask.0)))? {
                let Body::Ask(was) = &mut old.body else { return Ok(false) };
                if (&was.kind, &was.text, &was.why) == (&is.kind, &is.text, &is.why) {
                    return Ok(false);
                }
                was.state = AskState::Over;
                w.put_item(old)?;
            }
            hush(w, self.thing, None)?;
            if !too_long {
                let (line, now) = (words::line(&is.text), w.now);
                w.change_thing(self.thing, |it| (it.mark, it.line, it.touched) = (Mark::Asks, line, now))?;
            }
            w.add(self.thing, ItemId(id.0), Some(t.run), Body::Ask(is))?;
            decisions::comes(w, decisions::What::Ask(id))?;
            Ok(true)
        })?;
        if new {
            t.asks.retain(|_, k| *k != key);
            if too_long {
                t.tell.push_back((Tell::Answer { key, answer: Answer::Deny }, None));
            } else {
                t.asks.insert(id, key);
            }
        }
        Ok(())
    }

    fn priority(&self, attempt: Attempt) -> Option<Said> {
        let item = self.host.write(Keep::Soon, |w| w.item(attempt.id)).ok()??;
        if item.rev != attempt.rev {
            return None;
        }
        match item.body {
            Body::Said(said) if item.thing == self.thing && said.sent == Sent::Waiting => Some(said),
            _ => None,
        }
    }

    /// Somebody is to take over, and which one the row says: a later choice can be there before the order of an earlier one.
    fn switched_again(&mut self, t: &mut Running) {
        if t.now.is_some_and(|(now, there)| there || self.priority(now).is_some()) {
            return;
        }
        let all = self.host.write(Keep::Soon, |w| w.unfinished(self.thing)).unwrap_or_default();
        if let Some(attempt) = all.iter().find(|it| takes_over(it)).map(Attempt::of) {
            t.steers.retain(|it| it.id != attempt.id);
            (self.first, t.now) = (Some(attempt), Some((attempt, false)));
        }
    }

    /// Whether its turn waits for a tool: a stop would end that in the middle, and what it did would be lost. One that waits
    /// for a yes does nothing yet.
    fn a_tool_runs(&self, t: &Running) -> bool {
        let runs = |w: &mut Write| {
            let mut asked = vec![];
            for id in t.asks.keys() {
                if let Some(Body::Ask(Ask { kind: AskKind::Permission { target, .. }, .. })) =
                    w.item(ItemId(id.0))?.map(|it| it.body)
                {
                    asked.push(target);
                }
            }
            // One that only holds the line for an answer loses nothing: that comes as the next message.
            let held = w.waits_of(self.thing)?.iter().any(|it| it.held);
            let waits = |part: &str| t.ours.get(part).is_some_and(|it| it == "ask" || it == "say" && held);
            for (part, ..) in t.calls.iter().filter(|it| !waits(&it.0)) {
                let item = t.call(part).map_or(Ok(None), |id| w.item(id))?;
                let Some(Body::Call(call)) = item.map(|it| it.body) else { return Ok(true) };
                match asked.iter().position(|it| *it == call.target) {
                    Some(at) => _ = asked.remove(at),
                    None => return Ok(true),
                }
            }
            Ok(false)
        };
        !t.calls.is_empty() && self.host.write(Keep::Soon, runs).unwrap_or(true)
    }

    /// Hands messages into the running turn, when it has begun and the agent can take them. Else they wait their turn.
    fn steer(&mut self, t: &mut Running) {
        if t.runs == Runs::Nothing || t.stopped.is_some() || t.shortens.is_some() {
            return;
        }
        for attempt in std::mem::take(&mut t.steers) {
            // Behind one that is being changed it waits like any other, unless the person wants it to go now.
            let now = t.now.is_some_and(|it| it.0 == attempt);
            let held = |w: &mut Write| waiting::is_held(w, self.thing, attempt.id);
            let waits = !now && self.host.write(Keep::Soon, held).unwrap_or(false);
            if waits || !self.goes_to_helper(attempt, t.run) {
                t.steers.push(attempt);
            } else if t.now == Some((attempt, false)) {
                (self.first, t.now) = (None, None);
            }
        }
        let who = self.live.as_ref().map(|live| live.pick.clone());
        self.switched_again(t);
        if let Some((attempt, false)) = t.now {
            let id = attempt.id;
            match self.priority(attempt) {
                Some(said)
                    if said.takes_over(self.thing)
                        && said.pick.as_ref().map(|it| self.resolved(it)) != who
                        && self.a_tool_runs(t) => {}
                Some(said) if said.pick.as_ref().map(|it| self.resolved(it)) != who => {
                    // A switch can still be withdrawn. Only end_turn knows whether it stands.
                    t.goes_on = (!said.takes_over(self.thing)).then_some(id);
                    return t.stops_for(id);
                }
                Some(said) if !said.takes_over(self.thing) => {}
                other => {
                    // The target was withdrawn, or the one at work was chosen again.
                    if other.is_some() {
                        let _ = self.host.write(Keep::Disk, |w| nobody_goes_on(w, self.thing));
                    }
                    (self.first, t.now) = (None, None);
                    t.steers.retain(|it| *it != attempt);
                }
            }
        }
        // Not known yet: it is being asked, and there is another look when it has said.
        let Some(can) = self.host.core().can.get(of_account(&t.agent).0).copied() else { return };
        let mut steers = std::mem::take(&mut t.steers);
        if steers.len() > 1 {
            // One that was changed came in anew behind those that waited for it.
            let all = self.host.write(Keep::Soon, |w| waiting::in_order(w, self.thing)).unwrap_or_default();
            steers.sort_by_key(|it| all.iter().position(|item| item.id == it.id).unwrap_or(all.len()));
        }
        let table = self.live.as_ref().and_then(|l| l.table);
        for attempt in steers.into_iter().filter(|_| can.steer) {
            let id = attempt.id;
            // It goes with the next look, when nobody changes one before it any more.
            let now = t.now.is_some_and(|it| it.0 == attempt);
            if !now && self.host.write(Keep::Soon, |w| waiting::is_held(w, self.thing, id)).unwrap_or(false) {
                t.steers.push(attempt);
                continue;
            }
            let front = self.host.seen_with(self.thing);
            let around = self.host.around(&runs_as(self.live.as_ref(), &t.agent));
            let look = |w: &mut Write| match w.item(id)? {
                Some(Item { rev, run, body: Body::Said(said), .. })
                    if said.sent == Sent::Waiting
                        && rev == attempt.rev
                        && rooms::steers(w, self.thing, &said, table)? =>
                {
                    Ok(Some((tools::told(&self.host, w, self.thing, id, &said, &t.agent, &front, &around)?, said, run)))
                }
                _ => Ok(None),
            };
            let Ok(Some((text, said, run))) = self.host.write(Keep::Soon, look) else { continue };
            // Words for another one are not for this one, also when that is another model of the same program or another account.
            if said.pick.as_ref().is_some_and(|pick| Some(self.resolved(pick)) == who) {
                let (skills, files) = self.goes_along(&said);
                // A retry can overtake several receipts. Some ways of requeuing also clear the run.
                let mut key = id.to_string();
                if run.is_some() || self.live.as_ref().is_some_and(|live| live.steering.contains_key(&key)) {
                    key = format!("{id}:{}", attempt.rev);
                }
                t.tell.push_back((Tell::Steer { key, text: skills + &text.now(), files }, Some(attempt)));
                if now {
                    t.now = Some((attempt, true));
                    t.reads.push((attempt, Instant::now() + READS));
                }
            }
        }
        if let Some((attempt, false)) = t.now {
            if let Some(said) = self.priority(attempt) {
                // Whoever takes over waits for a tool, and is looked at again when that is through.
                if !said.takes_over(self.thing) {
                    t.stops_for(attempt.id);
                }
            } else {
                (self.first, t.now) = (None, None);
            }
        }
    }

    /// Words of the person for one helper that works go to that one, whoever the session speaks with by now, and begin no
    /// turn there. Once: what it did not take the session hears. For its program a word behind `/` could be a command: that goes
    /// to the session, as words.
    fn goes_to_helper(&mut self, attempt: Attempt, run: RunId) -> bool {
        let host = self.host.clone();
        let Ok(Some(item)) = host.write(Keep::Soon, |w| w.item(attempt.id)) else { return false };
        let Body::Said(said) = &item.body else { return false };
        let waits = item.rev == attempt.rev && said.sent == Sent::Waiting && item.run.is_none();
        let mut all = nova_model::tools::helpers_in(&said.files);
        let (Some(helper), None) = (all.next(), all.next()) else { return false };
        let Some((_, text)) = nova_model::passes_on(&said.text) else { return false };
        if !waits || said.by != Who::Me || said.files.len() != 1 || text.trim_start().starts_with('/') {
            return false;
        }
        let tells = |live: &Live| host.core().can.get(of_account(&live.agent).0).is_some_and(|can| can.tells_helper);
        let its = |live: &mut Live| live.inside.part_of(helper).filter(|_| tells(live));
        let mut all = self.live.iter_mut().chain(&mut self.aside);
        let Some((part, live)) = all.find_map(|live| Some((its(live)?, live))) else { return false };
        let (key, Ok(room)) = (item.id.to_string(), live.session.tell.try_reserve()) else { return false };
        if live.steering.contains_key(&key) {
            return false;
        }
        host.goes(self.thing, Some((attempt, live.rights)), run, false, || {
            let steering = Steering { attempt, run, until: None, back: false, now: false, helper: true };
            live.steering.insert(key.clone(), steering);
            room.send(Tell::ToHelper { key, part, text: text.to_owned() });
        })
    }

    /// What was handed over last of the message that this names, when it was so already. Named while it still waited it goes
    /// its usual way, also when a receipt of an earlier time is still out. It may have been handed over since it was named.
    fn has(&self, now: Attempt) -> Option<(String, Attempt)> {
        let all = self.live.as_ref()?.steering.iter().filter(|(_, it)| it.attempt.id == now.id && !it.helper);
        let (key, it) = all.max_by_key(|(_, it)| it.attempt.rev)?;
        let there = |w: &mut Write| {
            let item = w.item(now.id)?;
            Ok(item.is_some_and(|it| matches!(it.body, Body::Said(said) if said.sent == Sent::Starting)))
        };
        let since = it.attempt == now && self.host.write(Keep::Soon, there).unwrap_or(false);
        (since || it.attempt.rev < now.rev && self.priority(now).is_none()).then(|| (key.clone(), it.attempt))
    }

    /// "Send now": it goes into the turn, or that is stopped for it.
    fn goes_now(&mut self, t: &mut Running, attempt: Attempt) {
        if self.reads_soon(t, attempt) {
            return;
        }
        // It is on its way there already, and goes once.
        if t.tell.iter().any(|it| it.1 == Some(attempt) && matches!(it.0, Tell::Steer { .. })) {
            (self.first, t.now) = (Some(attempt), Some((attempt, true)));
            t.reads.push((attempt, Instant::now() + READS));
            return;
        }
        (self.first, t.now) = (Some(attempt), Some((attempt, false)));
        if !t.steers.contains(&attempt) {
            t.steers.push(attempt);
        }
        self.steer(t);
        // It was changed in the middle of that, so it is looked at again at once.
        if t.stopped.is_none() && t.now.is_none_or(|it| it.0 != attempt) {
            t.reads.push((attempt, Instant::now()));
        }
    }

    /// The person wants it read now that its program has. It gets the same time as if it had been said just before that. False
    /// when it has no such message.
    fn reads_soon(&mut self, t: &mut Running, now: Attempt) -> bool {
        let Some((key, attempt)) = self.has(now) else { return false };
        let asked = self.live.as_ref().and_then(|live| live.steering.get(&key)).is_none_or(|it| it.back || it.now);
        // A second press does not begin the time again.
        if !asked && t.stopped.is_none() && !t.reads.iter().any(|it| it.0 == attempt) {
            (self.first, t.now) = (Some(attempt), Some((attempt, true)));
            t.reads.push((attempt, Instant::now() + READS));
        }
        true
    }

    /// It had its time, and nobody knows whether it was read. One that can give it back says first whether it read it, and
    /// any other is stopped at once: what it had not read then goes first. False when it has no such message.
    fn reads_now(&mut self, t: &mut Running, now: Attempt) -> bool {
        let Some((key, attempt)) = self.has(now) else { return false };
        let it = self.live.as_mut().and_then(|live| live.steering.get_mut(&key));
        let again = it.is_none_or(|it| it.back || std::mem::replace(&mut it.now, true));
        if again || t.stopped.is_some() {
            return true;
        }
        self.first = Some(attempt);
        if self.host.core().can.get(of_account(&t.agent).0).is_some_and(|can| can.take_back) {
            t.now = Some((attempt, true));
            t.tell.push_back((Tell::TakeBack { key }, None));
        } else {
            t.stops_for(attempt.id);
        }
        true
    }

    /// The person wants a message back that its program has. Whether it was read meanwhile, `steered` hears.
    fn takes_back(&mut self, item: ItemId) -> Option<Tell> {
        let is = |it: &Steering| it.attempt.id == item && !it.back;
        for live in &mut self.aside {
            if let Some((key, it)) = live.steering.iter_mut().find(|(_, it)| is(it)) {
                it.back = true;
                let _ = live.session.tell.try_send(Tell::TakeBack { key: key.clone() });
                return None;
            }
        }
        let (key, it) = self.live.as_mut()?.steering.iter_mut().find(|(_, it)| is(it))?;
        it.back = true;
        Some(Tell::TakeBack { key: key.clone() })
    }

    /// Its program could not give this back, and nobody knows whether it was read. It keeps the state that it had. When it
    /// was to be read now, the turn is stopped for it, as with a program that cannot say so.
    fn not_back(&mut self, key: &str, turn: Option<&mut Running>) -> Result<()> {
        let mut all = self.live.iter_mut().chain(&mut self.aside);
        let Some(it) = all.find_map(|live| live.steering.get_mut(key)) else { return Ok(()) };
        let (attempt, run) = (it.attempt, it.run);
        if let Some(t) = turn.filter(|t| it.now || t.now == Some((attempt, true))) {
            t.stops_for(attempt.id);
        }
        if !std::mem::take(&mut it.back) {
            return Ok(());
        }
        let thing = self.thing;
        self.host.write(Keep::Disk, |w| {
            let is = |it: &Item| it.thing == thing && it.run == Some(run);
            let Some(item) = w.item(attempt.id)?.filter(is) else { return Ok(()) };
            w.put_item(item)?;
            w.add(thing, ItemId::new(), Some(run), Body::Note(NOT_BACK.into())).map(drop)
        })
    }

    /// A refusal goes back in the queue only while the turn runs or after it went well.
    fn steered(&mut self, key: &str, got: Got, replay: Option<RunId>, turn: Option<&mut Running>) -> Result<bool> {
        let mut all = self.live.iter_mut().chain(&mut self.aside);
        let Some(Steering { attempt, run, back, now, helper, .. }) = all.find_map(|live| live.steering.remove(key))
        else {
            return Ok(false);
        };
        let (id, mut then) = (attempt.id, None);
        let saved = self.host.write(Keep::Disk, |w| {
            // Ending the turn changes Starting to Unsure, but only another claim changes its run.
            let Some(mut item) = w.item(id)?.filter(|it| it.thing == self.thing && it.run == Some(run)) else {
                return Ok(None);
            };
            let before = item.rev;
            let over = |i: &Item| i.run == Some(run) && matches!(i.body, Body::Ended(_));
            let done = |i: &Item| i.run == Some(run) && matches!(&i.body, Body::Ended(e) if e.why == Why::Done);
            let sent = match got {
                Got::Read | Got::LeftOut => Sent::Taken,
                Got::Not if back => Sent::TakenBack,
                Got::Not if w.turn(self.thing)?.is_some_and(|t| t.run == run) => Sent::Waiting,
                Got::Not if w.newest(self.thing, 0, 50)?.iter().any(done) => Sent::Waiting,
                // It went between two turns, so none of them says how it stands.
                Got::Not if helper && !w.newest(self.thing, 0, 50)?.iter().any(over) => Sent::Waiting,
                Got::Not => Sent::NotSent,
            };
            if let Body::Said(said) = &mut item.body {
                said.left_out = matches!(got, Got::LeftOut);
            }
            let held = w.thing(self.thing)?.is_some_and(|it| it.waiting.holds(id));
            let sent = if held && matches!(got, Got::Not) { Sent::Waiting } else { sent };
            // Somebody else was chosen while it was here: what waits is for that one, and it waits again.
            if sent == Sent::Waiting
                && let Some(Body::Said(over)) = w.unfinished(self.thing)?.into_iter().find(takes_over).map(|it| it.body)
                && let Body::Said(said) = &mut item.body
            {
                said.pick = over.pick;
            }
            if held && matches!(got, Got::Read) {
                waiting::was_read(w, self.thing, &item)?;
            }
            if matches!(got, Got::Read) && !helper {
                crate::commands::received(w, self.thing, id)?;
            }
            crate::plans::receipt(w, item, sent, replay)?;
            then = if held && !matches!(got, Got::Read) {
                waiting::came_back(w, self.thing, id, matches!(got, Got::LeftOut))?
            } else {
                None
            };
            Ok(w.item(id)?.filter(|it| it.rev != before))
        })?;
        let Some(saved) = saved else { return Ok(false) };
        if let Some((thing, order)) = then {
            let mut core = self.host.core();
            self.host.order(&mut core, thing, order);
        }
        if helper {
            if let Some(t) = turn.filter(|t| t.run == run)
                && matches!(&saved.body, Body::Said(said) if said.sent == Sent::Waiting)
            {
                t.steers.push(Attempt::of(&saved));
                self.steer(t);
            }
            return Ok(true);
        }
        let waits = matches!(&saved.body, Body::Said(s) if s.sent == Sent::Waiting);
        let first = self.first == Some(attempt);
        if first {
            self.first = waits.then(|| Attempt::of(&saved));
        }
        // It was asked for it because its time was over: that counts, also when another one is to go now since then.
        if let Some(t) = turn.filter(|t| t.run == run && (now || first && t.now == Some((attempt, true)))) {
            t.now.take_if(|it| *it == (attempt, true));
            if waits {
                t.stops_for(attempt.id);
            }
        }
        Ok(true)
    }
}

impl Host {
    /// Words for the running turn are claimed right before they go, so they are never both sent and still waiting.
    /// Nothing goes to a deleted session, and only Stop goes once the run is stopping.
    /// Whether it went. A Stop or a Delete comes before that or after it, and not in between.
    fn goes(
        self: &Arc<Self>,
        thing: ThingId,
        attempt: Option<(Attempt, Rights)>,
        run: RunId,
        stop: bool,
        send: impl FnOnce(),
    ) -> bool {
        let keep = if attempt.is_some() { Keep::Disk } else { Keep::Soon };
        let check = |w: &mut Write| -> Result<bool> {
            if w.thing(thing)?.is_none() || (!stop && stopping(w, run)?) {
                return Ok(false);
            }
            let Some((Attempt { id: item, rev }, has)) = attempt else { return Ok(true) };
            let Some(message) = w.item(item)?.filter(|it| it.rev == rev) else { return Ok(false) };
            if matches!(&message.body, Body::Said(it) if matches!(it.by, Who::Caller(_)))
                && !self.counts(w, thing, has)?
            {
                return Ok(false);
            }
            if !claim(w, message, run, true)? {
                return Ok(false);
            }
            crate::plans::steering(w, item, run)?;
            Ok(true)
        };
        self.write_then(keep, check, |goes| {
            if *goes {
                crate::loops::held(self, "goes", || thing.to_string());
                send();
            }
        })
        .unwrap_or(false)
    }

    /// Whether the program that has the turn was started with the rights that count now. Another program on this computer
    /// says nothing into one that was started with others: its words wait for the next turn.
    fn counts(&self, w: &Write, thing: ThingId, has: Rights) -> Result<bool> {
        let Some(turn) = w.turn(thing)? else { return Ok(false) };
        let (name, _) = of_account(&turn.agent);
        let Some(agent) = self.agents.iter().find(|it| it.name() == name) else { return Ok(false) };
        let guarded = rooms::table(w, thing)?.is_some() || routines::alone(w, thing)?;
        Ok(nova_agents::told(&**agent, health::rights_with(w, thing, Some(name))?, guarded) == has)
    }

    pub(crate) fn shows(&self, thing: ThingId) -> bool {
        self.core().windows.values().any(|it| it.open.contains(&thing))
    }

    /// Until when one that rests since then stays though no window shows it.
    async fn stays_unseen(self: &Arc<Self>, thing: ThingId, rests: Instant) -> Instant {
        if self.shows(thing) {
            return Instant::now() + self.limits.unseen;
        }
        if let Some(stays) = self.stays_for_who_comes_back(thing, rests) {
            return stays;
        }
        let gone = self.core().sight.get(&thing).map_or(rests, |it| it.at.max(rests));
        // Only where it would begin again for who opens its answer, see `Host::brings_back`, and not for who is quick to do that.
        let late = self.core().comes_late;
        let fresh = late && self.write(Keep::Soon, |w| news(w, thing, self.limits.news)).is_ok_and(|it| it.is_some());
        let back = fresh && !self.is_short() && spawn_blocking(self.limits.spare).await.unwrap_or(false);
        gone + if back { self.limits.fresh.min(self.limits.unseen) } else { self.limits.unseen }
    }

    /// The same for one that somebody goes to and fro with. It would begin anew each time, so it has as long since it was
    /// seen as others have since they worked.
    fn stays_for_who_comes_back(&self, thing: ThingId, rests: Instant) -> Option<Instant> {
        let core = self.core();
        core.sight.get(&thing).filter(|it| it.back).map(|it| it.at.max(rests) + self.limits.idle)
    }

    pub(crate) fn is_short(&self) -> bool {
        self.short.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Looks whether memory is short now. Who rests hears it when that is no more as it was.
    pub(crate) fn feels(&self) {
        let was = self.is_short();
        let is = (self.limits.short)(was);
        if is != was {
            self.short.store(is, std::sync::atomic::Ordering::Relaxed);
            self.ready.send_modify(|_| {});
        }
    }

    /// Its program is ready and has nothing to do from now on, or is not.
    pub(crate) fn rests(&self, thing: ThingId, on: bool) {
        if on {
            self.feels();
            let rested = &mut self.core().rested;
            rested.retain(|it| *it != thing);
            rested.push(thing);
            let over = rested.len().saturating_sub(self.limits.ready);
            rested.drain(..over);
        }
        self.ready.send_modify(|all| {
            all.retain(|it| *it != thing);
            all.extend(on.then_some(thing));
        });
    }
}

/// An answer to the person that came not long ago and that nobody has seen: who would answer there next, and for how long it has
/// waited. Where agents talk to each other, or a routine or another program began it, the next words come from them, and they open
/// nothing before.
pub(crate) fn news(w: &mut Write, thing: ThingId, lately: Duration) -> Result<Option<(Soon, Duration)>> {
    let new = |it: &Thing| it.mark == Mark::Fresh && !it.inside && it.spoke.is_some();
    let Some(it) = w.thing(thing)?.filter(new) else { return Ok(None) };
    let Kind::Thread { pick: Some(pick) } = it.kind else { return Ok(None) };
    if w.chain(thing)?.hops > 0 {
        return Ok(None);
    }
    let waited = Duration::from_millis(w.now.saturating_sub(it.touched).max(0) as u64);
    Ok(Some((Soon { thing, workspace: it.workspace, pick }, waited)).filter(|_| waited <= lately))
}

/// Whether the agent of this session may begin because somebody writes there: it goes on with a talk that it knows, and
/// nothing works or waits there. Nothing: there is no such session yet.
pub(crate) fn comes_back(w: &mut Write, soon: &Soon) -> Result<Option<bool>> {
    let Some(it) = w.thing(soon.thing)? else { return Ok(None) };
    let own = matches!(&it.kind, Kind::Thread { pick: Some(pick) } if pick.agent == soon.pick.agent);
    let there = it.copy.as_ref().is_none_or(|copy| copy.is == Copying::There);
    let free = own && there && !matches!(it.mark, Mark::Working { .. });
    Ok(Some(free && w.talk(it.id, &soon.pick.agent)?.0.is_some()))
}

/// What became of words that went into a running turn.
#[derive(Clone, Copy)]
enum Got {
    Read,
    LeftOut,
    Not,
}

impl Got {
    fn of(taken: bool) -> Self {
        if taken { Self::Read } else { Self::Not }
    }
}

/// A message that was handed over got somewhere.
fn take(w: &mut Write, item: Option<ItemId>, sent: Sent) -> Result<()> {
    if let Some(mut item) = item.map_or(Ok(None), |item| w.item(item))?
        && let Body::Said(said) = &mut item.body
        && matches!(said.sent, Sent::Starting | Sent::Unsure)
    {
        if sent == Sent::Taken {
            crate::commands::received(w, item.thing, item.id)?;
        }
        said.sent = sent;
        let (thing, id) = (item.thing, item.id);
        w.put_item(item)?;
        if sent == Sent::Taken {
            again::taken(w, thing, id)?;
        }
    }
    Ok(())
}

fn background_call(host: &Arc<Host>, live: &mut Live, thing: ThingId, part: &str, call: Call) -> Result<()> {
    let Some(id) = live.inside.item(part) else { return Ok(()) };
    let unseen = call.state == CallState::Running && call.result == nova_model::COMMAND_UNSEEN;
    if (call.state == CallState::Running && !unseen) || call.tool != Tool::Run {
        return host.write(Keep::Soon, |w| {
            // A helper within its program is known before it goes on behind the turn.
            if call.tool == Tool::Agent && call.state == CallState::Running {
                let run = w.turn(thing)?.map(|it| it.run);
                crate::commands::begin(w, thing, id.0, run, false)?;
            } else if call.tool == Tool::Agent {
                crate::commands::ended(w, id.0)?;
            }
            // Stop did not end it, so whoever waits for it waits.
            if call.result == nova_model::NOT_ENDED {
                crate::commands::stop(w, id.0, false)?;
            }
            if call.tool == Tool::Run && call.result.is_empty() {
                crate::commands::visible(w, id.0)?;
            }
            live.inside.call(w, (thing, RunId::new()), None, part, clipped(call)).map(drop)
        });
    }
    let unknown = call.exit_unknown;
    let report = call.report_exit.filter(|_| matches!(call.state, CallState::Done | CallState::Failed));
    let text = report
        .map(|code| format!("Your command ended with exit code {code}."))
        .or_else(|| {
            let how = call.result.strip_prefix("Stopped").filter(|_| call.unheard && call.is_by_the_clock());
            how.map(|how| format!("Your command was stopped{how}. It didn't fail."))
        })
        .or_else(|| unknown.then(|| "Your command ended. Exit status unknown.".to_owned()))
        .or_else(|| unseen.then(|| nova_model::COMMAND_UNSEEN.to_owned()))
        .map(|line| format!("{line}\n{}", crate::commands::named(&call.target)));
    host.change(|w| {
        live.inside.call(w, (thing, RunId::new()), None, part, clipped(call))?;
        let next = if let Some(text) = text {
            if unknown || unseen {
                crate::commands::notice(w, id.0, &text, unknown)?
            } else {
                crate::commands::finish(w, id.0, &text)?
            }
        } else {
            crate::commands::ended(w, id.0)?;
            None
        };
        Ok(((), next.into_iter().collect()))
    })
}

/// As much of a call as is kept.
pub fn clipped(mut call: Call) -> Call {
    call.knows_its_tests();
    call.at = if call.tool == Tool::Run { words::clip(&call.at, nova_model::TARGET) } else { String::new() };
    call.target = words::clip(&call.target, nova_model::TARGET);
    call.result = words::clip(&call.result, RESULT);
    call.out = words::clip(&call.out, OUT);
    if let Tool::Other(name) = &mut call.tool {
        *name = words::clip(name, RESULT);
    }
    call
}

/// A new item, or a known one with a new body. Said twice it is written once.
pub fn put(w: &mut Write, thing: ThingId, run: RunId, known: Option<ItemId>, body: Body) -> Result<ItemId> {
    if let Body::Call(call) = &body {
        foreign::did(w, thing, call)?;
    }
    match known.map_or(Ok(None), |item| w.item(item))? {
        Some(mut item) => {
            let id = item.id;
            // Its program says that it failed. The person knows better.
            let refused = matches!(&item.body, Body::Call(call) if call.state == CallState::Refused);
            if item.body != body && !refused {
                item.body = body;
                w.put_item(item)?;
            }
            Ok(id)
        }
        None => Ok(w.add(thing, ItemId::new(), Some(run), body)?.id),
    }
}

impl Running {
    fn is_for(&self, key: &str) -> bool {
        self.message.map(|(_, run)| run).or(self.shortens).is_some_and(|run| run.to_string() == key)
    }

    /// The call that has this item, by its program's name for it.
    fn part(&self, call: ItemId) -> Option<String> {
        self.parts.iter().find(|((kind, _), item)| *kind == 'c' && **item == call).map(|((_, part), _)| part.clone())
    }

    fn call(&self, part: &str) -> Option<ItemId> {
        self.parts.get(&('c', part.to_owned())).copied()
    }

    /// Something new began.
    fn begins(&mut self) {
        self.silent.iter_mut().for_each(|it| it.0 = Instant::now());
    }

    /// A message is to go now and cannot go into the turn: that is stopped, and nothing that waits is lost for it.
    fn stops_for(&mut self, item: ItemId) {
        self.now = None;
        if self.stopped.is_none() {
            self.cut_for = Some(item);
            (self.stopped, self.heard) = (Some(Ms::MIN), Instant::now());
            self.tell = [(Tell::Stop, None)].into();
        }
    }

    /// Another turn runs now, or is waited for. Nothing of the one before belongs to it.
    fn turns(&mut self, runs: Runs, run: RunId) {
        (self.runs, self.run, self.at, self.beat, self.heard) = (runs, run, now(), now(), Instant::now());
        (self.plan, self.spent, self.pays, self.reason) = (None, None, false, None);
        self.done = mends::Done::default();
        self.shortening = false;
        self.silent = (runs == Runs::Own).then(|| (Instant::now(), true));
        self.writes = (Duration::ZERO, Instant::now());
        self.parts.clear();
        self.calls.clear();
        self.ours.clear();
        self.asks.clear();
    }

    /// A command that runs and a person who thinks say nothing about how fast the model is.
    fn passes(&mut self) {
        let (writes, since) = &mut self.writes;
        let passed = std::mem::replace(since, Instant::now()).elapsed();
        if self.runs != Runs::Nothing && self.calls.is_empty() && self.asks.is_empty() {
            *writes += passed;
        }
    }

    fn turn(&self) -> Turn {
        Turn { run: self.run, agent: self.agent.clone(), at: self.at }
    }

    fn ended(&self, why: Why) -> Ended {
        let why = if self.stopped.is_some() { Why::Stopped } else { why };
        let (took, goes_on) = ((now() - self.at).max(0), self.goes_on);
        let steered = self.cut_for.filter(|_| goes_on.is_none());
        let pays = self.pays && matches!(why, Why::Limit { .. });
        Ended { why, took, spent: self.spent, model: self.model.clone(), goes_on, steered, pays, ..Ended::default() }
    }

    /// When the program has had long enough.
    fn limit(&self, host: &Host, late: bool) -> Instant {
        let limits = &host.limits;
        // After a press on Stop that buys it no time.
        let waits = self.waits.filter(|_| self.stopped.is_none());
        waits.map_or(self.heard, |it| it.max(self.heard))
            + if self.stopped.is_some() {
                limits.stop
            } else if self.runs == Runs::Nothing && !late {
                limits.start
            } else if self.runs != Runs::Nothing && self.calls.is_empty() && self.asks.is_empty() {
                if self.shortening { limits.shortens } else { limits.quiet }
            } else {
                // A build can be silent for hours, and a person can be asleep.
                Duration::from_secs(365 * 24 * 3600)
            }
    }

    /// Shows what kind of work it is, unless a question waits: that is what the person has to see.
    fn mark(&self, w: &mut Write, thing: ThingId, work: Work, line: Option<String>) -> Result<()> {
        if self.stopped.is_none() && self.asks.is_empty() {
            let (work, line) = self.calls.last().map_or((work, line), |(_, work, line)| (*work, Some(line.clone())));
            show(w, thing, Mark::Working { work }, line)
        } else {
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use nova_model::WorkspaceId;
    use nova_store::{Chain, Store};

    /// Whether two commands are the same is read from it. Which file was changed first says nothing more.
    #[test]
    fn the_folder_that_a_program_says_beside_a_command_is_written_down() {
        let kept = |tool| {
            let call = clipped(Call { tool, target: "npm test".into(), at: "/work/shop".into(), ..Call::default() });
            let words = serde_json::to_string(&Body::Call(call)).unwrap();
            let Body::Call(call) = serde_json::from_str(&words).unwrap() else { panic!("{words}") };
            call.at
        };
        assert_eq!((kept(Tool::Run).as_str(), kept(Tool::Write).as_str()), ("/work/shop", ""));
    }

    /// Someone sets the clock back while an agent thinks.
    #[test]
    fn a_thought_never_took_less_than_nothing() {
        let folder = tempfile::tempdir().unwrap();
        let mut store = Store::open(&folder.path().join("nova.db")).unwrap();
        let think = |w: &mut Write| {
            let id = ThingId::new();
            w.put_thing(Thing::new(id, WorkspaceId::new(), Kind::Room, "One".into(), w.now))?;
            let mut item = w.add(id, ItemId::new(), None, Body::Thought { text: "hm".into(), took: None })?;
            item.at = w.now + 3_600_000;
            w.put_item(item.clone())?;
            hush(w, id, None)?;
            w.item(item.id)
        };
        let item = store.write(Keep::Soon, think).unwrap().0.unwrap();
        assert!(matches!(item.body, Body::Thought { took: Some(0), .. }), "{item:?}");
    }

    /// Its first command ran thousands of steps before its last one. One that ran in the turn before is not of this one.
    #[test]
    fn what_a_turn_of_hours_measured_first_is_set_beside_what_it_measured_last() {
        let folder = tempfile::tempdir().unwrap();
        let mut store = Store::open(&folder.path().join("nova.db")).unwrap();
        let (thing, run) = (ThingId::new(), RunId::new());
        let step = |tool, target: &str, out: &str| {
            let (target, out, took) = (target.into(), out.into(), Some(1));
            Body::Call(Call { tool, target, out, took, state: CallState::Done, ..Call::default() })
        };
        let print = |out| step(Tool::Run, "node print.js", out);
        let write = |store: &mut Store, run, all: Vec<Body>| {
            let adds =
                |w: &mut Write| all.into_iter().try_for_each(|it| w.add(thing, ItemId::new(), Some(run), it).map(drop));
            store.write(Keep::Soon, adds).unwrap();
        };
        let kind = Kind::Thread { pick: None };
        let row = Thing::new(thing, WorkspaceId::new(), kind, "One".into(), 1);
        store.write(Keep::Soon, |w| w.put_thing(row)).unwrap();
        write(&mut store, RunId::new(), vec![print("Print a week 9000 ms")]);
        write(&mut store, run, vec![print("Print a week 1840 ms"), step(Tool::Write, "src/pay.ts", "")]);
        write(
            &mut store,
            run,
            (0..6_000).map(|n| step(Tool::Read, &format!("src/{n}.ts"), "One line of it.")).collect(),
        );
        write(&mut store, run, vec![print("Print a week 410 ms")]);
        let says = |store: &Store| {
            let all = measured(&store.finder().unwrap(), thing, run, 0, &Ended::default()).unwrap();
            all.into_iter().map(|it| (it.before, it.after)).collect::<Vec<_>>()
        };
        assert_eq!(says(&store), [("1840".into(), "410".into())]);
        // With more than can be held at once nothing is said, and not something that may be wrong.
        write(&mut store, run, (0..MANY).map(|_| print("Print a week 400 ms")).collect());
        assert_eq!(says(&store), []);
    }

    /// Sessions as the engine moves them, without programs. Each message to one that rests is a turn of it.
    struct Sessions {
        all: Vec<ThingId>,
        /// Who asked whom.
        asked: Vec<(ThingId, ThingId)>,
        commands: Vec<(ThingId, ItemId)>,
        /// Who was put away, or stopped: they hear no more of what they asked before.
        away: Vec<ThingId>,
        turns: usize,
    }

    impl Sessions {
        fn new(w: &mut Write, many: usize) -> Result<Self> {
            let space = WorkspaceId::new();
            w.put_workspace(nova_model::Workspace::new(space, "Work".into(), None, w.now))?;
            let all: Vec<_> = (0..many).map(|_| ThingId::new()).collect();
            for (n, id) in all.iter().enumerate() {
                let kind = Kind::Thread { pick: Some(Pick { agent: "a".into(), model: None, effort: None }) };
                let mut it = Thing::new(*id, space, kind, format!("One{n}"), w.now);
                it.from = (n > 0).then_some(all[0]);
                w.put_thing(it)?;
            }
            Ok(Self { all, asked: vec![], commands: vec![], away: vec![], turns: 0 })
        }

        fn says(&self, w: &mut Write, to: ThingId, by: Who, text: &str) -> Result<ItemId> {
            let id = ItemId::new();
            acts::say(w, to, id, text, &[], None, by, nova_model::How::Next, |_| true)?;
            Ok(id)
        }

        fn asks(&mut self, w: &mut Write, it: ThingId, to: ThingId) -> Result<()> {
            let id = self.says(w, to, Who::Agent(it), "How is it?")?;
            if tools::asks_with(w, id, it, to)? {
                self.asked.push((it, to));
            }
            Ok(())
        }

        fn leaves(&mut self, w: &mut Write, it: ThingId, what: &str) -> Result<()> {
            let run = w.turn(it)?.map(|it| it.run);
            let (tool, target) = (Tool::Run, what.to_owned());
            let call = Call { tool, target, state: CallState::Running, behind: true, ..Call::default() };
            let id = w.add(it, ItemId::new(), run, Body::Call(call))?.id;
            crate::commands::begin(w, it, id.0, run, false)?;
            self.commands.push((it, id));
            Ok(())
        }

        /// The next message is taken, and its turn begins.
        fn begins(&mut self, w: &mut Write, it: ThingId) -> Result<bool> {
            if w.turn(it)?.is_some() {
                return Ok(false);
            }
            let waits = |i: &Item| matches!(&i.body, Body::Said(said) if said.sent == Sent::Waiting);
            let Some(item) = w.unfinished(it)?.into_iter().find(waits) else { return Ok(false) };
            let (id, run) = (item.id, RunId::new());
            claim(w, item, run, false)?;
            w.set_turn(it, Some(&Turn { run, agent: "a".into(), at: w.now }))?;
            take(w, Some(id), Sent::Taken)?;
            self.turns += 1;
            Ok(true)
        }

        fn ends(&self, w: &mut Write, it: ThingId, why: Why) -> Result<bool> {
            let Some(turn) = w.turn(it)? else { return Ok(false) };
            w.add(it, ItemId::new(), Some(turn.run), Body::Words { text: "So it is".into(), done: false })?;
            end_turn(w, it, Ended { why, ..Ended::default() }, None, None, None, None)?;
            self.rested(w)?;
            Ok(true)
        }

        /// What the engine does after each write for those that rest.
        fn rested(&self, w: &mut Write) -> Result<()> {
            for it in &self.all {
                if !w.thing(*it)?.is_some_and(|it| it.busy()) {
                    tools::rested(w, *it)?;
                }
            }
            Ok(())
        }

        /// A command ends: with a message of it, with a turn that the program begins by itself, or without a word.
        fn over(&mut self, w: &mut Write, at: usize, how: usize) -> Result<()> {
            let (it, id) = self.commands.swap_remove(at);
            if let Some(mut item) = w.item(id)?
                && let Body::Call(call) = &mut item.body
            {
                call.state = CallState::Done;
                w.put_item(item)?;
            }
            if how == 0 {
                crate::commands::finish(w, id.0, "Your command ended with exit code 0.")?;
                return Ok(());
            }
            crate::commands::ended(w, id.0)?;
            if how == 1 && !w.thing(it)?.is_some_and(|it| it.busy() || it.settled) {
                w.set_turn(it, Some(&Turn { run: RunId::new(), agent: "a".into(), at: w.now }))?;
                show(w, it, Mark::Working { work: Work::Think }, None)?;
                self.turns += 1;
            }
            self.rested(w)
        }

        /// Its program says nothing more.
        fn silent(&self, w: &mut Write, it: ThingId) -> Result<()> {
            tools::waits_no_more(w, it, "is done")?;
            self.rested(w)
        }
    }

    /// Whose agent is back when somebody opens their session, and may go soon before: only where the person writes next.
    #[test]
    fn an_answer_is_new_where_the_person_would_write_next() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let mut store = Store::open(&folder.path().join("nova.db"))?;
        let cases: [(&str, u32, fn(&mut Thing)); 7] = [
            ("new", 0, |_| ()),
            ("read", 0, |it| it.mark = Mark::Seen),
            ("of long ago", 0, |it| it.touched -= 61_000),
            ("of a helper inside a turn", 0, |it| it.inside = true),
            ("where the person never spoke", 0, |it| it.spoke = None),
            ("to another agent", 1, |_| ()),
            ("where nobody answers", 0, |it| it.kind = Kind::Thread { pick: None }),
        ];
        store.write(Keep::Soon, |w| {
            let all = Sessions::new(w, cases.len())?;
            for (id, (what, hops, change)) in all.all.iter().zip(cases) {
                let mut it = w.thing(*id)?.unwrap();
                (it.mark, it.spoke) = (Mark::Fresh, Some(it.touched));
                change(&mut it);
                w.put_thing(it)?;
                w.set_chain(*id, Chain { hops, ..w.chain(*id)? })?;
                let is = news(w, *id, Duration::from_secs(60))?.is_some();
                assert_eq!(is, what == "new", "an answer {what}");
            }
            Ok(())
        })?;
        Ok(())
    }

    /// Each of two left a command that goes on, and each asked the other. While both run nobody wakes anybody.
    #[test]
    fn two_that_asked_each_other_and_wait_for_commands_are_still() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let mut store = Store::open(&folder.path().join("nova.db"))?;
        store.write(Keep::Soon, |w| {
            let mut all = Sessions::new(w, 2)?;
            let (one, two) = (all.all[0], all.all[1]);
            for (it, of) in [(one, None), (two, None), (one, Some(two)), (two, None), (one, None), (two, Some(one))] {
                // Two hears the question of One in its second turn, and One the first answer to that.
                if all.turns != 3 && all.turns != 4 {
                    all.says(w, it, Who::Me, "Begin")?;
                }
                assert!(all.begins(w, it)?);
                if all.commands.len() < 2 {
                    all.leaves(w, it, "npm test")?;
                }
                if let Some(of) = of {
                    all.asks(w, it, of)?;
                }
                all.ends(w, it, Why::Done)?;
            }
            while all.turns < 30 {
                let (begins, ends) = (all.begins(w, one)?, all.ends(w, one, Why::Done)?);
                if !all.begins(w, two)? & !all.ends(w, two, Why::Done)? & !begins & !ends {
                    break;
                }
            }
            assert_eq!(tools::owing(w)?, 2, "both wait");
            assert!(all.turns <= 9, "{} turns, and nothing has ended", all.turns);
            Ok(())
        })?;
        Ok(())
    }

    /// Three or four sessions ask each other, leave commands and end their turns, in any order. When nobody begins anything
    /// more they come to rest after a few turns, and whoever asked has heard a last answer.
    #[test]
    fn who_asks_whom_in_any_order_they_come_to_rest() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let mut store = Store::open(&folder.path().join("nova.db"))?;
        let mut seed = 3_111_335_133u32;
        for round in 0..60 {
            let mut any = |most: usize| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (seed >> 8) as usize % most
            };
            let mut done = vec![];
            store.write(Keep::Soon, |w| {
                let act = |w: &mut Write, it| acts::perform(w, &it, Who::Me, ThingId::new(), true, |_| true).map(drop);
                let mut all = Sessions::new(w, 3 + round % 2)?;
                for it in all.all.clone() {
                    all.says(w, it, Who::Me, "Begin")?;
                }
                let mut began = all.all.len();
                for _ in 0..80 {
                    let it = all.all[any(all.all.len())];
                    let works = w.turn(it)?.is_some();
                    let what = any(20);
                    done.push((what, all.all.iter().position(|one| *one == it)));
                    match what {
                        0..5 => drop(all.begins(w, it)?),
                        5..9 => drop(all.ends(w, it, Why::Done)?),
                        9 => drop(all.ends(w, it, Why::Failed("It cannot go on.".into()))?),
                        10..14 if works && all.asked.len() < 14 => {
                            let to = all.all[any(all.all.len())];
                            if to != it && !all.away.contains(&to) {
                                all.asks(w, it, to)?;
                                began += 1;
                            }
                        }
                        14 | 15 if works && all.commands.len() < 5 => {
                            all.leaves(w, it, &format!("test {began}"))?;
                            began += 1;
                        }
                        16 | 17 if !all.commands.is_empty() => {
                            let at = any(all.commands.len());
                            all.over(w, at, any(3))?;
                        }
                        18 if !works && !w.thing(it)?.is_some_and(|it| it.busy() || it.waits()) => all.silent(w, it)?,
                        19 => match any(4) {
                            0 if !works => {
                                act(w, nova_model::Act::Settle { id: it, settled: true, at: None })?;
                                all.away.extend(crate::jobs::with_helpers(w, it)?);
                            }
                            1 => {
                                let row = w.thing(it)?.unwrap();
                                if row.busy() || !row.commands.is_empty() {
                                    act(w, nova_model::Act::Stop { thing: it })?;
                                }
                                // At rest only its commands end, and it hears on.
                                if row.busy() {
                                    all.away.push(it);
                                    all.ends(w, it, Why::Stopped)?;
                                }
                            }
                            _ => {}
                        },
                        _ => {}
                    }
                    all.rested(w)?;
                }
                // Nobody asks anything more, and what runs ends.
                let before = all.turns;
                loop {
                    let mut moved = false;
                    for it in all.all.clone() {
                        moved |= all.begins(w, it)?;
                        moved |= all.ends(w, it, Why::Done)?;
                    }
                    if !moved && !all.commands.is_empty() {
                        all.over(w, 0, any(3))?;
                        moved = true;
                    }
                    if !moved {
                        for it in all.all.clone() {
                            all.silent(w, it)?;
                        }
                        moved = !w.busy()?.is_empty();
                    }
                    if !moved {
                        break;
                    }
                    assert!(
                        all.turns - before <= 3 * began,
                        "round {round}: they wake each other without end, {done:?}"
                    );
                }
                assert_eq!(tools::owing(w)?, 0, "round {round}: somebody still waits for a last answer, {done:?}");
                assert!(w.all_waits()?.is_empty(), "round {round}: {:?}, {done:?}", w.all_waits()?);
                for (from, to) in all.asked.iter().filter(|it| !all.away.contains(&it.0)) {
                    let name = w.thing(*to)?.unwrap().name;
                    let heard = w.newest(*from, 0, 500)?.into_iter().rev().filter_map(|i| match i.body {
                        Body::Said(said) if said.by == Who::Agent(*from) => Some(said.text),
                        _ => None,
                    });
                    let about = |text: String| {
                        text.lines().filter(|it| it.contains(&format!("\"{name}\" "))).map(str::to_owned).next_back()
                    };
                    let last = heard.filter_map(about).next_back();
                    let is_last =
                        last.as_ref().is_some_and(|it| !it.contains(&format!("\"{name}\"{}", crate::commands::WAITS)));
                    assert!(is_last, "round {round}: {name} was asked, and last it was {last:?}, {done:?}");
                }
                Ok(())
            })?;
        }
        Ok(())
    }
}

/// Both clocks by hand: awake for hours it did not sleep, and a clock that is set back is no sleep either.
#[test]
fn only_the_clock_on_the_wall_goes_on_while_the_computer_sleeps() {
    let (worked, secs) = (Worked(1_000_000, Duration::from_secs(500)), Duration::from_secs);
    let slept = |wall: i64, awake: u64| worked.slept(1_000_000 + wall * 1_000, secs(500 + awake));
    assert_eq!([slept(59, 0), slept(61, 0), slept(7_200 + 61, 7_200)], [59, 61, 61].map(secs));
    assert_eq!([slept(28_800, 28_800), slept(-3_600, 5), slept(5, 6)], [secs(0); 3]);
}

#[test]
fn why_another_one_could_not_begin_asks_nobody_to_send_it_again() {
    let says = |words: &str| not_begun("OMP", &Why::Failed(words.into()));
    assert_eq!(
        says("OMP has no model yet. Sign in to a provider, then send again."),
        "OMP couldn't start. OMP has no model yet."
    );
    assert_eq!(says("Not signed in."), "OMP couldn't start. Not signed in.");
    assert_eq!(says("Then send it again."), "OMP couldn't start.");
    assert_eq!(not_begun("OMP", &Why::Limit { until: None }), "OMP has also reached its limit.");
}
