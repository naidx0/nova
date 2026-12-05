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
use crate::workspace_policy::WorkspacePolicy;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::num::NonZeroU64;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use tokio::io::AsyncWriteExt;
use tokio::sync::{mpsc, oneshot};

use crate::asks::{connector_scope, label_for, ApprovalRequest};
use crate::lex::*;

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

/// An agent's own file-editing tool (Claude's, Codex's file change), whose call names the paths it writes ([`crate::asks::edit_paths`]).
pub(crate) fn is_edit_tool(tool: &str) -> bool {
    matches!(
        tool,
        "Edit" | "Write" | "MultiEdit" | "NotebookEdit" | "fileChange" | "applyPatch"
    )
}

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

/// What an agent is told when a call it asked for is denied because nobody answered ([`ApprovalHub::request_why`]): a
/// walk-away run or an automation has nobody to approve it, and a bare "rejected" made the agent stop and ask what was
/// objected to. Sent only with that denial (Claude's permission answer), never in a prompt or a tool list.
pub const NOBODY_TO_ASK: &str = "Nobody can approve this now, so it did not run. Make file changes inside the \
project with your Edit or Write tools, run tests with the project's own test command, and carry on with the task.";

/// What a run outside a coding thread is told when its agent asks to change files or run a command ([`WRITE_ASKS`]).
pub const ONLY_READS: &str =
    "This chat only reads, so it did not run: hand the change to a coding thread with the \
delegate tool.";

/// What a Leave this plan turn is told when its agent asks to change files or run a command ([`WRITE_ASKS`]).
pub const PLAN_ONLY_READS: &str =
    "This is the plan, which only reads, so it did not run: the build starts once the \
person says yes. Write the plan.";

/// The asks that change files or run a command, case aside: an ACP agent's permission kinds and Claude's tool names. A
/// run that only reads is refused them by the hub ([`ApprovalHub::request_why`]). Claude and Codex never send them under
/// their own read-only settings; an ACP agent has no such setting and asks.
pub const WRITE_ASKS: &[&str] = &[
    "edit",
    "delete",
    "move",
    "execute",
    "write",
    "multiedit",
    "notebookedit",
    "bash",
];

/// What a read only Pilot's run is told when a call that changes files is refused, in every mode.
pub const READ_ONLY_PILOT: &str =
    "This Pilot is read only, so it did not run: it may read, search and run the \
project's checks, never change files. Say what should change instead.";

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

/// Whether a workspace's Allow for guardrail word `kind` covers any act ([`ALLOW_ACTS`]): "email" and "spend" cover
/// none, so an Allow for them never counts ([`crate::workspace_rules::allow_counts`]).
pub(crate) fn allow_covers(kind: &str) -> bool {
    ALLOW_ACTS.iter().any(|(k, ..)| *k == kind)
}

/// The tools an agent CLI asks the person a question with (`asks::VENDOR_ASK_TOOLS`): only the person answers them.
pub const VENDOR_ASKS: &[&str] = &crate::asks::VENDOR_ASK_TOOLS;
/// Claude Code's tool for leaving its plan mode: the plan's go-ahead, which the person gives in every mode.
pub const PLAN_EXIT: &str = "ExitPlanMode";
/// What a run nobody can answer is told when its agent asks the person a question.
pub const NOBODY_TO_ANSWER: &str = "Nobody is here to answer; go on with your best judgment.";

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

/// The quiet activity row's label for a call a full-autonomy Pilot approved on its own (T55).
pub const ON_ITS_OWN: &str = "approved on its own";

/// The activity row a full-autonomy run logs instead of a card: "approved on its own: Write src/x.rs".
pub fn on_its_own_row(label: &str) -> AgentEvent {
    serde_json::from_value(serde_json::json!({
        "type": "step", "kind": "tool", "label": ON_ITS_OWN, "target": label, "status": "done"
    }))
    .expect("a step event")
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
    /// The workspace policy pinned to it (`set_run_workspace_policy`).
    ws_policy: Option<WorkspacePolicy>,
    /// What its workspace adds (`set_run_workspace_access`).
    ws_access: Option<crate::workspace_rules::WorkspaceAccess>,
    /// Its event stream; asks and answers are mirrored into the run's chat.
    sink: Option<mpsc::Sender<AgentEvent>>,
    /// Calls the owner already allowed once, by rule key (`grant_once`).
    once: HashSet<String>,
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
        let mut p = self.bare_policy(from);
        p.mode = effective_mode(p.mode, p.ceiling);
        let mut states = self.states.lock().unwrap();
        let (root, scratch, pilot, setup, ws, on_its_own, pilot_id, plan) = states
            .get(from)
            .map(|src| {
                (
                    src.root.clone(),
                    src.scratch.clone(),
                    src.pilot.clone(),
                    src.setup_tools.clone(),
                    src.ws_policy.clone(),
                    src.on_its_own,
                    src.pilot_id.clone(),
                    src.plan,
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
        // A plan turn's child reads too: the plan cannot build by delegating.
        st.plan |= plan;
        // The workspace's lists bind what its lead starts: the ceiling came with the policy above,
        // the connector, plugin and computer-use rules come with this.
        if ws.is_some() {
            st.ws_policy = ws;
        }
        // So do its workspace's mode and rules.
        if access.is_some() {
            st.ws_access = access;
        }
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
    /// What a run that only reads is told when its agent asks to write ([`WRITE_ASKS`]); `None` for a run that writes.
    fn only_reads(&self, run_id: &str) -> Option<&'static str> {
        let states = self.states.lock().unwrap();
        let st = states.get(run_id)?;
        if st.pilot.as_ref().is_some_and(|e| e.0) {
            Some(READ_ONLY_PILOT)
        } else if st.plan {
            Some(PLAN_ONLY_READS)
        } else if st.codes_elsewhere {
            Some(ONLY_READS)
        } else {
            None
        }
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
    /// Settings (it may ask instead). In full auto the person's own run, and their own paired computer's, gets it at once
    /// with no card; a friend's run asks the owner, and a no is asked again next time. A yes turns the tool on for this
    /// run ([`run_tool_on`](Self::run_tool_on)), never as a rule. A tool already on is answered at once. Anything but the
    /// two tools is refused, and so is computer use for a run nobody can answer (an automation, a peer's prompt).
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
        if self.refuses_unseated.load(Ordering::Relaxed) && !self.has_policy(run_id) {
            return (Decision::Deny, Some(Refusal::Unseated.message()));
        }
        let seat = self.policy_of(run_id).seat;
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
        if !question
            && WRITE_ASKS
                .iter()
                .any(|w| w.eq_ignore_ascii_case(tool.trim()))
        {
            if let Some(why) = self.only_reads(run_id) {
                return (Decision::Deny, Some(why.into()));
            }
        }
        if question && matches!(seat, Seat::Unattended | Seat::Declining) {
            return (Decision::Deny, Some(NOBODY_TO_ANSWER.into()));
        }
        // The harness asks the owner about this call itself, naming the thread: one card, not two. A shared chat's
        // roster and task board are on every member's machine: nothing of this person's to ask about.
        let friend = seat == Seat::Peer && tool != TEAM && !harness_asks_owner(tool, &input);
        if !question && !friend {
            return (Decision::Allow, None);
        }
        let label = label_for(tool, &input);
        let once = if question { ONCE_ASK } else { ONCE_REMOTE };
        let (d, unanswered, _) = self
            .ask_kept(run_id, tool, input, label.clone(), Some(once))
            .await;
        let d = if d == Decision::AllowAlways {
            Decision::Allow
        } else {
            d
        };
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
                        // empty is the safe answer: an unreadable line names no registered run, so it is refused
                        // (`the_socket_refuses_a_run_nobody_registered`, its unreadable line).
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

    /// The agent's own question (Claude's AskUserQuestion): it reaches the person in every run, so the hub's question
    /// mechanics are tested with it.
    const Q: &str = "AskUserQuestion";

    fn question(text: &str) -> Value {
        json!({ "questions": [{ "question": text, "options": [] }] })
    }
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
        hub.inherit_run("plan", "plan-child");
        hub.inherit_run("chat", "chat-child");
        for (run, why) in [
            ("pilot", Some(READ_ONLY_PILOT)),
            ("plan", Some(PLAN_ONLY_READS)),
            ("plan-child", Some(PLAN_ONLY_READS)),
            ("chat", Some(ONLY_READS)),
            ("chat-child", None),
            ("own", None),
        ] {
            for tool in ["edit", "delete", "move", "execute", "Edit", "Bash"] {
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
                matches!(run, "pilot" | "plan" | "plan-child"),
                "{run}"
            );
        }
        assert!(asks.try_recv().is_err(), "nobody was asked");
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
        let _ = std::fs::remove_dir_all(&dir);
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
                tokio::spawn(async move { h2.ask_person("t6", "Bash", bash("git push")).await });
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
}
