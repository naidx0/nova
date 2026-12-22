//! What the window shows and what it can ask for. The link fills it and the window draws it; nothing here knows of either.

/// Ids are the engine's own strings.
pub type Id = String;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Space {
    pub id: Id,
    pub name: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Project {
    pub id: Id,
    pub space: Id,
    pub name: String,
    pub folder: String,
    pub branch: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Status {
    #[default]
    Idle,
    Queued,
    Working,
    Asks,
    Done,
    Stopped,
    Failed,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Changes {
    pub files: u32,
    pub added: u32,
    pub removed: u32,
}

/// One piece of work: a chat with an agent in a project's folder.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Session {
    pub id: Id,
    pub project: Id,
    pub title: String,
    pub status: Status,
    /// What it is doing, or what came of it.
    pub now: String,
    pub settled: bool,
    /// The computer it runs on; `None` is this one.
    pub computer: Option<Id>,
    pub changes: Option<Changes>,
    /// Steps done and steps in all, when it has a plan.
    pub steps: Option<(u32, u32)>,
    pub agents: u32,
    pub last_at_ms: i64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Step {
    #[default]
    Todo,
    Now,
    Done,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Phase {
    pub name: String,
    pub steps: Vec<(String, Step)>,
}

/// An agent another session sent out.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Agent {
    pub id: Id,
    pub name: String,
    pub status: Status,
    pub now: String,
    pub started_at_ms: Option<i64>,
}

/// A question only the person can answer.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ask {
    pub id: Id,
    pub session: Id,
    pub text: String,
    pub options: Vec<String>,
    pub free_text: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Same,
    Added,
    Removed,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub number: Option<u32>,
    pub side: Side,
    pub text: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FileDiff {
    pub path: String,
    pub added: u32,
    pub removed: u32,
    pub lines: Vec<Line>,
}

/// One thing in a chat, top to bottom.
#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    You {
        text: String,
        queued: bool,
    },
    /// Thinking or a group of tool calls. `title` names it in one line; `text` is the thought; `calls` are the tools.
    Work {
        title: String,
        text: String,
        calls: Vec<String>,
        done: bool,
    },
    /// What the agent says, as Markdown.
    Say {
        text: String,
        done: bool,
    },
    Diff(FileDiff),
    /// A turn ended: its work folds under this line.
    Ended {
        took_ms: u64,
        status: Status,
    },
    /// Something went wrong, in plain words.
    Problem {
        text: String,
    },
}

/// A model the person can pick, with where it sits on the small chart (0 to 1) when that is known.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Model {
    pub provider: Id,
    pub id: Id,
    pub name: String,
    pub efforts: Vec<String>,
    pub smart: Option<f32>,
    pub cost: Option<f32>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pick {
    pub provider: Id,
    pub model: Id,
    pub effort: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Computer {
    pub id: Id,
    pub name: String,
    pub here: bool,
    pub online: bool,
    pub why: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum How {
    #[default]
    Chat,
    Terminal,
    Background,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Link {
    Starting,
    Ready,
    Lost { why: String, retry_in_ms: u64 },
}

/// What a pane beside a session can show.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tool {
    Browser,
    Terminal,
    Files,
    Changes,
    Plan,
}

/// From the engine to the window. A whole value replaces the one before it.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Link(Link),
    Spaces(Vec<Space>),
    Projects(Vec<Project>),
    Sessions(Vec<Session>),
    Session(Session),
    Gone(Id),
    Asks(Vec<Ask>),
    Computers(Vec<Computer>),
    Models {
        list: Vec<Model>,
        pick: Option<Pick>,
    },
    /// The chat from its start or from `at`, replacing what was there from that index on.
    Chat {
        session: Id,
        at: usize,
        blocks: Vec<Block>,
    },
    /// More words for the block at `at`: a `Work` block's thought or a `Say` block's text.
    Text {
        session: Id,
        at: usize,
        more: String,
    },
    Plan {
        session: Id,
        phases: Vec<Phase>,
    },
    Agents {
        session: Id,
        list: Vec<Agent>,
    },
    /// How full the model's memory is, 0 to 1.
    Memory {
        session: Id,
        used: f32,
    },
    Diffs {
        session: Id,
        files: Vec<FileDiff>,
    },
    Files {
        session: Id,
        folder: String,
        entries: Vec<(String, bool)>,
    },
    Term {
        id: Id,
        bytes: Vec<u8>,
    },
    TermEnded {
        id: Id,
    },
    /// An act that did not work, in plain words.
    Failed {
        why: String,
    },
}

/// From the window to the engine. Sent and forgotten: the answer is an `Event`.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    /// Start or stop hearing about one session's chat, plan, agents and memory.
    Watch {
        session: Id,
        on: bool,
    },
    Start {
        project: Id,
        text: String,
        pick: Option<Pick>,
        computer: Option<Id>,
        how: How,
    },
    Send {
        session: Id,
        text: String,
    },
    Stop {
        session: Id,
    },
    Answer {
        ask: Id,
        session: Id,
        text: String,
    },
    Settle {
        session: Id,
        on: bool,
    },
    Rename {
        session: Id,
        title: String,
    },
    Choose {
        session: Option<Id>,
        pick: Pick,
    },
    Diffs {
        session: Id,
    },
    Files {
        session: Id,
        folder: String,
    },
    TermOpen {
        id: Id,
        session: Id,
        cols: u16,
        rows: u16,
    },
    TermWrite {
        id: Id,
        bytes: Vec<u8>,
    },
    TermSize {
        id: Id,
        cols: u16,
        rows: u16,
    },
    TermClose {
        id: Id,
    },
}
