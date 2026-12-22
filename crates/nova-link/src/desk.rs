//! What the window knows, the engine's side of every act, and what to read again when something changed.
//!
//! One task owns all of it, so nothing is locked and events keep their order. Nothing here waits for a reply: each call
//! says what to do with its own (`Then`).
mod engines;

use crate::chat::Chat;
use crate::turn::{pick, plan, steps, Snapshot};
use crate::view::{self, Doing, Home, Question, State, GONE, HERE};
use crate::wire::{Fault, Heard, Wire};
use crate::{call, engine, Options};
use nova_model::{
    Act, AskId, Computer, Event, FileDiff, How, Id, Kind, Link, Model, Pick, Project, Reply,
    Session, Space, Start, Status,
};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::time::Duration;
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};
use tokio::time::{sleep, sleep_until, Instant};

const FIRST_WAIT: Duration = Duration::from_millis(250);
const LONGEST_WAIT: Duration = Duration::from_secs(10);
/// A connection that held this long was a good one: the next loss starts from the first wait again.
const HELD: Duration = Duration::from_secs(5);

const NOW: Duration = Duration::ZERO;
/// Several changes in a row are read once.
const SOON: Duration = Duration::from_millis(100);
const LATER: Duration = Duration::from_secs(1);
/// The engine ran nothing because it was full.
const FULL: Duration = Duration::from_millis(200);
const TRIES: u32 = 50;

const PATCHES: usize = 4;
const DIFFS: usize = 300;
/// The engine takes at most 256 KB of typing at once.
const TYPED: usize = 64 << 10;
/// Of a terminal the window did not size: columns and rows.
const SIZE: (u16, u16) = (80, 24);
const PACE: Duration = Duration::from_millis(200);

/// Something kept up to date by reading it again. One read of each is out at a time.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Read {
    Home,
    Models,
    Settings,
    Computers,
    Branch(Id),
    Chat(Id),
    Queue(Id),
    Agents(Id),
    /// Asks for the live words of the sessions on other computers, and hears whether they come.
    Far,
}

#[derive(Default)]
struct Due {
    at: Option<Instant>,
    out: bool,
}

struct Call {
    method: &'static str,
    params: Value,
    then: Then,
    tries: u32,
}

/// What to do with a call's reply.
enum Then {
    Read(Read, Instant),
    /// Nothing depends on it.
    Nothing,
    /// Only a failure is news.
    Act(Id),
    Send(Id, String),
    /// A message for a session whose model is not known here: read it, then send.
    Seat(Id, String),
    Start(Start),
    Checkouts(Start),
    Theirs(Start, String),
    Choose,
    Answer(AskId, Reply),
    Names(Id),
    Patch(Id, u64, usize),
    Files(Id, String),
    Open(Id, (u16, u16)),
    /// What to type to start an agent's own program, then a terminal to type it in.
    Command(Start),
    StartIn(Start),
    Size(Id),
    For(engines::For),
}

/// The files a session changed, while their lines are being read.
struct Diffing {
    run: u64,
    files: Vec<FileDiff>,
    next: usize,
    out: usize,
}

struct Term {
    /// The session whose folder it is in. A start of an agent's own program has none.
    session: Option<Id>,
    /// The engine's own name for it.
    name: String,
    open: bool,
    size: (u16, u16),
    /// Typed before it was open, or half a character.
    typed: Vec<u8>,
}

/// What came back of one session and kind since the window was last told.
struct Came {
    amount: u32,
    told: Option<Instant>,
}

struct Copy {
    id: Id,
    asked: Instant,
    snap: Snapshot,
}

struct Desk {
    out: UnboundedSender<Event>,
    line: Option<UnboundedSender<String>>,
    last_call: u64,
    calls: HashMap<u64, Call>,
    /// Refused because the engine was full, to send again.
    later: Vec<(Instant, Call)>,
    reads: HashMap<Read, Due>,
    copies: (UnboundedSender<Copy>, UnboundedReceiver<Copy>),
    /// Acts from before the first lists were here.
    held: Vec<Act>,
    /// The lists were read on this connection.
    ready: bool,
    /// Home, models and settings were each read at least once.
    known: bool,

    /// Which start of the engine this connection is to.
    engine: String,
    home: Home,
    /// The questions of a connection that dropped, for the parts of them that were answered. Only the same start of the
    /// engine has them again.
    before: Vec<Question>,
    models: Option<Value>,
    settings: Option<Value>,
    /// What new work runs on when nothing was picked.
    pick: Option<Pick>,
    picks: HashMap<Id, Pick>,
    branches: HashMap<Id, Option<String>>,
    doing: HashMap<Id, Doing>,
    /// The sessions watched, the newest last.
    order: Vec<Id>,
    chats: HashMap<Id, Chat>,
    far: Vec<Id>,
    diffs: HashMap<Id, Diffing>,
    pace: HashMap<(Id, Kind), Came>,
    terms: HashMap<Id, Term>,
    /// Keeps this link's terminals and sign-ins apart from another window's.
    prefix: String,
    engines: engines::Engines,

    told: HashMap<Id, Session>,
    told_first: bool,
    /// The first try to reach the engine is over, and it failed or ended.
    lost_once: bool,
    told_spaces: Vec<Space>,
    told_projects: Vec<Project>,
    told_asks: Vec<nova_model::Ask>,
    told_models: Option<(Vec<Model>, Option<Pick>)>,
    told_computers: Vec<Computer>,
}

pub async fn run(options: Options, mut acts: UnboundedReceiver<Act>, out: UnboundedSender<Event>) {
    let mut desk = Desk::new(out);
    let mut wait = FIRST_WAIT;
    desk.say(Event::Link(Link::Starting));
    loop {
        let Some(reached) = desk.meanwhile(&mut acts, engine::reach(&options)).await else {
            return;
        };
        let why = match reached {
            Ok((socket, engine)) => {
                let since = Instant::now();
                if engine != desk.engine {
                    desk.before.clear();
                    desk.engine = engine;
                }
                if !desk.serve(Wire::new(socket), &mut acts).await {
                    return;
                }
                if since.elapsed() > HELD {
                    wait = FIRST_WAIT;
                }
                "Nova's engine stopped answering.".to_owned()
            }
            Err(why) => why,
        };
        desk.lost(why, wait);
        if desk.meanwhile(&mut acts, sleep(wait)).await.is_none() {
            return;
        }
        wait = (wait * 2).min(LONGEST_WAIT);
    }
}

impl Desk {
    fn new(out: UnboundedSender<Event>) -> Desk {
        use std::hash::{BuildHasher, Hasher};
        let seed = std::collections::hash_map::RandomState::new();
        Desk {
            out,
            line: None,
            last_call: 0,
            calls: HashMap::new(),
            later: Vec::new(),
            reads: HashMap::new(),
            copies: unbounded_channel(),
            held: Vec::new(),
            ready: false,
            known: false,
            engine: String::new(),
            home: Home::default(),
            before: Vec::new(),
            models: None,
            settings: None,
            pick: None,
            picks: HashMap::new(),
            branches: HashMap::new(),
            doing: HashMap::new(),
            order: Vec::new(),
            chats: HashMap::new(),
            far: Vec::new(),
            diffs: HashMap::new(),
            pace: HashMap::new(),
            terms: HashMap::new(),
            prefix: format!("{:016x}", seed.build_hasher().finish()),
            engines: engines::Engines::default(),
            told: HashMap::new(),
            told_first: false,
            lost_once: false,
            told_spaces: Vec::new(),
            told_projects: Vec::new(),
            told_asks: Vec::new(),
            told_models: None,
            told_computers: Vec::new(),
        }
    }

    fn say(&self, event: Event) {
        let _ = self.out.send(event);
    }

    fn failed(&self, session: Option<Id>, why: impl Into<String>, unsent: Option<String>) {
        self.say(Event::Failed {
            session,
            why: why.into(),
            unsent,
        });
    }

    /// Waits for `what` while there is no engine to ask. `None` when the window went.
    async fn meanwhile<T>(
        &mut self,
        acts: &mut UnboundedReceiver<Act>,
        what: impl Future<Output = T>,
    ) -> Option<T> {
        tokio::pin!(what);
        loop {
            tokio::select! {
                done = &mut what => return Some(done),
                act = acts.recv() => self.act(act?),
                _ = self.out.closed() => return None,
            }
        }
    }

    /// Until the connection ends. `false` when the window went.
    async fn serve(&mut self, mut wire: Wire, acts: &mut UnboundedReceiver<Act>) -> bool {
        self.line = Some(wire.say.clone());
        for read in [Read::Home, Read::Models, Read::Settings, Read::Computers] {
            self.want(read, NOW);
        }
        for id in self.order.clone() {
            self.want(Read::Queue(id.clone()), NOW);
            self.want(Read::Chat(id), NOW);
        }
        for id in self.branches.keys().cloned().collect::<Vec<_>>() {
            self.want(Read::Branch(id), NOW);
        }
        // A shell lives in the engine: asking for its size again makes it this window's.
        for id in self.terms.keys().cloned().collect::<Vec<_>>() {
            self.size(id);
        }
        loop {
            let due = self.due();
            tokio::select! {
                heard = wire.heard.recv() => match heard {
                    Some(Heard::Reply { id, result }) => self.reply(id, result),
                    Some(Heard::Event { topic, payload }) => self.event(&topic, &payload),
                    None => return true,
                },
                act = acts.recv() => match act {
                    Some(act) => self.act(act),
                    None => return false,
                },
                Some(copy) = self.copies.1.recv() => self.copied(copy),
                _ = sleep_until(due.unwrap_or_else(Instant::now)), if due.is_some() => self.tick(),
                _ = self.out.closed() => return false,
            }
        }
    }

    fn lost(&mut self, why: String, wait: Duration) {
        self.line = None;
        self.lost_once = true;
        self.ready = false;
        self.reads.clear();
        self.far.clear();
        self.diffs.clear();
        self.pace.clear();
        self.copies = unbounded_channel();
        for chat in self.chats.values_mut() {
            chat.lost_touch();
        }
        // The next home says what each does by then.
        for doing in self.doing.values_mut().filter(|d| d.kind.is_some()) {
            doing.now.clear();
        }
        self.say(Event::Link(Link::Lost {
            why,
            retry_in_ms: wait.as_millis() as u64,
        }));
        let out = self.calls.drain().map(|(_, call)| call);
        let calls: Vec<Call> = out.chain(self.later.drain(..).map(|(_, c)| c)).collect();
        for call in calls {
            self.dropped(call.then);
        }
        self.first_lost();
        for act in std::mem::take(&mut self.held) {
            self.act(act);
        }
        // What waits now is for the next list to say. Until then there is nothing here to answer.
        self.before = std::mem::take(&mut self.home.questions);
        self.before.iter_mut().for_each(Question::unsure);
        self.asks();
    }

    /// The connection ended before this call's reply: it may have run.
    fn dropped(&mut self, then: Then) {
        const MAYBE: &str =
            "The connection dropped before Nova's engine answered. Check the chat before you try again.";
        match then {
            Then::Read(..) | Then::Nothing | Then::Size(_) => {}
            Then::Send(id, text) => self.failed(Some(id), MAYBE, Some(text)),
            Then::Start(start) => self.unstarted(start, MAYBE, true),
            Then::Answer(ask, reply) => {
                let why = "The connection dropped before Nova's engine took the answer. If the question is still here, answer it again.";
                self.unanswered(ask, reply, why);
            }
            then => self.refused(then, "The connection to Nova's engine dropped. Try again."),
        }
    }

    // Reading again.

    fn want(&mut self, read: Read, within: Duration) {
        let at = Instant::now() + within;
        let due = self.reads.entry(read).or_default();
        due.at = Some(due.at.map_or(at, |old| old.min(at)));
    }

    fn waits(&self, read: &Read, due: &Due) -> Option<Instant> {
        // Paths in a chat are shown below the session's folder, which home says.
        let early = matches!(read, Read::Chat(_)) && !self.ready;
        due.at.filter(|_| !due.out && !early)
    }

    fn due(&self) -> Option<Instant> {
        let reads = (self.reads.iter()).filter_map(|(read, due)| self.waits(read, due));
        let pace = (self.pace.values()).filter(|c| c.amount > 0);
        let pace = pace.filter_map(|c| c.told.map(|at| at + PACE));
        reads
            .chain(self.later.iter().map(|(at, _)| *at))
            .chain(pace)
            .min()
    }

    fn tick(&mut self) {
        let now = Instant::now();
        let (again, later) = std::mem::take(&mut self.later)
            .into_iter()
            .partition(|(at, _)| *at <= now);
        self.later = later;
        for (_, call) in again {
            self.put(call);
        }
        for (session, kind) in self.pace.keys().cloned().collect::<Vec<_>>() {
            self.came(&session, kind, 0);
        }
        let due: Vec<Read> = (self.reads.iter())
            .filter(|(read, due)| self.waits(read, due).is_some_and(|at| at <= now))
            .map(|(read, _)| read.clone())
            .collect();
        for read in due {
            self.reads.insert(
                read.clone(),
                Due {
                    at: None,
                    out: true,
                },
            );
            let (method, params) = match &read {
                Read::Home => ("home", json!({})),
                Read::Models => ("models", json!({})),
                Read::Settings => ("settings", json!({})),
                Read::Computers => ("devices_list", json!({})),
                Read::Branch(id) => ("branch", json!({"project":id})),
                Read::Chat(id) => {
                    let rows = self.chats.get(id).map(Chat::rows);
                    ("detail", json!({"thread":id,"limit":rows}))
                }
                Read::Far => ("watch_threads", json!({"threads":&self.far})),
                Read::Queue(id) => ("queue_list", json!({"thread_id":number(id)})),
                Read::Agents(id) => ("thread_sessions", json!({"thread_id":number(id)})),
            };
            self.call(method, params, Then::Read(read, now));
        }
    }

    fn call(&mut self, method: &'static str, params: Value, then: Then) {
        self.put(Call {
            method,
            params,
            then,
            tries: 0,
        });
    }

    fn put(&mut self, call: Call) {
        let Some(line) = &self.line else {
            return self.dropped(call.then);
        };
        self.last_call += 1;
        let request = json!({
            "jsonrpc":"2.0","id":self.last_call,"method":call.method,"params":&call.params
        });
        let _ = line.send(request.to_string());
        self.calls.insert(self.last_call, call);
    }

    fn reply(&mut self, id: u64, result: Result<Value, Fault>) {
        let Some(mut call) = self.calls.remove(&id) else {
            return eprintln!("nova-link: ignored a reply to no call of this window");
        };
        match result {
            Ok(value) => self.answered(call.then, value),
            Err(fault) if fault.busy && call.tries < TRIES => {
                call.tries += 1;
                self.later.push((Instant::now() + FULL, call));
            }
            Err(fault) => self.refused(call.then, &fault.why),
        }
    }

    fn answered(&mut self, then: Then, value: Value) {
        match then {
            Then::Read(read, asked) => self.read(read, asked, value),
            Then::Nothing | Then::Size(_) => {}
            Then::Act(_) => self.want(Read::Home, NOW),
            Then::Send(id, _) => {
                self.want(Read::Queue(id), NOW);
                self.want(Read::Home, NOW);
            }
            Then::Seat(id, text) => {
                let seat = pick(&value["detail"]["seat"], "agent");
                self.send(id, text, seat);
            }
            Then::Start(start) => {
                self.want(Read::Home, NOW);
                if let Some(id) = value.as_str() {
                    self.say(Event::Started {
                        session: id.to_owned(),
                        start,
                    });
                }
            }
            Then::Checkouts(start) => self.find_there(start, &value),
            Then::Theirs(start, remote) => {
                let theirs = value["projects"].as_array().into_iter().flatten();
                let mut theirs = theirs.filter(|p| p["remote"] == remote.as_str());
                match theirs.find_map(|p| p["path"].as_str()) {
                    Some(path) => self.start(start, Some((path, &remote))),
                    None => self.unstarted(
                        start,
                        "That computer does not have this project. Open the same repository there first.",
                        false,
                    ),
                }
            }
            Then::Choose => self.want(Read::Models, NOW),
            Then::Answer(ask, _) => {
                if let Some(q) = self.question(&ask) {
                    q.state = State::Taken;
                }
                self.asks();
                self.want(Read::Home, NOW);
            }
            Then::Names(id) => self.names(id, &value),
            Then::Patch(id, run, at) => {
                let lines = call::lines(value["text"].as_str().unwrap_or_default());
                self.patched(id, run, at, lines);
            }
            Then::Files(session, folder) => self.say(Event::Files {
                entries: view::folder(&value, &folder),
                session,
                folder,
            }),
            Then::For(what) => self.first_answered(what, value),
            Then::Open(id, size) => self.opened(id, size, value.as_str()),
            Then::Command(start) => match value.as_str() {
                Some(command) => self.command(start, command),
                None => self.unstarted(start, "Nova's engine did not say how to start it.", false),
            },
            Then::StartIn(start) => {
                self.opened(start.id.clone(), SIZE, None);
                self.say(Event::StartedIn { start });
            }
        }
    }

    fn refused(&mut self, then: Then, why: &str) {
        match then {
            Then::Read(read, asked) if !self.is_old(&read, asked) => self.unread(read, why),
            Then::Read(..) => {}
            Then::Nothing => {}
            Then::Act(id) | Then::Names(id) | Then::Files(id, _) => {
                self.failed(Some(id), why, None)
            }
            Then::Send(id, text) | Then::Seat(id, text) => self.failed(Some(id), why, Some(text)),
            Then::Start(start)
            | Then::Checkouts(start)
            | Then::Theirs(start, _)
            | Then::Command(start) => self.unstarted(start, why, false),
            Then::StartIn(start) => {
                self.terms.remove(&start.id);
                self.unstarted(start, why, false);
            }
            Then::Choose => self.failed(None, why, None),
            Then::Answer(ask, reply) => {
                if let Some(q) = self.question(&ask) {
                    q.again();
                }
                self.unanswered(ask, reply, why);
                self.asks();
                self.want(Read::Home, NOW);
            }
            Then::Patch(id, run, at) => self.patched(id, run, at, Vec::new()),
            Then::Open(id, _) => {
                let session = self.terms.get(&id).and_then(|t| t.session.clone());
                self.failed(session, why, None);
                self.end_term(&id);
            }
            Then::Size(id) => self.end_term(&id),
            Then::For(what) => self.first_refused(what, why),
        }
    }

    /// A read that failed. What the window shows stays, and the lists are asked for again.
    fn unread(&mut self, read: Read, why: &str) {
        if let Some(due) = self.reads.get_mut(&read) {
            due.out = false;
        }
        match &read {
            Read::Home | Read::Models | Read::Settings | Read::Computers => {
                self.want(read, LATER);
                self.get_ready();
            }
            Read::Chat(id) => {
                let Some(chat) = self.chats.get_mut(id) else {
                    return;
                };
                if chat.is_told() {
                    self.want(read, LATER);
                } else {
                    self.failed(Some(id.clone()), why, None);
                }
            }
            Read::Queue(_) | Read::Far => self.want(read, LATER),
            Read::Branch(_) | Read::Agents(_) => {}
        }
    }

    /// Whether `read` was asked for by an earlier watch of its session, which says nothing about this one.
    fn is_old(&self, read: &Read, asked: Instant) -> bool {
        match read {
            Read::Chat(id) | Read::Queue(id) | Read::Agents(id) => {
                let chat = self.chats.get(id);
                chat.is_none_or(|chat| chat.outlives(asked.into_std()))
            }
            _ => false,
        }
    }

    fn read(&mut self, read: Read, asked: Instant, value: Value) {
        if self.is_old(&read, asked) {
            return;
        }
        if let Read::Chat(id) = read {
            // A long chat takes a while to read. Its next read waits for this one.
            let folder = self.home.folders.get(&id).cloned().unwrap_or_default();
            let rows = self.chats.get(&id).map_or(0, Chat::rows);
            let done = self.copies.0.clone();
            tokio::task::spawn_blocking(move || {
                let snap = Snapshot::read(&value, &folder, rows);
                let _ = done.send(Copy { id, asked, snap });
            });
            return;
        }
        if let Some(due) = self.reads.get_mut(&read) {
            due.out = false;
        }
        match read {
            Read::Home => self.homed(Home::read(&value)),
            Read::Models => {
                self.models = Some(value);
                self.model_list();
            }
            Read::Settings => {
                self.settings = Some(value);
                self.model_list();
            }
            Read::Computers => {
                let list = view::computers(&value);
                if list != self.told_computers {
                    self.told_computers.clone_from(&list);
                    self.say(Event::Computers(list));
                }
            }
            Read::Branch(id) => {
                self.branches.insert(id, value.as_str().map(str::to_owned));
                self.projects();
            }
            Read::Queue(id) => {
                let rows = value.as_array().into_iter().flatten();
                let own = rows.filter(|q| q["who"].is_null());
                let texts = own.filter_map(|q| q["text"].as_str().map(str::to_owned));
                if let Some(chat) = self.chats.get_mut(&id) {
                    chat.queue(texts.collect());
                    self.show_chat(&id);
                }
            }
            Read::Agents(id) => {
                let rows = value.as_array();
                let latest = |agent: &str| {
                    let agent = number(agent);
                    let row = rows?.iter().find(|r| r["id"] == agent)?;
                    row["latest"].as_str().map(str::to_owned)
                };
                if let Some(chat) = self.chats.get_mut(&id) {
                    chat.name_agents(&latest);
                    self.show_chat(&id);
                }
            }
            Read::Far => {
                // `false`: what talks to other computers is still starting.
                if value == false && !self.far.is_empty() {
                    return self.want(Read::Far, LATER);
                }
                for id in self.far.clone() {
                    self.want(Read::Chat(id), SOON);
                }
            }
            Read::Chat(_) => {}
        }
    }

    /// Adds to a session's pace, and says it when the last time is long enough ago.
    fn came(&mut self, session: &Id, kind: Kind, amount: u64) {
        let key = (session.clone(), kind);
        let came = self.pace.entry(key).or_insert(Came {
            amount: 0,
            told: None,
        });
        let amount = u32::try_from(amount).unwrap_or(u32::MAX);
        came.amount = came.amount.saturating_add(amount);
        let now = Instant::now();
        if came.amount > 0 && came.told.is_none_or(|at| now >= at + PACE) {
            let amount = std::mem::take(&mut came.amount);
            came.told = Some(now);
            self.say(Event::Pace {
                session: session.clone(),
                kind,
                amount,
            });
        }
    }

    fn copied(&mut self, Copy { id, asked, snap }: Copy) {
        let read = Read::Chat(id.clone());
        if self.is_old(&read, asked) {
            return;
        }
        if let Some(due) = self.reads.get_mut(&read) {
            due.out = false;
        }
        let Some(chat) = self.chats.get_mut(&id) else {
            return;
        };
        if snap.is_cut() && chat.earlier() {
            return self.want(read, NOW);
        }
        let working = !snap.agents.is_empty();
        if let Some(again) = chat.take(snap, asked.into_std()) {
            self.want(Read::Chat(id.clone()), again);
        }
        if working {
            self.want(Read::Agents(id.clone()), NOW);
        }
        self.show_chat(&id);
    }

    // What the window is told.

    fn show_chat(&mut self, id: &Id) {
        let Some(chat) = self.chats.get_mut(id) else {
            return;
        };
        for event in chat.news(id) {
            if matches!(event, Event::Pick { .. }) {
                self.picks.remove(id);
            }
            self.say(event);
        }
        let chat = &self.chats[id];
        if chat.is_told() {
            self.doing.entry(id.clone()).or_default().steps = chat.steps();
        }
        self.show_row(id);
    }

    fn homed(&mut self, mut home: Home) {
        let mut before = std::mem::take(&mut self.before);
        before.append(&mut self.home.questions);
        for q in &mut home.questions {
            // Half answered, or answered and still on its way: as it was.
            let same = |o: &Question| (&o.asker, &o.id) == (&q.asker, &q.id);
            if let Some(old) = before.iter().position(same) {
                *q = before.swap_remove(old);
            }
        }
        self.home = home;
        if self.home.spaces != self.told_spaces {
            self.told_spaces.clone_from(&self.home.spaces);
            self.say(Event::Spaces(self.told_spaces.clone()));
        }
        self.projects();
        self.rows();
        self.asks();
        self.look_far();
        if !self.ready {
            self.ready = true;
            self.say(Event::Link(Link::Ready));
        }
        self.get_ready();
    }

    /// Acts wait for the lists they need, the first time.
    fn get_ready(&mut self) {
        let read = |r: &Read| self.reads.get(r).is_some_and(|due| !due.out);
        if self.known || !self.ready || !read(&Read::Models) || !read(&Read::Settings) {
            return;
        }
        self.known = true;
        for act in std::mem::take(&mut self.held) {
            self.act(act);
        }
    }

    fn projects(&mut self) {
        let mut list = self.home.projects.clone();
        for project in &mut list {
            match self.branches.get(&project.id) {
                Some(branch) => project.branch.clone_from(branch),
                None if self.line.is_some() => {
                    self.branches.insert(project.id.clone(), None);
                    self.want(Read::Branch(project.id.clone()), NOW);
                }
                None => {}
            }
        }
        if list != self.told_projects {
            self.told_projects.clone_from(&list);
            self.say(Event::Projects(list));
        }
    }

    fn rows(&mut self) {
        let ids: HashSet<Id> = self.home.sessions.iter().map(|s| s.id.clone()).collect();
        self.doing.retain(|id, _| ids.contains(id));
        self.picks.retain(|id, _| ids.contains(id));
        let rows: Vec<Session> = self.home.sessions.iter().map(|s| self.row(s)).collect();
        if !std::mem::replace(&mut self.told_first, true) {
            self.told = rows.iter().map(|r| (r.id.clone(), r.clone())).collect();
            return self.say(Event::Sessions(rows));
        }
        let gone: Vec<Id> = (self.told.keys())
            .filter(|id| !ids.contains(*id))
            .cloned()
            .collect();
        for id in gone {
            self.told.remove(&id);
            self.say(Event::Gone(id));
        }
        for row in rows {
            self.show(row);
        }
    }

    fn show_row(&mut self, id: &str) {
        if let Some(session) = self.home.sessions.iter().find(|s| s.id == id) {
            let row = self.row(session);
            self.show(row);
        }
    }

    fn show(&mut self, row: Session) {
        if self.told.get(&row.id) != Some(&row) {
            self.told.insert(row.id.clone(), row.clone());
            self.say(Event::Session(row));
        }
    }

    /// A session as the engine lists it, with what its events and questions say.
    fn row(&self, session: &Session) -> Session {
        let mut row = session.clone();
        if let Some(doing) = self.doing.get(&row.id) {
            if !doing.now.is_empty() {
                row.now.clone_from(&doing.now);
                row.kind = doing.kind.filter(|_| row.status == Status::Working);
            }
            row.steps = doing.steps;
        }
        let asks = |q: &&Question| q.session == row.id && q.state != State::Taken;
        if let Some(q) = self.home.questions.iter().find(asks) {
            row.status = Status::Asks;
            row.now = q.ask(&self.engine).text;
            row.kind = None;
        }
        row
    }

    fn asks(&mut self) {
        let waits = |q: &&Question| q.state != State::Taken;
        let waiting = self.home.questions.iter().filter(waits);
        let asks: Vec<_> = waiting.map(|q| q.ask(&self.engine)).collect();
        if asks != self.told_asks {
            self.told_asks.clone_from(&asks);
            self.say(Event::Asks(asks));
            self.rows();
        }
    }

    fn model_list(&mut self) {
        if let (Some(models), Some(settings)) = (&self.models, &self.settings) {
            let (list, pick) = view::models(models, settings);
            self.pick.clone_from(&pick);
            let now = (list, pick);
            if self.told_models.as_ref() != Some(&now) {
                self.told_models = Some(now.clone());
                let (list, pick) = now;
                self.say(Event::Models { list, pick });
            }
        }
        self.get_ready();
    }

    // What the engine says by itself.

    fn event(&mut self, topic: &str, payload: &Value) {
        let id = &payload["thread_id"];
        let id: Id = id.as_str().map_or_else(|| id.to_string(), str::to_owned);
        match topic {
            "thread://event" => return self.live(&id, payload),
            "terminal://data" => {
                if let Some(id) = self.term_of(payload) {
                    let bytes = payload["data"].as_str().unwrap_or_default().into();
                    self.say(Event::Term { id, bytes });
                }
                return;
            }
            "accounts://connect" => return self.sign_in_event(payload),
            "clis://install_progress" => return self.install_event(payload),
            "terminal://exit" => {
                if let Some(id) = self.term_of(payload) {
                    self.end_term(&id);
                }
                return;
            }
            "thread://messages" => {
                let streaming = match self.chats.get(&id) {
                    Some(chat) if chat.is_streaming() => true,
                    Some(_) => {
                        self.want(Read::Chat(id.clone()), SOON / 3);
                        false
                    }
                    None => self
                        .told
                        .get(&id)
                        .is_some_and(|s| s.status == Status::Working),
                };
                return self.want(Read::Home, if streaming { LATER } else { SOON });
            }
            "queue://changed" if self.chats.contains_key(&id) => {
                self.want(Read::Queue(id), NOW);
            }
            "threads://synced" => {
                for id in self.order.clone() {
                    self.want(Read::Chat(id), NOW);
                }
            }
            "thread://settlement" | "thread://done" | "thread://worktree" => {
                let session = self.home.sessions.iter().find(|s| s.id == id);
                if let Some(project) = session.map(|s| s.project.clone()) {
                    self.want(Read::Branch(project), SOON);
                }
            }
            _ => {}
        }
        let parent = &payload["parent"];
        let parent = parent.as_str().map_or(parent.to_string(), str::to_owned);
        if self.chats.contains_key(&parent) {
            self.want(Read::Chat(parent), SOON);
        }
        match topic.split_once("://").unwrap_or_default().0 {
            "peers" | "devices" | "computer" => {
                self.want(Read::Computers, SOON);
                self.want(Read::Home, SOON);
            }
            "waiting" | "notifications" => self.want(Read::Home, NOW),
            "thread" | "threads" | "queue" => self.want(Read::Home, SOON),
            "settings" | "providers" | "accounts" | "account" | "clis" => {
                self.want(Read::Models, SOON);
                self.want(Read::Settings, SOON);
                self.want(Read::Home, SOON);
            }
            // The engine says much more than a window shows.
            _ => {}
        }
    }

    fn live(&mut self, id: &Id, payload: &Value) {
        let event = &payload["event"];
        match event["type"].as_str() {
            Some("approval" | "approval_resolved") => self.want(Read::Home, NOW),
            Some("exit" | "done") => self.want(Read::Home, SOON),
            _ => {}
        }
        let size = |k: &str| event[k].as_str().map_or(0, |s| s.chars().count() as u64);
        match event["type"].as_str() {
            Some("text") => self.came(id, Kind::Think, size("delta")),
            Some("thinking") => self.came(id, Kind::Think, size("text")),
            Some("output") => self.came(id, Kind::Run, event["size"].as_u64().unwrap_or(0)),
            Some("step") if event["status"] != "running" => {
                self.came(id, Kind::Edit, size("patch"));
            }
            Some("exit") => self
                .pace
                .retain(|(session, _), c| session != id || c.amount > 0),
            _ => {}
        }
        if let Some(folder) = self.home.folders.get(id) {
            let doing = self.doing.entry(id.clone()).or_default();
            doing.hear(event, folder);
            if event["type"] == "plan" && !self.chats.contains_key(id) {
                doing.steps = steps(&plan(event));
            }
        }
        match self.chats.get_mut(id) {
            Some(chat) => {
                let whole = payload["watched"] == true;
                if let Some(within) = chat.hear(event, whole, std::time::Instant::now()) {
                    self.want(Read::Chat(id.clone()), within);
                }
                self.show_chat(id);
            }
            None => self.show_row(id),
        }
        let leads: Vec<Id> = (self.chats.iter())
            .filter(|(_, chat)| chat.has_agent(id))
            .map(|(lead, _)| lead.clone())
            .collect();
        for lead in leads {
            self.want(Read::Agents(lead), LATER);
        }
    }

    // What the window asks for.

    fn act(&mut self, act: Act) {
        if let Act::Watch { session, on } = act {
            return self.watch(session, on);
        }
        if !self.known && (self.line.is_some() || !self.lost_once) {
            return self.held.push(act);
        }
        if self.line.is_none() {
            return self.away(act);
        }
        match act {
            Act::Watch { .. } => {}
            Act::Earlier { session } => {
                if self.chats.get_mut(&session).is_some_and(Chat::earlier) {
                    self.want(Read::Chat(session), NOW);
                }
            }
            Act::Start(start) => {
                if start.how == How::Terminal {
                    return self.start_in(start);
                }
                match there(&start) {
                    None => self.start(start, None),
                    Some(_) => self.call("project_checkouts", json!({}), Then::Checkouts(start)),
                }
            }
            Act::Send { session, text } => {
                let own = || self.chats.get(&session)?.pick();
                match self.picks.get(&session).cloned().or_else(own) {
                    Some(pick) => self.send(session, text, Some(pick)),
                    None => {
                        let params = json!({"thread":session,"limit":1});
                        self.call("detail", params, Then::Seat(session, text));
                    }
                }
            }
            Act::Stop { session } => {
                let params = json!({"thread":session});
                self.call("stop", params, Then::Act(session));
            }
            Act::Answer { ask, reply } => self.answer(ask, reply),
            Act::Settle { session, on } => {
                let action = json!(if on { "Settle" } else { "Unsettle" });
                self.action(session, action);
            }
            Act::Rename { session, title } => self.action(session, json!({"Rename":title})),
            Act::Choose {
                session: Some(session),
                pick,
            } => {
                self.picks.insert(session.clone(), pick.clone());
                self.say(Event::Pick { session, pick });
            }
            Act::Choose {
                session: None,
                pick,
            } => {
                let effort = pick.effort.unwrap_or_default();
                let params = json!({"provider":pick.provider,"model":pick.model,"effort":effort});
                self.call("default", params, Then::Choose);
            }
            Act::Diffs { session } => {
                let params = json!({"thread":session});
                self.call("changes", params, Then::Names(session));
            }
            Act::Files { session, folder } => {
                let params = json!({"thread":session});
                self.call("files", params, Then::Files(session, folder));
            }
            Act::TermOpen {
                id,
                session,
                cols,
                rows,
            } => {
                if self.terms.contains_key(&id) {
                    let why = "That terminal is already open.";
                    return self.failed(Some(session), why, None);
                }
                let place = json!({"thread":session,"resume":true});
                let open = Then::Open(id.clone(), (cols, rows));
                self.open(id, Some(session), place, (cols, rows), open);
            }
            Act::TermWrite { id, bytes } => self.write(id, bytes),
            Act::TermSize { id, cols, rows } => {
                if let Some(term) = self.terms.get_mut(&id) {
                    term.size = (cols, rows);
                    self.size(id);
                }
            }
            Act::TermClose { id } => {
                if let Some(term) = self.terms.remove(&id) {
                    self.call("terminal.close", json!({"id":term.name}), Then::Nothing);
                }
            }
            act => self.first(act),
        }
    }

    /// An act with no engine to do it.
    fn away(&mut self, act: Act) {
        let why = "Nova's engine is not connected. Try again when it is back.";
        let (session, unsent) = match act {
            // The window shows that the link is lost: a message for each key typed would say nothing more.
            Act::Watch { .. } | Act::TermWrite { .. } => return,
            Act::TermSize { id, cols, rows } => {
                if let Some(term) = self.terms.get_mut(&id) {
                    term.size = (cols, rows);
                }
                return;
            }
            Act::TermClose { id } => {
                self.terms.remove(&id);
                return;
            }
            Act::TermOpen { id, session, .. } => {
                self.say(Event::TermEnded { id });
                (Some(session), None)
            }
            Act::Start(start) => return self.unstarted(start, why, false),
            Act::Answer { ask, reply } => return self.unanswered(ask, reply, why),
            Act::Send { session, text } => (Some(session), Some(text)),
            Act::Choose { session, .. } => (session, None),
            Act::Stop { session }
            | Act::Earlier { session }
            | Act::Settle { session, .. }
            | Act::Rename { session, .. }
            | Act::Diffs { session }
            | Act::Files { session, .. } => (Some(session), None),
            act => return self.first_away(act, why),
        };
        self.failed(session, why, unsent);
    }

    fn watch(&mut self, id: Id, on: bool) {
        self.order.retain(|o| *o != id);
        if !on {
            self.chats.remove(&id);
            self.reads.remove(&Read::Chat(id.clone()));
            self.reads.remove(&Read::Queue(id.clone()));
            self.reads.remove(&Read::Agents(id));
            return self.look_far();
        }
        self.order.push(id.clone());
        if !self.chats.contains_key(&id) {
            self.chats.insert(id.clone(), Chat::new());
            if self.line.is_some() {
                self.want(Read::Queue(id.clone()), NOW);
                self.want(Read::Chat(id), NOW);
            }
        }
        self.look_far();
    }

    /// Live words of a session on another computer come only when asked for, two sessions at most.
    fn look_far(&mut self) {
        if self.line.is_none() || self.home.sessions.is_empty() {
            return;
        }
        let far = |id: &&Id| {
            let session = self.home.sessions.iter().find(|s| s.id == **id);
            session.is_some_and(|s| s.computer.is_some())
        };
        let far: Vec<Id> = self
            .order
            .iter()
            .rev()
            .filter(far)
            .take(2)
            .cloned()
            .collect();
        if far != self.far {
            self.far = far;
            self.want(Read::Far, NOW);
        }
    }

    fn action(&mut self, session: Id, action: Value) {
        let params = json!({"thread":session,"action":action});
        self.call("action", params, Then::Act(session));
    }

    fn send(&mut self, session: Id, text: String, pick: Option<Pick>) {
        let mut params = json!({"thread_id":session,"text":text,"model":"","effort":""});
        if let Some(pick) = pick {
            seat(&mut params, pick);
        }
        self.call("send", params, Then::Send(session, text));
    }

    /// `far`: the project's folder on the computer it goes to, and the repository that is the same on both.
    fn start(&mut self, start: Start, far: Option<(&str, &str)>) {
        let Some(pick) = start.pick.clone().or_else(|| self.pick.clone()) else {
            return self.unstarted(start, "Add an agent first, in Settings.", false);
        };
        let mut params = json!({"project":start.project,"text":start.text});
        seat(&mut params, pick);
        if let Some((folder, remote)) = far {
            params["project"] = json!(folder);
            params["machine"] = json!(there(&start));
            params["project_remote"] = json!(remote);
        }
        self.call("send", params, Then::Start(start));
    }

    /// The other computer keeps the same repository in a folder of its own.
    fn find_there(&mut self, start: Start, here: &Value) {
        let mut own = here["projects"].as_array().into_iter().flatten();
        let own = own.find(|p| p["path"] == start.project.as_str());
        let remote = own.and_then(|p| p["remote"].as_str());
        let (Some(remote), Some(key)) = (remote, there(&start)) else {
            let why = "This project has no shared repository, so another computer cannot find it.";
            return self.unstarted(start, why, false);
        };
        let params = json!({"key":key,"command":"projects_list","args":{}});
        self.call("env_call", params, Then::Theirs(start, remote.to_owned()));
    }

    /// The question of `ask`, whatever part of it is asked now. One of another start of the engine is never found.
    fn question(&mut self, ask: &AskId) -> Option<&mut Question> {
        if ask.engine != self.engine {
            return None;
        }
        let same = |q: &&mut Question| (&q.asker, &q.id) == (&ask.session, &ask.request);
        self.home.questions.iter_mut().find(same)
    }

    fn answer(&mut self, ask: AskId, reply: Reply) {
        let taken = match self.question(&ask) {
            Some(q) => q.answer(ask.part, &reply),
            None => Err(GONE),
        };
        match taken {
            Err(why) => return self.unanswered(ask, reply, why),
            Ok(Some(params)) => self.call("answer", params, Then::Answer(ask, reply)),
            Ok(None) => {}
        }
        self.asks();
    }

    fn unanswered(&self, ask: AskId, reply: Reply, why: &str) {
        self.say(Event::Unanswered {
            ask,
            reply,
            why: why.into(),
        });
    }

    fn unstarted(&self, start: Start, why: &str, maybe: bool) {
        self.say(Event::NotStarted {
            start,
            why: why.into(),
            maybe,
        });
    }

    fn names(&mut self, id: Id, changes: &Value) {
        let files = changes.as_array().into_iter().flatten().map(|f| FileDiff {
            path: f["name"].as_str().unwrap_or_default().to_owned(),
            added: call::count(&f["add"]),
            removed: call::count(&f["del"]),
            lines: Vec::new(),
        });
        let files: Vec<FileDiff> = files.collect();
        self.say(Event::Diffs {
            session: id.clone(),
            files: files.clone(),
        });
        if files.is_empty() {
            self.diffs.remove(&id);
            return;
        }
        let diffing = Diffing {
            run: self.last_call,
            files,
            next: 0,
            out: 0,
        };
        self.diffs.insert(id.clone(), diffing);
        self.patch(&id);
    }

    /// Reads the next files' lines, a few at a time, and says them all once the last is here.
    fn patch(&mut self, id: &Id) {
        while let Some(d) = self.diffs.get_mut(id) {
            let most = d.files.len().min(DIFFS);
            if d.next == most && d.out == 0 {
                let files = std::mem::take(&mut d.files);
                self.diffs.remove(id);
                return self.say(Event::Diffs {
                    session: id.clone(),
                    files,
                });
            }
            if d.next == most || d.out == PATCHES {
                return;
            }
            let (run, at) = (d.run, d.next);
            d.next += 1;
            d.out += 1;
            let params = json!({"thread":id,"name":d.files[at].path});
            self.call("patch", params, Then::Patch(id.clone(), run, at));
        }
    }

    fn patched(&mut self, id: Id, run: u64, at: usize, lines: Vec<nova_model::Line>) {
        // Asked again since: these are the older ones.
        if let Some(d) = self.diffs.get_mut(&id).filter(|d| d.run == run) {
            d.files[at].lines = lines;
            d.out -= 1;
            self.patch(&id);
        }
    }

    // Terminals.

    /// `place`: the session or the project it is in.
    fn open(&mut self, id: Id, session: Option<Id>, place: Value, size: (u16, u16), then: Then) {
        let name = format!("{}-{id}", self.prefix);
        let mut params = place;
        params["id"] = json!(name);
        params["cols"] = json!(size.0);
        params["rows"] = json!(size.1);
        let term = Term {
            session,
            name,
            open: false,
            size,
            typed: Vec::new(),
        };
        self.terms.insert(id, term);
        self.call("terminal.open", params, then);
    }

    /// An agent's own program. The engine says what to type, and a new shell in the project's folder is given it.
    fn start_in(&mut self, start: Start) {
        if there(&start).is_some() {
            let why = "An agent can start in a terminal only on this computer.";
            return self.unstarted(start, why, false);
        }
        if self.terms.contains_key(&start.id) {
            return self.unstarted(start, "That terminal is already open.", false);
        }
        let Some(pick) = start.pick.as_ref().or(self.pick.as_ref()) else {
            return self.unstarted(start, "Add an agent first, in Settings.", false);
        };
        let params = json!({"provider":pick.provider});
        self.call("agent_command", params, Then::Command(start));
    }

    fn command(&mut self, start: Start, command: &str) {
        let (id, place) = (start.id.clone(), json!({"project":start.project}));
        let typed = format!("{command}\r").into_bytes();
        self.open(id.clone(), None, place, SIZE, Then::StartIn(start));
        self.write(id, typed);
    }

    /// `kept`: the engine gave a shell this session had before, from a window that is gone.
    fn opened(&mut self, id: Id, asked: (u16, u16), kept: Option<&str>) {
        let Some(term) = self.terms.get_mut(&id) else {
            // Closed before it was open.
            if let Some(kept) = kept {
                self.call("terminal.close", json!({"id":kept}), Then::Nothing);
            }
            return;
        };
        term.open = true;
        let resize = kept.is_some() || term.size != asked;
        if let Some(kept) = kept {
            term.name = kept.to_owned();
        }
        if resize {
            self.size(id.clone());
        }
        self.write(id, Vec::new());
    }

    fn write(&mut self, id: Id, bytes: Vec<u8>) {
        let Some(term) = self.terms.get_mut(&id) else {
            return;
        };
        term.typed.extend(bytes);
        if !term.open {
            return;
        }
        // A character may come in two halves.
        let whole = match std::str::from_utf8(&term.typed) {
            Err(e) if e.error_len().is_none() => e.valid_up_to(),
            _ => term.typed.len(),
        };
        let typed: Vec<u8> = term.typed.drain(..whole).collect();
        let name = term.name.clone();
        let typed = String::from_utf8_lossy(&typed);
        let mut rest = &*typed;
        while !rest.is_empty() {
            let mut end = rest.len().min(TYPED);
            while !rest.is_char_boundary(end) {
                end -= 1;
            }
            let (part, next) = rest.split_at(end);
            let params = json!({"id":name,"data":part});
            self.call("terminal.write", params, Then::Nothing);
            rest = next;
        }
    }

    fn size(&mut self, id: Id) {
        if let Some(term) = self.terms.get(&id).filter(|t| t.open) {
            let (cols, rows) = term.size;
            let params = json!({"id":term.name,"cols":cols,"rows":rows});
            self.call("terminal.resize", params, Then::Size(id));
        }
    }

    fn term_of(&self, payload: &Value) -> Option<Id> {
        let name = payload["id"].as_str()?;
        let mut terms = self.terms.iter();
        terms
            .find(|(_, t)| t.name == name)
            .map(|(id, _)| id.clone())
    }

    fn end_term(&mut self, id: &Id) {
        if self.terms.remove(id).is_some() {
            self.say(Event::TermEnded { id: id.clone() });
        }
    }
}

/// The other computer a start is for.
fn there(start: &Start) -> Option<&Id> {
    (start.computer.as_ref()).filter(|c| *c != HERE && !c.is_empty())
}

fn number(id: &str) -> Value {
    id.parse::<i64>().map_or(Value::Null, Value::from)
}

fn seat(params: &mut Value, pick: Pick) {
    params["provider"] = json!(pick.provider);
    params["model"] = json!(pick.model);
    params["effort"] = json!(pick.effort.unwrap_or_default());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn desk() -> (Desk, UnboundedReceiver<Event>, UnboundedReceiver<String>) {
        let (out, events) = unbounded_channel();
        let (line, calls) = unbounded_channel();
        let mut desk = Desk::new(out);
        (desk.line, desk.ready, desk.known) = (Some(line), true, true);
        (desk, events, calls)
    }

    fn waits(desk: &Desk, read: Read) -> bool {
        desk.reads.get(&read).is_some_and(|due| due.at.is_some())
    }

    /// Opened, closed and opened again: the first read comes last, and says how the chat was.
    #[test]
    fn a_read_for_an_earlier_watch_changes_nothing() {
        let (mut desk, mut events, _calls) = desk();
        let id = Id::from("1");
        let snap = |text: &str| {
            let row = json!({"role":"user","kind":"text","body":text,"created_at":1});
            Snapshot::read(&json!({"detail":{},"messages":[row]}), "", 2000)
        };
        let queue = |text: &str| json!([{"who":null,"text":text}]);
        let before = Instant::now();
        desk.watch(id.clone(), true);
        desk.watch(id.clone(), false);
        std::thread::sleep(Duration::from_millis(2));
        desk.watch(id.clone(), true);
        let after = Instant::now();
        desk.reads.get_mut(&Read::Chat(id.clone())).unwrap().out = true;

        let copy = |asked, text| Copy {
            id: Id::from("1"),
            asked,
            snap: snap(text),
        };
        desk.copied(copy(before, "old"));
        desk.read(Read::Queue(id.clone()), before, queue("old"));
        desk.refused(Then::Read(Read::Chat(id.clone()), before), "old");
        assert!(events.try_recv().is_err(), "nothing was said");
        assert!(
            desk.reads[&Read::Chat(id.clone())].out,
            "the new read is still out"
        );

        desk.read(Read::Queue(id), after, queue("next"));
        desk.copied(copy(after, "new"));
        let blocks = std::iter::from_fn(|| events.try_recv().ok()).find_map(|e| match e {
            Event::Chat { blocks, .. } => Some(blocks),
            _ => None,
        });
        let you = |text: &str, queued| nova_model::Block::You {
            text: text.into(),
            queued,
        };
        assert_eq!(blocks.unwrap(), [you("new", false), you("next", true)]);
    }

    #[test]
    fn live_words_of_another_computer_are_asked_for_until_they_come() {
        let (mut desk, _events, mut calls) = desk();
        let far = |id: &str| Session {
            id: id.into(),
            computer: Some("laptop".into()),
            ..Session::default()
        };
        desk.home.sessions = ["1", "2", "3"].map(far).into();
        let asked = |calls: &mut UnboundedReceiver<String>| {
            let sent = std::iter::from_fn(|| calls.try_recv().ok());
            let sent = sent.map(|text| serde_json::from_str::<Value>(&text).unwrap());
            let mut far = sent.filter(|v| v["method"] == "watch_threads");
            far.next_back().map(|v| v["params"]["threads"].clone())
        };
        for id in ["1", "2", "3", "1"] {
            desk.watch(id.into(), true);
        }
        desk.tick();
        assert_eq!(
            asked(&mut calls),
            Some(json!(["1", "3"])),
            "the one looked at is first"
        );
        desk.reads.remove(&Read::Chat("1".into()));
        desk.read(Read::Far, Instant::now(), json!(false));
        assert!(waits(&desk, Read::Far), "it is asked again");
        assert!(!waits(&desk, Read::Chat("1".into())));
        desk.read(Read::Far, Instant::now(), json!(true));
        assert!(
            waits(&desk, Read::Chat("1".into())),
            "read anew, now it is live"
        );
    }

    #[test]
    fn a_queue_that_could_not_be_read_is_read_again() {
        let (mut desk, _events, _calls) = desk();
        desk.watch("1".into(), true);
        desk.tick();
        assert!(!waits(&desk, Read::Queue("1".into())));
        desk.unread(Read::Queue("1".into()), "busy");
        assert!(waits(&desk, Read::Queue("1".into())));
    }
}
