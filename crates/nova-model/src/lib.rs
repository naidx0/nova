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
    /// How many files, when that has been counted.
    pub files: Option<u32>,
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
    /// The kind of work `now` is, while it works.
    pub kind: Option<Kind>,
    /// When the turn that runs now began, one that waits for an answer included.
    pub began_ms: Option<i64>,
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

/// Which question it is. No two are equal, not even across a restart of the engine, so an answer can only reach the
/// question it was given to.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct AskId {
    /// The start of the engine it was asked in.
    pub engine: Id,
    /// The session whose agent asks.
    pub session: Id,
    pub request: Id,
    /// Which question of the request it is, from 0.
    pub part: u32,
}

/// A question only the person can answer.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ask {
    pub id: AskId,
    /// Where it belongs in the list: the session that asks, or the one that sent the asking agent out.
    pub session: Id,
    /// Who asks, when that is not `session` itself or `session` is not in the list.
    pub from: Option<String>,
    /// The question in one line.
    pub text: String,
    /// All of what a yes would run, or more about the question. Empty when `text` says it all.
    pub full: String,
    pub want: Want,
    /// How many questions the request has. They are asked one after another.
    pub parts: u32,
    /// `Reply::Refuse` answers it too.
    pub refuse: bool,
    /// A refusal may say why.
    pub reason: bool,
    /// Its answer is on its way. It takes no other until the engine has said what became of it.
    pub sending: bool,
}

/// What answers a question.
#[derive(Clone, Debug, PartialEq)]
pub enum Want {
    /// Leave to do one thing. Only `Reply::Allow` gives it, or `Reply::AllowAlways` where `always` is set. `once`: why a
    /// yes covers this one time.
    Permission { always: bool, once: Option<String> },
    /// One of `options`, or several when `many`. `own`: or words of the person's own. Without options, only words.
    Choice {
        options: Vec<String>,
        many: bool,
        own: bool,
    },
    /// Nova cannot show it. It can only be refused.
    Hidden,
}

impl Default for Want {
    fn default() -> Want {
        Want::Choice {
            options: Vec::new(),
            many: false,
            own: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Reply {
    /// This one time.
    Allow,
    AllowAlways,
    /// The reason goes to the agent. It may be empty.
    Refuse(String),
    /// Options of the question, as they were given.
    Picks(Vec<String>),
    /// The person's own words. Never permission.
    Words(String),
}

/// Work to begin.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Start {
    /// The window's own name for this start, and a new one each time. What comes of it carries it.
    pub id: Id,
    pub project: Id,
    pub text: String,
    /// `None`: what new work runs on.
    pub pick: Option<Pick>,
    /// `None`: this computer.
    pub computer: Option<Id>,
    pub how: How,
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

/// What work is made of. Searching, opening and fetching are `Read`; a tool nobody knows is `Run`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Kind {
    Think,
    Read,
    Edit,
    #[default]
    Run,
    /// A question to the person. The call's target is the question.
    Ask,
}

/// One thing an agent did with a tool.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Call {
    pub kind: Kind,
    /// A path below the session's folder, a command, or what was searched for. Short.
    pub target: String,
    /// What came of it in a few words, such as `+9 -9` or `48 passed`: never what a file holds. Empty when it is not
    /// known. It may come a moment after the call ended.
    pub result: String,
    pub at_ms: i64,
    /// `None` while it runs, and when nobody said how long it took.
    pub took_ms: Option<u64>,
    pub running: bool,
    pub failed: bool,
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
        calls: Vec<Call>,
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
    /// Something went wrong, in plain words. `signed_out`: the engine that has to be signed in again (`Act::SignIn`)
    /// before the words can be sent once more. It may come a moment after the text.
    Problem {
        text: String,
        signed_out: Option<Id>,
    },
}

/// An AI tool that can run sessions on this computer: Claude Code, Codex and the like.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Engine {
    /// What `Pick::provider` calls it.
    pub id: Id,
    pub name: String,
    pub version: Option<String>,
    pub state: EngineState,
    /// The person lets Nova use it.
    pub on: bool,
    pub sign_in: SignInWay,
    pub install: Install,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum EngineState {
    #[default]
    Checking,
    Missing,
    /// `how` in its own words when it says: "Max plan", "API key".
    SignedIn {
        how: Option<String>,
    },
    SignedOut,
    /// The check did not work, or could not tell. In plain words.
    Unsure(String),
}

/// How a person signs in to an engine.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SignInWay {
    /// `Act::SignIn` runs the engine's own sign-in, step by step.
    Here,
    /// In a terminal, by the person. Then `Act::Engines` checks again.
    #[default]
    Terminal,
}

/// How an engine that is missing gets here.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Install {
    /// By the person, from its maker's page.
    #[default]
    Own,
    /// With this command of its maker's, which the person runs.
    Command(String),
    /// `Act::Install` does it.
    Here,
}

/// Where a sign-in stands. The page to open is the engine maker's own.
#[derive(Clone, Debug, PartialEq)]
pub enum SignIn {
    Starting,
    /// It opens the browser by itself; `url` is for when it cannot.
    Browser {
        url: String,
    },
    /// Open `url` and type `code` there.
    Code {
        url: String,
        code: String,
    },
    /// The page shows a code: `Act::SignInCode` takes it.
    Paste {
        url: String,
    },
    Checking,
    /// Already signed in on this computer as `name`. `Act::EnginesOn` uses that, `Act::SignIn` with `other` does not.
    Already {
        name: String,
    },
    Done {
        plan: Option<String>,
    },
    Failed(String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Installing {
    /// `total` is `None` while it is not known.
    Loading {
        bytes: u64,
        total: Option<u64>,
    },
    Unpacking,
    Done,
    Failed(String),
}

/// What came of asking for a project.
#[derive(Clone, Debug, PartialEq)]
pub enum Opened {
    /// It is in the next `Event::Projects`. `note`: something about it did not work, in plain words.
    Ready {
        project: Id,
        note: Option<String>,
    },
    Failed(String),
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
    /// The agent's own program in a terminal, in the project's folder on this computer and on the person's own sign-in.
    /// It takes neither words nor a model: `Event::StartedIn` gives the start back so the window can offer the words.
    Terminal,
    /// The same as a chat, only nobody watches it: the engine runs either way.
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
    /// What one session runs on: its next message goes to this model.
    Pick {
        session: Id,
        pick: Pick,
    },
    /// The engines on this computer, and Claude Code and Codex even when they are not. It comes once each is known to be
    /// here, then again as each check answers.
    Engines(Vec<Engine>),
    SignIn {
        engine: Id,
        step: SignIn,
    },
    Install {
        engine: Id,
        step: Installing,
    },
    /// Folders the engines worked in before, the newest first.
    FoldersBefore(Vec<String>),
    /// The answer to `Act::Open`, `Act::Clone` and `Act::NewProject`, with the id it was given.
    Opened {
        id: Id,
        what: Opened,
    },
    /// `Act::Start` worked: this is the new session. Its row may come a moment later.
    Started {
        start: Start,
        session: Id,
    },
    /// `Act::Start` opened the agent's program in a terminal named by the start's `id`. It is not a session: Nova hears
    /// only what the terminal shows. Say its size with `Act::TermSize`.
    StartedIn {
        start: Start,
    },
    /// `Act::Start` did not work, with all it was given. `maybe`: the engine may have begun it all the same.
    NotStarted {
        start: Start,
        why: String,
        maybe: bool,
    },
    /// An answer that did not reach its question, given back. It went to no other question.
    Unanswered {
        ask: AskId,
        reply: Reply,
        why: String,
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
    /// More of this chat lies before its first block, or none does. `Act::Earlier` brings it.
    Earlier {
        session: Id,
        more: bool,
    },
    /// How full the model's memory is, in tokens. A `limit` of 0: it is not known. `parts` names what fills it, and is empty when that is not known.
    Memory {
        session: Id,
        used: u64,
        limit: u64,
        parts: Vec<(String, u64)>,
    },
    /// Characters of words or tool output that came back since the last one of this session and kind, at most five
    /// times a second. None comes while nothing does.
    Pace {
        session: Id,
        kind: Kind,
        amount: u32,
    },
    /// Tokens of the newest turn so far, for a watched session: none yet when a turn begins. `usd` is `None` when the cost is not known. `plan`: the
    /// turn runs on the person's own plan, so `usd` is what it would have cost, not a bill.
    Usage {
        session: Id,
        read: u64,
        written: u64,
        usd: Option<f64>,
        plan: bool,
    },
    /// What a session changed. It comes twice: names and counts at once, then the lines too.
    Diffs {
        session: Id,
        files: Vec<FileDiff>,
    },
    /// What is in one folder, folders first: each name, and whether it is a folder. `folder` is below the session's
    /// own, with `/` between names; empty is the top.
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
        /// The session it was about, when it was about one.
        session: Option<Id>,
        why: String,
        /// The person's words that did not go out, to put back in the chat box.
        unsent: Option<String>,
    },
}

/// From the window to the engine. Sent and forgotten: the answer is an `Event`.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    /// Looks for the engines and checks each one's sign-in. `again` also reads anew where programs are found, for a tool
    /// installed since Nova started.
    Engines {
        again: bool,
    },
    /// Lets Nova use these, on the sign-in each already has on this computer.
    EnginesOn(Vec<Id>),
    /// `other`: as somebody else than who is signed in now.
    SignIn {
        engine: Id,
        other: bool,
    },
    SignInCode {
        engine: Id,
        code: String,
    },
    /// No step of that sign-in comes after this.
    SignInStop {
        engine: Id,
    },
    Install {
        engine: Id,
    },
    FoldersBefore,
    /// Makes a folder on this computer a project. `id` is the window's own.
    Open {
        id: Id,
        folder: String,
    },
    /// `from`: an address, or owner/name on GitHub. It goes in a new folder inside `into`.
    Clone {
        id: Id,
        from: String,
        into: String,
    },
    /// A new folder `name` inside `into`, under git.
    NewProject {
        id: Id,
        name: String,
        into: String,
    },
    /// Start or stop hearing about one session's chat, plan, agents and memory. Everything about it is said anew when
    /// that starts. Said again of a session already watched, it is the one the person looks at now: of the sessions on
    /// other computers only the last two come live.
    Watch {
        session: Id,
        on: bool,
    },
    /// More of a chat from before its first block. The whole chat comes again, longer at its start.
    Earlier {
        session: Id,
    },
    Start(Start),
    Send {
        session: Id,
        text: String,
    },
    Stop {
        session: Id,
    },
    /// The answer to one question of the last `Event::Asks`. One that does not fit it, or whose question is gone, comes
    /// back as `Event::Unanswered`.
    Answer {
        ask: AskId,
        reply: Reply,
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
    /// Opens a shell in the session's folder. `id` is the window's own and must be new.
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
