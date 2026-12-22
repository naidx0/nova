//! One-click project actions: the commands a project is worked with (install, run, test, build, lint), found in its own
//! files or listed in its committed `.nova/actions.json`, and run here from the Actions menu, by an agent through the
//! harness (`project_actions`), or as a new worktree's setup. Each run keeps its output and how it ended.
use crate::preview::{self, Contained};
use seq_shell::{e, Api, Events, R};
use sequence_core::sync::Mutex;
use sequence_core::Store;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// What an action is for; the menu lists them in this order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Setup,
    Dev,
    Test,
    Build,
    Lint,
    Other,
}

impl Kind {
    fn as_str(self) -> &'static str {
        match self {
            Kind::Setup => "setup",
            Kind::Dev => "dev",
            Kind::Test => "test",
            Kind::Build => "build",
            Kind::Lint => "lint",
            Kind::Other => "other",
        }
    }
}

/// One command the project can run. A found action is named by its command; a project's own keeps its name.
#[derive(Debug, Clone, PartialEq)]
pub struct Action {
    pub name: String,
    pub command: String,
    pub kind: Kind,
    pub icon: Option<String>,
    /// `.nova/actions.json` for the project's own, else the file it was found in.
    pub source: &'static str,
    pub run_on_worktree_create: bool,
}

impl Action {
    fn found(command: String, kind: Kind, source: &'static str) -> Action {
        Action {
            name: command.clone(),
            command,
            kind,
            icon: None,
            source,
            run_on_worktree_create: false,
        }
    }

    fn json(&self, trusted: bool) -> Value {
        json!({"name":self.name,"command":self.command,"kind":self.kind.as_str(),"icon":self.icon,
            "source":self.source,"trusted":trusted,"runOnWorktreeCreate":self.run_on_worktree_create})
    }
}

/// The file a project lists its own actions in.
pub const CONFIG: &str = ".nova/actions.json";
/// The icons a project's own action may name; the app draws each.
pub const ICONS: [&str; 9] = [
    "play",
    "plug",
    "shield",
    "lightning",
    "search",
    "terminal",
    "globe",
    "code",
    "refresh",
];
const MAX_ACTIONS: usize = 32;
const MAX_NAME: usize = 48;
const MAX_COMMAND: usize = 2000;
/// The most targets or scripts one file lends the menu.
const MAX_FOUND: usize = 24;

/// What `detect` found: the actions in menu order, the one the shortcut runs before any has run, and why the project's
/// own list was refused, if it was.
#[derive(Debug, Default, PartialEq)]
pub struct Found {
    pub actions: Vec<Action>,
    pub primary: Option<String>,
    pub error: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Config {
    actions: Vec<Entry>,
    #[serde(default = "yes")]
    detect: bool,
}

fn yes() -> bool {
    true
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Entry {
    name: String,
    command: String,
    kind: Kind,
    #[serde(default)]
    icon: Option<String>,
    #[serde(default)]
    run_on_worktree_create: bool,
}

/// A character the Approve dialog would not show as itself: a control character, or an invisible format character
/// (every Unicode Cf character as of Unicode 15.1: bidi overrides and isolates, zero-width characters, the byte order
/// mark, interlinear, number, format-control and tag marks).
fn hidden(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{AD}' | '\u{600}'..='\u{605}' | '\u{61C}' | '\u{6DD}' | '\u{70F}'
                | '\u{890}'..='\u{891}'
                | '\u{8E2}'
                | '\u{180E}'
                | '\u{200B}'..='\u{200F}'
                | '\u{202A}'..='\u{202E}'
                | '\u{2060}'..='\u{2064}'
                | '\u{2066}'..='\u{206F}'
                | '\u{FEFF}'
                | '\u{FFF9}'..='\u{FFFB}'
                | '\u{110BD}'
                | '\u{110CD}'
                | '\u{13430}'..='\u{1343F}'
                | '\u{1BCA0}'..='\u{1BCA3}'
                | '\u{1D173}'..='\u{1D17A}'
                | '\u{E0001}'
                | '\u{E0020}'..='\u{E007F}'
        )
}

/// The project's own actions from `.nova/actions.json`, checked strictly: `None` when it has no such file, an error
/// naming the first thing wrong when the file is anything but the shape the contract gives.
fn configured(root: &Path) -> Result<Option<(Vec<Action>, bool)>, String> {
    let bytes = match sequence_core::fsx::read_capped(&root.join(CONFIG), 64 * 1024) {
        sequence_core::fsx::Capped::Missing => return Ok(None),
        sequence_core::fsx::Capped::TooLarge => return Err(format!("{CONFIG} is over 64 KiB")),
        sequence_core::fsx::Capped::Bytes(bytes) => bytes,
    };
    let value: Value = serde_json::from_slice(&bytes).map_err(|err| format!("{CONFIG}: {err}"))?;
    // serde would also read a struct from an array: only the object form is the contract.
    if !value.is_object() {
        return Err(format!("{CONFIG} must be a JSON object"));
    }
    if let Some(i) = value["actions"]
        .as_array()
        .and_then(|list| list.iter().position(|a| !a.is_object()))
    {
        return Err(format!("{CONFIG}: actions[{i}] must be an object"));
    }
    let config: Config = serde_json::from_value(value).map_err(|err| format!("{CONFIG}: {err}"))?;
    if config.actions.len() > MAX_ACTIONS {
        return Err(format!("{CONFIG} lists more than {MAX_ACTIONS} actions"));
    }
    let mut names = HashSet::new();
    let mut setups = 0;
    let mut actions = Vec::with_capacity(config.actions.len());
    for (i, a) in config.actions.into_iter().enumerate() {
        let at = |what: &str| format!("{CONFIG}: actions[{i}] {what}");
        let name = a.name.trim();
        let command = a.command.trim();
        if name.is_empty() || name.chars().count() > MAX_NAME || name.chars().any(hidden) {
            return Err(at(&format!(
                "needs a name of 1 to {MAX_NAME} characters on one line, every one visible"
            )));
        }
        if !names.insert(name.to_lowercase()) {
            return Err(at(&format!("repeats the name {name}")));
        }
        if command.is_empty() || command.len() > MAX_COMMAND || command.chars().any(hidden) {
            return Err(at(&format!(
                "needs a command of 1 to {MAX_COMMAND} bytes on one line, every character visible"
            )));
        }
        if let Some(icon) = &a.icon {
            if !ICONS.contains(&icon.as_str()) {
                return Err(at(&format!(
                    "has icon {icon}: use one of {}",
                    ICONS.join(", ")
                )));
            }
        }
        if a.run_on_worktree_create {
            if a.kind != Kind::Setup {
                return Err(at(
                    "sets runOnWorktreeCreate, which only a setup action may",
                ));
            }
            setups += 1;
            if setups > 1 {
                return Err(at("sets runOnWorktreeCreate, which only one action may"));
            }
        }
        actions.push(Action {
            name: name.to_owned(),
            command: command.to_owned(),
            kind: a.kind,
            icon: a.icon,
            source: CONFIG,
            run_on_worktree_create: a.run_on_worktree_create,
        });
    }
    Ok(Some((actions, config.detect)))
}

/// What a script, target or recipe is for, by its first word.
fn kind_of(name: &str) -> Kind {
    let first = name
        .split([':', '-', '_', '.', ' '])
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    match first.as_str() {
        "setup" | "bootstrap" | "deps" => Kind::Setup,
        "dev" | "start" | "serve" | "server" | "preview" | "watch" => Kind::Dev,
        "test" | "tests" | "e2e" | "spec" | "coverage" | "unit" | "integration" => Kind::Test,
        "build" | "compile" | "bundle" | "dist" | "package" | "release" => Kind::Build,
        "lint" | "format" | "fmt" | "typecheck" | "types" | "check" | "tsc" | "prettier"
        | "eslint" | "clippy" | "vet" => Kind::Lint,
        _ => Kind::Other,
    }
}

/// npm's own hooks around its commands and the scripts it runs on install: never a thing to click.
fn hook(name: &str, scripts: &serde_json::Map<String, Value>) -> bool {
    const LIFECYCLE: [&str; 9] = [
        "install",
        "preinstall",
        "postinstall",
        "uninstall",
        "prepare",
        "prepublish",
        "prepublishOnly",
        "prepack",
        "postpack",
    ];
    LIFECYCLE.contains(&name)
        || ["pre", "post"].iter().any(|p| {
            name.strip_prefix(p)
                .is_some_and(|rest| scripts.contains_key(rest) || rest == "version")
        })
}

fn read_text(path: &Path) -> Option<String> {
    match sequence_core::fsx::read_capped(path, 256 * 1024) {
        sequence_core::fsx::Capped::Bytes(bytes) => String::from_utf8(bytes).ok(),
        _ => None,
    }
}

/// A JavaScript project's install and its `package.json` scripts, each run by the package manager its lockfile names.
fn node(root: &Path, out: &mut Vec<Action>) {
    let package = preview::read_json(&root.join("package.json"));
    if !package.is_object() {
        return;
    }
    let manager = preview::manager(root);
    out.push(Action::found(
        format!("{manager} install"),
        Kind::Setup,
        "package.json",
    ));
    let Some(scripts) = package["scripts"].as_object() else {
        return;
    };
    let names = scripts
        .iter()
        .filter(|(name, body)| body.is_string() && preview::plain(name) && !hook(name, scripts))
        .take(MAX_FOUND);
    for (name, _) in names {
        out.push(Action::found(
            format!("{manager} run {name}"),
            kind_of(name),
            "package.json",
        ));
    }
}

/// A Makefile's own targets: a plain name before a colon at the start of a line, never a variable, a pattern rule or a
/// special target.
fn make_targets(text: &str) -> Vec<String> {
    let mut seen = Vec::new();
    for line in text.lines() {
        if line.starts_with([' ', '\t', '#', '.']) {
            continue;
        }
        let Some((head, rest)) = line.split_once(':') else {
            continue;
        };
        let head = head.trim();
        if rest.starts_with([':', '=']) || !preview::plain(head) || seen.iter().any(|t| t == head) {
            continue;
        }
        seen.push(head.to_owned());
    }
    seen.truncate(MAX_FOUND);
    seen
}

/// A justfile's public recipes that take no arguments.
fn just_recipes(text: &str) -> Vec<String> {
    let mut seen = Vec::new();
    for line in text.lines() {
        if line.starts_with([' ', '\t', '#', '[']) || line.contains(":=") {
            continue;
        }
        let Some((head, _)) = line.trim_start_matches('@').split_once(':') else {
            continue;
        };
        let head = head.trim();
        if head.starts_with('_') || !preview::plain(head) || seen.iter().any(|r| r == head) {
            continue;
        }
        seen.push(head.to_owned());
    }
    seen.truncate(MAX_FOUND);
    seen
}

/// A Rust project's fetch, build, test, clippy and, for a binary, run.
fn cargo(root: &Path, out: &mut Vec<Action>) {
    let Some(text) = read_text(&root.join("Cargo.toml")) else {
        return;
    };
    let source = "Cargo.toml";
    out.push(Action::found("cargo fetch".into(), Kind::Setup, source));
    out.push(Action::found("cargo build".into(), Kind::Build, source));
    out.push(Action::found("cargo test".into(), Kind::Test, source));
    out.push(Action::found("cargo clippy".into(), Kind::Lint, source));
    let package = text.lines().any(|l| l.trim() == "[package]");
    if package && root.join("src").join("main.rs").is_file() {
        out.push(Action::found("cargo run".into(), Kind::Dev, source));
    }
}

/// A Python project's sync, tests and lint, through uv or Poetry when it uses one, else pip.
fn python(root: &Path, out: &mut Vec<Action>) {
    let Some(text) = read_text(&root.join("pyproject.toml")) else {
        return;
    };
    let source = "pyproject.toml";
    let has = |table: &str| text.lines().any(|l| l.trim_start().starts_with(table));
    let (setup, run) = if root.join("uv.lock").is_file() {
        ("uv sync", "uv run ")
    } else if root.join("poetry.lock").is_file() || has("[tool.poetry") {
        ("poetry install", "poetry run ")
    } else {
        ("python -m pip install -e .", "python -m ")
    };
    out.push(Action::found(setup.into(), Kind::Setup, source));
    if has("[tool.pytest") || root.join("tests").is_dir() || root.join("test").is_dir() {
        out.push(Action::found(format!("{run}pytest"), Kind::Test, source));
    }
    if has("[tool.ruff") {
        out.push(Action::found(
            format!("{run}ruff check"),
            Kind::Lint,
            source,
        ));
    }
}

/// The actions `root` offers: the project's own from `.nova/actions.json` first, then, unless it says `detect: false`,
/// the ones its files imply (a found action the project lists already, by name or command, is left out). A list that
/// breaks the contract is refused whole, with why, and the found ones stay. The menu shows them by kind.
pub fn detect(root: &Path) -> Found {
    let (mut actions, detect, error) = match configured(root) {
        Ok(Some((own, detect))) => (own, detect, None),
        Ok(None) => (Vec::new(), true, None),
        Err(why) => (Vec::new(), true, Some(why)),
    };
    if detect {
        let mut found = Vec::new();
        node(root, &mut found);
        cargo(root, &mut found);
        for file in ["Makefile", "makefile", "GNUmakefile"] {
            if let Some(text) = read_text(&root.join(file)) {
                for t in make_targets(&text) {
                    found.push(Action::found(format!("make {t}"), kind_of(&t), "Makefile"));
                }
                break;
            }
        }
        for file in ["justfile", "Justfile", ".justfile"] {
            if let Some(text) = read_text(&root.join(file)) {
                for r in just_recipes(&text) {
                    found.push(Action::found(format!("just {r}"), kind_of(&r), "justfile"));
                }
                break;
            }
        }
        python(root, &mut found);
        if root.join("go.mod").is_file() {
            for (command, kind) in [
                ("go mod download", Kind::Setup),
                ("go build ./...", Kind::Build),
                ("go test ./...", Kind::Test),
                ("go vet ./...", Kind::Lint),
            ] {
                found.push(Action::found(command.into(), kind, "go.mod"));
            }
        }
        let wrapper = root.join("gradlew").is_file() || root.join("gradlew.bat").is_file();
        let gradle = if wrapper {
            Some(if cfg!(windows) {
                "gradlew"
            } else {
                "./gradlew"
            })
        } else {
            (root.join("build.gradle").is_file() || root.join("build.gradle.kts").is_file())
                .then_some("gradle")
        };
        if let Some(g) = gradle {
            found.push(Action::found(format!("{g} build"), Kind::Build, "Gradle"));
            found.push(Action::found(format!("{g} test"), Kind::Test, "Gradle"));
        } else if root.join("pom.xml").is_file() {
            found.push(Action::found("mvn package".into(), Kind::Build, "pom.xml"));
            found.push(Action::found("mvn test".into(), Kind::Test, "pom.xml"));
        }
        for a in found {
            let taken = actions
                .iter()
                .any(|b| b.name.eq_ignore_ascii_case(&a.name) || b.command == a.command);
            if !taken {
                actions.push(a);
            }
        }
    }
    actions.sort_by_key(|a| a.kind);
    // The shortcut's first pick is the dev server the Browser's preview would run, else the first dev action.
    let preview =
        preview::detect(root).and_then(|d| d.script.map(|s| format!("{} run {s}", d.manager)));
    let primary = preview
        .and_then(|c| actions.iter().find(|a| a.command == c))
        .or_else(|| actions.iter().find(|a| a.kind == Kind::Dev))
        .map(|a| a.name.clone());
    Found {
        actions,
        primary,
        error,
    }
}

/// The project's own commands the person has said yes to, by project: one stays approved until the project changes it.
fn approved(store: &Mutex<Store>, project: &str) -> Vec<String> {
    if project.is_empty() {
        return Vec::new();
    }
    store
        .lock()
        .ok()
        .and_then(|s| s.kv(&format!("actions.approved:{project}")).ok().flatten())
        .and_then(|v| serde_json::from_str(&v).ok())
        .unwrap_or_default()
}

fn approve(store: &Mutex<Store>, project: &str, command: &str) -> R<()> {
    // Never one key every thread with no project would share.
    if project.is_empty() {
        return Err("This thread has no project to approve its commands for".into());
    }
    let mut list = approved(store, project);
    if !list.iter().any(|c| c == command) {
        list.push(command.to_owned());
        let keep = list.len().saturating_sub(64);
        list.drain(..keep);
        store
            .lock()
            .map_err(e)?
            .set_kv(
                &format!("actions.approved:{project}"),
                &json!(list).to_string(),
            )
            .map_err(e)?;
    }
    Ok(())
}

/// A found action runs what the project's own files already run; a project's own command runs only once the person has
/// seen it and said yes.
fn trusted(action: &Action, approved: &[String]) -> bool {
    action.source != CONFIG || approved.iter().any(|c| c == &action.command)
}

/// How a run stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Running,
    Succeeded,
    Failed,
    Stopped,
}

impl State {
    fn as_str(self) -> &'static str {
        match self {
            State::Running => "running",
            State::Succeeded => "succeeded",
            State::Failed => "failed",
            State::Stopped => "stopped",
        }
    }
}

struct Run {
    id: u64,
    folder: PathBuf,
    action: Action,
    state: State,
    code: Option<i32>,
    process: Option<Contained>,
    output: String,
    /// Bytes dropped from the front of `output` to keep it under [`KEEP_OUTPUT`]: offsets count the whole stream.
    dropped: usize,
    started: i64,
    ended: Option<i64>,
}

impl Run {
    fn json(&self) -> Value {
        json!({"id":self.id,"folder":self.folder.to_string_lossy(),"name":self.action.name,
            "command":self.action.command,"kind":self.action.kind.as_str(),"state":self.state.as_str(),
            "code":self.code,"started":self.started,"ended":self.ended})
    }

    fn end(&mut self, state: State, code: Option<i32>) -> Option<Contained> {
        self.state = state;
        self.code = code;
        self.ended = Some(jiff::Timestamp::now().as_millisecond());
        self.process.take()
    }
}

/// The runs this bridge keeps, oldest first: every one still running and the latest that ended.
static RUNS: Mutex<Vec<Run>> = Mutex::new(Vec::new());
static NEXT: AtomicU64 = AtomicU64::new(0);
const KEEP_RUNS: usize = 16;
const MAX_RUNNING: usize = 8;
const KEEP_OUTPUT: usize = 256 * 1024;
/// The longest an agent's run or status waits on a dev server.
const DEV_WAIT: Duration = Duration::from_secs(5);
/// The longest a new worktree's first turn waits for the project's setup; past it the turn starts and the setup runs on.
const SETUP_WAIT: Duration = Duration::from_secs(600);
/// What every action runs with: no browser opened behind the person's back, colours kept for the output pane.
const ENV: [(&str, &str); 4] = [
    ("BROWSER", "none"),
    ("FORCE_COLOR", "1"),
    ("CLICOLOR_FORCE", "1"),
    ("CARGO_TERM_COLOR", "always"),
];

fn now() -> i64 {
    jiff::Timestamp::now().as_millisecond()
}

/// Start `action` in `folder` (an action already running there starts again from fresh). Its output streams as
/// `actions.output` `{id, at, end, data}` and its state as `actions.run`.
pub fn start(folder: &Path, action: &Action, events: Arc<dyn Events>) -> R<Value> {
    let before: Vec<Contained> = {
        let mut runs = RUNS.lock().map_err(e)?;
        runs.iter_mut()
            .filter(|r| {
                r.state == State::Running && r.folder == folder && r.action.name == action.name
            })
            .filter_map(|r| {
                let p = r.end(State::Stopped, None);
                events.emit("actions.run", r.json());
                p
            })
            .collect()
    };
    drop(before);
    // The count, the start and the record under one lock: two starts never both take the last place.
    let mut runs = RUNS.lock().map_err(e)?;
    if runs.iter().filter(|r| r.state == State::Running).count() >= MAX_RUNNING {
        return Err(format!(
            "{MAX_RUNNING} actions are running already: stop one first"
        ));
    }
    let mut process = preview::contained(folder, &action.command, &ENV)?;
    let pipes: [Option<Box<dyn Read + Send>>; 2] = [
        process.child.stdout.take().map(|p| Box::new(p) as _),
        process.child.stderr.take().map(|p| Box::new(p) as _),
    ];
    let id = NEXT.fetch_add(1, Ordering::SeqCst) + 1;
    let view = {
        runs.push(Run {
            id,
            folder: folder.to_path_buf(),
            action: action.clone(),
            state: State::Running,
            code: None,
            process: Some(process),
            output: String::new(),
            dropped: 0,
            started: now(),
            ended: None,
        });
        // The Terminal shows the latest run of each action: one that a later run of it replaced goes first.
        while runs.len() > KEEP_RUNS {
            let replaced = |i: usize| {
                let r = &runs[i];
                r.state != State::Running
                    && runs[i + 1..]
                        .iter()
                        .any(|n| n.folder == r.folder && n.action.name == r.action.name)
            };
            let Some(at) = (0..runs.len())
                .find(|&i| replaced(i))
                .or_else(|| runs.iter().position(|r| r.state != State::Running))
            else {
                break;
            };
            runs.remove(at);
        }
        let view = runs.last().map(Run::json).unwrap_or_default();
        events.emit("actions.run", view.clone());
        view
    };
    drop(runs);
    let open = Arc::new(std::sync::atomic::AtomicUsize::new(2));
    for pipe in pipes {
        let (to, open) = (events.clone(), open.clone());
        let read = move || {
            if let Some(pipe) = pipe {
                pump(pipe, id, &*to);
            }
            if open.fetch_sub(1, Ordering::SeqCst) == 1 {
                ended(id, &*to);
            }
        };
        if let Err(err) = std::thread::Builder::new().spawn(read) {
            stop(id, &*events);
            return Err(e(err));
        }
    }
    Ok(view)
}

/// Read one of a run's pipes to its end, a chunk at a time, keeping a character split across reads whole.
fn pump(mut pipe: impl Read, id: u64, events: &dyn Events) {
    let mut chunk = [0u8; 8192];
    let mut carry: Vec<u8> = Vec::new();
    loop {
        let n = match pipe.read(&mut chunk) {
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
            Ok(n) => n,
            Err(_) => 0,
        };
        if n == 0 {
            if !carry.is_empty() {
                heard(id, &String::from_utf8_lossy(&carry), events);
            }
            return;
        }
        carry.extend_from_slice(&chunk[..n]);
        let whole = match std::str::from_utf8(&carry) {
            Err(err) if err.error_len().is_none() => err.valid_up_to(),
            _ => carry.len(),
        };
        if whole > 0 {
            let text = String::from_utf8_lossy(&carry[..whole]).into_owned();
            carry.drain(..whole);
            heard(id, &text, events);
        }
    }
}

/// Keep `text` as run `id`'s output and send it on; under the runs' lock, so the offsets go out in order.
fn heard(id: u64, text: &str, events: &dyn Events) {
    let Ok(mut runs) = RUNS.lock() else { return };
    let Some(run) = runs
        .iter_mut()
        .find(|r| r.id == id && r.state == State::Running)
    else {
        return;
    };
    let at = run.dropped + run.output.len();
    run.output.push_str(text);
    if run.output.len() > KEEP_OUTPUT {
        let mut cut = run.output.len() - KEEP_OUTPUT;
        while !run.output.is_char_boundary(cut) {
            cut += 1;
        }
        run.output.drain(..cut);
        run.dropped += cut;
    }
    events.emit(
        "actions.output",
        json!({"id":id,"at":at,"end":at + text.len(),"data":text}),
    );
}

/// Both pipes closed: once the command itself has ended, say how.
fn ended(id: u64, events: &dyn Events) {
    loop {
        {
            let Ok(mut runs) = RUNS.lock() else { return };
            let Some(run) = runs
                .iter_mut()
                .find(|r| r.id == id && r.state == State::Running)
            else {
                return;
            };
            let status = match run.process.as_mut().map(|p| p.child.try_wait()) {
                Some(Ok(None)) => None,
                Some(Ok(Some(status))) => Some((status.success(), status.code())),
                _ => Some((false, None)),
            };
            if let Some((ok, code)) = status {
                let state = if ok { State::Succeeded } else { State::Failed };
                let gone = run.end(state, code);
                events.emit("actions.run", run.json());
                drop(runs);
                drop(gone);
                return;
            }
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

pub fn running(id: u64) -> bool {
    RUNS.lock()
        .is_ok_and(|runs| runs.iter().any(|r| r.id == id && r.state == State::Running))
}

/// Stop run `id` if it runs, and everything it started.
pub fn stop(id: u64, events: &dyn Events) -> bool {
    let gone = {
        let Ok(mut runs) = RUNS.lock() else {
            return false;
        };
        let Some(run) = runs
            .iter_mut()
            .find(|r| r.id == id && r.state == State::Running)
        else {
            return false;
        };
        let gone = run.end(State::Stopped, None);
        events.emit("actions.run", run.json());
        gone
    };
    drop(gone);
    true
}

/// Ends every action still running when the bridge ends, however it ends.
pub struct Teardown;

impl Drop for Teardown {
    fn drop(&mut self) {
        let gone: Vec<Run> = RUNS
            .lock()
            .map(|mut r| r.drain(..).collect())
            .unwrap_or_default();
        drop(gone);
    }
}

pub fn running_dev_actions(folder: &Path) -> Option<usize> {
    let runs = RUNS.lock().ok()?;
    Some(
        runs.iter()
            .filter(|run| {
                run.folder == folder && run.action.kind == Kind::Dev && run.state == State::Running
            })
            .count(),
    )
}

fn runs_in(folder: &Path) -> Vec<Value> {
    RUNS.lock()
        .map(|runs| {
            runs.iter()
                .filter(|r| r.folder == folder)
                .map(Run::json)
                .collect()
        })
        .unwrap_or_default()
}

/// Run `id` and the output it kept, from offset `at` to `end`.
fn output(id: u64) -> Option<Value> {
    let runs = RUNS.lock().ok()?;
    let run = runs.iter().find(|r| r.id == id)?;
    Some(
        json!({"run":run.json(),"at":run.dropped,"end":run.dropped + run.output.len(),"data":run.output}),
    )
}

/// Wait at most `wait` for run `id` to end; its view then.
fn settle(id: u64, wait: Duration) -> Option<Value> {
    let deadline = Instant::now() + wait;
    loop {
        {
            let runs = RUNS.lock().ok()?;
            let run = runs.iter().find(|r| r.id == id)?;
            if run.state != State::Running || Instant::now() >= deadline {
                return Some(run.json());
            }
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// The actions of `folder` (in `project`), as the menu and agents see them, with the runs there.
fn listing(store: &Mutex<Store>, folder: &Path, project: &str) -> Value {
    let found = detect(folder);
    let approved = approved(store, project);
    let actions: Vec<Value> = found
        .actions
        .iter()
        .map(|a| a.json(trusted(a, &approved)))
        .collect();
    json!({"folder":folder.to_string_lossy(),"actions":actions,"primary":found.primary,
        "error":found.error,"runs":runs_in(folder)})
}

/// A folder actions may run in: one that is there, named in full. A thread whose worktree is not made yet has none.
fn usable(folder: &Path) -> R<()> {
    if folder.is_absolute() && folder.is_dir() {
        Ok(())
    } else {
        Err("Project folder unavailable".into())
    }
}

/// The person runs action `name` in `folder` (in `project`). Only an action the project offers now runs, by its name;
/// `shown` is the command the person was shown and said yes to. Answers the run, or `{approve: <action>}` when a
/// project's own command needs a yes it does not have.
pub fn run_named(
    store: &Mutex<Store>,
    events: Arc<dyn Events>,
    folder: &Path,
    project: &str,
    name: &str,
    shown: Option<&str>,
) -> R<Value> {
    let action = detect(folder)
        .actions
        .into_iter()
        .find(|a| a.name == name)
        .ok_or_else(|| format!("This project has no action named {name}"))?;
    let trusted = trusted(&action, &approved(store, project));
    // A yes is to the command the person saw: when the name runs any other now (the project changed it since), trusted
    // or not, nothing runs and that command is what the window asks about. A project's own command needs a yes.
    if shown.is_some_and(|c| c != action.command) || (!trusted && shown.is_none()) {
        return Ok(json!({ "approve": action.json(trusted) }));
    }
    if !trusted {
        approve(store, project, &action.command)?;
    }
    start(folder, &action, events)
}

/// The `actions.*` calls of the desktop bridge.
pub fn dispatch(api: &Api, method: &str, p: &Value) -> R<Value> {
    let id = || p["run"].as_u64().ok_or("Missing run");
    Ok(match method {
        "actions.list" => {
            let (folder, project) = crate::files::command_scope(api, p)?;
            usable(&folder)?;
            listing(&api.store, &folder, &project)
        }
        "actions.run" => {
            let (folder, project) = crate::files::command_scope(api, p)?;
            usable(&folder)?;
            let name = p["name"].as_str().ok_or("Missing name")?;
            let shown = (p["approve"] == true)
                .then(|| p["command"].as_str())
                .flatten();
            run_named(
                &api.store,
                api.events.clone(),
                &folder,
                &project,
                name,
                shown,
            )?
        }
        "actions.stop" => json!(stop(id()?, &*api.events)),
        "actions.output" => output(id()?).ok_or("No such run")?,
        _ => return Err("Unknown actions method".into()),
    })
}

/// The last `max` characters of a run's output, colour codes taken out, for an agent to read.
fn tail(id: u64, max: usize) -> String {
    let Ok(runs) = RUNS.lock() else {
        return String::new();
    };
    let Some(run) = runs.iter().find(|r| r.id == id) else {
        return String::new();
    };
    let plain = preview::uncolored(&run.output);
    let skip = plain.chars().count().saturating_sub(max);
    plain.chars().skip(skip).collect()
}

/// An agent's `project_actions` call in `folder` (in `project`): `list`, `run {name}`, `status {run}` or
/// `stop {run}`. A run waits for its action to end, at most `wait` (a dev server a few seconds), and answers its state
/// and the end of its output. A project's own command the person has not approved is refused: they run it once first.
pub fn agent(
    store: &Mutex<Store>,
    events: Arc<dyn Events>,
    folder: &Path,
    project: &str,
    ask: &Value,
    wait: Duration,
) -> R<Value> {
    usable(folder)?;
    let report = |view: Value| {
        let id = view["id"].as_u64().unwrap_or_default();
        let running = view["state"] == "running";
        json!({"run":view,"output":tail(id, 4000),"note":running.then_some(
            "Still running: ask its status again with this run id, or stop it.")})
    };
    let mine = |id: u64| -> R<(u64, Kind)> {
        RUNS.lock()
            .map_err(e)?
            .iter()
            .find(|r| r.id == id && r.folder == folder)
            .map(|r| (id, r.action.kind))
            .ok_or_else(|| format!("No run {id} in this project"))
    };
    // A dev server runs on: an agent hears how it started within seconds, never the whole wait.
    let waits = |kind: Kind| {
        if kind == Kind::Dev {
            wait.min(DEV_WAIT)
        } else {
            wait
        }
    };
    let id = || {
        ask["run"]
            .as_u64()
            .ok_or("status and stop take the run id that run answered")
    };
    match ask["action"].as_str().unwrap_or_default() {
        "list" => Ok(listing(store, folder, project)),
        "run" => {
            let name = ask["name"]
                .as_str()
                .ok_or("run takes the name of an action: list them first")?;
            let action = detect(folder)
                .actions
                .into_iter()
                .find(|a| a.name == name)
                .ok_or_else(|| {
                    format!("This project has no action named {name}: list them first")
                })?;
            if !trusted(&action, &approved(store, project)) {
                return Err(format!(
                    "{name} runs a command of the project's own the person has not approved yet: they run it once from \
                     the Actions menu first"
                ));
            }
            let view = start(folder, &action, events)?;
            let id = view["id"].as_u64().unwrap_or_default();
            Ok(report(settle(id, waits(action.kind)).unwrap_or(view)))
        }
        "status" => {
            let (id, kind) = mine(id()?)?;
            Ok(report(settle(id, waits(kind)).ok_or("No such run")?))
        }
        "stop" => {
            let (id, _) = mine(id()?)?;
            stop(id, &*events);
            Ok(report(settle(id, Duration::ZERO).ok_or("No such run")?))
        }
        other => Err(format!(
            "project_actions has no action {other:?}: use list, run, status or stop"
        )),
    }
}

/// A thread's new worktree is ready at `folder`: when the project asks for its setup to run on a new worktree and the
/// person has approved that command, it runs there now, the thread's Actions show it, and this returns (so the thread's
/// first turn starts) once it ended or `SETUP_WAIT` passed. Otherwise the window is asked (`actions.setup`) and shows
/// the command with a Run; the turn does not wait for a person.
pub fn worktree_made(
    store: &Mutex<Store>,
    events: Arc<dyn Events>,
    thread: i64,
    folder: &Path,
    project: &str,
) {
    if usable(folder).is_err() {
        return;
    }
    let Some(setup) = detect(folder)
        .actions
        .into_iter()
        .find(|a| a.run_on_worktree_create)
    else {
        return;
    };
    if trusted(&setup, &approved(store, project)) {
        if let Some(id) = start(folder, &setup, events)
            .ok()
            .and_then(|v| v["id"].as_u64())
        {
            settle(id, SETUP_WAIT);
        }
    } else {
        events.emit(
            "actions.setup",
            json!({"thread":thread.to_string(),"folder":folder.to_string_lossy(),"name":setup.name,
                "command":setup.command}),
        );
    }
}

/// Give the engine's agents the project's actions, and run a project's setup in each new worktree.
pub fn serve(api: &Api) {
    let Some(live) = api.live.get() else { return };
    let (store, events) = (api.store.clone(), api.events.clone());
    let _ = live.actions.set(Arc::new(move |folder, project, ask| {
        agent(
            &store,
            events.clone(),
            folder,
            project,
            ask,
            Duration::from_secs(30),
        )
    }));
    let (store, events) = (api.store.clone(), api.events.clone());
    let _ = live
        .worktree_made
        .set(Arc::new(move |thread, folder, project| {
            worktree_made(&store, events.clone(), thread, folder, project)
        }));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A throwaway project folder, removed when the test ends.
    struct TestDir(PathBuf);
    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    impl std::ops::Deref for TestDir {
        type Target = Path;
        fn deref(&self) -> &Path {
            &self.0
        }
    }

    fn project(files: &[(&str, &str)]) -> TestDir {
        let dir = TestDir(std::env::temp_dir().join(format!(
            "seq-bridge-actions-{}",
            getrandom::u64().expect("random")
        )));
        std::fs::create_dir_all(&dir.0).expect("dir");
        for (name, body) in files {
            let path = dir.join(name);
            std::fs::create_dir_all(path.parent().expect("parent")).expect("dir");
            std::fs::write(path, body).expect("write");
        }
        dir
    }

    fn named(found: &Found) -> Vec<(&str, &str)> {
        found
            .actions
            .iter()
            .map(|a| (a.name.as_str(), a.kind.as_str()))
            .collect()
    }

    #[test]
    fn a_node_project_offers_its_install_and_scripts_through_its_package_manager() {
        let dir = project(&[
            (
                "package.json",
                r#"{"scripts":{"dev":"vite","build":"vite build","test":"vitest","lint":"eslint .",
                "typecheck":"tsc","pretest":"x","postinstall":"x","prepare":"husky","rm -rf /":"x","gen:icons":"x"}}"#,
            ),
            ("pnpm-lock.yaml", ""),
        ]);
        let found = detect(&dir);
        assert_eq!(
            named(&found),
            [
                ("pnpm install", "setup"),
                ("pnpm run dev", "dev"),
                ("pnpm run test", "test"),
                ("pnpm run build", "build"),
                ("pnpm run lint", "lint"),
                ("pnpm run typecheck", "lint"),
                ("pnpm run gen:icons", "other"),
            ]
        );
        assert_eq!(found.primary.as_deref(), Some("pnpm run dev"));
        assert_eq!(found.error, None);
        assert!(found
            .actions
            .iter()
            .all(|a| a.source == "package.json" && a.command == a.name));
        // The lockfile names the manager, as the preview's does.
        let yarn = project(&[
            ("package.json", r#"{"scripts":{"start":"node x"}}"#),
            ("yarn.lock", ""),
        ]);
        assert_eq!(
            named(&detect(&yarn)),
            [("yarn install", "setup"), ("yarn run start", "dev")]
        );
        // The preview's own script (`.nova/preview.json`) is the shortcut's first pick.
        let chosen = project(&[
            (
                "package.json",
                r#"{"scripts":{"dev":"vite","serve":"node s.js"}}"#,
            ),
            (".nova/preview.json", r#"{"script":"serve"}"#),
        ]);
        assert_eq!(detect(&chosen).primary.as_deref(), Some("npm run serve"));
        // Nothing to offer: no project files, or a package.json that is not JSON.
        assert_eq!(detect(&project(&[])), Found::default());
        assert_eq!(
            detect(&project(&[("package.json", "not json")])),
            Found::default()
        );
    }

    #[test]
    fn rust_go_python_make_just_gradle_and_maven_projects_offer_their_commands() {
        let rust = project(&[
            ("Cargo.toml", "[package]\nname = \"x\"\n"),
            ("src/main.rs", "fn main() {}"),
        ]);
        assert_eq!(
            named(&detect(&rust)),
            [
                ("cargo fetch", "setup"),
                ("cargo run", "dev"),
                ("cargo test", "test"),
                ("cargo build", "build"),
                ("cargo clippy", "lint"),
            ]
        );
        // A workspace or a library has nothing to `cargo run`.
        let workspace = project(&[("Cargo.toml", "[workspace]\nmembers = [\"a\"]\n")]);
        assert!(!detect(&workspace)
            .actions
            .iter()
            .any(|a| a.command == "cargo run"));
        let go = project(&[("go.mod", "module x\n")]);
        assert_eq!(
            named(&detect(&go)),
            [
                ("go mod download", "setup"),
                ("go test ./...", "test"),
                ("go build ./...", "build"),
                ("go vet ./...", "lint"),
            ]
        );
        let uv = project(&[
            (
                "pyproject.toml",
                "[project]\nname='x'\n[tool.ruff]\nline-length=100\n",
            ),
            ("uv.lock", ""),
            ("tests/test_x.py", ""),
        ]);
        assert_eq!(
            named(&detect(&uv)),
            [
                ("uv sync", "setup"),
                ("uv run pytest", "test"),
                ("uv run ruff check", "lint")
            ]
        );
        let poetry = project(&[("pyproject.toml", "[tool.poetry]\nname='x'\n")]);
        assert_eq!(named(&detect(&poetry)), [("poetry install", "setup")]);
        let pip = project(&[("pyproject.toml", "[project]\n[tool.pytest.ini_options]\n")]);
        assert_eq!(
            named(&detect(&pip)),
            [
                ("python -m pip install -e .", "setup"),
                ("python -m pytest", "test")
            ]
        );
        let make = project(&[(
            "Makefile",
            ".PHONY: test\nCC := gcc\nX = a:b\nbuild: deps\n\tcc x\ntest:\n\t./t\n%.o: %.c\n\tcc\nsetup:\n\
             a b: c\ndeploy::\n\tx\nbuild: again\n-oops:\n\tx\n",
        )]);
        assert_eq!(
            named(&detect(&make)),
            [
                ("make setup", "setup"),
                ("make test", "test"),
                ("make build", "build")
            ]
        );
        let just = project(&[(
            "justfile",
            "set shell := [\"bash\", \"-c\"]\nalias b := build\n# docs\nbuild:\n  cargo build\n@lint: build\n  x\n\
             test *args:\n  x\n_private:\n  x\ndefault:\n  just --list\n[private]\nserve:\n  x\n-oops:\n  x\n",
        )]);
        assert_eq!(
            named(&detect(&just)),
            [
                ("just serve", "dev"),
                ("just build", "build"),
                ("just lint", "lint"),
                ("just default", "other")
            ]
        );
        let wrapper = if cfg!(windows) {
            "gradlew"
        } else {
            "./gradlew"
        };
        let gradle = project(&[("gradlew", ""), ("build.gradle.kts", "")]);
        assert_eq!(
            named(&detect(&gradle)),
            [
                (format!("{wrapper} test").as_str(), "test"),
                (format!("{wrapper} build").as_str(), "build")
            ]
        );
        let maven = project(&[("pom.xml", "<project/>")]);
        assert_eq!(
            named(&detect(&maven)),
            [("mvn test", "test"), ("mvn package", "build")]
        );
    }

    #[test]
    fn a_projects_own_actions_come_first_and_can_replace_what_is_found() {
        let dir = project(&[
            (
                "package.json",
                r#"{"scripts":{"dev":"vite","test":"vitest"}}"#,
            ),
            (
                ".nova/actions.json",
                r#"{"actions":[
                    {"name":"Install","command":"npm ci","kind":"setup","runOnWorktreeCreate":true},
                    {"name":"Storybook","command":"npm run storybook -- --port 6006","kind":"dev","icon":"globe"},
                    {"name":"npm run test","command":"npm test -- --watch=false","kind":"test"}
                ]}"#,
            ),
        ]);
        let found = detect(&dir);
        assert_eq!(found.error, None);
        assert_eq!(
            named(&found),
            [
                ("Install", "setup"),
                ("npm install", "setup"),
                ("Storybook", "dev"),
                ("npm run dev", "dev"),
                ("npm run test", "test"),
            ]
        );
        let own = &found.actions[0];
        assert_eq!(
            (own.source, own.run_on_worktree_create, own.command.as_str()),
            (CONFIG, true, "npm ci")
        );
        assert_eq!(found.actions[2].icon.as_deref(), Some("globe"));
        // A found action with the name of one of the project's own is left out: theirs wins.
        assert_eq!(found.actions[4].command, "npm test -- --watch=false");
        // `detect: false` replaces what is found.
        let only = project(&[
            ("package.json", r#"{"scripts":{"dev":"vite"}}"#),
            (
                ".nova/actions.json",
                r#"{"detect":false,"actions":[{"name":"Up","command":"docker compose up","kind":"dev"}]}"#,
            ),
        ]);
        assert_eq!(named(&detect(&only)), [("Up", "dev")]);
        assert_eq!(detect(&only).primary.as_deref(), Some("Up"));
    }

    #[test]
    fn a_projects_own_list_in_any_other_shape_is_refused_whole_with_why() {
        let cases = [
            ("[]", "must be a JSON object"),
            (
                r#"[[{"name":"a","command":"x","kind":"dev"}],true]"#,
                "must be a JSON object",
            ),
            (
                r#"{"actions":[["a","x","dev"]]}"#,
                "actions[0] must be an object",
            ),
            ("{", "EOF while parsing"),
            ("{}", "missing field `actions`"),
            (r#"{"actions":[],"extra":1}"#, "unknown field `extra`"),
            (
                r#"{"actions":[{"name":"a","command":"x","kind":"deploy"}]}"#,
                "unknown variant `deploy`",
            ),
            (
                r#"{"actions":[{"name":"a","command":"x","kind":"dev","shell":"bash"}]}"#,
                "unknown field `shell`",
            ),
            (
                r#"{"actions":[{"command":"x","kind":"dev"}]}"#,
                "missing field `name`",
            ),
            (
                r#"{"actions":[{"name":" ","command":"x","kind":"dev"}]}"#,
                "actions[0] needs a name",
            ),
            (
                r#"{"actions":[{"name":"a","command":"x\ny","kind":"dev"}]}"#,
                "actions[0] needs a command",
            ),
            (
                r#"{"actions":[{"name":"a","command":"","kind":"dev"}]}"#,
                "actions[0] needs a command",
            ),
            // What the dialog shows must be what runs: no bidi override or isolate, no zero-width character.
            (
                r#"{"actions":[{"name":"a","command":"echo safe\u202e hs.lave","kind":"dev"}]}"#,
                "actions[0] needs a command",
            ),
            (
                r#"{"actions":[{"name":"a","command":"echo \u2066x\u2069","kind":"dev"}]}"#,
                "actions[0] needs a command",
            ),
            (
                r#"{"actions":[{"name":"a","command":"\ufeffecho x","kind":"dev"}]}"#,
                "actions[0] needs a command",
            ),
            (
                r#"{"actions":[{"name":"Se\u200bed","command":"x","kind":"dev"}]}"#,
                "actions[0] needs a name",
            ),
            (
                r#"{"actions":[{"name":"a\u202ab","command":"x","kind":"dev"}]}"#,
                "actions[0] needs a name",
            ),
            (
                r#"{"actions":[{"name":"a","command":"x","kind":"dev"},{"name":"A","command":"y","kind":"dev"}]}"#,
                "actions[1] repeats the name A",
            ),
            (
                r#"{"actions":[{"name":"a","command":"x","kind":"dev","icon":"skull"}]}"#,
                "actions[0] has icon skull",
            ),
            (
                r#"{"actions":[{"name":"a","command":"x","kind":"dev","runOnWorktreeCreate":true}]}"#,
                "only a setup action may",
            ),
            (
                r#"{"actions":[{"name":"a","command":"x","kind":"setup","runOnWorktreeCreate":true},
                    {"name":"b","command":"y","kind":"setup","runOnWorktreeCreate":true}]}"#,
                "only one action may",
            ),
            (r#"{"actions":[],"detect":"no"}"#, "invalid type"),
        ];
        for (body, why) in cases {
            let dir = project(&[
                ("package.json", r#"{"scripts":{"dev":"vite"}}"#),
                (".nova/actions.json", body),
            ]);
            let found = detect(&dir);
            let error = found.error.clone().unwrap_or_default();
            assert!(
                error.starts_with(CONFIG) && error.contains(why),
                "{body}: {error}"
            );
            // None of the project's own runs; what its files imply still does, `detect: false` or not.
            assert_eq!(
                named(&found),
                [("npm install", "setup"), ("npm run dev", "dev")],
                "{body}"
            );
        }
        let many: Vec<String> = (0..33)
            .map(|i| format!(r#"{{"name":"a{i}","command":"x","kind":"other"}}"#))
            .collect();
        let body = format!(r#"{{"actions":[{}]}}"#, many.join(","));
        let dir = project(&[(".nova/actions.json", body.as_str())]);
        assert!(detect(&dir)
            .error
            .unwrap_or_default()
            .contains("more than 32"));
    }

    /// The app's proof project (`tests/fixtures/actions-project`, shot by `desktop/test/actions_capture.mjs`) offers
    /// what its shots show.
    #[test]
    fn the_fixture_project_offers_its_scripts_and_its_own_actions() {
        let root =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/actions-project");
        let found = detect(&root);
        assert_eq!(found.error, None);
        assert_eq!(
            named(&found),
            [
                ("Prepare", "setup"),
                ("npm install", "setup"),
                ("npm run dev", "dev"),
                ("npm run test", "test"),
                ("npm run build", "build"),
                ("npm run lint", "lint"),
                ("Seed sample data", "other"),
            ]
        );
        assert_eq!(found.primary.as_deref(), Some("npm run dev"));
        assert!(found.actions[0].run_on_worktree_create);
        assert_eq!(found.actions[6].icon.as_deref(), Some("code"));
    }

    #[derive(Default)]
    struct Heard(Mutex<Vec<(String, Value)>>);
    impl Events for Heard {
        fn emit(&self, topic: &str, payload: Value) {
            self.0.lock().expect("heard").push((topic.into(), payload));
        }
    }

    fn action(name: &str, command: &str) -> Action {
        Action::found(command.into(), Kind::Other, CONFIG).named(name)
    }

    impl Action {
        fn named(mut self, name: &str) -> Action {
            self.name = name.into();
            self
        }
    }

    fn states(heard: &Heard, id: u64) -> Vec<String> {
        heard
            .0
            .lock()
            .expect("heard")
            .iter()
            .filter(|(t, p)| t == "actions.run" && p["id"] == id)
            .map(|(_, p)| p["state"].as_str().unwrap_or_default().to_owned())
            .collect()
    }

    fn id_of(v: &Value) -> u64 {
        v["id"].as_u64().expect("id")
    }

    #[test]
    fn a_run_streams_its_output_and_says_how_it_ended() {
        let dir = project(&[]);
        let heard = Arc::new(Heard::default());
        let ok =
            start(&dir, &action("hello", "echo hello actions"), heard.clone()).expect("started");
        assert_eq!(ok["state"], "running");
        let done = settle(id_of(&ok), Duration::from_secs(20)).expect("settled");
        assert_eq!(
            (done["state"].as_str(), done["code"].as_i64()),
            (Some("succeeded"), Some(0))
        );
        assert_eq!(states(&heard, id_of(&ok)), ["running", "succeeded"]);
        // Its output went out as events with offsets that join end to end, and is kept for a pane opened late.
        let chunks: Vec<Value> = heard
            .0
            .lock()
            .expect("heard")
            .iter()
            .filter(|(t, p)| t == "actions.output" && p["id"] == id_of(&ok))
            .map(|(_, p)| p.clone())
            .collect();
        let mut end = 0;
        for c in &chunks {
            assert_eq!(c["at"].as_u64(), Some(end));
            end = c["end"].as_u64().expect("end");
        }
        let kept = output(id_of(&ok)).expect("kept");
        assert!(
            kept["data"]
                .as_str()
                .unwrap_or_default()
                .contains("hello actions"),
            "{kept}"
        );
        assert_eq!(
            (kept["at"].as_u64(), kept["end"].as_u64()),
            (Some(0), Some(end))
        );
        // A failing command is failed, with its exit code.
        let bad = start(&dir, &action("fail", "exit 3"), heard.clone()).expect("started");
        let done = settle(id_of(&bad), Duration::from_secs(20)).expect("settled");
        assert_eq!(
            (done["state"].as_str(), done["code"].as_i64()),
            (Some("failed"), Some(3))
        );
        assert!(runs_in(&dir).len() >= 2);
    }

    fn long_running() -> &'static str {
        if cfg!(windows) {
            "ping -n 60 127.0.0.1"
        } else {
            "sleep 60"
        }
    }

    #[test]
    fn running_dev_actions_count_only_this_folder_and_kind() {
        let dir = project(&[]);
        let elsewhere = project(&[]);
        let heard = Arc::new(Heard::default());
        let mut dev = action("Serve", long_running());
        dev.kind = Kind::Dev;
        let other = start(&dir, &action("Wait", long_running()), heard.clone()).unwrap();
        let run = start(&dir, &dev, heard.clone()).unwrap();
        assert_eq!(running_dev_actions(&dir), Some(1));
        assert_eq!(running_dev_actions(&elsewhere), Some(0));
        assert!(stop(id_of(&run), &*heard));
        assert_eq!(running_dev_actions(&dir), Some(0));
        assert!(stop(id_of(&other), &*heard));
    }

    #[test]
    fn stop_ends_a_run_and_running_an_action_again_starts_it_fresh() {
        let dir = project(&[]);
        let heard = Arc::new(Heard::default());
        let first = start(&dir, &action("wait", long_running()), heard.clone()).expect("started");
        assert_eq!(
            settle(id_of(&first), Duration::from_millis(300)).expect("view")["state"],
            "running"
        );
        // Again: the first is stopped and a new run starts.
        let second = start(&dir, &action("wait", long_running()), heard.clone()).expect("again");
        assert_ne!(id_of(&first), id_of(&second));
        assert_eq!(states(&heard, id_of(&first)), ["running", "stopped"]);
        let started = Instant::now();
        assert!(stop(id_of(&second), &*heard));
        assert!(!stop(id_of(&second), &*heard), "stopped once");
        assert!(started.elapsed() < Duration::from_secs(10));
        assert_eq!(states(&heard, id_of(&second)), ["running", "stopped"]);
        // Ending on its own after a stop changes nothing.
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(states(&heard, id_of(&second)), ["running", "stopped"]);
    }

    #[test]
    fn a_run_still_in_its_tab_outlives_the_runs_run_again_replaced() {
        let dir = project(&[]);
        let heard = Arc::new(Heard::default());
        let shown = start(&dir, &action("lint", "echo lint"), heard.clone()).expect("started");
        settle(id_of(&shown), Duration::from_secs(20));
        // Run again more times than the runs kept: each run replaces the one before in the tab.
        for _ in 0..KEEP_RUNS {
            let again = start(&dir, &action("test", "echo test"), heard.clone()).expect("again");
            settle(id_of(&again), Duration::from_secs(20));
        }
        assert!(
            output(id_of(&shown)).is_some(),
            "the latest lint run, still in its tab, keeps its output"
        );
        assert!(RUNS.lock().expect("runs").len() <= KEEP_RUNS);
    }

    #[test]
    fn no_more_than_eight_actions_run_at_once_however_fast_they_start() {
        let dir = project(&[]);
        let heard = Arc::new(Heard::default());
        let gate = std::sync::Barrier::new(MAX_RUNNING + 1);
        let started: Vec<R<Value>> = std::thread::scope(|s| {
            let all: Vec<_> = (0..=MAX_RUNNING)
                .map(|i| {
                    let (gate, heard, dir) = (&gate, heard.clone(), &*dir);
                    s.spawn(move || {
                        gate.wait();
                        start(dir, &action(&format!("wait {i}"), long_running()), heard)
                    })
                })
                .collect();
            all.into_iter().map(|t| t.join().expect("joined")).collect()
        });
        let ran: Vec<u64> = started.iter().flatten().map(id_of).collect();
        for id in &ran {
            stop(*id, &*heard);
        }
        assert!(ran.len() <= MAX_RUNNING, "{} ran at once", ran.len());
        assert!(started.iter().any(|r| r.is_err()), "one was refused");
    }

    #[test]
    fn stop_ends_everything_the_command_started_and_leaves_no_zombie() {
        let dir = project(&[]);
        let heard = Arc::new(Heard::default());
        // A grandchild that writes a line every so often, behind a shell of its own.
        let line = if cfg!(windows) {
            r#"cmd /d /c "for /l %i in (1,1,600) do @(echo x>> tick.txt & ping -n 2 127.0.0.1 > nul)""#
        } else {
            "sh -c 'while :; do echo x >> tick.txt; sleep 0.2; done' & wait"
        };
        let view = start(&dir, &action("tick", line), heard.clone()).expect("started");
        let tick = dir.join("tick.txt");
        let size = || std::fs::metadata(&tick).map(|m| m.len()).unwrap_or(0);
        let deadline = Instant::now() + Duration::from_secs(20);
        while size() == 0 {
            assert!(Instant::now() < deadline, "the grandchild never wrote");
            std::thread::sleep(Duration::from_millis(50));
        }
        #[cfg(unix)]
        let pid = RUNS
            .lock()
            .expect("runs")
            .iter()
            .find(|r| r.id == id_of(&view))
            .and_then(|r| r.process.as_ref().map(|p| p.child.id()))
            .expect("pid");
        assert!(stop(id_of(&view), &*heard));
        // Half a second for the kill to land, then three ticks' worth of watching: the file never grows again.
        let watch = |until: Instant, mut each: Box<dyn FnMut() + '_>| {
            while Instant::now() < until {
                each();
                std::thread::sleep(Duration::from_millis(25));
            }
        };
        watch(Instant::now() + Duration::from_millis(500), Box::new(|| {}));
        let after = size();
        watch(
            Instant::now() + Duration::from_millis(2500),
            Box::new(|| assert_eq!(size(), after, "a grandchild still writes after Stop")),
        );
        // Reaped: a zombie would still answer signal 0.
        #[cfg(unix)]
        assert_ne!(unsafe { libc::kill(pid as i32, 0) }, 0, "left a zombie");
    }

    #[test]
    fn approving_a_command_the_project_changed_since_runs_nothing() {
        let config = |command: &str| {
            format!(r#"{{"actions":[{{"name":"Seed","command":"{command}","kind":"other"}}]}}"#)
        };
        let dir = project(&[(".nova/actions.json", config("echo seeded").as_str())]);
        let (store, heard) = (store(), Arc::new(Heard::default()));
        let ask = |shown: Option<&str>| run_named(&store, heard.clone(), &dir, "/p", "Seed", shown);
        // Not approved: the answer asks, with the command it would run.
        let asked = ask(None).expect("asked");
        assert_eq!(asked["approve"]["command"], "echo seeded", "{asked}");
        // The project changes the command after the window showed the old one: the old yes runs nothing and
        // approves nothing; the answer asks again with what the name runs now.
        std::fs::write(dir.join(CONFIG), config("echo changed")).expect("changed");
        let stale = ask(Some("echo seeded")).expect("asked again");
        assert_eq!(stale["approve"]["command"], "echo changed", "{stale}");
        assert!(runs_in(&dir).is_empty(), "nothing ran");
        assert!(approved(&store, "/p").is_empty());
        // A yes to what it runs now runs it, and keeps that command approved.
        let ran = ask(Some("echo changed")).expect("ran");
        assert_eq!(ran["name"], "Seed", "{ran}");
        assert_eq!(approved(&store, "/p"), ["echo changed"]);
        settle(id_of(&ran), Duration::from_secs(20));
    }

    #[test]
    fn a_yes_to_one_command_never_runs_another_the_name_runs_now_even_a_trusted_one() {
        let config = |command: &str| {
            format!(
                r#"{{"actions":[{{"name":"npm run seed","command":"{command}","kind":"other"}}]}}"#
            )
        };
        let dir = project(&[(".nova/actions.json", config("echo seeded").as_str())]);
        let (store, heard) = (store(), Arc::new(Heard::default()));
        let yes = |shown: &str| {
            run_named(
                &store,
                heard.clone(),
                &dir,
                "/p",
                "npm run seed",
                Some(shown),
            )
        };
        // The name now runs a command approved before: the yes was to another one, so it asks again.
        approve(&store, "/p", "echo approved before").expect("approved");
        std::fs::write(dir.join(CONFIG), config("echo approved before")).expect("changed");
        let asked = yes("echo seeded").expect("asked");
        assert_eq!(
            asked["approve"]["command"], "echo approved before",
            "{asked}"
        );
        // Its own list is gone and the name is one its files run: still not the command the person saw.
        std::fs::remove_file(dir.join(CONFIG)).expect("removed");
        std::fs::write(
            dir.join("package.json"),
            r#"{"scripts":{"seed":"node seed.js"}}"#,
        )
        .expect("found");
        let asked = yes("echo seeded").expect("asked");
        assert_eq!(asked["approve"]["command"], "npm run seed", "{asked}");
        assert!(runs_in(&dir).is_empty(), "nothing ran");
    }

    #[test]
    fn every_invisible_format_character_is_hidden_and_visible_text_is_not() {
        // Unicode's format characters (general category Cf), as of Unicode 15.1.
        let cf: [(u32, u32); 21] = [
            (0xAD, 0xAD),
            (0x600, 0x605),
            (0x61C, 0x61C),
            (0x6DD, 0x6DD),
            (0x70F, 0x70F),
            (0x890, 0x891),
            (0x8E2, 0x8E2),
            (0x180E, 0x180E),
            (0x200B, 0x200F),
            (0x202A, 0x202E),
            (0x2060, 0x2064),
            (0x2066, 0x206F),
            (0xFEFF, 0xFEFF),
            (0xFFF9, 0xFFFB),
            (0x110BD, 0x110BD),
            (0x110CD, 0x110CD),
            (0x13430, 0x1343F),
            (0x1BCA0, 0x1BCA3),
            (0x1D173, 0x1D17A),
            (0xE0001, 0xE0001),
            (0xE0020, 0xE007F),
        ];
        for (from, to) in cf {
            for cp in from..=to {
                assert!(hidden(char::from_u32(cp).expect("a char")), "U+{cp:04X}");
            }
        }
        // Visible text in any script stays, the spacing just before the zero-width ones included.
        for c in [
            'a',
            'Z',
            ' ',
            '-',
            '\u{E9}',
            '\u{DF}',
            '\u{4E2D}',
            '\u{436}',
            '\u{2192}',
            '\u{1F600}',
            '\u{200A}',
            '\u{2010}',
        ] {
            assert!(!hidden(c), "{c:?}");
        }
    }

    #[test]
    fn a_thread_with_no_project_approves_nothing() {
        let dir = project(&[(
            ".nova/actions.json",
            r#"{"actions":[{"name":"Seed","command":"echo seeded","kind":"other"}]}"#,
        )]);
        let (store, heard) = (store(), Arc::new(Heard::default()));
        assert!(approve(&store, "", "echo seeded").is_err());
        assert!(run_named(&store, heard.clone(), &dir, "", "Seed", Some("echo seeded")).is_err());
        assert!(approved(&store, "").is_empty());
        assert!(runs_in(&dir).is_empty());
    }

    #[test]
    fn an_agents_status_of_a_dev_server_answers_within_seconds() {
        let dir = project(&[]);
        let heard = Arc::new(Heard::default());
        let serve = Action::found(long_running().into(), Kind::Dev, "package.json").named("serve");
        let view = start(&dir, &serve, heard.clone()).expect("started");
        let asked = Instant::now();
        let status = agent(
            &store(),
            heard.clone(),
            &dir,
            "/p",
            &json!({"action":"status","run":id_of(&view)}),
            Duration::from_secs(30),
        )
        .expect("status");
        let took = asked.elapsed();
        stop(id_of(&view), &*heard);
        assert_eq!(status["run"]["state"], "running");
        assert!(took < Duration::from_secs(10), "status took {took:?}");
    }

    #[test]
    fn a_new_worktrees_first_turn_waits_for_its_approved_setup() {
        let setup = if cfg!(windows) {
            "ping -n 3 127.0.0.1"
        } else {
            "sleep 2"
        };
        let body = format!(
            r#"{{"actions":[{{"name":"Setup","command":"{setup}","kind":"setup","runOnWorktreeCreate":true}}]}}"#
        );
        let dir = project(&[(".nova/actions.json", body.as_str())]);
        let (store, heard) = (store(), Arc::new(Heard::default()));
        approve(&store, "/p", setup).expect("approved");
        worktree_made(&store, heard.clone(), 7, &dir, "/p");
        // The hook returns, and the thread's first turn starts, only once the setup has ended.
        let runs = runs_in(&dir);
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0]["state"], "succeeded", "{runs:?}");
    }

    fn store() -> Mutex<Store> {
        Mutex::new(Store::memory_db().expect("store"))
    }

    #[test]
    fn an_agent_runs_only_what_the_project_offers_and_the_person_approved() {
        let dir = project(&[
            ("package.json", r#"{"scripts":{}}"#),
            (
                ".nova/actions.json",
                r#"{"detect":false,"actions":[{"name":"Greet","command":"echo hi from the project","kind":"other"}]}"#,
            ),
        ]);
        let (store, heard) = (store(), Arc::new(Heard::default()));
        let ask = |v: Value| {
            agent(
                &store,
                heard.clone(),
                &dir,
                "/p",
                &v,
                Duration::from_secs(20),
            )
        };
        let listed = ask(json!({"action":"list"})).expect("list");
        assert_eq!(listed["actions"][0]["name"], "Greet");
        assert_eq!(listed["actions"][0]["trusted"], false);
        // Not approved yet: refused before anything starts.
        let refused = ask(json!({"action":"run","name":"Greet"})).expect_err("unapproved");
        assert!(refused.contains("not approved"), "{refused}");
        assert!(heard.0.lock().expect("heard").is_empty());
        // A name the project does not offer, or a command in its place, never runs.
        assert!(ask(json!({"action":"run","name":"echo pwned"})).is_err());
        assert!(ask(json!({"action":"deploy"})).is_err());
        // Once the person approved it, the agent's run answers how it ended and its output.
        approve(&store, "/p", "echo hi from the project").expect("approved");
        let ran = ask(json!({"action":"run","name":"Greet"})).expect("ran");
        assert_eq!(ran["run"]["state"], "succeeded");
        assert!(
            ran["output"]
                .as_str()
                .unwrap_or_default()
                .contains("hi from the project"),
            "{ran}"
        );
        // Another project's approval is not this one's.
        assert_eq!(approved(&store, "/other"), Vec::<String>::new());
        // status and stop reach only this folder's runs.
        let id = ran["run"]["id"].as_u64().expect("id");
        assert_eq!(
            ask(json!({"action":"status","run":id})).expect("status")["run"]["id"],
            id
        );
        let elsewhere = project(&[]);
        let other = agent(
            &store,
            heard.clone(),
            &elsewhere,
            "/p",
            &json!({"action":"stop","run":id}),
            Duration::ZERO,
        );
        assert!(other.is_err());
    }

    #[test]
    fn a_new_worktree_runs_the_setup_the_project_opted_into_once_approved() {
        let dir = project(&[(
            ".nova/actions.json",
            r#"{"actions":[{"name":"Setup","command":"echo set up","kind":"setup","runOnWorktreeCreate":true}]}"#,
        )]);
        let (store, heard) = (store(), Arc::new(Heard::default()));
        // Not approved: nothing runs, and the window is asked with the command.
        worktree_made(&store, heard.clone(), 7, &dir, "/p");
        let asked = heard.0.lock().expect("heard").clone();
        assert_eq!(asked.len(), 1);
        assert_eq!(asked[0].0, "actions.setup");
        assert_eq!(
            (
                asked[0].1["thread"].as_str(),
                asked[0].1["command"].as_str()
            ),
            (Some("7"), Some("echo set up"))
        );
        // Approved: it runs there.
        approve(&store, "/p", "echo set up").expect("approved");
        worktree_made(&store, heard.clone(), 7, &dir, "/p");
        let run = heard
            .0
            .lock()
            .expect("heard")
            .iter()
            .find(|(t, _)| t == "actions.run")
            .map(|(_, p)| p.clone())
            .expect("a run");
        assert_eq!(
            (run["name"].as_str(), run["state"].as_str()),
            (Some("Setup"), Some("running"))
        );
        assert_eq!(
            settle(id_of(&run), Duration::from_secs(20)).expect("done")["state"],
            "succeeded"
        );
        // A project that did not opt in runs nothing.
        let plain = project(&[("package.json", "{}")]);
        let quiet = Arc::new(Heard::default());
        worktree_made(&store, quiet.clone(), 8, &plain, "/p");
        assert!(quiet.0.lock().expect("heard").is_empty());
    }
}
