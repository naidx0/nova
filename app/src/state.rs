//! What the window shows, as plain data. [`State::apply`] takes news from the engine, [`State::on`] takes what the
//! person did, and both answer with what to ask the engine. Nothing here knows of a window.

mod find;
mod hands;
#[cfg(test)]
mod tests;

use std::collections::{HashMap, HashSet};

pub use find::{engine_name, how_name};
pub use hands::{Area, Held, Land, Place};
use nova_model::{
    Act, Agent, Ask, Block, Call, Changes, Computer, Event, FileDiff, How, Id, Kind, Link, Model, Phase, Pick, Project,
    Session, Space, Status, Step, Tool,
};

/// Below this a window has room for one thing beside the main one, and only with the left side away.
const ROOM: f32 = 900.0;
/// About four minutes at five values a second.
const MOST_PACE: usize = 1200;
/// Characters in one beat that fill the graph to its top.
const FULL: f32 = 120.0;
/// A call runs and has said nothing yet: the lowest row and no more.
const QUIET: f32 = 0.01;
/// This many silent beats leave the whole graph still.
const FLAT: usize = 20;
/// The live graph moves this often, in ms.
pub const BEAT: f64 = 200.0;

/// What one pane shows.
#[derive(Clone, Debug, PartialEq)]
pub enum Show {
    /// The page a new tab opens on; `project` is where a session started there goes.
    New {
        project: Option<Id>,
    },
    /// A session was asked for and the engine has not answered yet.
    Starting {
        text: String,
    },
    Session(Id),
    Agent {
        session: Id,
        id: Id,
    },
    Tool {
        tool: Tool,
        session: Option<Id>,
    },
    /// A shell in the session's folder. It runs for as long as something shows it, so `id` never changes hands.
    Shell {
        session: Id,
        id: Id,
    },
}

impl Show {
    pub const NEW: Self = Self::New { project: None };

    /// The session whose chat this is, an agent's included.
    pub fn chat(&self) -> Option<&Id> {
        match self {
            Self::Session(id) | Self::Agent { id, .. } => Some(id),
            _ => None,
        }
    }

    pub fn shell(&self) -> Option<&Id> {
        match self {
            Self::Shell { id, .. } => Some(id),
            _ => None,
        }
    }
}

/// How far a shell is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Shell {
    /// The engine was asked for it, which waits until its size is known.
    open: bool,
    pub ended: bool,
}

/// One card of a tab. `key` stays with it while it moves and changes.
#[derive(Clone, Debug, PartialEq)]
pub struct Pane {
    pub key: u64,
    pub show: Show,
}

/// The tabs of one space. A tab is one main pane and up to two beside it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Desk {
    pub tabs: Vec<Vec<Pane>>,
    pub cur: usize,
}

/// How full a model's memory is, in tokens.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Memory {
    pub used: u64,
    pub limit: u64,
    /// What fills it, largest first; empty when that is not known.
    pub parts: Vec<(String, u64)>,
}

impl Memory {
    /// 0 to 1.
    pub fn share(&self) -> f32 {
        (self.used as f32 / self.limit.max(1) as f32).min(1.0)
    }
}

/// What a turn has used so far, in tokens.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Usage {
    pub read: u64,
    pub written: u64,
    pub usd: Option<f64>,
    pub plan: bool,
}

/// What the engine told about one session's inside.
#[derive(Clone, Debug, Default)]
pub struct Talk {
    pub blocks: Vec<Block>,
    /// Grows whenever the block beside it changes, so a view redraws only that one.
    pub stamps: Vec<u64>,
    pub plan: Vec<Phase>,
    pub agents: Vec<Agent>,
    pub memory: Option<Memory>,
    /// How fast the last turn went, first to last: one value for every [`BEAT`].
    pub pace: Vec<(Kind, f32)>,
    /// The kind of work heard of last, and how much came back since the last beat.
    coming: Option<(Kind, u32)>,
    pub usage: Option<Usage>,
    began_ms: Option<i64>,
    /// How many agents were stopped with it.
    stopped: Option<usize>,
    pub diffs: Option<Vec<FileDiff>>,
    pub folders: HashMap<String, Vec<(String, bool)>>,
}

impl Talk {
    /// The kind of the call that is being made.
    fn running(&self) -> Option<Kind> {
        match self.blocks.last()? {
            Block::Work { calls, done: false, .. } => calls.last().filter(|c| c.took_ms.is_none()).map(|c| c.kind),
            _ => None,
        }
    }
}

/// What is open above a chat box.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Drawer {
    Trace,
    Plan,
    Agents,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Menu {
    Space,
    Add,
    Engine,
    Computer,
    How,
    Model,
    Memory,
}

/// What floats over the window. Only one thing does at a time.
#[derive(Clone, Debug, PartialEq)]
pub enum Float {
    /// `pane` is the one it was opened from.
    Menu { menu: Menu, pane: u64, at: usize },
    /// `into` is the pane whose message gets the name of the session found.
    Find { text: String, at: usize, into: Option<u64> },
    /// The tab that is let go on, by the key of its main pane.
    Switch(u64),
}

/// How the next session starts.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Run {
    /// A provider, or whichever the model belongs to.
    pub engine: Option<Id>,
    pub computer: Option<Id>,
    pub how: How,
}

/// Something the person did.
#[derive(Clone, Debug, PartialEq)]
pub enum Input {
    /// Go to a session, in its tab if it has one.
    Go(Id),
    /// Open a session in a tab of its own.
    OpenTab(Id),
    Tab(usize),
    Shut(usize),
    NewTab(Option<Id>),
    Beside,
    /// Open a tool beside the main pane.
    Side(Tool),
    Agent {
        session: Id,
        id: Id,
    },
    /// Turn a pane into something else.
    Here {
        pane: u64,
        show: Show,
    },
    Close(u64),
    ToTab(u64),
    /// Share of the width for the main pane, and of the height for the first beside it.
    Split {
        x: Option<f32>,
        y: Option<f32>,
    },
    Slim,
    Settled,
    Settle {
        session: Id,
        on: bool,
    },
    Answer {
        ask: Id,
        text: String,
    },
    /// Pick or drop one answer of a question that takes several.
    PickAnswer(String),
    Drawer {
        pane: u64,
        drawer: Drawer,
    },
    Menu {
        menu: Menu,
        pane: u64,
    },
    Find(Option<u64>),
    Query(String),
    /// Up or down in what floats.
    Move(isize),
    /// Take the lit row.
    Take,
    Escape,
    Space(Id),
    Engine(Option<Id>),
    Computer(Id),
    How(How),
    Choose {
        session: Option<Id>,
        pick: Pick,
    },
    /// Ask the system for a file to name in a message.
    Attach {
        pane: u64,
        pictures: bool,
    },
    /// Put words at the end of a message.
    Add {
        pane: u64,
        text: String,
    },
    Typed {
        pane: u64,
        text: String,
    },
    Send(u64),
    /// Stop a pane's session and every agent it sent out.
    StopAll(u64),
    /// How hard the model of a pane thinks, as a place in its own list.
    Effort {
        pane: u64,
        to: usize,
    },
    /// The new effort was named for long enough.
    Named,
    /// Make room in the model's memory.
    Tidy(u64),
    /// A tab goes to another place in the strip.
    Swap {
        tab: u64,
        to: usize,
    },
    Drop {
        held: Held,
        land: Land,
    },
    /// Fold or unfold the block at an index: a thought, or the turn that ends there.
    Fold {
        session: Id,
        at: usize,
    },
    Folder {
        session: Id,
        folder: String,
    },
    /// Next or previous tab while Control is held, then let go.
    Switch(isize),
    Release,
    /// Motion that belongs to one change is over.
    Rest,
    Width(f32),
    Dismiss,
    /// A shell has this much room now.
    ShellSize {
        id: Id,
        cols: u16,
        rows: u16,
    },
    /// Another shell where one ended.
    ShellAgain(Id),
    /// Send the last request of a session once more.
    Again(Id),
}

/// Which parts of the window have to be drawn again.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Dirty {
    pub left: bool,
    pub top: bool,
    pub panes: bool,
    pub float: bool,
}

impl Dirty {
    pub const ALL: Self = Self { left: true, top: true, panes: true, float: true };
}

pub struct State {
    /// `None` until a source says something.
    pub link: Option<Link>,
    pub spaces: Vec<Space>,
    pub projects: Vec<Project>,
    pub sessions: Vec<Session>,
    pub asks: Vec<Ask>,
    pub computers: Vec<Computer>,
    pub models: Vec<Model>,
    pub pick: Option<Pick>,
    pub talks: HashMap<Id, Talk>,

    pub space: Id,
    desks: HashMap<Id, Desk>,
    pub slim: bool,
    /// The left side went away to make room, so it comes back by itself.
    auto_slim: bool,
    pub old_open: bool,
    pub split: (f32, f32),
    pub drawer: Option<(u64, Drawer)>,
    pub float: Option<Float>,
    pub run: Run,
    /// The model picked for one session; the engine keeps its own copy.
    picks: HashMap<Id, Pick>,
    /// Unsent words, by session, or by "" for a new one.
    drafts: HashMap<Id, String>,
    unfolded: HashSet<(Id, usize)>,
    /// Turns and messages that are moving into place right now.
    pub moving: HashSet<(Id, usize)>,
    pub open_folders: HashSet<(Id, String)>,
    /// Something that did not work, in plain words.
    pub failed: Option<String>,
    /// The window owes the person a file dialog for this pane; `true` for pictures only.
    pub attach: Option<(u64, bool)>,
    pub dirty: Dirty,
    /// Which way the last change of tab went, for its motion.
    pub went: isize,
    /// The pane whose new effort is being named.
    pub naming: Option<u64>,

    last: Option<Id>,
    /// A session that started and has no row yet.
    awaited: Option<Id>,
    /// The time of day, set by the window before anything else happens.
    pub now_ms: i64,
    /// Picked so far, for a question with more than one answer.
    pub picked: Vec<String>,
    watching: HashSet<Id>,
    /// Tools on screen whose contents were asked for.
    asked: HashSet<(Tool, Id)>,
    pub shells: HashMap<Id, Shell>,
    /// Shells that were beside a main pane, by its key, while nothing is shown beside it.
    away: HashMap<u64, Vec<Pane>>,
    width: f32,
    keys: u64,
    stamp: u64,
}

impl Default for State {
    fn default() -> Self {
        let mut state = Self {
            link: None,
            spaces: Vec::new(),
            projects: Vec::new(),
            sessions: Vec::new(),
            asks: Vec::new(),
            computers: Vec::new(),
            models: Vec::new(),
            pick: None,
            talks: HashMap::new(),
            space: Id::new(),
            desks: HashMap::new(),
            slim: false,
            auto_slim: false,
            old_open: false,
            split: (0.5, 0.58),
            drawer: None,
            float: None,
            run: Run::default(),
            picks: HashMap::new(),
            drafts: HashMap::new(),
            unfolded: HashSet::new(),
            moving: HashSet::new(),
            open_folders: HashSet::new(),
            failed: None,
            attach: None,
            dirty: Dirty::ALL,
            went: 0,
            naming: None,
            last: None,
            awaited: None,
            now_ms: 0,
            picked: Vec::new(),
            watching: HashSet::new(),
            asked: HashSet::new(),
            shells: HashMap::new(),
            away: HashMap::new(),
            width: 1280.0,
            keys: 0,
            stamp: 0,
        };
        state.enter(Id::new());
        state
    }
}

impl State {
    // Looking things up.

    pub fn session(&self, id: &str) -> Option<&Session> {
        self.sessions.iter().find(|s| s.id == id)
    }

    pub fn project(&self, id: &str) -> Option<&Project> {
        self.projects.iter().find(|p| p.id == id)
    }

    pub fn project_of(&self, session: &str) -> Option<&Project> {
        self.project(&self.session(session)?.project)
    }

    pub fn talk(&self, id: &str) -> Option<&Talk> {
        self.talks.get(id)
    }

    /// The projects of the space shown.
    pub fn here(&self) -> impl Iterator<Item = &Project> {
        self.projects.iter().filter(|p| p.space == self.space)
    }

    fn in_space(&self, session: &Session) -> bool {
        self.here().any(|p| p.id == session.project)
    }

    /// Sessions of this space, settled ones or the others.
    pub fn listed(&self, settled: bool) -> impl Iterator<Item = &Session> {
        self.sessions.iter().filter(move |s| s.settled == settled && self.in_space(s))
    }

    pub fn desk(&self) -> &Desk {
        &self.desks[&self.space]
    }

    fn desk_mut(&mut self) -> &mut Desk {
        self.desks.get_mut(&self.space).expect("the space shown has a desk")
    }

    pub fn panes(&self) -> &[Pane] {
        let desk = self.desk();
        &desk.tabs[desk.cur]
    }

    fn panes_mut(&mut self) -> &mut Vec<Pane> {
        let desk = self.desk_mut();
        &mut desk.tabs[desk.cur]
    }

    pub fn pane(&self, key: u64) -> Option<&Pane> {
        self.panes().iter().find(|p| p.key == key)
    }

    pub fn name(&self, show: &Show) -> String {
        match show {
            Show::New { .. } => "New tab".into(),
            Show::Starting { text } => short(text),
            Show::Session(id) => self.session(id).map_or_else(|| "New session".into(), |s| s.title.clone()),
            Show::Agent { session, id } => self
                .talk(session)
                .and_then(|t| t.agents.iter().find(|a| a.id == *id))
                .map_or_else(|| "Agent".into(), |a| a.name.clone()),
            Show::Tool { tool, .. } => tool_name(*tool).into(),
            Show::Shell { .. } => tool_name(Tool::Terminal).into(),
        }
    }

    /// The question to show at the side: the first one from this space whose session is not in front of the person,
    /// because there it stands above the chat box.
    pub fn ask(&self) -> Option<&Ask> {
        let open = |a: &Ask| self.panes().iter().any(|p| p.show.chat() == Some(&a.session));
        self.asks.iter().find(|a| !open(a) && self.session(&a.session).is_some_and(|s| self.in_space(s)))
    }

    /// The model a session runs, or the one the next session starts with.
    pub fn pick_for(&self, session: Option<&str>) -> Option<&Pick> {
        session.and_then(|id| self.picks.get(id)).or(self.pick.as_ref())
    }

    pub fn model_name(&self, session: Option<&str>) -> &str {
        let Some(pick) = self.pick_for(session) else { return "" };
        self.models.iter().find(|m| m.provider == pick.provider && m.id == pick.model).map_or(&pick.model, |m| &m.name)
    }

    /// The models to choose from: those of the chosen engine when a session is being started.
    pub fn models_for(&self, session: Option<&str>) -> impl Iterator<Item = &Model> {
        let engine = self.run.engine.clone().filter(|_| session.is_none());
        self.models.iter().filter(move |m| engine.as_ref().is_none_or(|e| m.provider == *e))
    }

    pub fn computer_name(&self, id: Option<&str>) -> &str {
        let found = match id {
            Some(id) => self.computers.iter().find(|c| c.id == id),
            None => self.computers.iter().find(|c| c.here),
        };
        found.map_or("This computer", |c| &c.name)
    }

    pub fn is_unfolded(&self, session: &str, at: usize) -> bool {
        self.unfolded.contains(&(session.to_owned(), at))
    }

    pub fn draft(&self, show: &Show) -> &str {
        self.drafts.get(draft_key(show)).map_or("", String::as_str)
    }

    /// Whether a pane's button stops the turn instead of sending.
    pub fn stops(&self, show: &Show) -> bool {
        matches!(show, Show::Session(id) if self.is_working(id)) && self.draft(show).trim().is_empty()
    }

    pub fn is_working(&self, session: &str) -> bool {
        self.session(session).is_some_and(|s| s.status == Status::Working)
    }

    /// An agent works, so something on screen moves.
    pub fn works(&self) -> bool {
        self.sessions.iter().any(|s| s.status == Status::Working)
    }

    /// The project a session started from this page goes to.
    pub fn target(&self, project: Option<&str>) -> Option<&Project> {
        project
            .and_then(|id| self.project(id))
            .or_else(|| self.last.as_deref().and_then(|id| self.project_of(id)).filter(|p| p.space == self.space))
            .or_else(|| self.here().next())
    }

    /// Up to three sessions worth going back to that no tab shows.
    pub fn recent(&self) -> Vec<&Session> {
        let open = |id: &Id| self.desk().tabs.iter().flatten().any(|p| p.show.chat() == Some(id));
        let mut list: Vec<_> = self.listed(false).filter(|s| !open(&s.id)).collect();
        list.sort_by_key(|s| std::cmp::Reverse(s.last_at_ms));
        list.truncate(3);
        list
    }

    /// The step being worked on, and steps done and in all.
    pub fn progress(&self, session: &str) -> Option<(&str, usize, usize)> {
        let steps: Vec<_> = self.talk(session)?.plan.iter().flat_map(|p| &p.steps).collect();
        let now = steps.iter().find(|s| s.1 == Step::Now).or_else(|| steps.iter().find(|s| s.1 == Step::Todo));
        let done = steps.iter().filter(|s| s.1 == Step::Done).count();
        Some((&now.or(steps.last())?.0, done, steps.len()))
    }

    /// What kind of work a session is at.
    pub fn kind(&self, session: &str) -> Kind {
        let Some(talk) = self.talk(session) else { return Kind::Think };
        talk.running().or(talk.coming.map(|c| c.0)).unwrap_or(Kind::Think)
    }

    /// The engine is out of reach, and what happens now.
    pub fn lost(&self) -> Option<String> {
        match &self.link {
            Some(Link::Lost { why, retry_in_ms: 0 }) => Some(why.clone()),
            Some(Link::Lost { why, .. }) => Some(format!("{why} Trying again.")),
            _ => None,
        }
    }

    /// Every call since the person last said something, with when it was made, in ms since the turn began. The times
    /// only go up, also when a clock was set back in between.
    pub fn trace(&self, session: &str) -> Vec<(u64, &Call)> {
        let Some(talk) = self.talk(session) else { return Vec::new() };
        let from = talk.blocks.iter().rposition(|b| matches!(b, Block::You { queued: false, .. })).unwrap_or(0);
        let calls = talk.blocks[from..].iter().flat_map(|b| match b {
            Block::Work { calls, .. } => &calls[..],
            _ => &[],
        });
        let calls: Vec<&Call> = calls.collect();
        let first = calls.first().map_or(0, |c| c.at_ms);
        let began = talk.began_ms.map_or(first, |b| b.min(first));
        let mut last = 0;
        let timed = calls.into_iter().map(|c| {
            last = last.max((c.at_ms - began).max(0) as u64);
            (last, c)
        });
        timed.collect()
    }

    /// One line for what a session is doing, or how it ended.
    pub fn doing(&self, session: &str) -> String {
        let Some(s) = self.session(session) else { return String::new() };
        let agents = self.talk(session).and_then(|t| t.stopped).unwrap_or(0);
        match s.status {
            Status::Working | Status::Queued | Status::Asks => {
                let blocks = self.talk(session).map_or(&[][..], |t| &t.blocks);
                match blocks.last() {
                    Some(Block::Work { title, text, calls, done: false }) => working_on(title, text, calls),
                    Some(Block::Say { done: false, .. }) => "Writing the answer".into(),
                    _ => s.now.clone(),
                }
            }
            Status::Stopped if agents == 1 => "Stopped, with 1 agent".into(),
            Status::Stopped if agents > 1 => format!("Stopped, with {agents} agents"),
            Status::Stopped => "Stopped".into(),
            Status::Failed => "Failed".into(),
            Status::Done | Status::Idle => match self.changes(session) {
                Some(Changes { files: Some(1), .. }) => "Done, 1 file changed".into(),
                Some(Changes { files: Some(n), .. }) => format!("Done, {n} files changed"),
                _ => "Done".into(),
            },
        }
    }

    pub fn began(&self, session: &str) -> Option<i64> {
        self.talk(session)?.began_ms
    }

    /// How long the turn has run, or how long the last one took.
    pub fn turn_time(&self, session: &str) -> Option<u64> {
        let talk = self.talk(session)?;
        if self.is_working(session) {
            return Some((self.now_ms - talk.began_ms?).max(0) as u64 / 1000);
        }
        talk.blocks.iter().rev().find_map(|b| match b {
            Block::Ended { took_ms, .. } => Some(took_ms / 1000),
            _ => None,
        })
    }

    /// The efforts a pane's model knows and the one it is set to.
    pub fn efforts(&self, session: Option<&str>) -> (&[String], usize) {
        let Some(pick) = self.pick_for(session) else { return (&[], 0) };
        let model = self.models.iter().find(|m| m.provider == pick.provider && m.id == pick.model);
        let list = model.map_or(&[][..], |m| &m.efforts);
        (list, pick.effort.as_ref().and_then(|e| list.iter().position(|l| l == e)).unwrap_or(list.len() / 2))
    }

    pub fn changes(&self, session: &str) -> Option<Changes> {
        let mut changes = self.session(session)?.changes.filter(|c| c.files.unwrap_or(c.added + c.removed) > 0)?;
        if changes.added + changes.removed == 0 {
            for file in self.talk(session).and_then(|t| t.diffs.as_ref()).into_iter().flatten() {
                changes.added += file.added;
                changes.removed += file.removed;
            }
        }
        Some(changes)
    }

    /// Whether the last turn changed a file.
    fn edited(&self, session: &str) -> bool {
        let blocks = self.talk(session).map_or(&[][..], |t| &t.blocks);
        let mut turn = blocks.iter().rev().take_while(|b| !matches!(b, Block::You { queued: false, .. }));
        turn.any(|b| matches!(b, Block::Diff(_)))
    }

    // News from the engine.

    pub fn apply(&mut self, event: Event) -> Vec<Act> {
        self.dirty = match &event {
            // What a shell prints is drawn by its own grid.
            Event::Pace { .. } | Event::Term { .. } => self.dirty,
            Event::Text { .. } | Event::Usage { .. } | Event::TermEnded { .. } => Dirty { panes: true, ..self.dirty },
            _ => Dirty::ALL,
        };
        let mut acts = Vec::new();
        match event {
            Event::Link(link) => self.link = Some(link),
            Event::Spaces(list) => {
                self.spaces = list;
                if !self.spaces.iter().any(|s| s.id == self.space)
                    && let Some(first) = self.spaces.first()
                {
                    self.enter(first.id.clone());
                }
            }
            Event::Projects(list) => self.projects = list,
            Event::Sessions(list) => {
                // One that works already began about when it was last spoken to.
                for s in list.iter().filter(|s| in_turn(s)) {
                    if !self.session(&s.id).is_some_and(in_turn) {
                        self.begin(&s.id, s.last_at_ms);
                    }
                }
                self.sessions = list;
                self.forget_missing();
            }
            Event::Session(session) => {
                let changed = self.session(&session.id).is_some_and(|old| old.changes != session.changes);
                // The engine counts the files only when asked.
                let ended = self.session(&session.id).is_some_and(in_turn) && !in_turn(&session);
                if changed && self.shows_tool(Tool::Changes, &session.id) || ended && self.edited(&session.id) {
                    acts.push(Act::Diffs { session: session.id.clone() });
                }
                if in_turn(&session) && !self.session(&session.id).is_some_and(in_turn) {
                    self.begin(&session.id, self.now_ms);
                }
                match self.sessions.iter_mut().find(|s| s.id == session.id) {
                    Some(old) => *old = session,
                    None => {
                        self.awaited.take_if(|id| *id == session.id);
                        self.sessions.push(session);
                    }
                }
            }
            Event::Gone(id) => {
                self.awaited.take_if(|a| *a == id);
                self.sessions.retain(|s| s.id != id);
                self.forget_missing();
            }
            Event::Asks(list) => self.asks = list,
            Event::Computers(list) => self.computers = list,
            Event::Models { list, pick } => {
                self.models = list;
                self.pick = pick.or(self.pick.take());
            }
            Event::Chat { session, at, blocks } => self.chat(session, at, blocks),
            Event::Text { session, at, more } => {
                self.stamp += 1;
                let talk = self.talks.entry(session).or_default();
                if let Some(Block::Work { text, .. } | Block::Say { text, .. }) = talk.blocks.get_mut(at) {
                    text.push_str(&more);
                    talk.stamps[at] = self.stamp;
                }
            }
            Event::Plan { session, phases } => self.talks.entry(session).or_default().plan = phases,
            Event::Agents { session, list } => self.talks.entry(session).or_default().agents = list,
            Event::Memory { session, used, limit, parts } => {
                self.talks.entry(session).or_default().memory = Some(Memory { used, limit, parts });
            }
            Event::Usage { session, read, written, usd, plan } => {
                self.talks.entry(session).or_default().usage = Some(Usage { read, written, usd, plan });
            }
            Event::Pace { session, kind, amount } => {
                let coming = &mut self.talks.entry(session).or_default().coming;
                // Another kind of work changes the marks too.
                if coming.map(|c| c.0) != Some(kind) {
                    self.dirty = Dirty::ALL;
                }
                *coming = Some((kind, coming.map_or(0, |c| c.1).saturating_add(amount)));
            }
            Event::Pick { session, pick } => _ = self.picks.insert(session, pick),
            Event::Started { session, .. } => self.started(session),
            Event::Diffs { session, files } => self.talks.entry(session).or_default().diffs = Some(files),
            Event::Files { session, folder, entries } => {
                self.talks.entry(session).or_default().folders.insert(folder, entries);
            }
            Event::Term { .. } => {}
            Event::TermEnded { id } => {
                if let Some(shell) = self.shells.get_mut(&id) {
                    shell.ended = true;
                }
            }
            Event::Failed { session, why, unsent } => {
                self.failed = Some(why);
                match (session, unsent) {
                    (Some(id), Some(words)) => {
                        let draft = self.drafts.entry(id).or_default();
                        *draft = format!("{words} {draft}").trim_end().to_owned();
                    }
                    (None, _) => self.not_started(),
                    _ => {}
                }
            }
        }
        self.watch(&mut acts);
        acts
    }

    /// Closes one [`BEAT`] for the sessions on screen that work. The engine says nothing while nothing comes back, so
    /// the silence is counted here. `false` once every graph is still: the next news
    /// wakes the window by itself.
    pub fn beat(&mut self) -> bool {
        let shown: Vec<Id> = self.panes().iter().filter_map(|p| p.show.chat().cloned()).collect();
        let mut moves = false;
        for id in shown {
            let working = self.is_working(&id);
            let Some(talk) = self.talks.get_mut(&id).filter(|_| working) else { continue };
            let running = talk.running();
            let now = match &mut talk.coming {
                // Ten characters are already something, and a page at once is not a hundred times as much.
                Some((kind, amount)) if *amount > 0 => {
                    (*kind, ((1.0 + std::mem::take(amount) as f32).ln() / FULL.ln()).min(1.0))
                }
                // Many commands say nothing until they end.
                _ => running.map_or((Kind::Think, 0.0), |kind| (kind, QUIET)),
            };
            let still = |p: &(Kind, f32)| *p == now || p.1 == 0.0 && now.1 == 0.0;
            if now.1 <= QUIET
                && (now.1 == 0.0 || talk.pace.len() >= FLAT)
                && talk.pace.iter().rev().take(FLAT).all(still)
            {
                continue;
            }
            moves = true;
            talk.pace.push(now);
            // A long turn keeps its shape at half the detail.
            if talk.pace.len() > MOST_PACE {
                let mut keep = false;
                talk.pace.retain(|_| {
                    keep = !keep;
                    keep
                });
            }
        }
        moves
    }

    fn chat(&mut self, session: Id, at: usize, blocks: Vec<Block>) {
        self.stamp += 1;
        let talk = self.talks.entry(session.clone()).or_default();
        let first = talk.blocks.is_empty();
        let at = at.min(talk.blocks.len());
        if !first {
            let known = talk.blocks.len();
            for (i, block) in (at..).zip(&blocks) {
                let ended = matches!(block, Block::Ended { .. }) && talk.blocks.get(i) != Some(block);
                if ended || i >= known && matches!(block, Block::You { .. }) {
                    self.moving.insert((session.clone(), i));
                }
            }
        }
        // A block that did not change keeps its stamp, so it is not drawn again.
        talk.stamps.resize(at + blocks.len(), 0);
        for (i, block) in (at..).zip(&blocks) {
            if talk.blocks.get(i) != Some(block) {
                talk.stamps[i] = self.stamp;
            }
        }
        talk.blocks.truncate(at);
        talk.blocks.extend(blocks);
    }

    fn begin(&mut self, session: &str, at_ms: i64) {
        let talk = self.talks.entry(session.to_owned()).or_default();
        (talk.began_ms, talk.stopped, talk.usage, talk.coming) = (Some(at_ms), None, None, None);
        talk.pace.clear();
    }

    /// The page that asked for a session becomes it.
    fn started(&mut self, id: Id) {
        let mut panes = self.desks.values_mut().flat_map(|d| d.tabs.iter_mut().flatten());
        if let Some(pane) = panes.find(|p| matches!(p.show, Show::Starting { .. })) {
            pane.show = Show::Session(id.clone());
            self.last = Some(id.clone());
        }
        self.awaited = Some(id);
    }

    /// The words go back into the box they came from.
    fn not_started(&mut self) {
        for pane in self.desks.values_mut().flat_map(|d| d.tabs.iter_mut().flatten()) {
            if let Show::Starting { text } = &mut pane.show {
                self.drafts.insert(Id::new(), std::mem::take(text));
                pane.show = Show::NEW;
            }
        }
    }

    /// Panes of sessions that are gone go too.
    fn forget_missing(&mut self) {
        // A new session can be on screen before its row comes.
        self.awaited.take_if(|id| self.sessions.iter().any(|s| s.id == *id));
        let known: HashSet<&Id> = self.sessions.iter().map(|s| &s.id).chain(&self.awaited).collect();
        let gone = |show: &Show| match show {
            Show::Session(id)
            | Show::Agent { session: id, .. }
            | Show::Tool { session: Some(id), .. }
            | Show::Shell { session: id, .. } => !known.contains(id),
            _ => false,
        };
        self.away.values_mut().for_each(|panes| panes.retain(|p| !gone(&p.show)));
        for desk in self.desks.values_mut() {
            for (i, tab) in desk.tabs.iter_mut().enumerate() {
                tab.retain(|p| !gone(&p.show));
                if tab.is_empty() && i == desk.cur {
                    self.keys += 1;
                    tab.push(Pane { key: self.keys, show: Show::NEW });
                }
            }
            let before = desk.tabs[..desk.cur].iter().filter(|t| t.is_empty()).count();
            desk.cur -= before;
            desk.tabs.retain(|t| !t.is_empty());
        }
    }

    // What the person did.

    pub fn on(&mut self, input: Input) -> Vec<Act> {
        let mut acts = Vec::new();
        self.dirty = match &input {
            Input::Typed { .. }
            | Input::Fold { .. }
            | Input::Split { .. }
            | Input::Rest
            | Input::Named
            | Input::ShellAgain(_)
            | Input::Folder { .. } => Dirty { panes: true, ..self.dirty },
            Input::Move(_) | Input::Query(_) => Dirty { float: true, ..self.dirty },
            Input::Width(_) | Input::ShellSize { .. } => self.dirty,
            _ => Dirty::ALL,
        };
        match input {
            Input::Go(id) => self.go(id),
            Input::OpenTab(id) => self.add(Show::Session(id)),
            Input::Tab(i) => self.to(i),
            Input::Shut(i) => self.shut(i),
            Input::NewTab(project) => self.add(Show::New { project }),
            Input::Beside => {
                let main = self.panes()[0].key;
                if self.panes().len() > 1 {
                    // What runs in a shell goes on while it is out of sight.
                    let beside = self.panes_mut().split_off(1);
                    let shells: Vec<_> = beside.into_iter().filter(|p| p.show.shell().is_some()).collect();
                    if !shells.is_empty() {
                        self.away.entry(main).or_default().extend(shells);
                    }
                    self.make_room_back();
                } else if let Some(mut shells) = self.away.remove(&main) {
                    let room = if self.width < ROOM { 1 } else { 2 };
                    let rest = shells.split_off(room.min(shells.len()));
                    if !rest.is_empty() {
                        self.away.insert(main, rest);
                    }
                    self.panes_mut().extend(shells);
                    self.make_room();
                } else {
                    self.side(Show::NEW);
                }
            }
            Input::Side(tool) => {
                let session = self.main_session();
                let show = self.tool(tool, session);
                self.side(show);
            }
            Input::Agent { session, id } => self.side(Show::Agent { session, id }),
            Input::Here { pane, mut show } => {
                if let Show::Tool { tool, session } = show {
                    let session = session.or_else(|| self.main_session());
                    show = self.tool(tool, session);
                }
                if let Some(p) = self.panes_mut().iter_mut().find(|p| p.key == pane) {
                    p.show = show;
                    self.went = 1;
                }
            }
            Input::Close(key) => {
                if let Some(i) = self.panes().iter().position(|p| p.key == key).filter(|_| self.panes().len() > 1) {
                    self.panes_mut().remove(i);
                    self.make_room_back();
                    let main = self.panes()[0].key;
                    if let Some(shells) = self.away.remove(&key) {
                        self.away.insert(main, shells);
                    }
                }
            }
            Input::ToTab(key) => {
                if let Some(i) = self.panes().iter().position(|p| p.key == key).filter(|_| self.panes().len() > 1) {
                    let pane = self.panes_mut().remove(i);
                    self.make_room_back();
                    self.desk_mut().tabs.push(vec![pane]);
                    self.to(self.desk().tabs.len() - 1);
                }
            }
            Input::Split { x, y } => {
                let keep = |v: Option<f32>, old: f32| v.map_or(old, |v| v.clamp(0.25, 0.75));
                self.split = (keep(x, self.split.0), keep(y, self.split.1));
            }
            Input::Slim => {
                self.slim = !self.slim;
                self.auto_slim = false;
            }
            Input::Settled => self.old_open = !self.old_open,
            Input::Settle { session, on } => acts.push(Act::Settle { session, on }),
            Input::PickAnswer(text) => match self.picked.iter().position(|p| *p == text) {
                Some(i) => _ = self.picked.remove(i),
                None => self.picked.push(text),
            },
            Input::Answer { ask, text } => {
                self.picked.clear();
                if let Some(i) = self.asks.iter().position(|a| a.id == ask) {
                    let ask = self.asks.remove(i);
                    acts.push(Act::Answer { ask: ask.id, session: ask.session, text });
                }
            }
            Input::Drawer { pane, drawer } => {
                let next = Some((pane, drawer));
                self.drawer = if self.drawer == next { None } else { next };
            }
            Input::Menu { menu, pane } => {
                let open =
                    matches!(&self.float, Some(Float::Menu { menu: m, pane: p, .. }) if *m == menu && *p == pane);
                self.float = (!open).then_some(Float::Menu { menu, pane, at: 0 });
                let on = self.choices().iter().position(|c| c.on).unwrap_or(0);
                if let Some(Float::Menu { at, .. }) = &mut self.float {
                    *at = on;
                }
            }
            Input::Find(into) => {
                let open = matches!(self.float, Some(Float::Find { .. }));
                self.float = (!open).then(|| Float::Find { text: String::new(), at: 0, into });
            }
            Input::Query(words) => {
                if let Some(Float::Find { text, at, .. }) = &mut self.float {
                    *text = words;
                    *at = 0;
                }
            }
            Input::Move(by) => self.move_by(by),
            Input::Take => {
                if let Some(input) = self.taken() {
                    return self.on(input);
                }
            }
            Input::Escape => {
                if self.float.take().is_none() && self.drawer.take().is_none() {
                    self.failed = None;
                }
            }
            Input::Space(id) => {
                self.enter(id);
                self.float = None;
            }
            Input::Engine(engine) => {
                self.run.engine = engine;
                self.float = None;
                // A chosen engine cannot run another one's model.
                if let Some(engine) = &self.run.engine
                    && self.pick.as_ref().is_none_or(|p| p.provider != *engine)
                    && let Some(first) = self.models.iter().find(|m| m.provider == *engine)
                {
                    let pick = Pick { provider: first.provider.clone(), model: first.id.clone(), effort: None };
                    self.pick = Some(pick.clone());
                    acts.push(Act::Choose { session: None, pick });
                }
            }
            Input::Computer(id) => {
                self.run.computer = self.computers.iter().find(|c| c.id == id && !c.here).map(|c| c.id.clone());
                self.float = None;
            }
            Input::How(how) => {
                self.run.how = how;
                self.float = None;
            }
            Input::Choose { session, pick } => {
                match &session {
                    Some(id) => _ = self.picks.insert(id.clone(), pick.clone()),
                    None => self.pick = Some(pick.clone()),
                }
                acts.push(Act::Choose { session, pick });
            }
            Input::Attach { pane, pictures } => {
                self.float = None;
                self.attach = Some((pane, pictures));
            }
            Input::Add { pane, text } => {
                self.float = None;
                if let Some(key) = self.pane(pane).map(|p| draft_key(&p.show).clone()) {
                    self.drafts.entry(key).or_default().push_str(&text);
                }
            }
            Input::Typed { pane, text } => {
                if let Some(key) = self.pane(pane).map(|p| draft_key(&p.show).clone()) {
                    self.drafts.insert(key, text);
                }
            }
            Input::Send(pane) => self.send(pane, &mut acts),
            Input::StopAll(pane) => {
                if let Some(Show::Session(id)) = self.pane(pane).map(|p| p.show.clone())
                    && self.is_working(&id)
                {
                    let talk = self.talks.entry(id.clone()).or_default();
                    let busy = talk.agents.iter().filter(|a| a.status == Status::Working).map(|a| a.id.clone());
                    let agents: Vec<Id> = busy.collect();
                    talk.stopped = Some(agents.len());
                    acts.extend(std::iter::once(id).chain(agents).map(|session| Act::Stop { session }));
                }
            }
            Input::Effort { pane, to } => {
                let session = self.pane(pane).and_then(|p| p.show.chat()).cloned();
                let (list, now) = self.efforts(session.as_deref());
                if let Some(effort) = list.get(to).filter(|_| to != now).cloned()
                    && let Some(pick) = self.pick_for(session.as_deref()).cloned()
                {
                    self.naming = Some(pane);
                    return self.on(Input::Choose { session, pick: Pick { effort: Some(effort), ..pick } });
                }
            }
            Input::Named => self.naming = None,
            Input::Tidy(pane) => {
                self.float = None;
                if let Some(Show::Session(session)) = self.pane(pane).map(|p| p.show.clone()) {
                    acts.push(Act::Send { session, text: "/compact".into() });
                }
            }
            Input::Swap { tab, to } => self.swap_tabs(tab, to),
            Input::Drop { held, land } => self.drop_on(held, land),
            Input::Fold { session, at } => self.fold(session, at),
            Input::Folder { session, folder } => {
                let key = (session.clone(), folder.clone());
                if !self.open_folders.remove(&key) {
                    self.open_folders.insert(key);
                    acts.push(Act::Files { session, folder });
                }
            }
            Input::Switch(by) => self.switch(by),
            Input::Release => {
                if let Some(Float::Switch(key)) = self.float {
                    self.float = None;
                    if let Some(i) = self.desk().tabs.iter().position(|t| t[0].key == key) {
                        self.to(i);
                    }
                }
            }
            Input::Rest => self.moving.clear(),
            Input::Width(width) => self.width = width,
            Input::Dismiss => self.failed = None,
            Input::ShellSize { id, cols, rows } => {
                let session = self.desks.values().flat_map(|d| d.tabs.iter().flatten()).find_map(|p| match &p.show {
                    Show::Shell { session, id: i } if *i == id => Some(session.clone()),
                    _ => None,
                });
                if let Some(shell) = self.shells.get_mut(&id).filter(|s| !s.ended)
                    && let Some(session) = session
                {
                    acts.push(if std::mem::replace(&mut shell.open, true) {
                        Act::TermSize { id, cols, rows }
                    } else {
                        Act::TermOpen { id, session, cols, rows }
                    });
                }
            }
            Input::Again(session) => {
                let said = self.talk(&session).and_then(|t| {
                    t.blocks.iter().rev().find_map(|b| match b {
                        Block::You { text, queued: false } => Some(text.clone()),
                        _ => None,
                    })
                });
                if let Some(text) = said {
                    acts.push(Act::Send { session, text });
                }
            }
            Input::ShellAgain(id) => {
                let key = |p: &Pane| p.show.shell() == Some(&id);
                if let Some(Show::Shell { session, .. }) = self.panes().iter().find(|p| key(p)).map(|p| p.show.clone())
                {
                    let show = self.tool(Tool::Terminal, Some(session));
                    if let Some(pane) = self.panes_mut().iter_mut().find(|p| key(p)) {
                        pane.show = show;
                    }
                }
            }
        }
        self.watch(&mut acts);
        acts
    }

    fn go(&mut self, id: Id) {
        self.float = None;
        if let Some(space) = self.project_of(&id).map(|p| p.space.clone()) {
            self.enter(space);
        }
        let shows = |p: &Pane| p.show.chat() == Some(&id);
        if let Some(i) = self.desk().tabs.iter().position(|t| t.iter().any(shows)) {
            self.to(i);
        } else if self.panes()[0].show.shell().is_some() {
            self.add(Show::Session(id.clone()));
        } else {
            let pane = self.pane_of(Show::Session(id.clone()));
            let before = self.panes()[0].key;
            if let Some(shells) = self.away.remove(&before) {
                self.away.insert(pane.key, shells);
            }
            self.panes_mut()[0] = pane;
            self.went = 1;
            self.drawer = None;
        }
        self.last = Some(id);
    }

    fn enter(&mut self, space: Id) {
        if !self.desks.contains_key(&space) {
            let first = self.pane_of(Show::NEW);
            self.desks.insert(space.clone(), Desk { tabs: vec![vec![first]], cur: 0 });
        }
        if self.space != space {
            self.space = space;
            self.drawer = None;
            self.went = 1;
        }
    }

    fn pane_of(&mut self, show: Show) -> Pane {
        self.keys += 1;
        Pane { key: self.keys, show }
    }

    fn add(&mut self, show: Show) {
        self.float = None;
        let pane = self.pane_of(show);
        self.desk_mut().tabs.push(vec![pane]);
        self.to(self.desk().tabs.len() - 1);
    }

    fn to(&mut self, i: usize) {
        self.float = None;
        let cur = self.desk().cur;
        if i == cur || i >= self.desk().tabs.len() {
            return;
        }
        self.went = if i > cur { 1 } else { -1 };
        self.desk_mut().cur = i;
        self.drawer = None;
        self.last = self.main_session().or(self.last.take());
    }

    fn shut(&mut self, i: usize) {
        let desk = self.desk_mut();
        if desk.tabs.len() < 2 || i >= desk.tabs.len() {
            return;
        }
        let shown = i == desk.cur;
        desk.tabs.remove(i);
        if desk.cur >= i && desk.cur > 0 {
            desk.cur -= 1;
        }
        if shown {
            self.went = -1;
            self.drawer = None;
            self.make_room_back();
        }
    }

    /// What a tool shows. A terminal is a new shell every time.
    fn tool(&mut self, tool: Tool, session: Option<Id>) -> Show {
        match session {
            Some(session) if tool == Tool::Terminal => {
                self.keys += 1;
                let id = format!("shell-{}", self.keys);
                self.shells.insert(id.clone(), Shell::default());
                Show::Shell { session, id }
            }
            session => Show::Tool { tool, session },
        }
    }

    /// Opens something beside the main pane: over its own kind, over an empty page, stacked under the last, or in the
    /// place of the last. Only a shell is never pushed out: then it is a tab of its own.
    fn side(&mut self, show: Show) {
        self.float = None;
        let same = |p: &Pane| match (&p.show, &show) {
            (Show::Tool { tool: a, .. }, Show::Tool { tool: b, .. }) => a == b,
            (a, b) => a == b,
        };
        let panes = self.panes();
        let beside = || panes.iter().enumerate().skip(1);
        let over = beside()
            .find(|(_, p)| same(p))
            .or_else(|| beside().find(|(_, p)| matches!(p.show, Show::New { .. })))
            .map(|(i, _)| i)
            .or_else(|| self.is_full().then(|| self.gives_way()).flatten());
        if over.is_none() && self.is_full() {
            return self.add(show);
        }
        let pane = self.pane_of(show);
        match over {
            Some(i) => self.panes_mut()[i] = pane,
            None => self.panes_mut().push(pane),
        }
        self.make_room();
    }

    /// Nothing more fits beside.
    fn is_full(&self) -> bool {
        self.panes().len() > if self.width < ROOM { 1 } else { 2 }
    }

    /// The pane beside that another may take the place of.
    fn gives_way(&self) -> Option<usize> {
        self.panes().iter().skip(1).rposition(|p| p.show.shell().is_none()).map(|i| i + 1)
    }

    /// In a small window the left side goes away for what is beside.
    fn make_room(&mut self) {
        if self.width < ROOM && self.panes().len() > 1 && !self.slim {
            self.slim = true;
            self.auto_slim = true;
        }
    }

    fn make_room_back(&mut self) {
        if self.auto_slim && self.panes().len() < 2 {
            self.slim = false;
            self.auto_slim = false;
        }
    }

    /// The session a tool opened now would be about.
    fn main_session(&self) -> Option<Id> {
        match &self.panes()[0].show {
            Show::Session(id)
            | Show::Agent { session: id, .. }
            | Show::Tool { session: Some(id), .. }
            | Show::Shell { session: id, .. } => Some(id.clone()),
            _ => self.last.clone().filter(|id| self.session(id).is_some_and(|s| self.in_space(s))),
        }
    }

    fn shows_tool(&self, tool: Tool, id: &str) -> bool {
        self.panes()
            .iter()
            .any(|p| matches!(&p.show, Show::Tool { tool: t, session: Some(s) } if *t == tool && s == id))
    }

    fn send(&mut self, key: u64, acts: &mut Vec<Act>) {
        let Some(show) = self.pane(key).map(|p| p.show.clone()) else { return };
        let text = self.draft(&show).trim().to_owned();
        if text.is_empty() {
            if let Show::Session(session) = show
                && self.is_working(&session)
            {
                acts.push(Act::Stop { session });
            }
            return;
        }
        match &show {
            Show::Session(id) => {
                if let Some(i) = self.asks.iter().position(|a| a.session == *id && a.free_text) {
                    let ask = self.asks.remove(i);
                    acts.push(Act::Answer { ask: ask.id, session: ask.session, text });
                } else {
                    acts.push(Act::Send { session: id.clone(), text });
                }
            }
            Show::New { project } => {
                let Some(project) = self.target(project.as_deref()).map(|p| p.id.clone()) else {
                    self.failed = Some("Add a project first, so there is a folder to work in.".into());
                    return;
                };
                let how = self.run.how;
                acts.push(Act::Start {
                    project,
                    text: text.clone(),
                    pick: self.pick.clone(),
                    computer: self.run.computer.clone(),
                    how,
                });
                if how == How::Background {
                    self.leave(key);
                } else if let Some(p) = self.panes_mut().iter_mut().find(|p| p.key == key) {
                    p.show = Show::Starting { text };
                }
            }
            _ => return,
        }
        self.drafts.remove(draft_key(&show));
    }

    /// A page that did its work goes away: the pane, else its tab, else it stays empty.
    fn leave(&mut self, key: u64) {
        if self.panes().len() > 1 {
            self.panes_mut().retain(|p| p.key != key);
            self.make_room_back();
        } else {
            self.shut(self.desk().cur);
        }
    }

    fn fold(&mut self, session: Id, at: usize) {
        let key = (session, at);
        if matches!(self.talks.get(&key.0).and_then(|t| t.blocks.get(at)), Some(Block::Ended { .. })) {
            self.moving.insert(key.clone());
        }
        if !self.unfolded.remove(&key) {
            self.unfolded.insert(key);
        }
    }

    fn switch(&mut self, by: isize) {
        let (len, cur) = (self.desk().tabs.len(), self.desk().cur);
        if len < 2 {
            return;
        }
        let lit = |key| self.desk().tabs.iter().position(|t| t[0].key == key);
        let from = if let Some(Float::Switch(key)) = self.float { lit(key).unwrap_or(cur) } else { cur };
        self.float = Some(Float::Switch(self.desk().tabs[wrap(from, by, len)][0].key));
    }

    /// Asks to hear about the sessions on screen, and no longer about the others.
    fn watch(&mut self, acts: &mut Vec<Act>) {
        let owner = |key: u64| self.pane(key).is_some();
        let lost = match &self.float {
            Some(Float::Menu { menu, pane, .. }) => *menu != Menu::Space && !owner(*pane),
            Some(Float::Find { into: Some(pane), .. }) => !owner(*pane),
            Some(Float::Switch(key)) => !self.desk().tabs.iter().any(|t| t[0].key == *key),
            _ => false,
        };
        if lost {
            self.float = None;
            self.dirty.float = true;
        }
        let mut want = HashSet::new();
        for pane in self.desks.values().flat_map(|d| d.tabs.iter().flatten()) {
            match &pane.show {
                Show::Session(id) | Show::Tool { session: Some(id), .. } => _ = want.insert(id.clone()),
                Show::Agent { session, id } => want.extend([session.clone(), id.clone()]),
                _ => {}
            }
        }
        let mut told: Vec<_> = self.watching.symmetric_difference(&want).cloned().collect();
        told.sort();
        acts.extend(told.into_iter().map(|id| Act::Watch { on: want.contains(&id), session: id }));
        let tools: HashSet<_> = self
            .panes()
            .iter()
            .filter_map(|p| match &p.show {
                Show::Tool { tool: tool @ (Tool::Changes | Tool::Files), session: Some(id) } => {
                    Some((*tool, id.clone()))
                }
                _ => None,
            })
            .collect();
        for (tool, session) in tools.difference(&self.asked).cloned() {
            acts.push(match tool {
                Tool::Files => Act::Files { session, folder: String::new() },
                _ => Act::Diffs { session },
            });
        }
        self.asked = tools;
        self.watching = want;
        self.away.retain(|main, _| self.desks.values().flat_map(|d| &d.tabs).any(|t| t.iter().any(|p| p.key == *main)));
        let shown = self.desks.values().flat_map(|d| d.tabs.iter().flatten()).chain(self.away.values().flatten());
        let shown: HashSet<&Id> = shown.filter_map(|p| p.show.shell()).collect();
        self.shells.retain(|id, shell| {
            let stays = shown.contains(id);
            if !stays && shell.open && !shell.ended {
                acts.push(Act::TermClose { id: id.clone() });
            }
            stays
        });
    }
}

/// The box a pane's words are kept under.
fn draft_key(show: &Show) -> &Id {
    static NEW: Id = Id::new();
    match show {
        Show::Session(id) => id,
        _ => &NEW,
    }
}

/// The live line of a chat: the call being made, else that it thinks.
pub fn working_on(title: &str, text: &str, calls: &[Call]) -> String {
    match calls.last().filter(|c| c.took_ms.is_none()) {
        Some(call) => format!("{} {}", doing(call.kind), call.target),
        // A title comes from the thought itself, which is open right below while it is live.
        None if text.is_empty() && !title.is_empty() => title.into(),
        None => doing(Kind::Think).into(),
    }
}

/// A turn that waits for an answer is still the same turn.
fn in_turn(session: &Session) -> bool {
    matches!(session.status, Status::Working | Status::Asks)
}

fn doing(kind: Kind) -> &'static str {
    match kind {
        Kind::Think => "Thinking",
        Kind::Read => "Reading",
        Kind::Edit => "Changing",
        Kind::Run => "Running",
    }
}

fn wrap(at: usize, by: isize, len: usize) -> usize {
    (at as isize + by).rem_euclid(len as isize) as usize
}

fn short(text: &str) -> String {
    if text.chars().count() <= 20 {
        return text.into();
    }
    format!("{}…", text.chars().take(20).collect::<String>().trim_end())
}

pub fn tool_name(tool: Tool) -> &'static str {
    match tool {
        Tool::Browser => "Browser",
        Tool::Terminal => "Terminal",
        Tool::Files => "Files",
        Tool::Changes => "Changes",
        Tool::Plan => "Plan",
    }
}
