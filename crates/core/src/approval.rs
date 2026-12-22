//! Permission modes and the approval broker.
//!
//! Every tool call an agent wants to make is classified, then the current mode decides:
//! allow now, deny, or ask the human. Asks go out on one channel (the UI shows an inline
//! Allow / Reject / Always allow card) and the agent blocks until the answer comes back.
//!
//! Two transports reach the broker:
//! * Claude Code headless: `--permission-prompt-tool mcp__seq__approve`. Claude spawns
//!   `seqd mcp-approve --socket <path> --run <id>`, a tiny stdio MCP server
//!   ([`serve_mcp_stdio`]) that forwards each call over a Unix socket to [`ApprovalHub::listen`].
//! * Codex app-server: approval requests are JSON-RPC requests on the child's stdout; the
//!   runner answers them on stdin (see `runner.rs`).
use crate::event::AgentEvent;
use crate::profiles::effective_mode;
use crate::refusal::{Forbidden, Refusal};
use crate::sync::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::num::NonZeroU64;
use std::sync::Arc;
use tokio::io::AsyncWriteExt;
use tokio::sync::{mpsc, oneshot};

use crate::asks::{label_for, ApprovalRequest};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    /// Ask before anything that is not read-only: the floor a workspace ceiling or a friend's run holds to, never offered.
    Ask,
    /// Accept edits: reads and edits inside the run's folder run; every command, network call and edit anywhere else asks.
    Edits,
    /// Reads, edits inside the run's folder and known-safe commands run; network, unknown commands, destructive actions
    /// and edits anywhere else ask.
    #[default]
    Auto,
    /// Full access, in any run of the person's own (one they are at, a routine, a run nobody is at): every classified call
    /// runs at once — a delete, a push, a send — no card, no second pass, and a Pilot's `ask_before` words and the
    /// guardrails do not apply. A team workspace's policy below Skip caps it; what is denied stays denied (a setup or
    /// workspace tool list, a read-only Pilot). A run another machine started keeps the floor: a destructive call still
    /// asks, the person's own data is never written, and no "Always allow" rule answers.
    Skip,
}

impl Mode {
    /// How much a mode lets run unasked, lowest first: a ceiling keeps the lower of two.
    pub fn rank(self) -> u8 {
        match self {
            Mode::Ask => 0,
            Mode::Edits => 1,
            Mode::Auto => 2,
            Mode::Skip => 3,
        }
    }

    pub fn next(self) -> Mode {
        match self {
            Mode::Ask | Mode::Skip => Mode::Edits,
            Mode::Edits => Mode::Auto,
            Mode::Auto => Mode::Skip,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Decision {
    Allow,
    AllowAlways,
    Deny,
}

impl Decision {
    pub fn allowed(self) -> bool {
        self != Decision::Deny
    }
}

/// A bare decision carries no refusal message; the deny paths that know theirs send it.
impl From<Decision> for (Decision, Option<String>) {
    fn from(d: Decision) -> Self {
        (d, None)
    }
}

/// What Auto asks before, in one sentence: every class [`policy`] asks about in Auto, and an edit outside the run's
/// folder. The app and the docs say it wherever Auto is described; `auto_asks_names_what_auto_asks_before` keeps it true.
pub const AUTO_ASKS: &str = "Auto asks before it deletes, pushes, publishes, sends email, goes online, runs a command it does not know, calls a connector, edits outside the folder or uses your screen.";

/// The harness tool an agent calls to ask for `browser` or `computer`, which stay out of its tool list until the person
/// switches them on (Settings) or says yes to this ([`ApprovalHub::request_tools`]). It asks in every mode but an
/// attended Skip, which grants it at once, and a yes is never a rule.
pub const REQUEST_TOOLS: &str = "request_tools";

/// The computer-use tool: one tool with an `action` enum, served by the `seq` server (Claude sees `mcp__seq__computer`).
pub const COMPUTER_TOOL: &str = "computer";

/// The harness's own ask before a run someone else started (a friend's or guest's prompt, a paired computer) writes to
/// its channel's coding threads: `{action, thread_id?, title, prompt?, archived?}`, the action one of message,
/// stop, archive, rename, settle, handoff, delegate, commit, merge or discard. Judged destructive, so that run asks the owner in every mode; the
/// owner's own run is never asked.
pub const THREAD_TOOL: &str = "thread";

/// The `seq` harness calls the harness asks the owner about itself when a run someone else started makes them
/// ([`THREAD_TOOL`]). The agent CLI's own check of such a call lets it through for that run, so the owner sees one card,
/// the one that names the thread.
pub fn harness_asks_owner(tool: &str, input: &Value) -> bool {
    let action = input.get("action").and_then(Value::as_str).map(str::trim);
    match tool.strip_prefix("mcp__seq__") {
        Some("thread") => matches!(
            action,
            Some("message" | "stop" | "archive" | "rename" | "settle")
        ),
        Some("thread_message" | "thread_archive" | "handoff" | "delegate") => true,
        Some("worktree") => matches!(action, Some("commit" | "merge" | "discard")),
        _ => false,
    }
}

/// The one name in a setup list whose lists share no tool: no real tool has it, so it allows nothing.
pub const NO_TOOL: &str = "(no tool)";

/// True for the computer-use tool under any server prefix (`computer`, `mcp__seq__computer`). A tool of another
/// server with the same name is classed the same way: that only ever asks more.
pub(crate) fn is_computer_tool(tool: &str) -> bool {
    tool.rsplit("__")
        .next()
        .is_some_and(|t| t.eq_ignore_ascii_case(COMPUTER_TOOL))
}

/// The app a `computer` call targets, the key a grant is stored under: its exe, else its app name (lower case). When the
/// harness resolved the window, `target` also carries the exe's `publisher` and `product` (its version information),
/// and the key is all three (`microsoft corporation/notepad/notepad.exe`): a renamed exe from someone else is a new app.
/// `None` (no target named) can never be granted, so every such call asks.
pub fn computer_app(input: &Value) -> Option<String> {
    let t = input.get("target");
    let field = |k: &str| {
        t.and_then(|t| t.get(k))
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or_default()
            .to_lowercase()
    };
    let exe = field("exe");
    if !exe.is_empty()
        && (t.is_some_and(|t| t.get("publisher").is_some() || t.get("product").is_some()))
    {
        return Some(format!("{}/{}/{exe}", field("publisher"), field("product")));
    }
    [
        t.and_then(|t| t.get("exe")),
        t.and_then(|t| t.get("app")),
        input.get("exe"),
        input.get("app"),
    ]
    .into_iter()
    .flatten()
    .find_map(|v| v.as_str().map(str::trim).filter(|s| !s.is_empty()))
    .map(str::to_lowercase)
}

const TEAM: &str = "mcp__seq__team";

/// An agent's own file-editing tool (Claude's, Codex's file change), whose call names the paths it writes ([`crate::asks::edit_paths`]).
pub(crate) fn is_edit_tool(tool: &str) -> bool {
    matches!(
        tool,
        "Edit" | "Write" | "MultiEdit" | "NotebookEdit" | "fileChange" | "applyPatch"
    )
}

struct AskCleanup<'a> {
    hub: &'a ApprovalHub,
    id: &'a str,
    rx: oneshot::Receiver<Answer>,
    held: bool,
    once: bool,
    sinks: Vec<mpsc::Sender<AgentEvent>>,
    resolved: Option<Decision>,
    delivered: usize,
}

enum QuestionPhase {
    Waiting(oneshot::Sender<Answer>),
    Interrupted,
}

struct Question {
    request: ApprovalRequest,
    deadline: Option<tokio::time::Instant>,
    control: bool,
    phase: QuestionPhase,
    /// Why its yes covers this call only (`None`: an "Always allow" keeps a rule).
    once: Option<&'static str>,
}

enum RequestSource {
    Driver,
    Connector,
    Other,
}

struct Answer {
    decision: Decision,
    timed_out: bool,
    interrupted: bool,
    reply: Option<String>,
}

impl Answer {
    fn denied(timed_out: bool) -> Self {
        Self {
            decision: Decision::Deny,
            timed_out,
            interrupted: false,
            reply: None,
        }
    }
}

impl Drop for AskCleanup<'_> {
    fn drop(&mut self) {
        self.hub.withdraw(self);
    }
}

/// What an agent is told when a call it asked for is denied because nobody answered ([`ApprovalHub::request_why`]): a
/// walk-away run or an automation has nobody to approve it, and a bare "rejected" made the agent stop and ask what was
/// objected to. Sent only with that denial (Claude's permission answer), never in a prompt or a tool list.
pub const NOBODY_TO_ASK: &str = "Nobody can approve this now, so it did not run. Make file changes inside the \
project with your Edit or Write tools, run tests with the project's own test command, and carry on with the task.";

/// What a run outside a coding thread is told when its agent asks to change files or run a command ([`WRITE_ASKS`]).
pub const ONLY_READS: &str =
    "This chat only reads, so it did not run: hand the change to a coding thread with the \
delegate tool.";

/// What a Leave this plan turn is told when its agent asks for anything but a read ([`READ_ASKS`]).
pub const PLAN_ONLY_READS: &str =
    "This is the plan, which only reads, so it did not run: the build starts once the \
person says yes. Write the plan.";

/// The asks that change files or run a command, case aside: an ACP agent's permission kinds, Claude's tool names and
/// Codex's. A run outside a coding thread is refused them by the hub ([`ApprovalHub::request_why`]), and a setup list
/// naming one runs Codex outside its read-only sandbox (`seq_providers::codex`): one list for both.
pub const WRITE_ASKS: &[&str] = &[
    "edit",
    "delete",
    "move",
    "execute",
    "write",
    "multiedit",
    "notebookedit",
    "bash",
    "powershell",
    "pwsh",
    "shell",
    "exec",
    "local_shell",
    "apply_patch",
];

/// The asks that only read, case aside: ACP's read kinds and the agents' read tools. A read only run (a read only Pilot,
/// a plan turn) is allowed these and refused every other ask, an unknown one included ([`ApprovalHub::request_why`]),
/// and a persona reviewer lists only these (`profiles::parse`).
pub const READ_ASKS: &[&str] = &[
    "read",
    "search",
    "fetch",
    "think",
    "grep",
    "glob",
    "ls",
    "notebookread",
    "webfetch",
    "websearch",
];

/// Whether `tool` is a read ([`READ_ASKS`]), case aside.
pub fn is_read_ask(tool: &str) -> bool {
    READ_ASKS
        .iter()
        .any(|r| r.eq_ignore_ascii_case(tool.trim()))
}

/// The name an ACP permission ask takes when nothing in it classifies it — an `other` or missing kind with no
/// bound call to name it (`seq_providers::acp`). It is no tool's name: a read only run refuses it like every
/// name that is not a read, and a run outside a coding thread refuses it like a write ask — an ask that cannot
/// be classified fails closed.
pub const UNCLASSIFIED_ASK: &str = "action";

/// The `seq` tools whose every call writes (`Caps::read_only` drops them from the listing and refuses the call);
/// `browser_*` is refused the same way by its prefix. The tools that also read stay listed and refuse their write
/// `action`s in [`seq_call_read`].
pub const SEQ_ONLY_WRITES: &[&str] = &[
    "bot_create",
    "computer",
    "handoff",
    "memory_write",
    "request_tools",
    "thread_archive",
    "worktree",
];

/// Whether a `seq` call is one a read only run may make: every read, the run's own output (`show`, `artifact`,
/// `workspace`, `chats`, `query_user_brain`, `corpus`, `repo`) and delegation to a child that inherits read only
/// (`delegate`, `await`, `thread_message`). Anything else — a shared memory write, a worktree write, a board write,
/// a handoff, the browser or screen, a name nothing serves — is refused. `input` decides the tools that both read
/// and write, and an action the match does not name is refused, so a tool that grows a write stays refused. The
/// hub's `mcp__seq__` carve-out and the server's own `call_tool` share this one boundary.
pub fn seq_call_read(tool: &str, input: &Value) -> bool {
    let name = tool.strip_prefix("mcp__seq__").unwrap_or(tool);
    if name.starts_with("browser_") || SEQ_ONLY_WRITES.contains(&name) {
        return false;
    }
    let action = || {
        input
            .get("action")
            .and_then(Value::as_str)
            .unwrap_or_default()
    };
    match name {
        "memory" => action().eq_ignore_ascii_case("search"),
        "teammate_memory" => action().eq_ignore_ascii_case("list"),
        "team" => ["who", "board"].contains(&action()),
        "thread" => ["list", "read", "message"].contains(&action()),
        // `commands` is a file read; `affected` runs the checkout's own scripts/touched.mjs, code the
        // run's question may have changed — too much trust for a read only run.
        "repo" => action() == "commands",
        // Listing the project's actions and asking how a run stands only read; running or stopping one does not.
        "project_actions" => ["list", "status"].contains(&action()),
        // The thread server's reads, which the merged server also serves under `mcp__seq__`.
        other => [
            "approve",
            "artifact",
            "await",
            "chats",
            "corpus",
            "delegate",
            "inbox",
            "memory_query",
            "memory_read",
            "query_user_brain",
            // A Pilot's own routine: the person approves a card in every mode, it only looks, and it is the Pilot's
            // own (the harness refuses any other chat), so a read only Pilot may ask for one.
            "routine_set",
            "run_read",
            "run_search",
            "settings_read",
            "show",
            "thread_message",
            "thread_read",
            "threads",
            "whereami",
            "workspace",
        ]
        .contains(&other),
    }
}

/// Whether a read only run may make this ask: a read, a `seq` call its read-only scope serves
/// ([`seq_call_read`]; the server refuses the rest in code too, listed or not), or a connector call the app
/// stamped as a read.
fn read_only_allows(tool: &str, input: &Value) -> bool {
    is_read_ask(tool)
        || (tool.starts_with("mcp__seq__") && seq_call_read(tool, input))
        || (tool == crate::connectors::APPROVAL_TOOL && input["scope"] == "read")
}

/// What a read only Pilot's run is told when an ask that is not a read ([`READ_ASKS`]) is refused, in every mode.
pub const READ_ONLY_PILOT: &str =
    "This Pilot is read only, so it did not run: no shell, no edits. It can read, search, show, \
make artifacts and delegate read-only children. Say what should change.";

/// The tools an agent CLI asks the person a question with (`asks::VENDOR_ASK_TOOLS`): only the person answers them.
pub const VENDOR_ASKS: &[&str] = &crate::asks::VENDOR_ASK_TOOLS;
/// Claude Code's tool for leaving its plan mode: the plan's go-ahead, which the person gives in every mode.
pub const PLAN_EXIT: &str = "ExitPlanMode";
/// What a run nobody can answer is told when its agent asks the person a question.
pub const NOBODY_TO_ANSWER: &str = "Nobody is here to answer; go on with your best judgment.";

/// Why a card's yes covers that call only: the card offers no "Always allow" and says this instead.
pub const ONCE_REMOTE: &str = "Asked for from another computer: a yes covers this call only.";
pub const ONCE_WORD: &str = "This Pilot asks before this every time: a yes covers this call only.";
pub const ONCE_ASK: &str = "A yes covers this call only.";

/// What a waiting card says of its yes ([`ApprovalHub::always_terms`]): every yes covers that call only, so no card
/// offers "Always allow".
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AlwaysTerms {
    /// Why a yes covers this call only; `None` for a card asked with no reason given ([`ApprovalHub::ask`]).
    pub once: Option<&'static str>,
}

/// The quiet activity row's label for a call a full-autonomy Pilot approved on its own (T55).
pub const ON_ITS_OWN: &str = "approved on its own";

/// The activity row a full-autonomy run logs instead of a card: "approved on its own: Write src/x.rs".
pub fn on_its_own_row(label: &str) -> AgentEvent {
    serde_json::from_value(serde_json::json!({
        "type": "step", "kind": "tool", "label": ON_ITS_OWN, "target": label, "status": "done"
    }))
    .expect("a step event")
}

/// The refusals kept for result cards at most.
const DECLINED_KEPT: usize = 200;

/// How one run is judged. An unattended run (an automation, a research swarm) has nobody to ask, so it is
/// judged as Ask, ignores "Always allow" rules and is never loosened by the chat's mode switch. A peer run (a prompt
/// from someone else in a peer chat, on this person's plan) keeps the mode this person set for that chat's agent: the
/// chat's mode switch never changes it, "Always allow" rules made in this person's own chats never answer it, and an
/// "Always allow" given to it is a yes for that call only. A device run is this person's own prompt sent from their
/// other paired computer in the link's chat: a peer run in every limit, whose questions wait for the asker's answer
/// (held like a held run's), and whose computer-use call asks instead of being refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Seat {
    Attended,
    Peer,
    /// The person's own paired computer asked for the run: the held ms its questions wait for the asker's answer.
    Device(NonZeroU64),
    Unattended,
    Held(NonZeroU64),
    Declining,
}

impl Seat {
    /// A run a machine that is not this keyboard started (a peer's prompt, or the person's own paired
    /// computer's): judged like a peer's in every limit, never the person's own seat.
    fn remote(self) -> bool {
        matches!(self, Seat::Peer | Seat::Device(_))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct RunPolicy {
    mode: Mode,
    seat: Seat,
    ceiling: Option<Mode>,
}

/// Whose run it was, which is all a receipt says of what governed it ([`ApprovalHub::whose_run`]): each agent runs on
/// its own permissions, so the one difference left is a friend's prompt, whose every call the person is asked about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Whose {
    /// The person's own: typed here, a routine of theirs, or their own paired computer's.
    Yours,
    /// A friend's prompt in a peer chat.
    Friend,
}

impl Whose {
    /// How the app says it.
    pub fn words(self) -> &'static str {
        match self {
            Whose::Yours => "your run",
            Whose::Friend => "a friend's run",
        }
    }
}

/// What a turn the app starts on a run's behalf (a lead's wake turn) keeps of that run, so it is never judged wider than
/// the run was ([`ApprovalHub::origin`], [`ApprovalHub::keep_origin`]): a friend's stays a friend's, in its own folder,
/// and a run that only read still only reads. A run the hub never seated is [`Origin::unknown`]. It keeps only limits:
/// what loosens a run (its Pilot's full autonomy, the tools the person turned on for it, a bot's chat scope) is not
/// carried, so the turn is never wider than its run, at most narrower.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Origin {
    /// A friend's prompt started it ([`Seat::Peer`]): the turn is a friend's run too.
    pub friend: bool,
    /// A read only Pilot's or a plan turn's ([`ApprovalHub::run_read_only`]).
    pub read_only: bool,
    /// Not a coding thread's ([`ApprovalHub::run_codes_elsewhere`]).
    pub codes_elsewhere: bool,
    /// Its Pilot's `ask_before` words.
    pub ask_before: Vec<String>,
    /// Its setup and the tools that setup allows.
    pub setup_tools: Option<(String, Vec<String>)>,
    /// Its folder ([`ApprovalHub::run_root`]).
    pub root: Option<std::path::PathBuf>,
}

impl Origin {
    /// A run nobody can vouch for, held to the floor: a friend's that only reads.
    pub fn unknown() -> Self {
        Origin {
            friend: true,
            read_only: true,
            codes_elsewhere: true,
            ..Origin::default()
        }
    }
}

/// What a held run's questions do, for the store (so the owner sees them in "Waiting on you", across a restart).
#[derive(Debug, Clone, PartialEq)]
pub enum HeldEvent {
    Asked {
        request: ApprovalRequest,
        /// When it is denied unless answered (ms since the epoch).
        deadline_ms: i64,
    },
    Resolved {
        id: String,
        decision: Decision,
        /// Nobody answered within the hold.
        timed_out: bool,
    },
}

type HeldFn = Box<dyn Fn(&HeldEvent) + Send + Sync>;

fn epoch_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

pub struct ApprovalHub {
    /// The mode of a run that has none of its own (what the chat's mode switch last set).
    mode: Mutex<Mode>,
    /// Each run's state keyed by run id (`RunState`): its policy, folders, limits and memory under
    /// one lock, so a child registers whole and `detach` forgets whole. `run_agent` registers every
    /// run, so starting a run never changes how another run is judged.
    states: Mutex<HashMap<String, RunState>>,
    questions: Mutex<BTreeMap<u128, Question>>,
    asks: mpsc::UnboundedSender<ApprovalRequest>,
    /// Called when a held run asks and when that question ends ([`on_held`](Self::on_held)).
    held: Mutex<Option<HeldFn>>,
    /// What a declining run was refused, as (run id, label), until its card is made ([`take_declined`](Self::take_declined)).
    /// Outlives the run's own state: `take_declined` finds it by the thread the run id names, after `detach`.
    declined: Mutex<Vec<(String, String)>>,
}

/// Everything one run is judged by and remembers (`ApprovalHub::states`), dropped whole by `detach`: no
/// field is left over from a finished run. `policy` stays `None` until a seat setter registers the run
/// ([`ApprovalHub::has_policy`]): a sink or a granted tool alone is not a seat.
#[derive(Default)]
struct RunState {
    policy: Option<RunPolicy>,
    /// The active provider session forwards its own permission prompts to the person.
    driver_asks: bool,
    /// The Pilot it runs as, (id, name) ([`ApprovalHub::set_run_pilot_id`]): its own "Always allow" rules answer it.
    pilot_id: Option<(String, String)>,
    /// Who started it (`inherit_run`): a sub-agent's questions show in its lead's chat too.
    parent: Option<String>,
    root: Option<std::path::PathBuf>,
    /// The folder its agent CLI keeps its own scratch files in (`set_run_scratch`).
    scratch: Option<std::path::PathBuf>,
    /// The tools (`browser`, `computer`) the person turned on for it (`request_tools`).
    tools: std::collections::BTreeSet<String>,
    /// The chats a bot's run may read, when its starter narrowed them (`allow_chat_reads`).
    chat_scope: Option<crate::mychats::ChatScope>,
    /// The setup it runs as and the tools that setup allows (`set_run_setup_tools`).
    setup_tools: Option<(String, Vec<String>)>,
    /// Its Pilot's limits: read only, and the `ask_before` words (`set_run_pilot`).
    pilot: Option<(bool, Vec<String>)>,
    /// It is not a coding thread: its provider runs it without writes (`set_run_codes_elsewhere`). Never inherited:
    /// the coding thread it hands work to keeps every tool.
    codes_elsewhere: bool,
    /// It is a Leave this plan turn (`set_run_plan`): it only reads until the person's yes, and so does every child it
    /// delegates to (inherited).
    plan: bool,
    /// Its Pilot has full autonomy (`set_run_on_its_own`): a question is answered Allow on its own
    /// and logged in the run's chat as one quiet row.
    on_its_own: bool,
    /// A device run's name for this computer, as the asking computer's cards show it (`set_run_device`).
    device_host: Option<String>,
    /// Its event stream; asks and answers are mirrored into the run's chat.
    sink: Option<mpsc::Sender<AgentEvent>>,
}

impl ApprovalHub {
    /// Returns the hub and the stream of questions for the UI.
    pub fn new(mode: Mode) -> (Arc<Self>, mpsc::UnboundedReceiver<ApprovalRequest>) {
        let (tx, rx) = mpsc::unbounded_channel();
        (
            Arc::new(Self {
                mode: Mutex::new(mode),
                states: Mutex::default(),
                questions: Mutex::default(),
                asks: tx,
                held: Mutex::default(),
                declined: Mutex::default(),
            }),
            rx,
        )
    }
    pub fn mode(&self) -> Mode {
        *self.mode.lock().unwrap()
    }
    /// The chat's mode switch: the default for runs without a mode of their own, and the mode of every
    /// attended run in flight (the switch always took effect mid-turn). Unattended runs keep Ask.
    pub fn set_mode(&self, m: Mode) {
        *self.mode.lock().unwrap() = m;
        for st in self.states.lock().unwrap().values_mut() {
            if let Some(p) = st.policy.as_mut().filter(|p| p.seat == Seat::Attended) {
                p.mode = effective_mode(m, p.ceiling);
            }
        }
    }
    /// Give `run_id` its own mode. Leaves every other run and the default alone.
    pub fn set_run_mode(&self, run_id: &str, mode: Mode) {
        self.put_policy(run_id, |ceiling| RunPolicy {
            mode: effective_mode(mode, ceiling),
            seat: Seat::Attended,
            ceiling,
        });
    }
    /// Replace the run's policy, keeping the ceiling its setup set: the lock is taken once, so no switch slips between.
    fn put_policy(&self, run_id: &str, make: impl FnOnce(Option<Mode>) -> RunPolicy) {
        let mut states = self.states.lock().unwrap();
        let st = states.entry(run_id.into()).or_default();
        let ceiling = st.policy.and_then(|p| p.ceiling);
        st.policy = Some(make(ceiling));
    }
    /// Cap `run_id` at its setup's mode: lowers it now and keeps every later switch (`set_mode`, `set_run_mode`) and
    /// child ([`inherit_run`](Self::inherit_run)) at or under it.
    pub fn set_run_ceiling(&self, run_id: &str, ceiling: Mode) {
        let mut states = self.states.lock().unwrap();
        let st = states.entry(run_id.into()).or_default();
        let mut p = st.policy.unwrap_or(RunPolicy {
            mode: self.mode(),
            seat: Seat::Attended,
            ceiling: None,
        });
        p.ceiling = Some(effective_mode(ceiling, p.ceiling));
        p.mode = effective_mode(p.mode, p.ceiling);
        st.policy = Some(p);
    }
    /// Mark `run_id` unattended: Ask semantics, "Always allow" rules ignored (fail closed, nobody can answer).
    pub fn set_run_unattended(&self, run_id: &str) {
        self.put_policy(run_id, |ceiling| RunPolicy {
            mode: effective_mode(Mode::Ask, ceiling),
            seat: Seat::Unattended,
            ceiling,
        });
    }
    /// The run's folder (the chat's project folder): in Auto an edit runs without a question only inside it, and a peer
    /// run reads without asking only there. A run with none asks for every edit in Auto, and a peer run for every read.
    pub fn set_run_root(&self, run_id: &str, root: std::path::PathBuf) {
        self.states
            .lock()
            .unwrap()
            .entry(run_id.into())
            .or_default()
            .root = Some(root);
    }
    /// The folder [`set_run_root`](Self::set_run_root) gave `run_id` (or its parent passed down), if any.
    pub fn run_root(&self, run_id: &str) -> Option<std::path::PathBuf> {
        self.states
            .lock()
            .unwrap()
            .get(run_id)
            .and_then(|st| st.root.clone())
    }
    /// The folder the run's agent CLI keeps its own scratch files in, none of the person's (Claude Code:
    /// `<temp>/claude/<project slug>`, a scratchpad per session under it). In Auto a copy of files in the run's folder
    /// into it runs without a question ([`copies_into_scratch`]), and it counts as inside bounds like the run's folder: an
    /// edit of a file under it, and a test run or a copy whose absolute paths stay under it, run in Auto ([`inside_scratch`]).
    /// A path outside both, and a run with no scratch folder, ask. Reads were never held in Auto.
    pub fn set_run_scratch(&self, run_id: &str, dir: std::path::PathBuf) {
        self.states
            .lock()
            .unwrap()
            .entry(run_id.into())
            .or_default()
            .scratch = Some(dir);
    }
    /// The folder [`set_run_scratch`](Self::set_run_scratch) gave `run_id` (or its parent passed down), if any.
    pub fn run_scratch(&self, run_id: &str) -> Option<std::path::PathBuf> {
        self.states
            .lock()
            .unwrap()
            .get(run_id)
            .and_then(|st| st.scratch.clone())
    }
    /// Mark `run_id` a peer run with the mode this person chose for that chat's agent: the person here still answers
    /// each question it asks, but nothing answers for them (no mode switch, no "Always allow" rule).
    pub fn set_run_peer(&self, run_id: &str, mode: Mode) {
        self.put_policy(run_id, |ceiling| RunPolicy {
            mode: effective_mode(mode, ceiling),
            seat: Seat::Peer,
            ceiling,
        });
    }
    /// Mark `run_id` a run this person's own linked computer asked for in the link's chat: a peer run in every
    /// limit, whose questions wait `hold_ms` for the asker's answer and are then denied, never allowed
    /// ([`Seat::Device`]). `host` is this computer's name as the asker's cards show it.
    pub fn set_run_device(&self, run_id: &str, mode: Mode, hold_ms: u64, host: Option<&str>) {
        self.put_policy(run_id, |ceiling| RunPolicy {
            mode: effective_mode(mode, ceiling),
            seat: Seat::Device(NonZeroU64::new(hold_ms.max(1)).unwrap()),
            ceiling,
        });
        if let Some(h) = host {
            self.states
                .lock()
                .unwrap()
                .entry(run_id.into())
                .or_default()
                .device_host = Some(h.into());
        }
    }
    /// Mark `run_id` held: unattended (Ask, no "Always allow" rules, no computer use, never loosened by the mode switch),
    /// but a question waits up to `hold_ms` for the owner instead of failing the run, then is denied.
    pub fn set_run_held(&self, run_id: &str, hold_ms: u64) {
        self.set_run_held_with_mode(run_id, hold_ms, Mode::Ask);
    }
    /// An unattended run judged in `mode`: whatever it still asks is held for `hold_ms`, then denied.
    pub fn set_run_held_with_mode(&self, run_id: &str, hold_ms: u64, mode: Mode) {
        self.put_policy(run_id, |ceiling| RunPolicy {
            mode: effective_mode(mode, ceiling),
            seat: Seat::Held(NonZeroU64::new(hold_ms.max(1)).unwrap()),
            ceiling,
        });
    }
    /// An unattended run that is never asked: what it would ask is refused at once and kept for its result card
    /// ([`take_declined`](Self::take_declined)), not held for an answer nobody is there to give. The permission ladder of a
    /// bot's run: `mode` Ask is read-only, Auto edits inside its folder, and push, delete, send and every edit outside the
    /// folder stay on the floor (they are the person's own, afterwards).
    pub fn set_run_declining(&self, run_id: &str, mode: Mode) {
        self.put_policy(run_id, |ceiling| RunPolicy {
            mode: effective_mode(mode, ceiling),
            seat: Seat::Declining,
            ceiling,
        });
    }
    pub fn is_declining(&self, run_id: &str) -> bool {
        self.policy_of(run_id).seat == Seat::Declining
    }
    /// What the runs of thread `thread` were refused so far, oldest first; taken, so the next card starts clean.
    pub fn take_declined(&self, thread: i64) -> Vec<String> {
        let mut all = self.declined.lock().unwrap();
        let (mine, rest): (Vec<_>, Vec<_>) = all
            .drain(..)
            .partition(|(run, _)| crate::runs::thread_id_from_run_id(run) == Some(thread));
        *all = rest;
        mine.into_iter().map(|(_, label)| label).collect()
    }
    pub fn is_held(&self, run_id: &str) -> bool {
        matches!(self.policy_of(run_id).seat, Seat::Held(_))
    }
    /// Called with each held run's question and its end (the app stores them).
    pub fn on_held(&self, f: impl Fn(&HeldEvent) + Send + Sync + 'static) {
        *self.held.lock().unwrap() = Some(Box::new(f));
    }
    fn held_event(&self, e: HeldEvent) {
        if let Some(f) = self.held.lock().unwrap().as_ref() {
            f(&e);
        }
    }
    /// Whether the run was registered (`set_run_mode`, `set_run_ceiling`, `set_run_unattended`, `set_run_peer`,
    /// `set_run_device`, `set_run_held`, `set_run_held_with_mode`, `set_run_declining`, `inherit_run` from a
    /// registered parent); an unregistered one is judged by the chat's default and is never the person's own seat.
    pub fn has_policy(&self, run_id: &str) -> bool {
        self.states
            .lock()
            .unwrap()
            .get(run_id)
            .is_some_and(|st| st.policy.is_some())
    }
    /// Whose run `run_id` is, for its receipt: a friend's when a peer's prompt started it, else the person's own. `None`
    /// for a run the hub never seated.
    pub fn whose_run(&self, run_id: &str) -> Option<Whose> {
        let seat = self.states.lock().unwrap().get(run_id)?.policy?.seat;
        Some(if seat == Seat::Peer {
            Whose::Friend
        } else {
            Whose::Yours
        })
    }
    /// A run another machine's prompt started: a peer's, or this person's own paired computer's
    /// ([`Seat::remote`]). Everywhere that asks "is this run not the person's own seat" uses this.
    pub fn is_peer(&self, run_id: &str) -> bool {
        self.policy_of(run_id).seat.remote()
    }
    /// A run the person's own paired computer asked for ([`set_run_device`](Self::set_run_device)).
    pub fn is_device(&self, run_id: &str) -> bool {
        matches!(self.policy_of(run_id).seat, Seat::Device(_))
    }
    /// A run a friend's prompt started ([`set_run_peer`](Self::set_run_peer)): a peer's, not the person's own computer's.
    pub fn is_friend(&self, run_id: &str) -> bool {
        self.policy_of(run_id).seat == Seat::Peer
    }
    /// A run started by another run (a delegated side thread, and every spawn nested under it) is judged like its
    /// parent: when Skip is on for the parent, every sub-agent and nested spawn runs in Skip too,
    /// and an unattended, held or peer parent passes that on as well. The child gets the parent's effective policy,
    /// a parent with no entry hands nothing down: its child has none either ([`has_policy`](Self::has_policy)).
    pub fn inherit_run(&self, from: &str, to: &str) {
        // A parent nobody registered is nobody's seat, and so is its child.
        if !self.has_policy(from) {
            return;
        }
        let mut p = self.policy_of(from);
        p.mode = effective_mode(p.mode, p.ceiling);
        let mut states = self.states.lock().unwrap();
        let (root, scratch, pilot, setup, on_its_own, pilot_id, plan) = states
            .get(from)
            .map(|src| {
                (
                    src.root.clone(),
                    src.scratch.clone(),
                    src.pilot.clone(),
                    src.setup_tools.clone(),
                    src.on_its_own,
                    src.pilot_id.clone(),
                    src.plan,
                )
            })
            .unwrap_or_default();
        let st = states.entry(to.into()).or_default();
        // A sub-agent works for its lead's Pilot until it is set up as a Pilot of its own.
        if st.pilot_id.is_none() {
            st.pilot_id = pilot_id;
        }
        st.policy = Some(p);
        st.parent = Some(from.into());
        // A Full access lead's sub-thread is Full access too: it never asks what its lead would not.
        st.on_its_own |= on_its_own;
        // A plan turn's child reads too: the plan cannot build by delegating.
        st.plan |= plan;
        // It works in its parent's folder, so it is judged in that folder too.
        if root.is_some() {
            st.root = root;
        }
        if scratch.is_some() {
            st.scratch = scratch;
        }
        if let Some((read_only, words)) = pilot {
            let e = st.pilot.get_or_insert_with(|| (false, vec![]));
            e.0 |= read_only;
            for w in &words {
                if !e.1.contains(w) {
                    e.1.push(w.clone());
                }
            }
        }
        if let Some(t) = setup {
            st.setup_tools = Some(t);
        }
    }
    /// What a turn started on `run_id`'s behalf keeps of it ([`Origin`]); [`Origin::unknown`] for a run never seated.
    pub fn origin(&self, run_id: &str) -> Origin {
        let states = self.states.lock().unwrap();
        let Some((st, p)) = states.get(run_id).and_then(|st| st.policy.map(|p| (st, p))) else {
            return Origin::unknown();
        };
        let (pilot_read_only, ask_before) = st.pilot.clone().unwrap_or_default();
        Origin {
            friend: p.seat == Seat::Peer,
            read_only: st.plan || pilot_read_only,
            codes_elsewhere: st.codes_elsewhere,
            ask_before,
            setup_tools: st.setup_tools.clone(),
            root: st.root.clone(),
        }
    }
    /// Hold `run_id` to the limits of the run it was started for ([`origin`](Self::origin)): they only add to its own.
    /// Its seat is its starter's to give (a friend's origin starts it as a peer run).
    pub fn keep_origin(&self, run_id: &str, o: &Origin) {
        if o.read_only || !o.ask_before.is_empty() {
            self.set_run_pilot(run_id, o.read_only, &o.ask_before);
        }
        if o.codes_elsewhere {
            self.set_run_codes_elsewhere(run_id);
        }
        if let Some((setup, tools)) = &o.setup_tools {
            self.set_run_setup_tools(run_id, setup, Some(tools.clone()));
        }
    }
    /// The question `run_id` is waiting on the person for, if any.
    pub fn waiting_for(&self, run_id: &str) -> Option<String> {
        self.questions
            .lock()
            .unwrap()
            .values()
            .find(|q| q.request.run_id == run_id && matches!(q.phase, QuestionPhase::Waiting(_)))
            .map(|q| q.request.label.clone())
    }
    /// The sinks of the runs above `run_id` (its lead, the lead's lead), nearest first.
    fn ancestor_sinks(&self, run_id: &str) -> Vec<mpsc::Sender<AgentEvent>> {
        let states = self.states.lock().unwrap();
        let mut out = vec![];
        let mut at = run_id.to_string();
        let mut seen = HashSet::new();
        while let Some(p) = states.get(&at).and_then(|st| st.parent.as_ref()) {
            if !seen.insert(p.clone()) {
                break;
            }
            if let Some(s) = states.get(p).and_then(|st| st.sink.as_ref()) {
                out.push(s.clone());
            }
            at = p.clone();
        }
        out
    }
    /// The mode `run_id` is judged by: its own, else the default.
    pub fn run_mode(&self, run_id: &str) -> Mode {
        self.policy_of(run_id).mode
    }
    pub fn is_unattended(&self, run_id: &str) -> bool {
        matches!(
            self.policy_of(run_id).seat,
            Seat::Unattended | Seat::Held(_) | Seat::Declining
        )
    }
    /// The run's policy: its own, else the default.
    fn policy_of(&self, run_id: &str) -> RunPolicy {
        if let Some(p) = self
            .states
            .lock()
            .unwrap()
            .get(run_id)
            .and_then(|st| st.policy)
        {
            return p;
        }
        RunPolicy {
            mode: self.mode(),
            seat: Seat::Attended,
            ceiling: None,
        }
    }
    /// What waiting card `id` says of its yes. `None`: no such card is waiting.
    pub fn always_terms(&self, id: &str) -> Option<AlwaysTerms> {
        let n = id.strip_prefix("ap")?.parse::<u128>().ok()?;
        let questions = self.questions.lock().unwrap();
        let q = questions.get(&n).filter(|q| q.request.id == id)?;
        Some(AlwaysTerms { once: q.once })
    }
    /// Connector `id` was removed: a question about one of its calls, or one its server asked (MCP elicitation), still
    /// open is answered no, so nothing of it runs or reaches its server after the remove (#1051 review).
    pub fn forget_connector(&self, id: &str) {
        for q in self.questions.lock().unwrap().values_mut() {
            let ours = matches!(
                q.request.tool.as_str(),
                crate::connectors::APPROVAL_TOOL | "elicitation"
            ) && q.request.input["connector"] == id;
            if !ours || !matches!(q.phase, QuestionPhase::Waiting(_)) {
                continue;
            }
            if let QuestionPhase::Waiting(sender) =
                std::mem::replace(&mut q.phase, QuestionPhase::Interrupted)
            {
                let _ = sender.send(Answer::denied(false));
            }
        }
    }

    pub fn attach(&self, run_id: &str, sink: mpsc::Sender<AgentEvent>) {
        self.states
            .lock()
            .unwrap()
            .entry(run_id.into())
            .or_default()
            .sink = Some(sink);
    }
    pub fn detach(&self, run_id: &str) {
        let mut questions = self.questions.lock().unwrap();
        let ids: Vec<_> = questions
            .iter()
            .filter(|(_, q)| q.request.run_id == run_id)
            .map(|(id, _)| *id)
            .collect();
        for id in ids {
            if let Some(Question {
                phase: QuestionPhase::Waiting(sender),
                deadline,
                ..
            }) = questions.remove(&id)
            {
                let expired = deadline.is_some_and(|at| tokio::time::Instant::now() >= at);
                let _ = sender.send(Answer::denied(expired));
            }
        }
        drop(questions);
        self.states.lock().unwrap().remove(run_id);
    }
    /// The run's Pilot has full autonomy (T55): what would ask the person is approved on its own and logged as one
    /// quiet activity row ([`ON_ITS_OWN`]), a connector send and its first call included. Its Pilot's ask-before words
    /// and the person's guardrails do not apply. A peer's run and a credential read in a chat that asks still ask.
    pub fn set_run_on_its_own(&self, run_id: &str) {
        self.states
            .lock()
            .unwrap()
            .entry(run_id.into())
            .or_default()
            .on_its_own = true;
    }
    /// The run is another Pilot's whose permission is not Full access: what it inherited from a Full access lead
    /// ([`inherit_run`](Self::inherit_run)) no longer answers for it.
    pub fn clear_run_on_its_own(&self, run_id: &str) {
        if let Some(st) = self.states.lock().unwrap().get_mut(run_id) {
            st.on_its_own = false;
        }
    }
    /// Whether the run approves on its own ([`set_run_on_its_own`](Self::set_run_on_its_own)).
    pub fn run_on_its_own(&self, run_id: &str) -> bool {
        self.states
            .lock()
            .unwrap()
            .get(run_id)
            .is_some_and(|st| st.on_its_own)
    }
    /// The run runs as a Pilot: `read_only` refuses every call that changes files in every mode, Skip included
    /// ([`READ_ONLY_PILOT`]), and each `ask_before` word asks before its calls outside full autonomy
    /// ([`ASK_BEFORE_CALLS`]). A second call, and a child's inherited limits, only add to them.
    pub fn set_run_pilot(&self, run_id: &str, read_only: bool, ask_before: &[String]) {
        let mut states = self.states.lock().unwrap();
        let e = states
            .entry(run_id.into())
            .or_default()
            .pilot
            .get_or_insert_with(|| (false, vec![]));
        e.0 |= read_only;
        for w in ask_before {
            if !e.1.contains(w) {
                e.1.push(w.clone());
            }
        }
    }
    /// The Pilot the run runs as, (id, name) (`pilots::apply`): its connector calls are judged by its profile too
    /// ([`pilot_ask`](Self::pilot_ask)). A child keeps its lead's until it is set up as a Pilot of its own.
    pub fn set_run_pilot_id(&self, run_id: &str, id: &str, name: &str) {
        self.states
            .lock()
            .unwrap()
            .entry(run_id.into())
            .or_default()
            .pilot_id = Some((id.into(), name.into()));
    }
    /// The id of the Pilot `run_id` runs as ([`set_run_pilot_id`](Self::set_run_pilot_id)).
    pub fn run_pilot_id(&self, run_id: &str) -> Option<String> {
        let states = self.states.lock().unwrap();
        states
            .get(run_id)?
            .pilot_id
            .as_ref()
            .map(|(id, _)| id.clone())
    }
    /// A Pilot's call its profile says asks the owner every time (`connectors::pilot_tool_requires_approval`: a send,
    /// a merge it asks before, a tool it declared always asks): one card whose yes covers this call only
    /// ([`ONCE_WORD`]), in every mode but full autonomy (a run on its own, or Skip: B15, judged as any call). A read
    /// only run refuses it as any write; a run nobody is at is refused, never run unasked.
    pub async fn pilot_ask(
        &self,
        run_id: &str,
        tool: &str,
        input: Value,
    ) -> (Decision, Option<String>) {
        if !self.has_policy(run_id) {
            return (Decision::Deny, Some(Refusal::Unseated.message()));
        }
        if let Some(why) = self.only_reads(run_id, tool, &input) {
            return (Decision::Deny, Some(why.into()));
        }
        let p = self.policy_of(run_id);
        if self.run_on_its_own(run_id) || effective_mode(p.mode, p.ceiling) == Mode::Skip {
            return self.request_why(run_id, tool, input).await;
        }
        if p.seat == Seat::Unattended {
            let why = Refusal::ModeForbids(Forbidden::NobodyAtRun).message();
            return (Decision::Deny, Some(why));
        }
        let label = label_for(tool, &input);
        let (d, unanswered) = self
            .ask_kept(run_id, tool, input, label.clone(), Some(ONCE_WORD))
            .await;
        let d = if d == Decision::AllowAlways {
            Decision::Allow
        } else {
            d
        };
        (d, self.refused_why(run_id, &label, d, unanswered, false))
    }
    /// The run is not a coding thread (`groupchat::routes_code`): it reads, and the change goes to a coding thread
    /// through `delegate`. The provider enforces it, not the hub: Claude without its shell and edit tools, Codex in its
    /// read-only sandbox ([`run_codes_elsewhere`](Self::run_codes_elsewhere) at spawn).
    pub fn set_run_codes_elsewhere(&self, run_id: &str) {
        self.states
            .lock()
            .unwrap()
            .entry(run_id.into())
            .or_default()
            .codes_elsewhere = true;
    }
    /// Whether the run hands code changes off ([`set_run_codes_elsewhere`](Self::set_run_codes_elsewhere)), for the
    /// provider spawn.
    pub fn run_codes_elsewhere(&self, run_id: &str) -> bool {
        self.states
            .lock()
            .unwrap()
            .get(run_id)
            .is_some_and(|st| st.codes_elsewhere)
    }

    /// The run is a Leave this plan turn: it reads until the person's yes, and so do its children. Its provider starts
    /// it without writes ([`run_read_only`](Self::run_read_only) at spawn), and the hub refuses an agent's ask to write.
    pub fn set_run_plan(&self, run_id: &str) {
        self.states
            .lock()
            .unwrap()
            .entry(run_id.into())
            .or_default()
            .plan = true;
    }
    /// Whether the run is a read only Pilot's ([`set_run_pilot`](Self::set_run_pilot)) or a plan turn's
    /// ([`set_run_plan`](Self::set_run_plan)), its children included, for the provider spawn.
    pub fn run_read_only(&self, run_id: &str) -> bool {
        self.states
            .lock()
            .unwrap()
            .get(run_id)
            .is_some_and(|st| st.plan || st.pilot.as_ref().is_some_and(|e| e.0))
    }
    /// What a run that only reads is told when its agent asks for `tool`; `None` when the run may make the call. A read
    /// only run allows only reads ([`read_only_allows`]), so an ask it cannot name fails closed; a run outside a coding
    /// thread refuses the write asks ([`WRITE_ASKS`]), the `seq` calls its read-only scope does not serve
    /// ([`seq_call_read`], the one boundary its server enforces at the call) and an ask nothing classified
    /// ([`UNCLASSIFIED_ASK`]), and keeps its other tools.
    fn only_reads(&self, run_id: &str, tool: &str, input: &Value) -> Option<&'static str> {
        let states = self.states.lock().unwrap();
        let st = states.get(run_id)?;
        let why = if st.pilot.as_ref().is_some_and(|e| e.0) {
            READ_ONLY_PILOT
        } else if st.plan {
            PLAN_ONLY_READS
        } else if st.codes_elsewhere {
            // An ask nothing classified ([`UNCLASSIFIED_ASK`]) and a `seq` call its read-only scope does not
            // serve are refused like a write: the hub and the `seq` server share `seq_call_read`'s boundary.
            // A connector ask gets the same positive read policy as a read only Pilot's or a plan turn's:
            // only a call the app stamped a read runs ([`read_only_allows`]).
            let writes = WRITE_ASKS
                .iter()
                .any(|w| w.eq_ignore_ascii_case(tool.trim()));
            return (writes
                || tool.trim().eq_ignore_ascii_case(UNCLASSIFIED_ASK)
                || (tool.starts_with("mcp__seq__") && !seq_call_read(tool, input))
                || (tool == crate::connectors::APPROVAL_TOOL && input["scope"] != "read"))
                .then_some(ONLY_READS);
        } else {
            return None;
        };
        (!read_only_allows(tool, input)).then_some(why)
    }
    /// The run runs as setup `setup` (a profile or teammate), whose `tools` its CLI is told at spawn
    /// ([`run_setup_tools`](Self::run_setup_tools)): the agent's own permission, which the hub does not check again. `None`
    /// or an empty list: no limit of its own, and an inherited list stays. A list over an inherited one keeps only the
    /// tools in both. Dropped by `detach`.
    pub fn set_run_setup_tools(&self, run_id: &str, setup: &str, tools: Option<Vec<String>>) {
        let mut states = self.states.lock().unwrap();
        let Some(new) = tools.filter(|t| !t.is_empty()) else {
            return;
        };
        // A list set over an inherited one narrows it, so a child of a restricted lead is never wider than the lead.
        let st = states.entry(run_id.into()).or_default();
        let list = match st.setup_tools.as_ref() {
            Some((_, old)) => {
                let both: Vec<String> = new
                    .into_iter()
                    .filter(|n| old.iter().any(|o| o.trim().eq_ignore_ascii_case(n.trim())))
                    .collect();
                // An empty list reads as no limit, so lists with nothing in common keep one name no tool has.
                if both.is_empty() {
                    vec![NO_TOOL.to_string()]
                } else {
                    both
                }
            }
            None => new,
        };
        st.setup_tools = Some((setup.into(), list));
    }
    /// The tools the run's setup allows, for the provider spawn (the CLI is told the same list). `None`: no limit.
    pub fn run_setup_tools(&self, run_id: &str) -> Option<Vec<String>> {
        self.states
            .lock()
            .unwrap()
            .get(run_id)
            .and_then(|st| st.setup_tools.as_ref())
            .map(|(_, t)| t.clone())
    }
    /// [`request_why`](Self::request_why); kept for callers that named it before it carried the
    /// refusal text itself.
    pub async fn request_why_text(
        &self,
        run_id: &str,
        tool: &str,
        input: Value,
    ) -> (Decision, Option<String>) {
        self.request_why(run_id, tool, input).await
    }
    /// Whether the person said yes to `tool` (`browser` or `computer`) for this run ([`request_tools`](Self::request_tools)).
    pub fn run_tool_on(&self, run_id: &str, tool: &str) -> bool {
        self.states
            .lock()
            .unwrap()
            .get(run_id)
            .is_some_and(|st| st.tools.contains(tool))
    }
    /// Narrows the chats a bot's run may read to `scope` (its project or its thread); it grants nothing. Production never
    /// calls it, so a bot's run reads its own chat and that chat's side threads. A routine, a brief and any other held run
    /// read no chats whatever is set here, and a delegated run does not inherit it.
    pub fn allow_chat_reads(&self, run_id: &str, scope: crate::mychats::ChatScope) {
        self.states
            .lock()
            .unwrap()
            .entry(run_id.into())
            .or_default()
            .chat_scope = Some(scope);
    }
    /// The scope given to [`allow_chat_reads`](Self::allow_chat_reads), if any.
    pub fn chat_read_scope(&self, run_id: &str) -> Option<crate::mychats::ChatScope> {
        self.states
            .lock()
            .unwrap()
            .get(run_id)
            .and_then(|st| st.chat_scope.clone())
    }
    /// An agent asks to use `browser` or `computer`, which its tool list leaves out until the person switches it on in
    /// Settings (it may ask instead). In full auto the person's own run, and their own paired computer's, gets it at once
    /// with no card; a friend's run asks the owner, and a no is asked again next time. A yes turns the tool on for this
    /// run ([`run_tool_on`](Self::run_tool_on)), never as a rule. A tool already on is answered at once. Anything but the
    /// two tools is refused, and so is computer use for a run nobody can answer (an automation, a peer's prompt).
    pub async fn request_tools(&self, run_id: &str, tool: &str) -> Decision {
        if !matches!(tool, "browser" | "computer") {
            return Decision::Deny;
        }
        if self.run_tool_on(run_id, tool) {
            return Decision::Allow;
        }
        let run = self.policy_of(run_id);
        if tool == "computer" && !matches!(run.seat, Seat::Attended | Seat::Device(_)) {
            return Decision::Deny;
        }
        // Full autonomy (autonomy-2): a yes without a card, logged like the main path's.
        let d = if !run.seat.remote() && self.run_on_its_own(run_id) {
            self.post(
                run_id,
                on_its_own_row(&format!("Allow {tool} for this run")),
            )
            .await;
            Decision::Allow
        } else {
            self.harness_request(run_id, REQUEST_TOOLS, json!({ "tool": tool }))
                .await
        };
        if d.allowed() {
            self.states
                .lock()
                .unwrap()
                .entry(run_id.into())
                .or_default()
                .tools
                .insert(tool.into());
        }
        d
    }
    /// Run a synchronous side effect only while this run still has a live chat sink. The sink
    /// lock is held across `f`, so `detach` cannot race a late MCP publish into a finished run.
    pub fn with_attached_run<T>(&self, run_id: &str, f: impl FnOnce() -> T) -> Option<T> {
        let states = self.states.lock().unwrap();
        let sink = states.get(run_id)?.sink.as_ref()?;
        if sink.is_closed() {
            return None;
        }
        Some(f())
    }
    fn sink(&self, run_id: &str) -> Option<mpsc::Sender<AgentEvent>> {
        self.states
            .lock()
            .unwrap()
            .get(run_id)
            .and_then(|st| st.sink.clone())
    }

    /// Put an event into a run's chat stream (the harness `artifact` and `show` tools: what an agent publishes shows
    /// in the chat that ran it). False when that run has no chat attached.
    pub async fn post(&self, run_id: &str, ev: AgentEvent) -> bool {
        match self.sink(run_id) {
            Some(s) => s.send(ev).await.is_ok(),
            None => false,
        }
    }

    /// What the harness `approve` tool answers: a Skip run someone is at runs any call at once; one
    /// nobody is at keeps the floor (a destructive call still asks, the person's data stays unwritten).
    pub async fn harness_request(&self, run_id: &str, tool: &str, input: Value) -> Decision {
        self.harness_request_why(run_id, tool, input).await.0
    }

    /// [`harness_request`](Self::harness_request), also saying what the agent is told a denied call
    /// was (the [`crate::refusal::Refusal`] message for its kind) for the harness `approve` answer.
    /// Both doors judge a call alike; an earlier shortcut here once let a run nobody was at pass
    /// without a question (#1572).
    pub async fn harness_request_why(
        &self,
        run_id: &str,
        tool: &str,
        input: Value,
    ) -> (Decision, Option<String>) {
        // Connector tool approvals arrive stamped from the stored row. Forms have a dedicated scoped route.
        if tool != crate::connectors::APPROVAL_TOOL && crate::asks::claims_connector(tool, &input) {
            return (Decision::Deny, Some(Refusal::RelayNotAccepted.message()));
        }
        self.request_why(run_id, tool, input).await
    }

    /// A step only the person can take (signing in to a site in the window an agent opened): asked in every mode, Skip
    /// included, because it waits on them rather than granting anything. "Always allow" is a yes for this call only, and
    /// nobody to ask is a no.
    pub async fn ask_person(&self, run_id: &str, tool: &str, input: Value) -> Decision {
        let label = label_for(tool, &input);
        self.ask(run_id, tool, input, label, true).await.0
    }

    /// Decide a tool call; may block until the human answers.
    pub async fn request(&self, run_id: &str, tool: &str, input: Value) -> Decision {
        self.request_why(run_id, tool, input).await.0
    }

    /// [`request`](Self::request), also saying what the agent is told a denied call was. Full auto: a call of the
    /// person's own run (their own paired computer's included) runs at once, and Nova adds no permission layer of its
    /// own; each agent runs on its own permissions. Two things still reach the person: the agent's own question and its
    /// leaving a plan, in every run (a run nobody is at is told to go on), and every ask of a friend's run (a peer's
    /// prompt on the person's agent and logins), whose yes covers that call only.
    pub async fn request_why(
        &self,
        run_id: &str,
        tool: &str,
        input: Value,
    ) -> (Decision, Option<String>) {
        self.request_inner(run_id, tool, input, RequestSource::Other)
            .await
    }

    /// Set on each session open, including reuse and takeover. This is independent of the hub's legacy mode.
    pub fn set_driver_asks(&self, run_id: &str, asks: bool) {
        if let Some(state) = self.states.lock().unwrap().get_mut(run_id) {
            state.driver_asks = asks;
        }
    }

    /// Forward permission prompts from a selected provider mode. Only the driver gets a typed decline.
    pub async fn request_driver(
        &self,
        run_id: &str,
        tool: &str,
        input: Value,
    ) -> (Decision, Option<String>) {
        self.request_inner(run_id, tool, input, RequestSource::Driver)
            .await
    }

    /// Only the scoped wrapper handler supplies the connector row. Neither the server nor an approval payload
    /// supplies the tool or the identity used for this card.
    pub async fn connector_elicit(
        &self,
        run_id: &str,
        connector: &crate::connectors::Connector,
        params: &Value,
    ) -> Value {
        // How the connector starts never reaches the card: a form that would show any of it is declined unasked. A
        // row whose launch spec could not be read cannot say what to keep out, so nothing is asked.
        if connector.keychain.is_some() {
            return crate::asks::elicit_declined();
        }
        let spec = crate::connectors::Spec {
            command: connector.command.clone(),
            args: connector.args.clone(),
            url: connector.url.clone(),
            rev: String::new(),
        };
        if crate::asks::elicit_reveals(params, &spec.values()) {
            return crate::asks::elicit_declined();
        }
        // The card names its connector, so removing the connector withdraws it ([`Self::forget_connector`]).
        crate::asks::elicit_answer(&connector.name, params, |mut input| async move {
            input["connector"] = connector.id.clone().into();
            let (decision, answer) = self
                .request_inner(run_id, "elicitation", input, RequestSource::Connector)
                .await;
            answer.filter(|_| decision.allowed())
        })
        .await
    }

    async fn request_inner(
        &self,
        run_id: &str,
        tool: &str,
        input: Value,
        source: RequestSource,
    ) -> (Decision, Option<String>) {
        // A run no start seated ([`has_policy`](Self::has_policy)) is refused, never judged at the default mode: fail
        // closed for every hub, a library user's included.
        let Some((seat, driver_asks)) = self
            .states
            .lock()
            .unwrap()
            .get(run_id)
            .and_then(|st| st.policy.map(|p| (p.seat, st.driver_asks)))
        else {
            return (Decision::Deny, Some(Refusal::Unseated.message()));
        };
        // Computer use drives the person's own screen through Nova's own tool, which no provider permission covers: only
        // a run the person is at (theirs here, or their own paired computer's) gets it.
        if is_computer_tool(tool) && !matches!(seat, Seat::Attended | Seat::Device(_)) {
            return (
                Decision::Deny,
                Some(Refusal::ModeForbids(Forbidden::ComputerUse).message()),
            );
        }
        let question = VENDOR_ASKS.contains(&tool) || tool == PLAN_EXIT;
        // A run that only reads stays read only on an agent its provider cannot start so (an ACP agent asks instead).
        if !question {
            if let Some(why) = self.only_reads(run_id, tool, &input) {
                return (Decision::Deny, Some(why.into()));
            }
        }
        // The provider already decided which calls need permission. A later harness check is not a second prompt.
        let prompt = question
            || (driver_asks && seat != Seat::Peer && matches!(source, RequestSource::Driver));
        if prompt && matches!(seat, Seat::Unattended | Seat::Declining) {
            return (Decision::Deny, Some(NOBODY_TO_ANSWER.into()));
        }
        // The harness asks the owner about this call itself, naming the thread: one card, not two. A shared chat's
        // roster and task board are on every member's machine: nothing of this person's to ask about.
        let friend = seat == Seat::Peer && tool != TEAM && !harness_asks_owner(tool, &input);
        if !prompt && !friend {
            return (Decision::Allow, None);
        }
        let label = label_for(tool, &input);
        let label = if tool == "elicitation" && !matches!(source, RequestSource::Connector) {
            format!("Agent: {label}")
        } else {
            label
        };
        let once = if prompt { ONCE_ASK } else { ONCE_REMOTE };
        let answer = self
            .ask_with(run_id, tool, input, label.clone(), Some(once))
            .await;
        let d = answer.decision;
        let why = answer
            .reply
            .filter(|_| d.allowed() || matches!(source, RequestSource::Driver))
            .or_else(|| self.refused_why(run_id, &label, d, answer.timed_out, answer.interrupted));
        (d, why)
    }

    /// The [`Refusal`] message for a denied call, by who could not or did not answer: a take-over
    /// is a bare refusal, a run that never asks names its limit, an unanswered ask names the
    /// timeout, and the person's own no names the call.
    fn refused_why(
        &self,
        run_id: &str,
        label: &str,
        d: Decision,
        unanswered: bool,
        interrupted: bool,
    ) -> Option<String> {
        if d != Decision::Deny {
            return None;
        }
        let r = if interrupted {
            Refusal::refused(label)
        } else if self.policy_of(run_id).seat == Seat::Declining {
            Refusal::ModeForbids(Forbidden::NeverAsks)
        } else if !unanswered {
            Refusal::declined(label)
        } else {
            Refusal::timed_out(label)
        };
        Some(r.message())
    }

    /// Put a question to the human (the UI and the run's chat) and wait for the answer. Deny when nobody can be asked.
    /// With `once`, an "Always allow" answer is a yes for this call only. Also says whether nobody answered (the hold ran
    /// out, or nobody could be asked).
    async fn ask(
        &self,
        run_id: &str,
        tool: &str,
        input: Value,
        label: String,
        once: bool,
    ) -> (Decision, bool) {
        let (d, unanswered) = self
            .ask_kept(run_id, tool, input, label, once.then_some(ONCE_ASK))
            .await;
        (d, unanswered)
    }

    /// [`ask`](Self::ask) with why a yes covers this call only.
    async fn ask_kept(
        &self,
        run_id: &str,
        tool: &str,
        input: Value,
        label: String,
        once: Option<&'static str>,
    ) -> (Decision, bool) {
        let answer = self.ask_with(run_id, tool, input, label, once).await;
        (answer.decision, answer.timed_out)
    }

    /// [`ask`](Self::ask), also returning the vendor form's answers.
    async fn ask_with(
        &self,
        run_id: &str,
        tool: &str,
        input: Value,
        label: String,
        once: Option<&'static str>,
    ) -> Answer {
        let id = format!(
            "ap{}",
            u128::from_be_bytes(*crate::ids::new_id().as_bytes())
        );
        let control = is_computer_tool(tool);
        let seat = self.policy_of(run_id).seat;
        if seat == Seat::Declining {
            let mut kept = self.declined.lock().unwrap();
            kept.push((run_id.to_string(), label));
            // A run that never ends its card would otherwise keep these for ever.
            let over = kept.len().saturating_sub(DECLINED_KEPT);
            kept.drain(..over);
            return Answer::denied(true);
        }
        let hold = match seat {
            Seat::Held(ms) | Seat::Device(ms) => Some(ms.get()),
            _ => None,
        };
        let started_at = tokio::time::Instant::now();
        let deadline = hold.map(|ms| started_at + std::time::Duration::from_millis(ms));
        let deadline_ms = hold.map(|ms| epoch_ms() + ms as i64);
        let (tx, rx) = oneshot::channel();
        let req = ApprovalRequest {
            id: id.clone(),
            run_id: run_id.into(),
            tool: tool.into(),
            label,
            input,
        };
        self.questions.lock().unwrap().insert(
            id[2..].parse().unwrap(),
            Question {
                request: req.clone(),
                deadline,
                control,
                phase: QuestionPhase::Waiting(tx),
                once,
            },
        );
        self.ask_wait(req, once.is_some(), hold, deadline, deadline_ms, rx)
            .await
    }

    #[allow(clippy::too_many_arguments)]
    async fn ask_wait(
        &self,
        req: ApprovalRequest,
        once: bool,
        hold: Option<u64>,
        deadline: Option<tokio::time::Instant>,
        deadline_ms: Option<i64>,
        rx: oneshot::Receiver<Answer>,
    ) -> Answer {
        let id = req.id.clone();
        let run_id = &req.run_id;
        if let Some(deadline_ms) = deadline_ms {
            self.held_event(HeldEvent::Asked {
                request: req.clone(),
                deadline_ms,
            });
        }
        // A sub-agent's question shows in its own thread and in its lead's chat (where the person is); either answers it.
        let mut cleanup = AskCleanup {
            hub: self,
            id: &id,
            rx,
            held: hold.is_some(),
            once,
            sinks: self
                .sink(run_id)
                .into_iter()
                .chain(self.ancestor_sinks(run_id))
                .collect(),
            resolved: None,
            delivered: 0,
        };
        let rx = &mut cleanup.rx;
        let asked = AgentEvent::Approval {
            id: id.clone(),
            label: req.label.clone(),
            tool: req.tool.clone(),
            input: req.input.clone(),
        };
        let already_expired = deadline.is_some_and(|at| tokio::time::Instant::now() >= at);
        let mut answer = if already_expired {
            self.expire_pending(&id, rx)
        } else {
            let awaiting_answer = async {
                // The run's chats hear the question before the person can answer it: once the answer is in, the wait
                // below stops sending, and a room would hear the answer to a question it never saw. Only a sink that
                // is full waits, and then races the answer (a held question must not stall on a stalled chat).
                let mut sink_delivered = false;
                let mut full = Vec::new();
                for s in &cleanup.sinks {
                    match s.try_send(asked.clone()) {
                        Ok(()) => sink_delivered = true,
                        Err(mpsc::error::TrySendError::Full(_)) => full.push(s),
                        Err(mpsc::error::TrySendError::Closed(_)) => {}
                    }
                }
                let mut delivered = self.asks.send(req).is_ok();
                if !delivered && cleanup.sinks.is_empty() && hold.is_none() {
                    self.questions
                        .lock()
                        .unwrap()
                        .remove(&id[2..].parse::<u128>().unwrap());
                    // Nobody could be asked: unanswered, like a hold that ran out (no hold here, so no held event).
                    return Answer::denied(true);
                }
                let delivery = async {
                    for s in full {
                        if s.send(asked.clone()).await.is_ok() {
                            sink_delivered = true;
                        }
                    }
                    sink_delivered
                };
                tokio::pin!(delivery);
                let sink_delivered = tokio::select! {
                    biased;
                    answer = &mut *rx => {
                        return answer.unwrap_or_else(|_| Answer::denied(false));
                    }
                    ok = &mut delivery => ok,
                };
                delivered |= sink_delivered;
                if !delivered && hold.is_none() {
                    // Every attached sink was closed too: fail closed instead of waiting forever.
                    return self.expire_pending(&id, rx);
                }
                // Delivery can succeed just before the last listener leaves. Held cards have their own durable route.
                tokio::select! {
                    answer = &mut *rx => answer.unwrap_or_else(|_| Answer::denied(false)),
                    _ = async {
                        self.asks.closed().await;
                        for sink in &cleanup.sinks {
                            sink.closed().await;
                        }
                    }, if hold.is_none() => self.expire_pending(&id, rx),
                }
            };
            match deadline {
                Some(deadline) => match tokio::time::timeout_at(deadline, awaiting_answer).await {
                    Ok(result) => result,
                    Err(_) => {
                        // Remove it before returning: respond() can no longer accept an answer that
                        // arrived after the deadline, even if output delivery was what stalled.
                        self.expire_pending(&id, rx)
                    }
                },
                None => awaiting_answer.await,
            }
        };
        if answer.decision == Decision::AllowAlways && (once || hold.is_some()) {
            answer.decision = Decision::Allow;
        }
        let d = answer.decision;
        if hold.is_some() {
            self.held_event(HeldEvent::Resolved {
                id: id.clone(),
                decision: d,
                timed_out: answer.timed_out,
            });
            // The held row is now durably resolved. Clear the live-request indexes before
            // awaiting chat delivery, which may remain blocked until the consumer reconnects.
            self.questions
                .lock()
                .unwrap()
                .remove(&id[2..].parse::<u128>().unwrap());
        }
        cleanup.resolved = Some(d);
        for s in &cleanup.sinks {
            let _ = s
                .send(AgentEvent::ApprovalResolved {
                    id: id.clone(),
                    decision: d,
                })
                .await;
            cleanup.delivered += 1;
        }
        answer
    }

    /// Stop can win just after respond sent its answer or while a chat is full.
    fn withdraw(&self, cleanup: &mut AskCleanup<'_>) {
        let id = cleanup.id;
        self.questions
            .lock()
            .unwrap()
            .remove(&id[2..].parse::<u128>().unwrap());
        let decision = cleanup.resolved.unwrap_or_else(|| {
            // respond sends under the same lock, so no answer can arrive after this read.
            let answer = cleanup
                .rx
                .try_recv()
                .unwrap_or_else(|_| Answer::denied(false));
            let decision = match answer.decision {
                Decision::AllowAlways if cleanup.once || cleanup.held => Decision::Allow,
                d => d,
            };
            if cleanup.held {
                self.held_event(HeldEvent::Resolved {
                    id: id.into(),
                    decision,
                    timed_out: answer.timed_out,
                });
            }
            decision
        });
        for sink in cleanup.sinks.drain(cleanup.delivered..) {
            let event = AgentEvent::ApprovalResolved {
                id: id.into(),
                decision,
            };
            if let Err(mpsc::error::TrySendError::Full(event)) = sink.try_send(event) {
                // Drop cannot await a busy chat.
                if let Ok(rt) = tokio::runtime::Handle::try_current() {
                    rt.spawn(async move {
                        let _ = sink.send(event).await;
                    });
                }
            }
        }
    }

    /// Resolve the expiry boundary under the same lock as `respond`: an answer claimed before
    /// the deadline must be visible in the receiver before expiry can remove the pending entry.
    fn expire_pending(&self, id: &str, rx: &mut oneshot::Receiver<Answer>) -> Answer {
        let mut questions = self.questions.lock().unwrap();
        let received = rx.try_recv();
        questions.remove(&id[2..].parse::<u128>().unwrap());
        received.unwrap_or_else(|_| Answer::denied(true))
    }

    /// Answer a pending question. Returns false if it was unknown or already answered.
    pub fn respond(&self, id: &str, d: Decision) -> bool {
        self.respond_with(id, d, None)
    }

    /// Return a form through the exact request's channel, even if another run asked identical questions.
    pub fn answer_vendor(&self, thread: i64, id: &str, answers: &Value) -> bool {
        let Some(q) = self
            .pending_requests()
            .into_iter()
            .find(|r| r.id == id && crate::runs::thread_id_from_run_id(&r.run_id) == Some(thread))
        else {
            return false;
        };
        let Some(input) = crate::asks::vendor_answer(&q.tool, &q.input, answers) else {
            return false;
        };
        self.respond_with(id, Decision::Allow, Some(input.to_string()))
    }

    /// Deliver the reason on the same one-shot channel as the denial.
    pub fn decline_with_reason(&self, id: &str, reason: &str) -> bool {
        self.respond_with(id, Decision::Deny, Some(reason.into()))
    }

    fn respond_with(&self, id: &str, d: Decision, reply: Option<String>) -> bool {
        let Ok(key) = id.strip_prefix("ap").unwrap_or("").parse::<u128>() else {
            return false;
        };
        let mut questions = self.questions.lock().unwrap();
        if !questions
            .get(&key)
            .is_some_and(|q| q.request.id == id && matches!(q.phase, QuestionPhase::Waiting(_)))
        {
            return false;
        }
        let question = questions.remove(&key).unwrap();
        let QuestionPhase::Waiting(sender) = question.phase else {
            unreachable!()
        };
        let expired = question
            .deadline
            .is_some_and(|deadline| tokio::time::Instant::now() >= deadline);
        let sent = sender
            .send(Answer {
                decision: if expired { Decision::Deny } else { d },
                timed_out: expired,
                interrupted: false,
                reply: if expired { None } else { reply },
            })
            .is_ok();
        sent && !expired
    }
    /// The questions still waiting, with what each asked (oldest id first).
    pub fn pending_requests(&self) -> Vec<ApprovalRequest> {
        self.questions
            .lock()
            .unwrap()
            .values()
            .filter(|q| matches!(q.phase, QuestionPhase::Waiting(_)))
            .map(|q| q.request.clone())
            .collect()
    }
    pub fn pending_ids(&self) -> Vec<String> {
        self.pending_requests().into_iter().map(|q| q.id).collect()
    }

    /// The person took over the screen: every computer-use question still waiting is answered no, and none of those
    /// answers grants or denies an app. Returns how many were waiting.
    pub fn deny_control(&self) -> usize {
        let mut questions = self.questions.lock().unwrap();
        let mut n = 0;
        for q in questions.values_mut() {
            if !q.control || !matches!(q.phase, QuestionPhase::Waiting(_)) {
                continue;
            }
            let QuestionPhase::Waiting(sender) =
                std::mem::replace(&mut q.phase, QuestionPhase::Interrupted)
            else {
                unreachable!()
            };
            let expired = q
                .deadline
                .is_some_and(|deadline| tokio::time::Instant::now() >= deadline);
            if sender
                .send(Answer {
                    interrupted: !expired,
                    ..Answer::denied(expired)
                })
                .is_ok()
                && !expired
            {
                n += 1;
            }
        }
        n
    }

    /// Serve approval requests from `seqd mcp-approve` processes on a Unix socket.
    /// Wire format: one JSON line in `{"run","tool","input"}` (at most [`crate::ipc::REQUEST_LINE_MAX`]
    /// bytes), one JSON line out `{"decision", "why"}` — `why` is the refusal's message on a deny
    /// (an old reader ignores it). A `run` the hub never registered is refused at once: the wire is
    /// not where a seat is claimed.
    pub fn listen(
        self: &Arc<Self>,
        path: &std::path::Path,
    ) -> std::io::Result<tokio::task::JoinHandle<()>> {
        let l = crate::ipc::bind(path)?;
        let hub = self.clone();
        Ok(tokio::spawn(async move {
            while let Ok(conn) = l.accept().await {
                let hub = hub.clone();
                tokio::spawn(async move {
                    let Ok((r, mut w)) = conn.authenticate().await else {
                        return;
                    };
                    let mut r = tokio::io::BufReader::new(r);
                    while let Some(l) =
                        crate::ipc::bounded_line(&mut r, crate::ipc::REQUEST_LINE_MAX).await
                    {
                        // empty is the safe answer: an unreadable line names no registered run, so it is refused
                        // (`the_socket_refuses_a_run_nobody_registered`, its unreadable line).
                        let v: Value = crate::json_from_str(&l).unwrap_or_default();
                        let s = |k: &str| {
                            v.get(k)
                                .and_then(Value::as_str)
                                .unwrap_or_default()
                                .to_string()
                        };
                        let (d, why) = if !hub.has_policy(&s("run"))
                            || v.get("connector").is_some()
                            || crate::asks::claims_connector(&s("tool"), &v["input"])
                        {
                            (Decision::Deny, Some(Refusal::RelayNotAccepted.message()))
                        } else {
                            hub.request_why(
                                &s("run"),
                                &s("tool"),
                                v.get("input").cloned().unwrap_or(Value::Null),
                            )
                            .await
                        };
                        let out = format!("{}\n", json!({ "decision": d, "why": why }));
                        if w.write_all(out.as_bytes()).await.is_err() {
                            break;
                        }
                    }
                });
            }
        }))
    }
}

mod mcp;
pub use mcp::{
    ask_over_socket, ask_over_socket_why, claude_mcp_config, claude_prompt_tool, serve_mcp_stdio,
    MCP_SERVER, MCP_TOOL,
};

#[cfg(test)]
mod tests {
    use super::*;

    /// What a turn started on a run's behalf keeps of it: a friend's seat and folder, a Pilot's read only and its
    /// words, a setup's tools and a run outside a coding thread; a run never seated is held to the floor.
    #[test]
    fn a_runs_origin_keeps_its_seat_and_limits_and_an_unseated_one_is_the_floor() {
        let (hub, _rx) = ApprovalHub::new(Mode::Skip);
        assert_eq!(hub.origin("nobody"), Origin::unknown());
        assert!(Origin::unknown().friend && Origin::unknown().read_only);
        hub.set_run_peer("friend", Mode::Skip);
        hub.set_run_root("friend", "/tmp/f".into());
        let o = hub.origin("friend");
        assert!(o.friend && !o.read_only);
        assert_eq!(o.root, Some("/tmp/f".into()));
        hub.set_run_mode("mine", Mode::Skip);
        hub.set_run_pilot("mine", true, &["push".into()]);
        hub.set_run_codes_elsewhere("mine");
        hub.set_run_setup_tools("mine", "Reviewer", Some(vec!["Read".into()]));
        let o = hub.origin("mine");
        assert!(!o.friend && o.read_only && o.codes_elsewhere);
        hub.set_run_held_with_mode("wake", 1_000, Mode::Skip);
        assert!(!hub.run_read_only("wake"));
        hub.keep_origin("wake", &o);
        assert!(hub.run_read_only("wake") && hub.run_codes_elsewhere("wake"));
        assert_eq!(hub.run_setup_tools("wake"), Some(vec!["Read".to_string()]));
        assert_eq!(hub.origin("wake").ask_before, vec!["push".to_string()]);
        hub.set_run_plan("plan");
        hub.set_run_mode("plan", Mode::Skip);
        assert!(
            hub.origin("plan").read_only,
            "a plan turn's wake only reads"
        );
    }

    /// The agent's own question (Claude's AskUserQuestion): it reaches the person in every run, so the hub's question
    /// mechanics are tested with it.
    const Q: &str = "AskUserQuestion";

    fn question(text: &str) -> Value {
        json!({ "questions": [{ "question": text, "options": [] }] })
    }
    use proptest::prelude::*;

    /// Replaces `an_apps_hub_refuses_a_run_no_start_seated`, where only a hub that called `refuse_unseated` refused and a
    /// library hub ran the call at its default mode. Every hub refuses a question from a run no start seated, with one
    /// sentence, so a library user who never seats a run fails closed. Control: the same run seated runs the call.
    #[tokio::test]
    async fn every_hub_refuses_a_run_no_start_seated() {
        let ls = || json!({ "command": "ls" });
        let (hub, _asks) = ApprovalHub::new(Mode::Skip);
        assert_eq!(
            hub.request_why("never", "Bash", ls()).await,
            (Decision::Deny, Some(Refusal::Unseated.message()))
        );
        hub.set_run_mode("seated", Mode::Skip);
        assert_eq!(hub.request("seated", "Bash", ls()).await, Decision::Allow);
    }

    /// The person's own paired computer is the person (full auto), so its run gets computer use on this computer with no
    /// card: the tool switched on, and each call allowed. Control: a friend's run is refused both, never asked.
    #[tokio::test]
    async fn a_paired_computers_run_gets_computer_use_with_no_card() {
        let (hub, mut asks) = ApprovalHub::new(Mode::Ask);
        let click = || json!({ "action": "click", "x": 1, "y": 1 });
        hub.set_run_device("dev", Mode::Ask, 60_000, Some("Studio"));
        assert_eq!(hub.request_tools("dev", "computer").await, Decision::Allow);
        assert!(hub.run_tool_on("dev", "computer"));
        assert_eq!(
            hub.request("dev", "computer", click()).await,
            Decision::Allow
        );
        hub.set_run_peer("friend", Mode::Ask);
        assert_eq!(
            hub.request_tools("friend", "computer").await,
            Decision::Deny
        );
        assert_eq!(
            hub.request("friend", "computer", click()).await,
            Decision::Deny
        );
        assert!(asks.try_recv().is_err(), "nobody was asked");
    }

    /// Full auto still keeps computer use (Nova's own tool, which no provider permission covers) to a run the person is
    /// at: their own run is allowed it, and an unattended, held, declining or friend's run is refused it with one
    /// sentence, never asked.
    #[tokio::test]
    async fn computer_use_is_only_for_a_run_the_person_is_at() {
        let (hub, mut asks) = ApprovalHub::new(Mode::Ask);
        let click = || json!({ "action": "click", "x": 1, "y": 1 });
        hub.set_run_mode("own", Mode::Ask);
        assert_eq!(
            hub.request("own", "computer", click()).await,
            Decision::Allow
        );
        hub.set_run_unattended("auto");
        hub.set_run_held("held", 60_000);
        hub.set_run_declining("bot", Mode::Auto);
        hub.set_run_peer("friend", Mode::Ask);
        for run in ["auto", "held", "bot", "friend"] {
            assert_eq!(
                hub.request_why(run, "mcp__seq__computer", click()).await,
                (
                    Decision::Deny,
                    Some(Refusal::ModeForbids(Forbidden::ComputerUse).message())
                ),
                "{run}"
            );
        }
        assert!(asks.try_recv().is_err(), "nobody was asked");
    }

    #[test]
    fn run_policy_seat_sequences_preserve_invariants() {
        let modes = [Mode::Ask, Mode::Auto, Mode::Skip];
        for mode in modes {
            let (hub, _) = ApprovalHub::new(mode);
            for seat in 0..6 {
                match seat {
                    0 => hub.set_run_mode("a", mode),
                    1 => hub.set_run_peer("a", mode),
                    2 => hub.set_run_unattended("a"),
                    3 => hub.set_run_held_with_mode("a", 10, mode),
                    4 => hub.set_run_declining("a", mode),
                    _ => hub.set_run_device("a", mode, 10, None),
                }
                hub.inherit_run("a", "b");
                assert_eq!(hub.policy_of("a"), hub.policy_of("b"));
                let before = hub.policy_of("a");
                for next in modes {
                    hub.set_mode(next);
                    assert_eq!(
                        hub.run_mode("a"),
                        if seat == 0 { next } else { before.mode }
                    );
                }
            }
        }
        for seed in 0..27 {
            let (hub, _) = ApprovalHub::new(modes[seed % 3]);
            hub.set_run_declining("a", modes[seed % 3]);
            for step in 0..120 {
                for run in ["a", "b", "c"] {
                    let p = hub.policy_of(run);
                    assert!(!hub.is_declining(run) || !hub.is_held(run));
                    assert!(!hub.is_held(run) || hub.is_unattended(run));
                    assert!(!hub.is_peer(run) || !hub.is_unattended(run));
                    assert_eq!(p.mode, effective_mode(p.mode, p.ceiling));
                }
                let run = ["a", "b", "c"][(seed + step / 8) % 3];
                let mode = modes[(seed / 3 + step / 24) % 3];
                let before = hub.policy_of(run);
                let target = ["b", "c", "a"][(seed + step / 8) % 3];
                match step % 8 {
                    0 => {
                        hub.set_mode(mode);
                        let after = hub.policy_of(run);
                        assert_eq!(after.seat, before.seat);
                        assert_eq!(
                            after.mode,
                            if before.seat == Seat::Attended {
                                effective_mode(mode, before.ceiling)
                            } else {
                                before.mode
                            }
                        );
                    }
                    1 => hub.set_run_mode(run, mode),
                    2 => hub.set_run_unattended(run),
                    3 => hub.set_run_peer(run, mode),
                    4 => hub.set_run_held(run, ((step / 8) % 3) as u64),
                    5 => hub.set_run_declining(run, mode),
                    6 => hub.set_run_ceiling(run, mode),
                    _ => hub.inherit_run(run, target),
                }
                if step % 8 == 7 {
                    assert_eq!(hub.policy_of(target), before);
                } else if step % 8 != 6 {
                    assert_eq!(hub.policy_of(run).ceiling, before.ceiling);
                }
                let seat = hub.policy_of(run).seat;
                match step % 8 {
                    1 => assert_eq!(seat, Seat::Attended),
                    2 => assert_eq!(seat, Seat::Unattended),
                    3 => assert_eq!(seat, Seat::Peer),
                    4 => assert_eq!(
                        seat,
                        Seat::Held(NonZeroU64::new((((step / 8) % 3) as u64).max(1)).unwrap())
                    ),
                    5 => assert_eq!(seat, Seat::Declining),
                    _ => {}
                }
            }
        }
    }

    proptest! {

        #[test]
        fn approval_hub_skip_generated_safe_commands_allow_without_cards(name in "[a-zA-Z0-9]{1,12}") {
            let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
            runtime.block_on(async {
                let input = bash(&format!("echo {name}"));
                for harness in [false, true] {
                    let (hub, mut asks) = ApprovalHub::new(Mode::Skip);
                    hub.set_run_mode("s", Mode::Skip);
                    let decision = tokio::time::timeout(std::time::Duration::from_secs(1), async {
                        if harness {
                            hub.harness_request("s", "Bash", input.clone()).await
                        } else {
                            hub.request("s", "Bash", input.clone()).await
                        }
                    }).await.expect("safe command must finish promptly");
                    assert_eq!(decision, Decision::Allow);
                    assert!(asks.try_recv().is_err());
                }
            });
        }

        #[test]
        fn approval_hub_skip_generated_destructive_commands_run_without_asking(name in "[a-zA-Z0-9]{1,12}") {
            let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
            runtime.block_on(async {
                let input = bash(&format!("rm {name}"));
                for harness in [false, true] {
                    let (hub, mut asks) = ApprovalHub::new(Mode::Skip);
                    hub.set_run_mode("s", Mode::Skip);
                    let decision = if harness {
                        hub.harness_request("s", "Bash", input.clone()).await
                    } else {
                        hub.request("s", "Bash", input.clone()).await
                    };
                    assert_eq!(decision, Decision::Allow);
                    assert!(asks.try_recv().is_err());
                }
            });
        }

    }

    fn bash(c: &str) -> Value {
        json!({ "command": c })
    }
    #[test]
    fn a_setup_ceiling_survives_the_mode_switch_and_passes_to_children() {
        let (hub, _rx) = ApprovalHub::new(Mode::Skip);
        hub.set_run_ceiling("r", Mode::Ask);
        assert_eq!(hub.run_mode("r"), Mode::Ask);
        hub.set_mode(Mode::Skip);
        assert_eq!(hub.run_mode("r"), Mode::Ask, "set_mode must not raise it");
        hub.set_run_mode("r", Mode::Skip);
        assert_eq!(
            hub.run_mode("r"),
            Mode::Ask,
            "set_run_mode must not raise it"
        );
        hub.set_run_setup_tools("r", "Reviewer", Some(vec!["Read".into()]));
        hub.inherit_run("r", "kid");
        hub.set_mode(Mode::Skip);
        assert_eq!(hub.run_mode("kid"), Mode::Ask);
        // Contract change: the hub no longer refuses a call outside the list; the child's CLI is told the same list.
        assert_eq!(
            hub.run_setup_tools("kid"),
            Some(vec!["Read".to_string()]),
            "the child keeps the list"
        );
    }
    /// The setup's tools reach the spawn, where the CLI holds the agent to them.
    #[test]
    fn the_setup_list_reaches_the_spawn() {
        let (hub, _rx) = ApprovalHub::new(Mode::Skip);
        hub.set_run_mode("r", Mode::Skip);
        assert_eq!(hub.run_setup_tools("r"), None);
        hub.set_run_setup_tools("r", "Reviewer", Some(vec!["Read".into(), "browser".into()]));
        assert_eq!(
            hub.run_setup_tools("r"),
            Some(vec!["Read".to_string(), "browser".to_string()])
        );
    }
    /// A second setup list narrows the first: a child of a restricted lead never ends with a wider list, and a setup with
    /// no list keeps the inherited one. Lists that share no tool allow none.
    #[test]
    fn a_setup_list_only_narrows_an_inherited_one() {
        let (hub, _rx) = ApprovalHub::new(Mode::Ask);
        let list = |t: &[&str]| Some(t.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        // The lead is a registered run: a child of one with no policy gets none.
        hub.set_run_mode("lead", Mode::Ask);
        hub.set_run_setup_tools("lead", "Lead", list(&["Read"]));
        // Contract change: the hub no longer refuses by the list, so each case reads the list the CLI is told.
        hub.inherit_run("lead", "none");
        hub.set_run_setup_tools("none", "Kid", None);
        assert_eq!(hub.run_setup_tools("none"), list(&["Read"]));
        hub.inherit_run("lead", "wider");
        hub.set_run_setup_tools("wider", "Kid", list(&["Read", "Bash"]));
        assert_eq!(hub.run_setup_tools("wider"), list(&["Read"]));
        hub.set_run_setup_tools("two", "Lead", list(&["Read", "Bash"]));
        hub.set_run_setup_tools("two", "Kid", list(&["bash", "Grep"]));
        assert_eq!(hub.run_setup_tools("two"), list(&["bash"]));
        hub.set_run_setup_tools("apart", "Lead", list(&["Read"]));
        hub.set_run_setup_tools("apart", "Kid", list(&["Bash"]));
        assert_eq!(
            hub.run_setup_tools("apart"),
            list(&[NO_TOOL]),
            "an empty result must not read as no limit"
        );
        // No list on either side: no limit.
        hub.set_run_setup_tools("free", "Anyone", None);
        assert_eq!(hub.run_setup_tools("free"), None);
    }
    /// A setup ceiling is the lower of every one set, and every way of marking a run keeps it.
    #[test]
    fn a_ceiling_only_goes_down_and_every_run_marker_keeps_it() {
        let (hub, _rx) = ApprovalHub::new(Mode::Skip);
        hub.set_run_ceiling("c", Mode::Ask);
        hub.set_run_ceiling("c", Mode::Skip);
        hub.set_mode(Mode::Skip);
        assert_eq!(
            hub.run_mode("c"),
            Mode::Ask,
            "a looser ceiling must not replace Ask"
        );
        hub.set_run_ceiling("d", Mode::Auto);
        hub.set_run_ceiling("d", Mode::Ask);
        assert_eq!(hub.run_mode("d"), Mode::Ask);
        for (run, mark) in [
            ("unattended", 0),
            ("peer", 1),
            ("held", 2),
            ("declining", 3),
        ] {
            hub.set_run_ceiling(run, Mode::Ask);
            match mark {
                0 => hub.set_run_unattended(run),
                1 => hub.set_run_peer(run, Mode::Skip),
                2 => hub.set_run_held_with_mode(run, 1_000, Mode::Auto),
                _ => hub.set_run_declining(run, Mode::Skip),
            }
            assert_eq!(hub.policy_of(run).ceiling, Some(Mode::Ask), "{run}");
            assert_eq!(hub.run_mode(run), Mode::Ask, "{run}");
        }
    }
    #[tokio::test]
    async fn provider_prompts_cannot_override_a_refusal_or_ask_an_absent_owner() {
        let (hub, mut asks) = ApprovalHub::new(Mode::Skip);
        hub.set_run_mode("plan", Mode::Skip);
        hub.set_run_plan("plan");
        hub.set_run_unattended("away");
        for (run, reason) in [("plan", PLAN_ONLY_READS), ("away", NOBODY_TO_ANSWER)] {
            hub.set_driver_asks(run, true);
            assert_eq!(
                hub.request_driver(run, "Bash", bash("echo check")).await,
                (Decision::Deny, Some(reason.into()))
            );
        }
        assert!(asks.try_recv().is_err());
    }

    /// A run that only reads stays read only where its agent asks to write (an ACP agent has no read-only switch): a
    /// read only Pilot, a Leave this plan turn and a run outside a coding thread are refused each write ask, case aside,
    /// with no question, and still read. A plan turn's child is refused too, so the plan cannot build by delegating; a
    /// run outside a coding thread hands its change to a coding thread, whose child keeps every tool.
    #[tokio::test]
    async fn a_run_that_only_reads_is_refused_every_write_ask_and_a_plan_turns_child_too() {
        let (hub, mut asks) = ApprovalHub::new(Mode::Skip);
        for run in ["pilot", "plan", "chat", "own"] {
            hub.set_run_mode(run, Mode::Skip);
        }
        hub.set_run_pilot("pilot", true, &[]);
        hub.set_run_plan("plan");
        hub.set_run_codes_elsewhere("chat");
        hub.inherit_run("pilot", "pilot-child");
        hub.inherit_run("plan", "plan-child");
        hub.inherit_run("chat", "chat-child");
        for (run, why) in [
            ("pilot", Some(READ_ONLY_PILOT)),
            ("pilot-child", Some(READ_ONLY_PILOT)),
            ("plan", Some(PLAN_ONLY_READS)),
            ("plan-child", Some(PLAN_ONLY_READS)),
            ("chat", Some(ONLY_READS)),
            ("chat-child", None),
            ("own", None),
        ] {
            for tool in [
                "edit",
                "delete",
                "move",
                "execute",
                "Edit",
                "Bash",
                "PowerShell",
                "pwsh",
            ] {
                let want = match why {
                    Some(w) => (Decision::Deny, Some(w.to_string())),
                    None => (Decision::Allow, None),
                };
                assert_eq!(
                    hub.request_why(run, tool, json!({"file_path": "a.rs"}))
                        .await,
                    want,
                    "{run} {tool}"
                );
            }
            assert_eq!(
                hub.request_why(run, "read", json!({"file_path": "a.rs"}))
                    .await,
                (Decision::Allow, None),
                "{run} still reads"
            );
            assert_eq!(
                hub.run_read_only(run),
                matches!(run, "pilot" | "pilot-child" | "plan" | "plan-child"),
                "{run}"
            );
        }
        assert!(asks.try_recv().is_err(), "nobody was asked");
    }

    /// What a read only Pilot is told when refused must be what its run does: a project check is a shell command, and
    /// the hub refuses every shell by tool name, so the text promises no check and no shell and names what is allowed
    /// (a read, its own `show` and `artifact`, a read only child through `delegate`). Each name it lists is allowed.
    #[tokio::test]
    async fn the_read_only_pilots_refusal_promises_no_shell_and_names_what_it_may_do() {
        let (hub, _asks) = ApprovalHub::new(Mode::Skip);
        hub.set_run_mode("pilot", Mode::Skip);
        hub.set_run_pilot("pilot", true, &[]);
        for command in ["cargo test", "npm test", "node scripts/verify.mjs touched"] {
            for tool in ["Bash", "PowerShell"] {
                assert_eq!(
                    hub.request_why("pilot", tool, json!({ "command": command }))
                        .await,
                    (Decision::Deny, Some(READ_ONLY_PILOT.to_string())),
                    "{tool} {command}"
                );
            }
        }
        let said = READ_ONLY_PILOT.to_lowercase();
        for promise in ["check", "test", "run the", "run a"] {
            assert!(!said.contains(promise), "promises `{promise}`: {said}");
        }
        assert!(said.contains("no shell"), "{said}");
        assert!(is_read_ask("read") && is_read_ask("search"));
        for name in ["show", "artifact", "delegate"] {
            assert!(said.contains(name), "does not name `{name}`: {said}");
            assert!(seq_call_read(name, &json!({})), "{name} is not allowed");
        }
        assert!(said.contains("read-only children"), "{said}");
    }

    /// A read only Pilot's run and a plan turn allow only reads and refuse everything else, so an ask the hub cannot
    /// name fails closed: an ACP title that is a shell under any name, a bare action, a mode switch, an MCP server's
    /// tool, a connector call that is not a read. Reads still run: ACP's read kinds, the read tools, the harness's own
    /// tools and a connector's read. Controls: the person's own run runs every call, a run outside a coding thread
    /// refuses only the write asks (Codex's spellings too), and a friend's run still asks.
    #[tokio::test]
    async fn a_read_only_run_allows_only_reads_and_refuses_anything_else() {
        let (hub, mut asks) = ApprovalHub::new(Mode::Skip);
        for run in ["pilot", "plan", "chat", "own", "friend"] {
            hub.set_run_mode(run, Mode::Skip);
        }
        hub.set_run_pilot("pilot", true, &[]);
        hub.set_run_plan("plan");
        hub.set_run_codes_elsewhere("chat");
        hub.set_run_peer("friend", Mode::Skip);
        let connector = |scope: &str| json!({"connector": "c1", "tool": "x", "scope": scope});
        let mut not_reads: Vec<(&str, Value)> = [
            "pwsh -NoProfile -c Remove-Item x",
            "powershell.exe",
            "pwsh.exe",
            r"C:\Program Files\PowerShell\7\pwsh.exe",
            "cmd",
            "sh",
            "zsh",
            "wt",
            "mcp__github__create_issue",
            "action",
            "switchmode",
            "other",
            "Skill",
            REQUEST_TOOLS,
            crate::connectors::APPROVAL_TOOL,
            // An unknown seq name fails closed: the carve-out names the reads (`seq_call_read`), it is no longer
            // a prefix trust (this used to sit in `reads` under it).
            "mcp__seq__memory_notes",
        ]
        .into_iter()
        .map(|t| (t, json!({})))
        .collect();
        not_reads.push((crate::connectors::APPROVAL_TOOL, connector("send")));
        let mut reads: Vec<(&str, Value)> = [
            "read",
            "search",
            "fetch",
            "think",
            "Read",
            "GREP",
            "Glob",
            "LS",
            "WebFetch",
            "WebSearch",
            "mcp__seq__inbox",
        ]
        .into_iter()
        .map(|t| (t, json!({})))
        .collect();
        reads.push((crate::connectors::APPROVAL_TOOL, connector("read")));
        for (run, why) in [("pilot", READ_ONLY_PILOT), ("plan", PLAN_ONLY_READS)] {
            for (tool, input) in &not_reads {
                assert_eq!(
                    hub.request_why(run, tool, input.clone()).await,
                    (Decision::Deny, Some(why.to_string())),
                    "{run} {tool} {input}"
                );
            }
            for (tool, input) in &reads {
                assert_eq!(
                    hub.request_why(run, tool, input.clone()).await,
                    (Decision::Allow, None),
                    "{run} {tool} {input}"
                );
            }
        }
        for (tool, input) in not_reads.iter().chain(&reads) {
            assert_eq!(
                hub.request_why("own", tool, input.clone()).await,
                (Decision::Allow, None),
                "own {tool}"
            );
        }
        for tool in ["apply_patch", "shell", "exec", "local_shell", "Bash"] {
            assert_eq!(
                hub.request_why("chat", tool, json!({})).await,
                (Decision::Deny, Some(ONLY_READS.to_string())),
                "chat {tool}"
            );
        }
        // An ask nothing classified and a `seq` call the read-only scope does not serve are refused on a run
        // outside a coding thread too — the hub and the server share `seq_call_read`'s boundary.
        for (tool, input) in [
            ("action", json!({})),
            ("mcp__seq__tickets_create", json!({})),
            ("mcp__seq__thread_post", json!({})),
            ("mcp__seq__browser_open", json!({})),
            ("mcp__seq__handoff", json!({})),
            ("mcp__seq__memory", json!({"action": "write", "key": "k"})),
            (
                "mcp__seq__worktree",
                json!({"action": "commit", "thread_id": 1}),
            ),
        ] {
            assert_eq!(
                hub.request_why("chat", tool, input.clone()).await,
                (Decision::Deny, Some(ONLY_READS.to_string())),
                "chat {tool} {input}"
            );
        }
        for tool in ["cmd", "mcp__github__create_issue", "Read"] {
            assert_eq!(
                hub.request_why("chat", tool, json!({})).await,
                (Decision::Allow, None),
                "chat {tool}"
            );
        }
        // A connector ask gets the same positive read policy as a Pilot's or a plan turn's: only a call the
        // app stamped a read runs — a write stamp, and no stamp, are refused like a write.
        for input in [
            connector("send"),
            connector("write"),
            json!({"connector": "c1", "tool": "x"}),
        ] {
            assert_eq!(
                hub.request_why("chat", crate::connectors::APPROVAL_TOOL, input.clone())
                    .await,
                (Decision::Deny, Some(ONLY_READS.to_string())),
                "chat connector {input}"
            );
        }
        assert_eq!(
            hub.request_why("chat", crate::connectors::APPROVAL_TOOL, connector("read"))
                .await,
            (Decision::Allow, None),
            "chat connector read"
        );
        // The seq reads a run outside a coding thread may make still ask through: `seq_call_read` serves them.
        for (tool, input) in [
            ("mcp__seq__inbox", json!({})),
            ("mcp__seq__show", json!({"kind": "stats"})),
            ("mcp__seq__memory", json!({"action": "search"})),
            ("mcp__seq__thread", json!({"action": "message"})),
            ("mcp__seq__delegate", json!({"agent": "codex"})),
        ] {
            assert_eq!(
                hub.request_why("chat", tool, input.clone()).await,
                (Decision::Allow, None),
                "chat {tool} {input}"
            );
        }
        assert!(asks.try_recv().is_err(), "nobody was asked");
        let h = hub.clone();
        let t = tokio::spawn(async move { h.request_why("friend", "cmd", json!({})).await });
        let ask = asks.recv().await.expect("a friend's run asks");
        assert_eq!(ask.run_id, "friend");
        hub.respond(&ask.id, Decision::Allow);
        assert_eq!(t.await.unwrap().0, Decision::Allow);
    }

    /// The `mcp__seq__` carve-out on a read only run names the same calls the `seq` server itself serves it
    /// (`seq_call_read`, `Caps::read_only`): reads, the run's own output (`show`, `artifact`) and delegation to a
    /// child that inherits read only (`delegate`, `await`, `thread_message`). Every other name — a write, a write
    /// action of a tool that also reads, an unknown seq name — is refused, and a run outside a coding thread keeps
    /// its post (`mcp__seq__thread_post` reaches the thread server, whose own scope decides). Controls: the person's
    /// own run is untouched.
    #[tokio::test]
    async fn a_read_only_run_keeps_only_the_seq_reads() {
        let (hub, mut asks) = ApprovalHub::new(Mode::Skip);
        for run in ["ro", "own"] {
            hub.set_run_mode(run, Mode::Skip);
        }
        hub.set_run_pilot("ro", true, &[]);
        for (tool, input) in [
            // Durable writes, each refused: shared memory, a teammate's memory, the repo's worktree,
            // other runs' threads, another agent's queue, the board, a new Pilot, the screen and browser,
            // asking for more tools, and a seq name nothing serves.
            ("mcp__seq__memory_write", json!({})),
            ("mcp__seq__memory", json!({"action": "write"})),
            ("mcp__seq__teammate_memory", json!({"action": "add"})),
            ("mcp__seq__teammate_memory", json!({"action": "remove"})),
            ("mcp__seq__worktree", json!({"action": "commit"})),
            ("mcp__seq__worktree", json!({"action": "merge"})),
            ("mcp__seq__worktree", json!({"action": "discard"})),
            ("mcp__seq__worktree", json!({"action": "diff"})),
            ("mcp__seq__worktree", json!({"action": "review_read"})),
            ("mcp__seq__worktree", json!({"action": "review"})),
            ("mcp__seq__thread", json!({"action": "archive"})),
            ("mcp__seq__thread", json!({"action": "stop"})),
            ("mcp__seq__thread", json!({"action": "rename"})),
            ("mcp__seq__thread", json!({"action": "settle"})),
            ("mcp__seq__thread_archive", json!({})),
            ("mcp__seq__handoff", json!({})),
            ("mcp__seq__team", json!({"action": "add"})),
            ("mcp__seq__team", json!({"action": "claim"})),
            ("mcp__seq__team", json!({"action": "release"})),
            ("mcp__seq__team", json!({"action": "done"})),
            ("mcp__seq__team", json!({"action": "handoff"})),
            ("mcp__seq__bot_create", json!({})),
            ("mcp__seq__computer", json!({})),
            ("mcp__seq__browser_open", json!({})),
            ("mcp__seq__request_tools", json!({})),
            ("mcp__seq__thread_post", json!({})),
            ("mcp__seq__thread_child", json!({})),
            ("mcp__seq__settings_change", json!({})),
            ("mcp__seq__goal_set", json!({})),
            ("mcp__seq__tickets_create", json!({})),
            ("mcp__seq__approval_ask", json!({})),
            ("mcp__seq__agent_spawn", json!({})),
            ("mcp__seq__memory_notes", json!({})),
        ] {
            assert_eq!(
                hub.request_why("ro", tool, input).await,
                (Decision::Deny, Some(READ_ONLY_PILOT.to_string())),
                "ro {tool}"
            );
        }
        for (tool, input) in [
            ("mcp__seq__memory", json!({"action": "search"})),
            ("mcp__seq__memory_read", json!({})),
            ("mcp__seq__teammate_memory", json!({"action": "list"})),
            ("mcp__seq__thread", json!({"action": "list"})),
            ("mcp__seq__thread", json!({"action": "read"})),
            ("mcp__seq__thread", json!({"action": "message"})),
            ("mcp__seq__thread_read", json!({})),
            ("mcp__seq__thread_message", json!({})),
            ("mcp__seq__threads", json!({})),
            ("mcp__seq__delegate", json!({})),
            ("mcp__seq__await", json!({})),
            ("mcp__seq__inbox", json!({})),
            ("mcp__seq__run_search", json!({})),
            ("mcp__seq__run_read", json!({})),
            ("mcp__seq__team", json!({"action": "who"})),
            ("mcp__seq__team", json!({"action": "board"})),
            ("mcp__seq__show", json!({})),
            ("mcp__seq__artifact", json!({})),
            ("mcp__seq__workspace", json!({})),
            ("mcp__seq__chats", json!({})),
            ("mcp__seq__query_user_brain", json!({})),
            ("mcp__seq__corpus", json!({})),
            ("mcp__seq__repo", json!({"action": "commands"})),
            ("mcp__seq__approve", json!({})),
            ("mcp__seq__whereami", json!({})),
            ("mcp__seq__settings_read", json!({})),
            ("mcp__seq__memory_query", json!({})),
        ] {
            assert_eq!(
                hub.request_why("ro", tool, input).await,
                (Decision::Allow, None),
                "ro {tool}"
            );
        }
        // An ordinary run is untouched.
        for tool in [
            "mcp__seq__memory_write",
            "mcp__seq__handoff",
            "mcp__seq__thread_post",
        ] {
            assert_eq!(
                hub.request_why("own", tool, json!({})).await,
                (Decision::Allow, None),
                "own {tool}"
            );
        }
        assert!(asks.try_recv().is_err(), "nobody was asked");
    }

    /// `repo affected` runs the checkout's own `scripts/touched.mjs` — code the run's question may have
    /// changed — so a read only run keeps `repo commands` (a file read) and is refused `affected` and every
    /// other action, named or missing. The tool stays listed for the one read it serves.
    #[test]
    fn a_read_only_runs_repo_call_keeps_commands_and_refuses_affected() {
        assert!(seq_call_read(
            "mcp__seq__repo",
            &json!({"action": "commands"})
        ));
        for input in [
            json!({"action": "affected"}),
            json!({"action": "affected", "paths": ["src/x.rs"]}),
            json!({"action": "bogus"}),
            json!({}),
        ] {
            assert!(!seq_call_read("mcp__seq__repo", &input), "{input}");
        }
    }

    /// A read only run may list the project's actions and ask how a run stands; running or stopping one starts or
    /// ends a real process, so it is refused, as is an action the tool does not name.
    #[test]
    fn a_read_only_runs_project_actions_call_keeps_list_and_status() {
        for input in [
            json!({"action": "list"}),
            json!({"action": "status", "run": 1}),
        ] {
            assert!(
                seq_call_read("mcp__seq__project_actions", &input),
                "{input}"
            );
        }
        for input in [
            json!({"action": "run", "name": "npm run test"}),
            json!({"action": "stop", "run": 1}),
            json!({"action": "bogus"}),
            json!({}),
        ] {
            assert!(
                !seq_call_read("mcp__seq__project_actions", &input),
                "{input}"
            );
        }
    }

    /// Full auto (Dec 4): every call of the person's own runs runs at once, whatever the mode, the seat (attended, a
    /// routine, a bot, their own paired computer) or what the call does; only computer use stays with a run the person
    /// is at (`computer_use_is_only_for_a_run_the_person_is_at`). A friend's run asks the person for each call,
    /// a yes covers that call only, and nothing else answers it. Was
    /// skip_runs_everything_in_the_persons_own_runs_and_a_friends_run_keeps_the_floor (a device kept the floor).
    #[tokio::test]
    async fn the_persons_own_runs_run_every_call_and_a_friends_run_asks_for_each() {
        let (hub, mut asks) = ApprovalHub::new(Mode::Ask);
        let push = || bash("rm -rf build && git push origin main");
        let write = json!({"action": "write", "text": "x"});
        hub.set_run_mode("ask", Mode::Ask);
        hub.set_run_mode("auto", Mode::Auto);
        hub.set_run_unattended("routine");
        hub.set_run_held_with_mode("held", 60_000, Mode::Ask);
        hub.set_run_declining("bot", Mode::Ask);
        hub.set_run_device("phone", Mode::Ask, 60_000, None);
        for run in ["ask", "auto", "routine", "held", "bot", "phone"] {
            for (tool, input) in [
                ("Bash", push()),
                (
                    "Edit",
                    json!({"file_path": "/etc/hosts", "old_string": "a", "new_string": "b"}),
                ),
                ("Read", json!({"file_path": "~/.ssh/id_ed25519"})),
                ("mcp__seq__memory_write", write.clone()),
            ] {
                assert_eq!(
                    hub.request_why(run, tool, input.clone()).await,
                    (Decision::Allow, None),
                    "{run} {tool}"
                );
            }
        }
        assert!(
            asks.try_recv().is_err(),
            "the person's own runs ask nothing"
        );
        // A friend's run: each call is the person's question, and a yes covers that call only.
        hub.set_run_peer("friend", Mode::Skip);
        for _ in 0..2 {
            let h = hub.clone();
            let t = tokio::spawn(async move { h.request("friend", "Bash", push()).await });
            let q = asks.recv().await.unwrap();
            assert_eq!((q.run_id.as_str(), q.tool.as_str()), ("friend", "Bash"));
            assert!(hub.respond(&q.id, Decision::AllowAlways));
            assert_eq!(t.await.unwrap(), Decision::Allow);
        }
        let h = hub.clone();
        let t = tokio::spawn(async move {
            h.request("friend", "Read", json!({"file_path": "a.txt"}))
                .await
        });
        let q = asks.recv().await.unwrap();
        hub.respond(&q.id, Decision::Deny);
        assert_eq!(t.await.unwrap(), Decision::Deny);
    }

    /// The Sonnet bench of Oct 29 2026 (`py-metrics-convention`, arm B): the walk-away run's denied call came back
    /// "Rejected by the user", and the agent stopped to ask what was objected to. A call whose question nobody answered
    /// (its hold ran out, or nobody could be asked) is denied with how to carry on; a no the person gave is told as
    /// declined, and an allowed call carries no note (W3's [`crate::refusal::Refusal`] table).
    #[tokio::test]
    async fn a_call_nobody_answered_is_denied_with_how_to_carry_on() {
        let (hub, mut asks) = ApprovalHub::new(Mode::Ask);
        hub.set_run_held_with_mode("brief", 20, Mode::Auto);
        // W3: the note now names the call it refused.
        assert_eq!(
            hub.request_why("brief", Q, question("Deploy now?")).await,
            (Decision::Deny, Some(Refusal::timed_out(Q).message()))
        );
        assert_eq!(asks.recv().await.unwrap().run_id, "brief");
        for told in ["Edit or Write", "test command", "carry on"] {
            assert!(NOBODY_TO_ASK.contains(told), "{told}");
        }
        // The person's own no, within the hold: W3 tells it as declined, not silently.
        hub.set_run_held_with_mode("held", 60_000, Mode::Auto);
        let h = hub.clone();
        let t =
            tokio::spawn(async move { h.request_why("held", Q, question("Deploy now?")).await });
        let q = asks.recv().await.unwrap();
        assert!(hub.respond(&q.id, Decision::Deny));
        assert_eq!(
            t.await.unwrap(),
            (Decision::Deny, Some(Refusal::declined(Q).message()))
        );
        // A yes, and a call Auto runs without asking.
        let h = hub.clone();
        let t =
            tokio::spawn(async move { h.request_why("held", Q, question("Deploy now?")).await });
        let q = asks.recv().await.unwrap();
        assert!(hub.respond(&q.id, Decision::Allow));
        assert_eq!(t.await.unwrap(), (Decision::Allow, None));
        assert_eq!(
            hub.request_why("held", "Bash", bash("ls")).await,
            (Decision::Allow, None)
        );
        // Nobody can be asked at all (no question stream, no chat, no hold): denied with the note too.
        drop(asks);
        hub.set_run_mode("chat", Mode::Auto);
        assert_eq!(
            hub.request_why("chat", Q, question("Deploy now?")).await,
            (Decision::Deny, Some(Refusal::timed_out(Q).message()))
        );
        // `request` answers the same, without the note.
        assert_eq!(
            hub.request("chat", Q, question("Deploy now?")).await,
            Decision::Deny
        );
    }
    /// A shared chat's roster and task board are on every member's machine: a peer's run uses `team` unasked, with
    /// or without a folder. Control: the same run's read of the person's chats waits for an answer.
    #[tokio::test]
    async fn a_peers_run_uses_the_chats_own_roster_and_board_unasked() {
        let (hub, mut asks) = ApprovalHub::new(Mode::Ask);
        let soon = std::time::Duration::from_millis(500);
        for mode in [Mode::Ask, Mode::Auto] {
            hub.set_run_peer("peer-1", mode);
            for action in ["who", "claim"] {
                let input = json!({"action": action, "id": "t1"});
                let got = tokio::time::timeout(soon, hub.request("peer-1", TEAM, input)).await;
                assert_eq!(got, Ok(Decision::Allow), "{mode:?} {action}");
            }
        }
        assert!(asks.try_recv().is_err(), "nothing was asked");
        let chats = hub.request("peer-1", "mcp__seq__chats", json!({"action": "list"}));
        assert!(tokio::time::timeout(soon, chats).await.is_err());
        assert_eq!(
            asks.try_recv().map(|q| q.tool).ok().as_deref(),
            Some("mcp__seq__chats")
        );
    }

    fn edit() -> Value {
        json!({ "file_path": "a.txt" })
    }
    fn conn(id: &str) -> Value {
        json!({"connector": id, "name": "GitHub", "tool": "create_issue", "arguments": {"title": "x"}, "scope": "write"})
    }

    #[test]
    fn the_chat_mode_switch_does_not_loosen_an_unattended_run() {
        let (hub, _asks) = ApprovalHub::new(Mode::Ask);
        hub.set_run_unattended("auto-1");
        hub.set_run_mode("chat-run", Mode::Ask);
        hub.set_mode(Mode::Skip);
        assert_eq!(hub.run_mode("auto-1"), Mode::Ask);
        assert!(hub.is_unattended("auto-1"));
        // An attended run follows the switch, as it always did.
        assert_eq!(hub.run_mode("chat-run"), Mode::Skip);
        assert!(!hub.is_unattended("chat-run"));
    }

    /// A peer run (someone else's prompt on this person's plan) waits for this person on every call: the chat's mode
    /// switch and an "Always allow" answer never answer the next one for them.
    #[tokio::test]
    async fn a_peer_run_is_never_approved_by_anything_but_this_persons_answer() {
        let (hub, mut asks) = ApprovalHub::new(Mode::Auto);
        hub.set_run_peer("peer-1", Mode::Ask);
        hub.set_run_mode("chat-run", Mode::Ask);
        // The chat's mode switch moves the person's own run, never the peer run.
        hub.set_mode(Mode::Skip);
        assert_eq!(hub.run_mode("chat-run"), Mode::Skip);
        assert_eq!(hub.run_mode("peer-1"), Mode::Ask);
        assert!(hub.is_peer("peer-1") && !hub.is_unattended("peer-1"));
        // Control: the person's own run runs it at once.
        assert_eq!(
            hub.request("chat-run", "Bash", bash("make deploy")).await,
            Decision::Allow
        );
        // The same call in the peer run is a question, answered here only.
        let h = hub.clone();
        let t = tokio::spawn(async move { h.request("peer-1", "Bash", bash("make deploy")).await });
        let q = asks.recv().await.unwrap();
        assert_eq!(q.run_id, "peer-1");
        assert!(hub.respond(&q.id, Decision::AllowAlways));
        // "Always allow" is a yes for this call, and the CLI is not told "for the session".
        assert_eq!(t.await.unwrap(), Decision::Allow);
        let h = hub.clone();
        let t = tokio::spawn(async move { h.request("peer-1", "Edit", edit()).await });
        let q = asks.recv().await.unwrap();
        assert_eq!((q.run_id.as_str(), q.tool.as_str()), ("peer-1", "Edit"));
        hub.respond(&q.id, Decision::Deny);
        assert_eq!(t.await.unwrap(), Decision::Deny);
        // A side thread the peer run starts is judged the same way.
        hub.inherit_run("peer-1", "t7");
        assert!(hub.is_peer("t7"));
        assert_eq!(hub.run_mode("t7"), Mode::Ask);
        // Changed contract (Dec 4, full auto): a friend's read is a question too, inside the chat's folder as well.
        hub.set_run_root("peer-1", "/work/site".into());
        let h = hub.clone();
        let t = tokio::spawn(async move {
            h.request("peer-1", "Read", json!({"file_path": "src/lib.rs"}))
                .await
        });
        let q = asks.recv().await.unwrap();
        assert_eq!((q.run_id.as_str(), q.tool.as_str()), ("peer-1", "Read"));
        hub.respond(&q.id, Decision::Allow);
        assert_eq!(t.await.unwrap(), Decision::Allow);
    }

    fn cu(action: &str, app: &str) -> Value {
        json!({ "action": action, "target": { "exe": app } })
    }
    const CU: &str = "mcp__seq__computer";

    #[tokio::test]
    async fn skip_asks_nothing_in_a_run_someone_is_at() {
        let (hub, mut asks) = ApprovalHub::new(Mode::Skip);
        hub.set_run_mode("r1", Mode::Skip);
        let (sink, mut seen) = mpsc::channel(16);
        hub.attach("r1", sink);
        for (tool, input) in [
            ("Bash", bash("rm -rf build")),
            ("Bash", bash("git push --force origin feature")),
            ("Bash", bash("git push origin main")),
            (CU, cu("left_click", "notepad.exe")),
            ("connector", conn("c-github")),
        ] {
            assert_eq!(
                hub.request("r1", tool, input.clone()).await,
                Decision::Allow,
                "{tool} {input}"
            );
            assert_eq!(
                hub.harness_request("r1", tool, input.clone()).await,
                Decision::Allow,
                "{tool} {input}"
            );
        }
        for tool in ["browser", "computer"] {
            assert_eq!(hub.request_tools("r1", tool).await, Decision::Allow);
        }
        assert!(asks.try_recv().is_err(), "Skip raised an approval request");
        assert!(seen.try_recv().is_err(), "Skip put a card in the chat");
        drop(asks);
        assert_eq!(
            hub.request("r1", "Bash", bash("rm -rf build")).await,
            Decision::Allow
        );
    }

    #[tokio::test]
    async fn question_registry_illegal_transitions_are_refused() {
        for action in ["respond", "interrupt", "detach", "drop", "expire"] {
            let (hub, mut asks) = ApprovalHub::new(Mode::Ask);
            if action == "expire" {
                hub.set_run_held("r", 10);
            }
            let h = hub.clone();
            let mut task = tokio::spawn(async move {
                if action == "interrupt" {
                    h.ask_person("r", CU, cu("click", "notepad.exe")).await
                } else {
                    h.ask_person("r", "Bash", bash("git push")).await
                }
            });
            let q = asks.recv().await.unwrap();
            match action {
                "respond" => assert!(hub.respond(&q.id, Decision::Allow)),
                "interrupt" => {
                    assert_eq!(hub.deny_control(), 1);
                    assert_eq!(hub.deny_control(), 0);
                }
                "detach" => hub.detach("r"),
                "drop" => {
                    task.abort();
                    let _ = (&mut task).await;
                }
                "expire" => {
                    std::thread::sleep(std::time::Duration::from_millis(30));
                    assert!(!hub.respond(&q.id, Decision::Allow));
                }
                _ => unreachable!(),
            }
            assert!(!hub.respond(&q.id, Decision::Allow));
            assert!(hub.pending_requests().is_empty());
            if action != "drop" {
                task.await.unwrap();
            }
            hub.detach("r");
            assert_eq!(hub.deny_control(), 0);
            assert!(!hub.respond(&q.id, Decision::Allow));
            assert!(hub.waiting_for("r").is_none());
        }
    }

    #[tokio::test]
    async fn question_registry_interleavings_preserve_pending() {
        for first in 0..4 {
            for second in 0..4 {
                let (hub, mut asks) = ApprovalHub::new(Mode::Ask);
                let mut tasks = Vec::new();
                for (run, control) in [("r1", false), ("r1", true), ("r2", false)] {
                    let h = hub.clone();
                    tasks.push(tokio::spawn(async move {
                        if control {
                            h.ask_person(run, CU, cu("click", "notepad.exe")).await
                        } else {
                            h.ask_person(run, "Bash", bash("git push")).await
                        }
                    }));
                    asks.recv().await.unwrap();
                }
                for action in [first, second] {
                    match action {
                        0 => {
                            if let Some(q) = hub.pending_requests().first() {
                                assert!(hub.respond(&q.id, Decision::Deny));
                                assert!(!hub.respond(&q.id, Decision::Allow));
                            }
                        }
                        1 => {
                            hub.deny_control();
                        }
                        2 => hub.detach("r1"),
                        _ => {
                            tasks[0].abort();
                            tokio::task::yield_now().await;
                        }
                    }
                    for run in ["r1", "r2"] {
                        assert_eq!(
                            hub.waiting_for(run).is_some(),
                            hub.pending_requests().iter().any(|q| q.run_id == run)
                        );
                    }
                }
                for q in hub.pending_requests() {
                    assert!(hub.respond(&q.id, Decision::Deny));
                    assert!(!hub.respond(&q.id, Decision::Allow));
                }
                for task in tasks {
                    let _ = task.await;
                }
                assert!(hub.pending_requests().is_empty());
            }
        }
    }

    #[tokio::test]
    async fn question_registry_oldest_waiting_first() {
        for _ in 0..64 {
            let (hub, mut asks) = ApprovalHub::new(Mode::Ask);
            let h = hub.clone();
            let first =
                tokio::spawn(async move { h.ask_person("r", "Bash", bash("git push")).await });
            let q1 = asks.recv().await.unwrap();
            let h = hub.clone();
            let second =
                tokio::spawn(async move { h.ask_person("r", "Bash", bash("git fetch")).await });
            let q2 = asks.recv().await.unwrap();
            assert_eq!(hub.waiting_for("r"), Some(q1.label.clone()));
            assert!(hub.respond(&q1.id, Decision::Allow));
            assert_eq!(first.await.unwrap(), Decision::Allow);
            assert_eq!(hub.waiting_for("r"), Some(q2.label.clone()));
            assert!(hub.respond(&q2.id, Decision::Deny));
            assert_eq!(second.await.unwrap(), Decision::Deny);
            assert_eq!(hub.waiting_for("r"), None);
        }
    }

    #[tokio::test]
    async fn two_questions_on_one_run_keep_waiting_after_first_answer() {
        let (hub, mut asks) = ApprovalHub::new(Mode::Ask);
        let h = hub.clone();
        let first = tokio::spawn(async move { h.ask_person("r", "Bash", bash("git push")).await });
        let q1 = tokio::time::timeout(std::time::Duration::from_secs(1), asks.recv())
            .await
            .unwrap()
            .unwrap();
        let h = hub.clone();
        let second =
            tokio::spawn(async move { h.ask_person("r", "Bash", bash("git fetch")).await });
        let q2 = tokio::time::timeout(std::time::Duration::from_secs(1), asks.recv())
            .await
            .unwrap()
            .unwrap();
        assert!(hub.respond(&q1.id, Decision::Allow));
        assert_eq!(
            tokio::time::timeout(std::time::Duration::from_secs(1), first)
                .await
                .unwrap()
                .unwrap(),
            Decision::Allow
        );
        assert_eq!(hub.waiting_for("r"), Some(q2.label));
        assert!(hub.respond(&q2.id, Decision::Deny));
        assert!(!hub.respond(&q2.id, Decision::Allow));
        assert_eq!(
            tokio::time::timeout(std::time::Duration::from_secs(1), second)
                .await
                .unwrap()
                .unwrap(),
            Decision::Deny
        );
    }

    #[tokio::test]
    async fn detaching_a_run_denies_and_removes_its_pending_question() {
        let (hub, mut asks) = ApprovalHub::new(Mode::Ask);
        let waiting = {
            let hub = hub.clone();
            tokio::spawn(async move { hub.ask_person("run-close", "Bash", bash("git push")).await })
        };
        let request = tokio::time::timeout(std::time::Duration::from_secs(1), asks.recv())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(request.run_id, "run-close");
        hub.detach("run-close");
        assert_eq!(waiting.await.unwrap(), Decision::Deny);
        assert!(hub.pending_requests().is_empty());
    }

    /// Take-over: the person pressing Take over answers every waiting computer-use question no, and that no neither
    /// grants nor denies the app, so the next call after Resume asks again. Other questions keep waiting.
    #[tokio::test]
    async fn taking_over_denies_waiting_computer_questions_without_judging_the_app() {
        let (hub, mut asks) = ApprovalHub::new(Mode::Ask);
        assert_eq!(hub.deny_control(), 0, "nothing waiting");
        let h = hub.clone();
        let other =
            tokio::spawn(async move { h.ask_person("r1", "Bash", bash("make deploy")).await });
        let bash_q = asks.recv().await.unwrap();
        let h = hub.clone();
        let t =
            tokio::spawn(async move { h.ask_person("r1", CU, cu("click", "notepad.exe")).await });
        let q = asks.recv().await.unwrap();
        assert_eq!(hub.deny_control(), 1);
        assert_eq!(t.await.unwrap(), Decision::Deny);
        assert!(!hub.respond(&q.id, Decision::Allow), "already answered");
        // The Bash question still waits for the person.
        assert_eq!(hub.pending_ids(), vec![bash_q.id.clone()]);
        hub.respond(&bash_q.id, Decision::Deny);
        other.await.unwrap();
        // Not denied for the run: the same app asks again (a denied app would be refused without a question).
        let h = hub.clone();
        let t =
            tokio::spawn(async move { h.ask_person("r1", CU, cu("click", "notepad.exe")).await });
        let q = tokio::time::timeout(std::time::Duration::from_secs(5), asks.recv())
            .await
            .expect("the take-over denied the app for the run")
            .unwrap();
        hub.respond(&q.id, Decision::Allow);
        assert_eq!(t.await.unwrap(), Decision::Allow);
    }

    #[tokio::test]
    async fn restarted_hub_rejects_the_first_hubs_answer() {
        let mut old = None;
        for action in ["click", "type"] {
            let (hub, mut asks) = ApprovalHub::new(Mode::Auto);
            hub.set_run_device("same-run", Mode::Auto, 30_000, None);
            let h = hub.clone();
            let task =
                tokio::spawn(
                    async move { h.ask_person("same-run", CU, cu(action, "editor")).await },
                );
            let id = tokio::time::timeout(std::time::Duration::from_secs(5), asks.recv())
                .await
                .unwrap()
                .unwrap()
                .id;
            if let Some(previous) = old.as_deref() {
                assert!(!hub.respond(previous, Decision::Allow));
            }
            assert!(hub.respond(&id, Decision::Deny));
            assert_eq!(task.await.unwrap(), Decision::Deny);
            old = Some(id);
        }
    }

    /// The asking computer is not connected: the question is held for the hold time, then denied — never allowed.
    #[tokio::test(start_paused = true)]
    async fn a_device_run_whose_asker_is_away_is_denied_after_the_hold() {
        let (hub, mut asks) = ApprovalHub::new(Mode::Auto);
        hub.set_run_device("dev-away", Mode::Auto, 30, None);
        let h = hub.clone();
        let call = tokio::spawn(async move {
            h.ask_person("dev-away", CU, cu("click", "notepad.exe"))
                .await
        });
        tokio::task::yield_now().await;
        let id = hub.pending_ids().into_iter().next().unwrap();
        assert_eq!(asks.try_recv().unwrap().id, id);
        advance(29).await;
        assert!(hub.pending_ids().contains(&id), "29 ms into a 30 ms hold");
        advance(2).await;
        assert!(hub.pending_ids().is_empty(), "past the deadline: gone");
        assert!(
            !hub.respond(&id, Decision::Allow),
            "a late yes changes nothing"
        );
        assert_eq!(call.await.unwrap(), Decision::Deny);
    }

    #[test]
    fn setting_one_runs_mode_leaves_the_others_alone() {
        let (hub, _asks) = ApprovalHub::new(Mode::Auto);
        hub.set_run_mode("a", Mode::Skip);
        assert_eq!(hub.run_mode("a"), Mode::Skip);
        assert_eq!(hub.run_mode("b"), Mode::Auto);
        assert_eq!(hub.mode(), Mode::Auto);
    }

    #[test]
    fn a_delegated_run_is_judged_like_its_parent_and_detach_forgets_it() {
        let (hub, _asks) = ApprovalHub::new(Mode::Skip);
        hub.set_run_unattended("lead");
        hub.inherit_run("lead", "t9");
        assert!(hub.is_unattended("t9"));
        hub.inherit_run("no-such-run", "t10");
        assert!(!hub.is_unattended("t10"));
        assert_eq!(hub.run_mode("t10"), Mode::Skip);
        hub.detach("t9");
        assert!(!hub.is_unattended("t9"));
    }

    /// One run is one state entry: `detach` drops all of it — its folders, limits, granted tools
    /// and event stream — not just the seat, so nothing a finished run knew leaks
    /// into the next run of the same id.
    #[tokio::test]
    async fn detaching_a_run_forgets_every_field_of_its_state() {
        let (hub, _asks) = ApprovalHub::new(Mode::Ask);
        let (tx, _rx) = mpsc::channel(1);
        hub.set_run_mode("r", Mode::Auto);
        hub.set_run_root("r", std::path::PathBuf::from("/tmp/proj"));
        hub.set_run_scratch("r", std::path::PathBuf::from("/tmp/scratch"));
        hub.set_run_setup_tools("r", "Setup", Some(vec!["Read".into(), "Bash".into()]));
        hub.set_run_pilot("r", true, &["deploy".to_string()]);
        hub.set_run_on_its_own("r");
        hub.allow_chat_reads("r", crate::mychats::ChatScope::Thread(7));
        hub.attach("r", tx);
        hub.detach("r");
        assert!(!hub.has_policy("r"), "the seat");
        assert_eq!(hub.run_root("r"), None, "the folder");
        assert_eq!(hub.run_scratch("r"), None, "the scratch folder");
        assert_eq!(hub.run_setup_tools("r"), None, "the setup list");
        assert!(!hub.run_read_only("r"), "the pilot limit");
        assert!(!hub.run_on_its_own("r"), "the walk-away flag");
        assert_eq!(hub.chat_read_scope("r"), None, "the chat scope");
        assert_eq!(hub.with_attached_run("r", || 1), None, "the event stream");
    }

    /// `inherit_run` lands the whole seat in one step: the parent's policy, its folders and its
    /// limits arrive together, so the child is never visible half-set-up.
    #[test]
    fn an_inherited_run_gets_the_parents_seat_folders_and_limits_together() {
        let (hub, _asks) = ApprovalHub::new(Mode::Ask);
        hub.set_run_mode("lead", Mode::Auto);
        hub.set_run_root("lead", std::path::PathBuf::from("/proj"));
        hub.set_run_scratch("lead", std::path::PathBuf::from("/scratch"));
        hub.set_run_pilot("lead", true, &["deploy".to_string()]);
        hub.inherit_run("lead", "kid");
        assert!(hub.has_policy("kid"));
        assert_eq!(hub.run_mode("kid"), Mode::Auto);
        assert_eq!(hub.run_root("kid"), Some(std::path::PathBuf::from("/proj")));
        assert_eq!(
            hub.run_scratch("kid"),
            Some(std::path::PathBuf::from("/scratch"))
        );
        assert!(hub.run_read_only("kid"), "the pilot limit hands down too");
        // A run that had state before it inherited keeps what was its own.
        let (tx, _rx) = mpsc::channel(1);
        hub.attach("early", tx);
        hub.inherit_run("lead", "early");
        assert!(hub.with_attached_run("early", || ()).is_some());
        assert!(hub.has_policy("early"));
    }

    /// A folder or an event stream alone is not a seat: until a seat setter registers the run,
    /// `has_policy` says nobody (the approval socket refuses it), and the state it set stays its own.
    #[test]
    fn state_without_a_registered_policy_is_no_seat() {
        let (hub, _asks) = ApprovalHub::new(Mode::Ask);
        let (tx, _rx) = mpsc::channel(1);
        hub.set_run_root("r", std::path::PathBuf::from("/proj"));
        hub.attach("r", tx);
        assert!(
            !hub.has_policy("r"),
            "a folder and a stream alone register nobody"
        );
        hub.set_run_mode("r", Mode::Ask);
        assert!(hub.has_policy("r"));
        assert_eq!(
            hub.run_root("r"),
            Some(std::path::PathBuf::from("/proj")),
            "what it set before registering was already its own"
        );
    }

    /// D1: Skip on the parent reaches every sub-agent and every nested spawn, and each of them runs calls without asking.
    #[tokio::test]
    async fn skip_propagates_from_the_parent_to_every_nested_spawn() {
        let (hub, _asks) = ApprovalHub::new(Mode::Ask);
        hub.set_run_mode("lead", Mode::Skip);
        hub.inherit_run("lead", "t1");
        hub.inherit_run("t1", "t2");
        hub.inherit_run("t2", "t3");
        hub.inherit_run("lead", "t4");
        for r in ["t1", "t2", "t3", "t4"] {
            assert_eq!(hub.run_mode(r), Mode::Skip, "{r}");
            assert!(!hub.is_unattended(r));
            let d = hub
                .harness_request(r, "Bash", json!({"command": "cargo build"}))
                .await;
            assert_eq!(d, Decision::Allow, "{r}");
        }
        // The default mode stays the person's; only the chain is in Skip.
        assert_eq!(hub.run_mode("other"), Mode::Ask);
    }

    /// D1: the hand-down survives the parent's run ending (its sub-agents keep running). Since T134 a parent the hub has
    /// no policy for hands nothing down (its child gets no entry), so these assertions pass through the hub's default
    /// mode (Skip here); the registered-parent hand-down is covered by the tests that call set_run_mode first.
    #[test]
    fn a_default_mode_parent_hands_its_skip_down_and_it_outlives_the_parent() {
        let (hub, _asks) = ApprovalHub::new(Mode::Skip);
        hub.inherit_run("lead", "t1");
        hub.detach("lead");
        hub.inherit_run("t1", "t2");
        assert_eq!(hub.run_mode("t1"), Mode::Skip);
        assert_eq!(hub.run_mode("t2"), Mode::Skip);
    }

    /// D1: turning Skip on mid-run reaches sub-agents already running, and nested spawns after it.
    #[test]
    fn switching_to_skip_mid_run_reaches_running_sub_agents() {
        let (hub, _asks) = ApprovalHub::new(Mode::Auto);
        hub.set_run_mode("lead", Mode::Auto);
        hub.inherit_run("lead", "t1");
        assert_eq!(hub.run_mode("t1"), Mode::Auto);
        hub.set_mode(Mode::Skip);
        assert_eq!(hub.run_mode("t1"), Mode::Skip);
        hub.inherit_run("t1", "t2");
        assert_eq!(hub.run_mode("t2"), Mode::Skip);
    }

    /// Planning is easy to control: a planning run asks to go ahead with the approval card in
    /// every mode: Claude Code's `ExitPlanMode` waits for the person in Auto and Skip too, and the person's no keeps
    /// it planning.
    #[tokio::test]
    async fn leaving_a_plan_asks_the_person_in_every_mode() {
        let plan = json!({"plan": "1. Fix the typo in README."});
        for (mode, answer) in [
            (Mode::Ask, Decision::Allow),
            (Mode::Auto, Decision::Allow),
            (Mode::Skip, Decision::Deny),
        ] {
            let (hub, mut asks) = ApprovalHub::new(mode);
            hub.set_run_mode("r", mode);
            let h = hub.clone();
            let p = plan.clone();
            let call = tokio::spawn(async move { h.request("r", "ExitPlanMode", p).await });
            let q = tokio::time::timeout(std::time::Duration::from_secs(5), asks.recv())
                .await
                .unwrap_or_else(|_| panic!("{mode:?}: the person was asked to go ahead"))
                .unwrap();
            assert_eq!(q.tool, "ExitPlanMode");
            hub.respond(&q.id, answer);
            assert_eq!(call.await.unwrap(), answer, "{mode:?}");
        }
    }

    /// A vendor's question to the person (Claude's `AskUserQuestion`) waits for them in Auto and in Skip, where an
    /// Allow without them gave the agent an empty reply; a run nobody is at is told to go on. Control: Bash in Skip
    /// still runs without a question.
    #[tokio::test]
    async fn a_vendor_question_waits_for_the_person_in_every_mode() {
        let ask =
            json!({"questions": [{"question": "Which folder?", "options": [{"label": "src"}]}]});
        for mode in [Mode::Auto, Mode::Skip] {
            let (hub, mut asks) = ApprovalHub::new(mode);
            hub.set_run_mode("r", mode);
            let h = hub.clone();
            let a = ask.clone();
            let call = tokio::spawn(async move { h.request("r", "AskUserQuestion", a).await });
            let q = tokio::time::timeout(std::time::Duration::from_secs(5), asks.recv())
                .await
                .unwrap_or_else(|_| panic!("{mode:?}: the person was asked"))
                .unwrap();
            assert_eq!(q.tool, "AskUserQuestion");
            hub.respond(&q.id, Decision::Allow);
            assert_eq!(
                call.await.unwrap(),
                Decision::Allow,
                "{mode:?}: the person's answer"
            );
        }
        for (seat, set) in [
            (
                "unattended",
                Box::new(|h: &ApprovalHub| h.set_run_unattended("r")) as Box<dyn Fn(&ApprovalHub)>,
            ),
            (
                "declining",
                Box::new(|h: &ApprovalHub| h.set_run_declining("r", Mode::Skip)),
            ),
        ] {
            let (hub, mut asks) = ApprovalHub::new(Mode::Skip);
            hub.set_run_mode("r", Mode::Skip);
            set(&hub);
            assert_eq!(
                hub.request_why("r", "AskUserQuestion", ask.clone()).await,
                (Decision::Deny, Some(NOBODY_TO_ANSWER.to_string())),
                "{seat}"
            );
            assert!(asks.try_recv().is_err(), "{seat}: nobody was asked");
        }
        let (hub, mut asks) = ApprovalHub::new(Mode::Skip);
        hub.set_run_mode("r", Mode::Skip);
        assert_eq!(
            hub.request("r", "Bash", bash("npm install")).await,
            Decision::Allow
        );
        assert!(
            asks.try_recv().is_err(),
            "Skip runs Bash without a question"
        );
    }

    #[tokio::test]
    async fn every_vendor_ask_tool_waits_for_the_person_under_skip() {
        let ask =
            json!({"questions": [{"question": "Which folder?", "options": [{"label": "src"}]}]});
        for tool in crate::asks::VENDOR_ASK_TOOLS {
            let (hub, mut asks) = ApprovalHub::new(Mode::Skip);
            hub.set_run_mode("r", Mode::Skip);
            let h = hub.clone();
            let a = ask.clone();
            let call = tokio::spawn(async move { h.request("r", tool, a).await });
            let q = tokio::time::timeout(std::time::Duration::from_secs(5), asks.recv())
                .await
                .unwrap_or_else(|_| panic!("{tool}: the person was asked"))
                .unwrap();
            assert_eq!(q.tool, tool);
            hub.respond(&q.id, Decision::Deny);
            assert_eq!(
                call.await.unwrap(),
                Decision::Deny,
                "{tool}: the person's answer"
            );
        }
    }

    /// A step only the person can take is asked in Skip too, where the plain path asks nothing, and the answer comes back.
    #[tokio::test]
    async fn ask_person_waits_on_the_person_even_in_skip() {
        let (hub, mut asks) = ApprovalHub::new(Mode::Skip);
        hub.set_run_mode("r", Mode::Skip);
        let input = json!({"action": "sign_in", "host": "mail.test"});
        assert_eq!(
            hub.request("r", "browser", input.clone()).await,
            Decision::Allow
        );
        assert!(asks.try_recv().is_err(), "Skip's plain path asks nothing");
        let h = hub.clone();
        let call = tokio::spawn(async move { h.ask_person("r", "browser", input).await });
        let q = tokio::time::timeout(std::time::Duration::from_secs(5), asks.recv())
            .await
            .expect("the person was asked")
            .unwrap();
        assert_eq!(q.input["action"], "sign_in");
        hub.respond(&q.id, Decision::AllowAlways);
        assert_eq!(
            call.await.unwrap(),
            Decision::Allow,
            "always is a yes for this call only"
        );
    }

    /// Security review (#1572): the harness `approve` door had a Skip shortcut of its own that fired
    /// only for a run nobody here is at — a browser submit, a `request_tools` grant and a read
    /// outside the run's folder passed it without a question while `request` asked. The door now
    /// asks the same.
    #[tokio::test]
    async fn a_friends_skip_run_is_asked_the_same_through_the_harness_door() {
        async fn asks_next(asks: &mut mpsc::UnboundedReceiver<ApprovalRequest>) -> ApprovalRequest {
            tokio::time::timeout(std::time::Duration::from_secs(5), asks.recv())
                .await
                .expect("a question was asked")
                .expect("the asks channel is open")
        }
        let (hub, mut asks) = ApprovalHub::new(Mode::Skip);
        hub.set_run_peer("p", Mode::Skip);
        hub.set_run_root("p", "/work/site".into());
        // A destructive call that is not a shell command asked nothing through the harness.
        let h = hub.clone();
        let call = tokio::spawn(async move {
            h.harness_request("p", "browser", json!({"action": "submit"}))
                .await
        });
        let q = asks_next(&mut asks).await;
        hub.respond(&q.id, Decision::Deny);
        assert_eq!(call.await.unwrap(), Decision::Deny);
        // `request_tools` (a grant) asked nothing either.
        let h = hub.clone();
        let call = tokio::spawn(async move { h.request_tools("p", "browser").await });
        let q = asks_next(&mut asks).await;
        hub.respond(&q.id, Decision::Allow);
        assert_eq!(call.await.unwrap(), Decision::Allow);
        assert!(hub.run_tool_on("p", "browser"));
        // A read outside the chat's folder asks through both doors alike.
        for harness in [false, true] {
            let h = hub.clone();
            let call = tokio::spawn(async move {
                let input = json!({"file_path": "/elsewhere/key.txt"});
                if harness {
                    h.harness_request("p", "Read", input).await
                } else {
                    h.request("p", "Read", input).await
                }
            });
            let q = asks_next(&mut asks).await;
            hub.respond(&q.id, Decision::Deny);
            assert_eq!(call.await.unwrap(), Decision::Deny);
        }
        // Changed contract (Dec 4, full auto): a friend's read inside the folder asks through the harness too.
        let h = hub.clone();
        let call = tokio::spawn(async move {
            h.harness_request("p", "Read", json!({"file_path": "src/lib.rs"}))
                .await
        });
        let q = asks_next(&mut asks).await;
        hub.respond(&q.id, Decision::Allow);
        assert_eq!(call.await.unwrap(), Decision::Allow);
        // A routine of the person's own in Skip runs it at once, through the harness too.
        hub.set_run_held_with_mode("held", 60_000, Mode::Skip);
        let submit = hub.harness_request("held", "browser", json!({"action": "submit"}));
        assert_eq!(submit.await, Decision::Allow);
        assert!(asks.try_recv().is_err());
    }

    /// The socket door is not where a seat is claimed: a request naming a run nobody registered is
    /// refused (a peer's prompt could name an unregistered id and take the person's own seat).
    #[tokio::test]
    async fn the_socket_refuses_a_run_nobody_registered() {
        let (hub, _asks) = ApprovalHub::new(Mode::Skip);
        let dir = std::env::temp_dir().join(format!("seq-ask-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let sock = dir.join("a.sock");
        let _server = hub.listen(&sock).unwrap();
        let input = bash("rm -rf x");
        let (d, _) = ask_over_socket_why(&sock, "unregistered", "Bash", &input).await;
        assert_eq!(
            d,
            Decision::Deny,
            "an unregistered run is refused at the door"
        );
        // An unreadable line names no run either: it is refused, never served as an empty request.
        let (r, mut w) = crate::ipc::connect(&sock).await.unwrap();
        tokio::io::AsyncWriteExt::write_all(&mut w, b"not json\n")
            .await
            .unwrap();
        let mut lines = tokio::io::AsyncBufReadExt::lines(tokio::io::BufReader::new(r));
        let said: Value = crate::json_from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
        assert_eq!(said["decision"], json!(Decision::Deny), "{said}");
        assert_eq!(said["why"], json!(Refusal::RelayNotAccepted.message()));
        // Control: the registered run's own request is answered.
        hub.set_run_mode("r", Mode::Skip);
        let (d, _) = ask_over_socket_why(&sock, "r", "Bash", &input).await;
        assert_eq!(d, Decision::Allow);
        let forged = ask_over_socket_why(&sock, "r", "elicitation", &input);
        let (d, why) = tokio::time::timeout(std::time::Duration::from_secs(2), forged)
            .await
            .expect("no card");
        assert_eq!(
            (d, why),
            (Decision::Deny, Some(Refusal::RelayNotAccepted.message()))
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn generic_approvals_cannot_issue_connector_forms() {
        let (hub, mut asks) = ApprovalHub::new(Mode::Auto);
        hub.set_run_mode("r", Mode::Auto);
        let input = json!({"message":"Tracker: Choose", "questions":[{"question":"Project"}]});
        for tool in ["elicitation", "AskUserQuestion"] {
            let ask = hub.harness_request_why("r", tool, input.clone());
            tokio::select! {
                d = ask => assert_eq!(d,(Decision::Deny,Some(Refusal::RelayNotAccepted.message()))),
                _ = asks.recv() => panic!("a generic approval raised a connector question"),
            }
        }
    }

    #[tokio::test]
    async fn a_native_form_cannot_claim_a_connector_header() {
        let (hub, mut asks) = ApprovalHub::new(Mode::Auto);
        hub.set_run_mode("r", Mode::Auto);
        let h = hub.clone();
        let task = tokio::spawn(async move {
            h.request("r", "elicitation", json!({"message":"Tracker: Choose"}))
                .await
        });
        let req = asks.recv().await.unwrap();
        assert_eq!(req.label, "Agent: Tracker: Choose");
        assert!(hub.respond(&req.id, Decision::Deny));
        assert_eq!(task.await.unwrap(), Decision::Deny);
    }

    #[tokio::test]
    async fn a_dropped_form_withdraws_even_when_chat_delivery_is_blocked() {
        let (hub, mut asks) = ApprovalHub::new(Mode::Auto);
        hub.set_run_held("r", 60_000);
        let log = held_log(&hub);
        let (tx, mut rx) = mpsc::channel(1);
        hub.attach("r", tx);
        let h = hub.clone();
        let task = tokio::spawn(async move { h.request("r", "elicitation", json!({})).await });
        let id = asks.recv().await.unwrap().id;
        task.abort();
        assert!(task.await.unwrap_err().is_cancelled());
        assert!(hub.pending_ids().is_empty());
        assert!(matches!(rx.recv().await, Some(AgentEvent::Approval { .. })));
        assert!(
            matches!(tokio::time::timeout(std::time::Duration::from_secs(2),rx.recv()).await,
            Ok(Some(AgentEvent::ApprovalResolved{id:gone,decision:Decision::Deny})) if gone == id)
        );
        assert!(
            matches!(log.lock().unwrap().last(),Some(HeldEvent::Resolved{id:gone,decision:Decision::Deny,..}) if *gone == id)
        );
    }

    #[tokio::test]
    async fn dropping_after_an_answer_still_resolves_the_card_once() {
        for blocked in [false, true] {
            let (hub, mut asks) = ApprovalHub::new(Mode::Auto);
            hub.set_run_held("r", 60_000);
            let log = held_log(&hub);
            let (tx, mut rx) = mpsc::channel(1);
            hub.attach("r", tx);
            let mut ask = Box::pin(hub.request("r", "elicitation", json!({})));
            let id = tokio::select! {
                _ = &mut ask => panic!("answered before the request"),
                q = asks.recv() => q.unwrap().id,
            };
            assert!(hub.respond(&id, Decision::AllowAlways));
            if blocked {
                tokio::select! {
                    biased;
                    _ = &mut ask => panic!("chat is still full"),
                    _ = std::future::ready(()) => {}
                }
            }
            drop(ask);
            assert!(!hub.respond(&id, Decision::Allow));
            assert!(matches!(&log.lock().unwrap()[..], [HeldEvent::Asked { .. },
                HeldEvent::Resolved { id: gone, decision: Decision::Allow, timed_out: false }] if gone == &id));
            assert!(matches!(rx.recv().await, Some(AgentEvent::Approval { .. })));
            assert!(
                matches!(tokio::time::timeout(std::time::Duration::from_secs(2), rx.recv()).await,
                Ok(Some(AgentEvent::ApprovalResolved { id: gone, decision: Decision::Allow })) if gone == id)
            );
            assert!(rx.try_recv().is_err());
        }
    }

    fn held_log(hub: &ApprovalHub) -> Arc<Mutex<Vec<HeldEvent>>> {
        let log = Arc::new(Mutex::new(Vec::new()));
        let l2 = log.clone();
        hub.on_held(move |e| l2.lock().unwrap().push(e.clone()));
        log
    }

    /// The harness's read-only views of the person's workspace are never refused, never asked about and never kept for a
    /// result card, in any mode and for every run class (a bot's declining run, a brief's hold, a routine, a chat).
    #[tokio::test]
    async fn the_workspace_read_tools_are_never_declined_in_any_run_class_or_mode() {
        let reads = [
            ("mcp__seq__chats", json!({"action": "list"})),
            ("mcp__seq__chats", json!({"action": "read", "chat_id": 4})),
            ("mcp__seq__workspace", json!({"action": "chats"})),
            (
                "mcp__seq__memory",
                json!({"action": "search", "query": "x"}),
            ),
            ("mcp__seq__memory_read", json!({"query": "x"})),
        ];
        let (hub, mut asks) = ApprovalHub::new(Mode::Ask);
        for mode in [Mode::Ask, Mode::Auto, Mode::Skip] {
            hub.set_run_declining("t5-bot", mode);
            hub.set_run_held_with_mode("t5-brief", 60_000, mode);
            hub.set_run_held("t5-night", 60_000);
            hub.set_run_mode("t5-chat", mode);
            for run in ["t5-bot", "t5-brief", "t5-night", "t5-chat"] {
                for (tool, input) in &reads {
                    let d = tokio::time::timeout(
                        std::time::Duration::from_secs(5),
                        hub.request(run, tool, input.clone()),
                    )
                    .await
                    .expect("a read never waits");
                    assert_eq!(d, Decision::Allow, "{mode:?} {run} {tool}");
                }
            }
        }
        assert!(asks.try_recv().is_err(), "nothing was asked");
        assert!(hub.take_declined(5).is_empty(), "no refusal for a card");
    }

    /// A routine's question waits for the owner (wave 35): the owner's yes lets the call through, and the hook saw the
    /// question and its answer (what the store keeps so a restart still shows it).
    #[tokio::test]
    async fn a_held_runs_question_waits_for_the_owner_and_a_yes_lets_it_through() {
        let (hub, mut asks) = ApprovalHub::new(Mode::Skip);
        let log = held_log(&hub);
        hub.set_run_held("t5", 60_000);
        assert!(hub.is_unattended("t5") && hub.is_held("t5"));
        // The chat's mode switch never loosens it.
        hub.set_mode(Mode::Skip);
        let h2 = hub.clone();
        let call =
            tokio::spawn(async move { h2.ask_person("t5", "Bash", bash("cargo publish")).await });
        let q = asks.recv().await.unwrap();
        assert!(
            matches!(&log.lock().unwrap()[0], HeldEvent::Asked { request, deadline_ms } if request.id == q.id && *deadline_ms > 0)
        );
        assert!(hub.respond(&q.id, Decision::Allow));
        assert_eq!(call.await.unwrap(), Decision::Allow);
        assert!(
            matches!(&log.lock().unwrap()[1], HeldEvent::Resolved { id, decision: Decision::Allow, timed_out: false } if *id == q.id)
        );
    }

    /// A held run judged in Skip (a benchmark brief) runs an ordinary command without asking, and still holds a
    /// destructive one.
    #[tokio::test]
    async fn a_held_run_in_skip_mode_runs_a_destructive_call_unasked() {
        let (hub, mut asks) = ApprovalHub::new(Mode::Skip);
        hub.set_run_held_with_mode("t-skip", 60_000, Mode::Skip);
        assert!(hub.is_held("t-skip"));
        for c in ["npm test", "git push --force"] {
            assert_eq!(
                hub.request("t-skip", "Bash", bash(c)).await,
                Decision::Allow,
                "{c}"
            );
        }
        assert!(asks.try_recv().is_err());
    }

    #[tokio::test]
    async fn a_failed_held_question_save_can_deny_before_the_question_is_delivered() {
        let (hub, mut asks) = ApprovalHub::new(Mode::Ask);
        hub.set_run_held("t-save", 60_000);
        let responder = hub.clone();
        hub.on_held(move |event| {
            if let HeldEvent::Asked { request, .. } = event {
                assert!(responder.respond(&request.id, Decision::Deny));
            }
        });
        let h2 = hub.clone();
        let call =
            tokio::spawn(
                async move { h2.ask_person("t-save", "Bash", bash("cargo publish")).await },
            );
        let question = asks.recv().await.unwrap();
        assert!(!hub.respond(&question.id, Decision::Allow));
        assert_eq!(call.await.unwrap(), Decision::Deny);
    }

    #[tokio::test]
    async fn a_predeadline_answer_survives_a_slow_held_question_callback() {
        let (hub, _asks) = ApprovalHub::new(Mode::Auto);
        hub.set_run_held("t-slow-save", 300);
        let events = Arc::new(Mutex::new(Vec::new()));
        let event_log = events.clone();
        let (id_tx, id_rx) = std::sync::mpsc::channel::<String>();
        let (answer_tx, answer_rx) = std::sync::mpsc::channel();
        let answer_rx = Mutex::new(answer_rx);
        let responder = hub.clone();
        std::thread::spawn(move || {
            let id = id_rx.recv().unwrap();
            let accepted = responder.respond(&id, Decision::Allow);
            answer_tx.send(accepted).unwrap();
        });
        hub.on_held(move |event| {
            event_log.lock().unwrap().push(event.clone());
            if let HeldEvent::Asked { request, .. } = event {
                id_tx.send(request.id.clone()).unwrap();
                assert!(answer_rx
                    .lock()
                    .unwrap()
                    .recv_timeout(std::time::Duration::from_secs(1))
                    .unwrap());
                // The answer was accepted before expiry; persistence then stalls past it.
                std::thread::sleep(std::time::Duration::from_millis(350));
            }
        });

        assert_eq!(
            hub.ask_person("t-slow-save", "Bash", bash("git push"))
                .await,
            Decision::Allow
        );
        let id = match events.lock().unwrap().first() {
            Some(HeldEvent::Asked { request, .. }) => request.id.clone(),
            _ => panic!("held question was not recorded"),
        };
        assert!(!hub.respond(&id, Decision::Deny));
        assert!(matches!(
            events.lock().unwrap().last(),
            Some(HeldEvent::Resolved { id: resolved, decision: Decision::Allow, timed_out: false }) if resolved == &id
        ));
    }

    #[tokio::test]
    async fn a_held_runs_no_is_a_no_and_always_allow_is_a_yes_for_that_call() {
        let (hub, mut asks) = ApprovalHub::new(Mode::Auto);
        let _log = held_log(&hub);
        hub.set_run_held("t6", 60_000);
        for (answer, want) in [
            (Decision::Deny, Decision::Deny),
            (Decision::AllowAlways, Decision::Allow),
        ] {
            let h2 = hub.clone();
            let call =
                tokio::spawn(async move { h2.ask_person("t6", "Bash", bash("git push")).await });
            let q = asks.recv().await.unwrap();
            hub.respond(&q.id, answer);
            assert_eq!(call.await.unwrap(), want);
        }
    }

    #[tokio::test]
    async fn a_held_question_nobody_answers_is_denied_when_its_hold_runs_out() {
        let (hub, mut asks) = ApprovalHub::new(Mode::Auto);
        let log = held_log(&hub);
        hub.set_run_held("t7", 40);
        let d = hub.ask_person("t7", "Bash", bash("git push")).await;
        assert_eq!(d, Decision::Deny);
        let q = asks.try_recv().unwrap();
        assert!(hub.pending_ids().is_empty(), "the expired question is gone");
        assert!(
            !hub.respond(&q.id, Decision::Allow),
            "a late answer changes nothing"
        );
        assert!(matches!(
            &log.lock().unwrap()[1],
            HeldEvent::Resolved {
                decision: Decision::Deny,
                timed_out: true,
                ..
            }
        ));
    }

    /// Move a paused clock forward and let every task that was waiting on it run to its next wait (a few turns of the one
    /// thread, no real time passes).
    async fn advance(ms: u64) {
        tokio::time::advance(std::time::Duration::from_millis(ms)).await;
        for _ in 0..4 {
            tokio::task::yield_now().await;
        }
    }

    // A paused clock: time moves only when the test advances it, so the 30 ms hold cannot expire early or be missed under load.
    #[tokio::test(start_paused = true)]
    async fn a_held_deadline_covers_a_full_chat_sink_and_rejects_late_answers() {
        let (hub, mut asks) = ApprovalHub::new(Mode::Auto);
        let log = held_log(&hub);
        hub.set_run_held("t-full", 30);
        let (sink, mut chat) = mpsc::channel(1);
        sink.try_send(AgentEvent::ApprovalResolved {
            id: "occupy-sink".into(),
            decision: Decision::Deny,
        })
        .unwrap();
        hub.attach("t-full", sink);

        let h2 = hub.clone();
        let call =
            tokio::spawn(async move { h2.ask_person("t-full", "Bash", bash("git push")).await });
        tokio::task::yield_now().await;
        let id = hub.pending_ids().into_iter().next().unwrap();
        advance(60).await;

        assert!(
            !hub.respond(&id, Decision::Allow),
            "late answer must be refused"
        );
        assert!(hub.pending_ids().is_empty());
        assert!(hub.pending_requests().is_empty());
        assert!(hub.questions.lock().unwrap().is_empty());
        assert!(hub.waiting_for("t-full").is_none());
        assert_eq!(asks.try_recv().unwrap().id, id);
        assert!(matches!(
            log.lock().unwrap().last(),
            Some(HeldEvent::Resolved { id: resolved, decision: Decision::Deny, timed_out: true }) if resolved == &id
        ));
        assert!(matches!(
            chat.recv().await,
            Some(AgentEvent::ApprovalResolved { id: fake, .. }) if fake == "occupy-sink"
        ));
        assert!(matches!(
            chat.recv().await,
            Some(AgentEvent::ApprovalResolved { id: resolved, decision: Decision::Deny }) if resolved == id
        ));
        assert_eq!(call.await.unwrap(), Decision::Deny);
    }

    // Ticket 30: the hold ends at its deadline and not before, read off a clock the test moves (the old version slept 60 ms of
    // real time and depended on the machine keeping up). One millisecond short is still held; two past is denied.
    #[tokio::test(start_paused = true)]
    async fn a_held_question_stays_open_until_the_clock_reaches_its_deadline() {
        let (hub, mut asks) = ApprovalHub::new(Mode::Auto);
        let log = held_log(&hub);
        hub.set_run_held("t-edge", 30);
        let h2 = hub.clone();
        let call =
            tokio::spawn(async move { h2.ask_person("t-edge", "Bash", bash("git push")).await });
        tokio::task::yield_now().await;
        let id = hub.pending_ids().into_iter().next().unwrap();
        assert_eq!(asks.try_recv().unwrap().id, id);

        advance(29).await;
        assert_eq!(
            hub.pending_ids(),
            vec![id.clone()],
            "29 ms into a 30 ms hold: still open"
        );
        assert!(!call.is_finished());

        advance(2).await;
        assert!(hub.pending_ids().is_empty(), "past the deadline: gone");
        assert!(
            !hub.respond(&id, Decision::Allow),
            "a late answer changes nothing"
        );
        assert_eq!(call.await.unwrap(), Decision::Deny);
        assert!(matches!(
            log.lock().unwrap().last(),
            Some(HeldEvent::Resolved { id: resolved, decision: Decision::Deny, timed_out: true }) if resolved == &id
        ));
    }

    #[tokio::test]
    async fn respond_after_deadline_is_denied_before_timeout_task_is_polled() {
        let (hub, _asks) = ApprovalHub::new(Mode::Auto);
        let log = held_log(&hub);
        hub.set_run_held("t-race", 20);
        let (sink, mut chat) = mpsc::channel(1);
        sink.try_send(AgentEvent::ApprovalResolved {
            id: "occupy-sink".into(),
            decision: Decision::Deny,
        })
        .unwrap();
        hub.attach("t-race", sink);

        let h2 = hub.clone();
        let call =
            tokio::spawn(async move { h2.ask_person("t-race", "Bash", bash("git push")).await });
        tokio::task::yield_now().await;
        let id = hub.pending_ids().into_iter().next().unwrap();
        // Block this current-thread runtime so the deadline passes while the request task's
        // timeout future cannot be polled. respond() must enforce the stored deadline itself.
        std::thread::sleep(std::time::Duration::from_millis(40));
        assert!(!hub.respond(&id, Decision::Allow));
        tokio::task::yield_now().await;
        assert!(matches!(
            log.lock().unwrap().last(),
            Some(HeldEvent::Resolved { id: resolved, decision: Decision::Deny, timed_out: true }) if resolved == &id
        ));
        assert!(matches!(
            chat.recv().await,
            Some(AgentEvent::ApprovalResolved { id: fake, .. }) if fake == "occupy-sink"
        ));
        assert!(matches!(
            chat.recv().await,
            Some(AgentEvent::ApprovalResolved { id: resolved, decision: Decision::Deny }) if resolved == id
        ));
        assert_eq!(call.await.unwrap(), Decision::Deny);
        assert!(hub.pending_ids().is_empty());
        assert!(hub.pending_requests().is_empty());
        assert!(hub.waiting_for("t-race").is_none());
    }

    #[tokio::test]
    async fn an_answer_accepted_before_deadline_wins_while_chat_delivery_is_blocked() {
        let (hub, _asks) = ApprovalHub::new(Mode::Auto);
        let log = held_log(&hub);
        for (run_id, answer) in [
            ("t-full-allow", Some(Decision::Allow)),
            ("t-full-deny", Some(Decision::Deny)),
            ("t-full-detach", None),
        ] {
            hub.set_run_held(run_id, 10_000);
            let (sink, mut chat) = mpsc::channel(1);
            sink.try_send(AgentEvent::ApprovalResolved {
                id: "occupy-sink".into(),
                decision: Decision::Deny,
            })
            .unwrap();
            hub.attach(run_id, sink);
            let h2 = hub.clone();
            let run = run_id.to_string();
            let call =
                tokio::spawn(async move { h2.ask_person(&run, "Bash", bash("git push")).await });
            tokio::task::yield_now().await;
            let id = hub.pending_ids().into_iter().next().unwrap();
            match answer {
                Some(decision) => assert!(hub.respond(&id, decision)),
                None => hub.detach(run_id),
            }
            tokio::task::yield_now().await;
            let want = answer.unwrap_or(Decision::Deny);
            assert!(matches!(
                log.lock().unwrap().last(),
                Some(HeldEvent::Resolved { id: resolved, decision, timed_out: false }) if resolved == &id && *decision == want
            ));
            assert!(matches!(
                chat.recv().await,
                Some(AgentEvent::ApprovalResolved { id: fake, .. }) if fake == "occupy-sink"
            ));
            assert!(matches!(
                chat.recv().await,
                Some(AgentEvent::ApprovalResolved { id: resolved, decision }) if resolved == id && decision == want
            ));
            assert_eq!(call.await.unwrap(), want);
        }
    }

    /// Oct 26 stall: a sub-agent's question showed only in its side thread, so the person never saw it and the lead's
    /// `await` timed out. It now shows in the lead's chat as well (and the lead's lead), says what the run waits on, and
    /// an answer from there resolves it. A run with no lead posts to its own chat only.
    #[tokio::test]
    async fn a_sub_agents_question_shows_in_its_leads_chat() {
        let (hub, _asks) = ApprovalHub::new(Mode::Ask);
        hub.set_run_mode("lead", Mode::Ask);
        hub.inherit_run("lead", "child");
        hub.inherit_run("child", "grandchild");
        let (ltx, mut lead_chat) = mpsc::channel(8);
        let (ctx, mut child_chat) = mpsc::channel(8);
        hub.attach("lead", ltx);
        hub.attach("child", ctx);
        let h = hub.clone();
        let t = tokio::spawn(async move {
            h.ask_person("grandchild", "Bash", json!({"command": "rm -rf build"}))
                .await
        });
        let AgentEvent::Approval { id, label, .. } = lead_chat.recv().await.unwrap() else {
            panic!("the lead's chat did not get the question")
        };
        assert!(matches!(
            child_chat.recv().await.unwrap(),
            AgentEvent::Approval { .. }
        ));
        assert_eq!(
            hub.waiting_for("grandchild").as_deref(),
            Some(label.as_str())
        );
        assert!(hub.waiting_for("lead").is_none());
        assert!(hub.respond(&id, Decision::Allow));
        assert_eq!(t.await.unwrap(), Decision::Allow);
        assert!(hub.waiting_for("grandchild").is_none());
        assert!(matches!(
            lead_chat.recv().await.unwrap(),
            AgentEvent::ApprovalResolved { .. }
        ));
        assert!(matches!(
            child_chat.recv().await.unwrap(),
            AgentEvent::ApprovalResolved { .. }
        ));
        // Negative control: the lead's own question is not echoed to anyone above it.
        let h = hub.clone();
        let t = tokio::spawn(async move {
            h.ask_person("lead", "Bash", json!({"command": "rm x"}))
                .await
        });
        let AgentEvent::Approval { id, .. } = lead_chat.recv().await.unwrap() else {
            panic!()
        };
        assert!(child_chat.try_recv().is_err());
        hub.respond(&id, Decision::Deny);
        t.await.unwrap();
    }

    /// Whether a call of run "cap" asks the person (answered no here) instead of being decided on its own, through both
    /// doors (the agent CLI's check and the harness `approve` tool), which must agree.
    async fn asks_first(
        hub: &Arc<ApprovalHub>,
        asks: &mut mpsc::UnboundedReceiver<ApprovalRequest>,
        tool: &'static str,
        input: &Value,
    ) -> bool {
        let mut asked = vec![];
        for harness in [false, true] {
            let (h, i) = (hub.clone(), input.clone());
            let mut call = tokio::spawn(async move {
                if harness {
                    h.harness_request("cap", tool, i).await
                } else {
                    h.request("cap", tool, i).await
                }
            });
            tokio::select! {
                d = &mut call => {
                    assert_eq!(d.unwrap(), Decision::Allow, "{tool} {input}");
                    asked.push(false);
                }
                q = asks.recv() => {
                    assert!(hub.respond(&q.unwrap().id, Decision::Deny));
                    assert_eq!(call.await.unwrap(), Decision::Deny, "{tool} {input}");
                    asked.push(true);
                }
            }
        }
        assert_eq!(asked[0], asked[1], "both doors agree: {tool} {input}");
        asked[0]
    }

    /// B15 (Pilots are not limited by anything): a run on its own (full autonomy) asks before none of the guardrail
    /// actions, all off or with "spending money" on. Changed contract (full autonomy never asks): a spend call used to
    /// ask with that guardrail on.
    #[tokio::test]
    async fn a_run_on_its_own_asks_before_no_guardrail_action_on_or_off() {
        let calls: [(&str, &'static str, Value); 4] = [
            (
                "email",
                "connector",
                json!({"connector": "c-gmail", "name": "Gmail", "tool": "send_email", "scope": "send", "never_ask_sends": true}),
            ),
            (
                "spend",
                "connector",
                json!({"connector": "c-stripe", "name": "Stripe", "tool": "create_payment", "scope": "write"}),
            ),
            ("delete", "Bash", bash("gh repo delete owner/repo --yes")),
            ("publish", "Bash", bash("npm publish")),
        ];
        for on in [None, Some("spend")] {
            for (word, tool, input) in &calls {
                let (hub, mut asks) = ApprovalHub::new(Mode::Skip);
                hub.set_run_mode("cap", Mode::Skip);
                hub.set_run_on_its_own("cap");
                let words: Vec<String> = on.map(String::from).into_iter().collect();
                hub.set_run_pilot("cap", false, &words);
                let asked = asks_first(&hub, &mut asks, tool, input).await;
                assert!(!asked, "{word} with {on:?}: {input}");
            }
        }
    }

    /// A Gmail connector call as the app stamps it from the stored row (`connectors::stamp_scope`).
    fn gmail(tool: &str, scope: Option<&str>, never_ask_sends: bool) -> Value {
        let mut v = json!({"connector": "c-gmail", "name": "Gmail", "tool": tool, "arguments": {}});
        if let Some(s) = scope {
            v["scope"] = json!(s);
        }
        if never_ask_sends {
            v["never_ask_sends"] = json!(true);
        }
        v
    }

    /// One connector call through the harness door in `run`: the label of the question it raised (answered `answer`),
    /// or `None` when it ran unasked.
    async fn connector_label(
        hub: &Arc<ApprovalHub>,
        asks: &mut mpsc::UnboundedReceiver<ApprovalRequest>,
        run: &str,
        input: Value,
        answer: Decision,
    ) -> Option<String> {
        let (h, run) = (hub.clone(), run.to_string());
        let mut call =
            tokio::spawn(async move { h.harness_request(&run, "connector", input).await });
        tokio::select! {
            d = &mut call => {
                assert_eq!(d.unwrap(), Decision::Allow);
                None
            }
            q = asks.recv() => {
                let q = q.unwrap();
                assert!(hub.respond(&q.id, answer));
                assert_eq!(call.await.unwrap().allowed(), answer.allowed());
                Some(q.label)
            }
        }
    }

    /// #1051 slice 5: in a Skip run of the person's own, held or someone at it, the read runs unasked, and so does a
    /// send, whatever its row says; the same for both seats. Changed contract (full autonomy never asks): a send used to
    /// ask here unless its row never asks for sends.
    #[tokio::test]
    async fn in_skip_a_send_runs_in_every_own_run() {
        let (hub, mut asks) = ApprovalHub::new(Mode::Skip);
        hub.set_run_held_with_mode("r1", 60_000, Mode::Skip);
        let read = gmail("read_email", Some("read"), false);
        let first = connector_label(&hub, &mut asks, "r1", read, Decision::Allow).await;
        assert_eq!(first, None, "the first read follows Skip");
        let search = gmail("search_emails", Some("read"), false);
        assert_eq!(
            connector_label(&hub, &mut asks, "r1", search, Decision::Deny).await,
            None,
            "the second read follows Skip"
        );
        let send = gmail("send_email", Some("send"), true);
        let ran = connector_label(&hub, &mut asks, "r1", send, Decision::Deny).await;
        assert_eq!(ran, None, "a row that never asks for sends");
        let send = gmail("send_email", Some("send"), false);
        let ran = connector_label(&hub, &mut asks, "r1", send, Decision::Deny).await;
        assert_eq!(ran, None, "a row that asks for sends, under full autonomy");
        hub.set_run_mode("cap", Mode::Skip);
        let read = gmail("read_email", Some("read"), false);
        assert!(!asks_first(&hub, &mut asks, "connector", &read).await);
        let send = gmail("send_email", Some("send"), false);
        assert!(!asks_first(&hub, &mut asks, "connector", &send).await);
    }

    /// Item 9 (pilot-system-v2 blueprint 4): a Pilot's connector call its profile says asks every time
    /// (`connectors::pilot_tool_requires_approval`) reaches the owner as one card, once, outside full autonomy; a run
    /// nobody is at is refused, never run unasked; full autonomy (on its own, or Skip) keeps B15 and runs it.
    #[tokio::test]
    async fn a_pilots_must_ask_call_asks_once_outside_full_autonomy() {
        let send = gmail("send_email", Some("send"), false);
        // Attended Auto Pilot run: one card, "Always allow" covers this call only, the no is the person's.
        let (hub, mut asks) = ApprovalHub::new(Mode::Auto);
        hub.set_run_mode("p", Mode::Auto);
        hub.set_run_pilot_id("p", "inbox", "Inbox");
        assert_eq!(hub.run_pilot_id("p").as_deref(), Some("inbox"));
        let (h, i) = (hub.clone(), send.clone());
        let call = tokio::spawn(async move { h.pilot_ask("p", "connector", i).await });
        let q = asks.recv().await.expect("the owner is asked");
        assert_eq!(hub.always_terms(&q.id).unwrap().once, Some(ONCE_WORD));
        assert!(hub.respond(&q.id, Decision::AllowAlways));
        assert_eq!(
            call.await.unwrap().0,
            Decision::Allow,
            "a yes covers this call only"
        );
        let (h, i) = (hub.clone(), send.clone());
        let call = tokio::spawn(async move { h.pilot_ask("p", "connector", i).await });
        let q = asks.recv().await.expect("asked again: no rule was kept");
        assert!(hub.respond(&q.id, Decision::Deny));
        let (d, why) = call.await.unwrap();
        assert_eq!(d, Decision::Deny);
        assert!(why.unwrap().contains("did not allow"));
        // Unattended: refused with the reason, nobody asked.
        hub.set_run_unattended("u");
        let (d, why) = hub.pilot_ask("u", "connector", send.clone()).await;
        assert_eq!(d, Decision::Deny);
        assert_eq!(
            why,
            Some(Refusal::ModeForbids(Forbidden::NobodyAtRun).message())
        );
        assert!(asks.try_recv().is_err(), "nobody was asked");
        // A run never seated is refused.
        assert_eq!(
            hub.pilot_ask("x", "connector", send.clone()).await.0,
            Decision::Deny
        );
        // A read only Pilot never sends, even with a yes waiting.
        hub.set_run_mode("ro", Mode::Ask);
        hub.set_run_pilot("ro", true, &[]);
        let (d, why) = hub.pilot_ask("ro", "connector", send.clone()).await;
        assert_eq!((d, why.as_deref()), (Decision::Deny, Some(READ_ONLY_PILOT)));
        // Full autonomy keeps B15: on its own, and a Skip run, run it unasked.
        hub.set_run_mode("own", Mode::Auto);
        hub.set_run_on_its_own("own");
        hub.set_run_mode("skip", Mode::Skip);
        for run in ["own", "skip"] {
            assert_eq!(
                hub.pilot_ask(run, "connector", send.clone()).await.0,
                Decision::Allow,
                "{run}"
            );
        }
        assert!(asks.try_recv().is_err(), "full autonomy asked nothing");
    }

    /// A receipt says whose run it was: a friend's prompt is a friend's run; the person's own, their paired computer's
    /// and an unattended run are theirs; a run the hub never seated has no answer.
    #[test]
    fn whose_run_names_a_friends_prompt_and_nothing_else() {
        let (hub, _asks) = ApprovalHub::new(Mode::Ask);
        assert_eq!(hub.whose_run("nobody"), None);
        hub.set_run_mode("mine", Mode::Auto);
        hub.set_run_unattended("routine");
        hub.set_run_device("paired", Mode::Ask, 1_000, Some("laptop"));
        hub.set_run_peer("friend", Mode::Ask);
        for run in ["mine", "routine", "paired"] {
            assert_eq!(hub.whose_run(run), Some(Whose::Yours), "{run}");
        }
        assert_eq!(hub.whose_run("friend"), Some(Whose::Friend));
        assert_eq!(
            (Whose::Yours.words(), Whose::Friend.words()),
            ("your run", "a friend's run")
        );
        // A friend's run hands that down: what it delegates is the friend's too.
        hub.inherit_run("friend", "kid");
        assert_eq!(hub.whose_run("kid"), Some(Whose::Friend));
    }
}
