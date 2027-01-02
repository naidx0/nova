//! Claude Code: `claude -p` with lines of JSON both ways, one process for many turns.

use crate::{
    Agent, Event, Help, Later, Session, Start,
    limits::{Key, thousandths, who},
    logs::{self, Are, Logs},
    process::{Home, LOOK, Process, Program, find, home_of, managed_in, place_of, signing},
    reads::{self, Read},
    straight::{self, Reads},
    talk::{self, Desk, Form, Speak, begun, key, text},
    words::{self, list},
};
use nova_model::health::{Amount, Span, Used, Who};
use nova_model::{
    AgentInfo, Answer, AskKind, Call, CallState, Can, Changes, Compacted, Fill, ModelInfo, Parts, Pick, Proven, Rights,
    Slash, Spent, Step, StepState, Tool, Wants, Why, model_name,
};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    env,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, Instant},
};
use tokio::time::timeout;
use uuid::Uuid;

pub(super) const LABEL: &str = "Claude Code";

pub struct Claude {
    pub program: PathBuf,
    /// Not the first sign-in: its folder.
    home: Option<Home>,
    /// All of its talks spend the same plan, and each question goes to its maker: so one of them asks, and not more often than
    /// `OFTEN`.
    plan_asked: Arc<Mutex<PlanAsked>>,
}

#[derive(Default)]
struct PlanAsked {
    /// When one of them last asked what is used of it.
    at: Option<Instant>,
    /// One that is `quiet` ended a turn since, and cannot say what that used.
    untold: bool,
}

impl Claude {
    pub fn new(program: impl Into<PathBuf>) -> Self {
        Self { program: program.into(), home: None, plan_asked: Arc::default() }
    }
}

impl Default for Claude {
    fn default() -> Self {
        Self::new("claude")
    }
}

/// https://code.claude.com/docs/en/env-vars
const HOME: &str = "CLAUDE_CONFIG_DIR";
const NOT: &[&str] =
    &["ANTHROPIC_API_KEY", "ANTHROPIC_AUTH_TOKEN", "CLAUDE_CODE_OAUTH_TOKEN", "CLAUDE_SECURESTORAGE_CONFIG_DIR"];

impl Claude {
    /// The same, only to ask it something.
    fn asked(&self) -> Option<Program> {
        self.found().map(Program::quietly)
    }

    fn found(&self) -> Option<Program> {
        find(&self.program).map(|it| it.with(self.home.as_ref()))
    }
}

/// `-p` is its mode for programs. Without the last flag nobody would be asked, and every question would fail.
const TALK: &str = "-p --input-format stream-json --output-format stream-json --verbose --include-partial-messages \
                    --replay-user-messages --forward-subagent-text --permission-prompt-tool stdio";

fn args(more: &[&str]) -> Vec<String> {
    TALK.split_whitespace().chain(more.iter().copied()).map(Into::into).collect()
}

impl Agent for Claude {
    fn name(&self) -> &str {
        "claude"
    }

    fn label(&self) -> String {
        LABEL.into()
    }

    fn says_what_it_left(&self) -> bool {
        true
    }

    fn own_first(&self) -> bool {
        true
    }

    fn keeps_to_the_folder(&self) -> bool {
        true
    }

    /// Since 2.1.265 it notes that text at the first message and sends its note each time, see `--system-prompt-snapshot`:
    /// https://code.claude.com/docs/en/cli-reference
    fn keeps_start(&self) -> bool {
        true
    }

    fn waits_unseen(&self) -> bool {
        true
    }

    fn program(&self) -> Option<&Path> {
        Some(&self.program)
    }

    fn holds(&self, _: Rights) -> bool {
        true
    }

    fn at(&self, home: &Path) -> Option<Arc<dyn Agent>> {
        // What the person tells every session stands in the first one. This one points there, and nothing is copied.
        let (file, first) = (home.join("CLAUDE.md"), env::var(HOME).unwrap_or_else(|_| "~/.claude".into()));
        if home.is_dir() && !file.exists() {
            _ = nova_first::whole(&file, format!("@{first}/CLAUDE.md\n").as_bytes());
            let real =
                first.strip_prefix("~/").and_then(|it| Some(env::home_dir()?.join(it))).unwrap_or_else(|| first.into());
            for name in ["skills", "agents", "commands"] {
                // Windows allows it only to some. Then `in_plugin` brings the skills.
                #[cfg(unix)]
                let _ = std::os::unix::fs::symlink(real.join(name), home.join(name));
                #[cfg(windows)]
                let _ = std::os::windows::fs::symlink_dir(real.join(name), home.join(name));
            }
        }
        let home = Some(Home { word: HOME, folder: home.into(), not: NOT });
        Some(Arc::new(Self { home, ..Self::new(&self.program) }))
    }

    fn weighs(&self, resume: &str) -> Option<u64> {
        let all = std::fs::read_dir(home_of(self.home.as_ref(), HOME, ".claude")?.join("projects")).ok()?;
        let name = format!("{resume}.jsonl");
        all.flatten().find_map(|it| it.path().join(&name).metadata().ok()).map(|it| it.len())
    }

    fn logs(&self, home: &Path) -> Option<Logs> {
        let own = home_of(self.home.as_ref(), HOME, ".claude")?;
        let first = self.home.is_none() || own == home.join(".claude");
        Some(Logs {
            folders: vec![own.join("projects")],
            are: Are::Lines(None, logs::claude),
            keeps: Some(30),
            counted: if first { crate::counted::counted(home) } else { vec![] },
        })
    }

    fn signed_in(&self) -> Later<'_, Option<bool>> {
        Box::pin(async {
            let status = self.asked()?.print(&["auth", "status"], &env::temp_dir()).await?;
            serde_json::from_str::<Value>(&status).ok()?["loggedIn"].as_bool()
        })
    }

    fn signs_out(&self) -> Later<'_, bool> {
        Box::pin(async {
            let Some(program) = self.asked() else { return false };
            program.says(&["auth", "logout"], &env::temp_dir()).await.is_ok()
        })
    }

    fn forks(&self) -> bool {
        true
    }

    fn look(&self) -> Later<'_, AgentInfo> {
        Box::pin(async {
            let can = Can {
                steer: true,
                take_back: true,
                resume: true,
                ask: true,
                plan: true,
                pictures: true,
                shorten: true,
                thinks: true,
                offers: true,
                ends_helper: true,
                slashes: true,
                names: true,
                patient: true,
                ..Can::default()
            };
            let mut info = crate::unasked("claude", LABEL, can);
            let Some(program) = self.asked() else { return info };
            (info.program, info.others) = crate::process::several(&self.program);
            info.sign_in = self.help().sign_in.unwrap_or_default();
            let here = env::temp_dir();
            let (about, signed_in) = tokio::join!(timeout(LOOK, about(&program, &here)), self.signed_in());
            let about = about.ok().flatten().unwrap_or_default();
            info.version = Some(text(&about["claude_code_version"]).into());
            info.models = models(list(&about["models"]));
            info.signed_in = signed_in;
            info
        })
    }

    fn plan(&self) -> Later<'_, Option<Used>> {
        Box::pin(async {
            let program = self.asked()?;
            let all = [json!({"subtype": "initialize"}), usage()];
            let mut all = timeout(LOOK, asks(&program, &env::temp_dir(), not_quiet(), &all)).await.ok()??;
            let (mut it, about) = (all.pop()?, all.pop()?);
            // It asked nobody all the same, and these are the numbers it heard once.
            if tokio::task::spawn_blocking(|| says_quiet(&managed())).await.unwrap_or_default() {
                it["rate_limits"].take();
            }
            let (spans, plan) = plan(&it, called(&about)).unwrap_or_default();
            let amounts: Vec<_> = extra(&it["rate_limits"]).into_iter().collect();
            if spans.is_empty() && amounts.is_empty() {
                // It has a plan, and its maker did not answer.
                let no = format!("{LABEL} didn't report its usage.");
                return (it["rate_limits_available"] == true).then(|| Used { no, ..Used::default() });
            }
            Some(Used { spans, plan, amounts, ..Used::default() })
        })
    }

    fn plan_after(&self) -> bool {
        std::mem::take(&mut self.plan_asked.lock().unwrap_or_else(PoisonError::into_inner).untold)
    }

    fn who(&self, key: Key) -> Later<'_, Option<Who>> {
        Box::pin(async move {
            let it: Value =
                serde_json::from_str(&self.found()?.print(&["auth", "status"], &env::temp_dir()).await?).ok()?;
            who(key, &it["email"], &it["orgId"], &Value::Null)
        })
    }

    fn slashes(&self, folder: PathBuf) -> Later<'_, Vec<Slash>> {
        Box::pin(async move {
            let Some(program) = self.asked() else { return vec![] };
            let it = timeout(LOOK, about(&program, &folder)).await.ok().flatten().unwrap_or_default();
            let one = |it: &Value| Slash {
                writes: format!("/{}", text(&it["name"])),
                about: words::one_line(text(&it["description"]), 200),
            };
            list(&it["commands"]).iter().map(one).collect()
        })
    }

    fn kept(&self) -> Option<PathBuf> {
        place_of(Some(HOME), ".claude")
    }

    fn help(&self) -> Help {
        signing(&self.program, self.home.as_ref(), "auth login", "https://claude.com/claude-code")
    }

    fn think(&self, question: String) -> Later<'_, Option<String>> {
        Box::pin(async {
            // Nothing of the person's goes in but the question: no tools, servers, hooks, files or notes of theirs.
            // The model that these questions were tried with, and not the largest one that the person may use.
            let model = ["-p", "--model", "sonnet"];
            let alone = ["--tools", "", "--strict-mcp-config", "--setting-sources", "", "--no-session-persistence"];
            self.found()?.think(&[&model[..], &alone].concat(), question).await
        })
    }

    fn reads(&self) -> Option<&'static str> {
        Some("Anthropic")
    }

    fn read(&self, question: String, model: Option<String>) -> Later<'_, Option<Read>> {
        Box::pin(async move {
            let alone =
                ["-p", "--output-format", "json", "--tools", "", "--strict-mcp-config", "--setting-sources", ""];
            let more = ["--disable-slash-commands", "--no-session-persistence", "--system-prompt", reads::ONLY];
            let model = model.iter().flat_map(|it| ["--model", it]);
            let args: Vec<_> = alone.into_iter().chain(more).chain(model).collect();
            reads::claude(&self.found()?.think(&args, question).await?)
        })
    }

    fn start(&self, start: Start) -> Later<'_, Session> {
        Box::pin(async move {
            // Its list of steps is off for programs unless its tools are named.
            let own = ["TaskCreate".into(), "TaskUpdate".into()].into_iter();
            let own = own.chain(start.tools.iter().map(|_| "mcp__nova".to_owned()));
            // Beside others it changes files of the folder by itself and asks for the rest. What the person allowed and
            // noted for themselves is not for them. Its `acceptEdits` would also let `rm`, `mv` and `touch` run unasked.
            let (mode, files) = match start.rights {
                Rights::Reads => ("dontAsk", None),
                Rights::All if !start.guarded => (FREE, None),
                // Where that is not there it is in `default` by itself, and says so (`keeps_to`).
                Rights::Auto if !start.guarded => ("auto", Some("Edit(/**)".to_owned())),
                // Its help names the other word for this one. It takes both, and an older one only this.
                _ => (ASKS, Some("Edit(/**)".to_owned())),
            };
            let own = own.chain(files).collect::<Vec<_>>().join(",");
            let mut args = args(&["--permission-mode", mode, "--allowedTools", &own]);
            if start.rights == Rights::Reads {
                // What the person allowed in its settings counts there, but not for writing.
                args.extend(["--disallowedTools", "Edit,Write,NotebookEdit"].map(Into::into));
            }
            let mut add = |name: &str, value: String| args.extend([name.into(), value]);
            if start.guarded {
                add("--setting-sources", String::new());
                add("--settings", json!({"showThinkingSummaries": true, "autoMemoryEnabled": false}).to_string());
            } else {
                add("--settings", json!({"showThinkingSummaries": true}).to_string());
            }
            if let Some(model) = &start.pick.model {
                add("--model", model.clone());
            }
            if let Some(effort) = &start.pick.effort {
                add("--effort", effort.clone());
            }
            if !start.about.is_empty() {
                add("--append-system-prompt", start.about.clone());
            }
            if let Some(tools) = &start.tools {
                // It puts in the value from its own environment, so the value itself stands in no argument.
                let env: Value =
                    tools.env.iter().map(|(name, _)| (name.clone(), Value::from(format!("${{{name}}}")))).collect();
                // Eight small tools: there from the start is cheaper than being searched for.
                let nova = json!({"command": tools.program, "args": tools.args, "env": env, "alwaysLoad": true});
                add("--mcp-config", json!({"mcpServers": {"nova": nova}}).to_string());
            }
            if let Some(resume) = &start.resume {
                add("--resume", words::original(resume).unwrap_or(resume).into());
            }
            let (guarded, first) =
                (start.guarded, self.home.as_ref().is_none_or(|it| it.folder.join("skills").exists()));
            let plugin = if start.skills.iter().any(|s| in_plugin(s, guarded, first)) {
                let skills = start.skills.clone();
                match tokio::task::spawn_blocking(move || plugin(&skills, guarded, first)).await {
                    Ok(Ok(folder)) => {
                        add("--plugin-dir", folder.path().join("nova").to_string_lossy().into());
                        Some(folder)
                    }
                    _ => return talk::refuse("Couldn't prepare the skills for Claude Code.".into()),
                }
            } else {
                None
            };
            let original: Option<String> = start.resume.as_deref().and_then(words::original).map(Into::into);
            args.extend(original.is_some().then(|| "--fork-session".into()));
            let place = start.resume.as_deref().and_then(words::place);
            args.extend(place.into_iter().flat_map(|it| ["--resume-session-at".into(), it.into()]));
            let (home, folder) = (home_of(self.home.as_ref(), HOME, ".claude"), start.folder.clone());
            let theirs = tokio::task::spawn_blocking(move || settings(home, &folder)).await.unwrap_or_default();
            let speak = Speaks {
                _plugin: plugin,
                model: start.pick.model.clone(),
                effort: start.pick.effort.clone(),
                original,
                resume: start.resume.clone(),
                offers: start.offers,
                rights: start.rights,
                free: mode == FREE,
                guarded: start.guarded,
                quiet: is_quiet(&theirs),
                plan_asked: self.plan_asked.clone(),
                ..Speaks::default()
            };
            let set = |name: &str| {
                let around = env::var(name).ok();
                around.or_else(|| theirs.iter().find_map(|it| Some(it[name].as_str()?.to_owned())))
            };
            let program = self.found().map(|it| it.knowing(limits(set)));
            talk::start(speak, program, args, start)
        })
    }
}

/// Its answer to the first message, without a turn. The person's hooks and servers have no part in it.
async fn about(program: &Program, folder: &Path) -> Option<Value> {
    asks(program, folder, json!({}), &[json!({"subtype": "initialize"})]).await?.pop()
}

/// Asks one after the other, with `env` around it, and gives every answer.
async fn asks(program: &Program, folder: &Path, env: Value, all: &[Value]) -> Option<Vec<Value>> {
    let settings = json!({"disableAllHooks": true, "env": env}).to_string();
    let args = args(&["--strict-mcp-config", "--settings", &settings]);
    let mut process = Process::asks(program, &args, folder).ok()?;
    let mut said = vec![];
    for request in all {
        process.write(&control(OPEN, request.clone()));
        said.push(loop {
            let mut line = process.lines.recv().await?;
            if line["type"] == "control_response" {
                break line["response"]["response"].take();
            }
        });
    }
    Some(said)
}

fn usage() -> Value {
    json!({"subtype": "get_usage", "skip_behaviors": true})
}

/// Its stretches and what the plan is called. Nothing when it has none.
fn plan(it: &Value, called: &str) -> Option<(Vec<Span>, String)> {
    let spans = spans(&it["rate_limits"]);
    // Beside the numbers stands an older word: "max", also of "Claude Ultra".
    let called = if called.is_empty() { text(&it["subscription_type"]) } else { called };
    (!spans.is_empty()).then(|| (spans, called.to_owned()))
}

/// "Claude Ultra" is "Ultra". Its answer to the first message says it.
fn called(about: &Value) -> &str {
    let name = text(&about["account"]["subscriptionType"]);
    name.strip_prefix("Claude ").unwrap_or(name)
}

/// What it takes by itself comes first and by its real name, not once more as "Default".
fn models(all: &[Value]) -> Vec<ModelInfo> {
    let (usual, mut all): (Vec<_>, Vec<_>) = all.iter().partition(|m| m["value"] == "default");
    let same = |m: &&Value| usual.iter().any(|u| u["resolvedModel"] == m["resolvedModel"]);
    match all.iter().position(same) {
        Some(at) => all[..=at].rotate_right(1),
        None => all.splice(..0, usual.clone()).for_each(drop),
    }
    all.into_iter().map(model).collect()
}

fn model(model: &Value) -> ModelInfo {
    let efforts = list(&model["supportedEffortLevels"]).iter();
    let is = model["resolvedModel"].as_str();
    ModelInfo {
        id: text(&model["value"]).into(),
        label: numbered(text(&model["displayName"]), is.unwrap_or_default(), model["value"] == "default"),
        efforts: efforts.map(|effort| text(effort).into()).collect(),
        usual: None,
        is: is.map(Into::into),
    }
}

/// Where its program may ask nobody it calls its models "Opus" and "Sonnet (1M context)" alone. Which one that is changes with
/// its version, so the number stands there: "Opus 5.6". The `usual` one has no name of its own, and "Opus Plan Mode" is more than
/// a model.
fn numbered(name: &str, is: &str, usual: bool) -> String {
    let (own, more) = name.split_at(name.find(" (").unwrap_or(name.len()));
    // Where another shop sells it, its id has more in it than that.
    let ours = is.starts_with("claude-") && !is.contains(['@', ':']);
    if !ours || own.contains(|c: char| c.is_ascii_digit()) {
        return name.into();
    }
    let named = model_name(is);
    match () {
        () if named.starts_with(own) => named + more,
        () if usual => named,
        () => name.into(),
    }
}

/// How long a command may run, for this program. https://code.claude.com/docs/en/tools-reference
///
/// Where a program drives it, one behind the turn ends after 30 minutes, and after 2 hours at most. A day is for one that hangs.
const DAY: &str = "86400000";
/// The most that a command may ask for. That is for those in front of the turn as well.
const MOST: &str = "BASH_MAX_TIMEOUT_MS";
/// What one behind the turn has that asked for nothing. Older versions than 2.1.336 do not know it.
const BEHIND_IT: &str = "BASH_DEFAULT_BACKGROUND_TIMEOUT_MS";
/// After so long one in front goes on behind the turn, however much it asked for: the most that it had there before.
const MAKES_WAY: &str = "CLAUDE_CODE_AUTO_BACKGROUND_TIMEOUT_MS";
const IN_FRONT: u64 = 600_000;
/// What one in front has that asked for nothing. Above half an hour it is for those behind as well. Nova never sets it.
const USUAL: &str = "BASH_DEFAULT_TIMEOUT_MS";
const HALF_AN_HOUR: u64 = 1_800_000;

/// What Nova says about it. What the person set stays, and nothing is said that would go against it.
fn limits(set: impl Fn(&str) -> Option<String>) -> Vec<(&'static str, String)> {
    let set = |name: &str| set(name).filter(|it| !it.trim().is_empty());
    if set(MOST).is_some() {
        return vec![];
    }
    // What is no number says nothing to the program either.
    let usual = set(USUAL).and_then(|it| it.trim().parse::<u64>().ok()).unwrap_or_default();
    let all = [
        (MOST, DAY.to_owned(), true),
        (BEHIND_IT, DAY.to_owned(), usual <= HALF_AN_HOUR),
        (MAKES_WAY, IN_FRONT.to_string(), usual <= IN_FRONT),
    ];
    let free = |(name, value, fits)| (fits && set(name).is_none()).then_some((name, value));
    all.into_iter().filter_map(free).collect()
}

/// With this word it asks nobody by itself, and says of the plan what it heard last: of another day, maybe of another account.
/// https://code.claude.com/docs/en/env-vars
const QUIET: &str = "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC";

/// For Nova's own question without that word: it is the person who looks at that number. All else it stands for stays off.
fn not_quiet() -> Value {
    let others = ["AUTOUPDATER", "TELEMETRY", "ERROR_REPORTING", "FEEDBACK_COMMAND"];
    let others = others.iter().map(|it| (format!("DISABLE_{it}"), Value::from("1")));
    others.chain([(QUIET.to_owned(), "".into())]).collect()
}

fn is_quiet(settings: &[Value]) -> bool {
    env::var_os(QUIET).is_some_and(|it| !it.is_empty()) || settings.iter().any(says_quiet)
}

/// Any word behind it is a yes, "0" too.
fn says_quiet(env: &Value) -> bool {
    !env[QUIET].is_null() && env[QUIET] != ""
}

/// The environment that its settings give it: what is `managed`, the person's own and both of the project. Only the names above
/// are asked for.
fn settings(home: Option<PathBuf>, folder: &Path) -> Vec<Value> {
    let project = ["settings.json", "settings.local.json"].map(|it| folder.join(".claude").join(it));
    let all = home.map(|it| it.join("settings.json")).into_iter().chain(project);
    [managed()].into_iter().chain(all.filter_map(env_of)).collect()
}

/// What whoever manages this computer sets there for everybody. It goes before all else, also before what Nova hands the
/// program. A company can also say it by a profile of macOS, in the registry of Windows or from its server, and that is not seen
/// here. https://code.claude.com/docs/en/managed-settings
fn managed() -> Value {
    let folder = managed_in(if cfg!(target_os = "macos") {
        "/Library/Application Support/ClaudeCode"
    } else if cfg!(windows) {
        r"C:\Program Files\ClaudeCode"
    } else {
        "/etc/claude-code"
    });
    let more = std::fs::read_dir(folder.join("managed-settings.d")).into_iter().flatten().flatten();
    let mut more: Vec<_> =
        more.map(|it| it.path()).filter(|it| it.extension().is_some_and(|it| it == "json")).collect();
    // The later one counts.
    more.sort();
    let all = [folder.join("managed-settings.json")].into_iter().chain(more).filter_map(env_of);
    all.filter_map(|it| it.as_object().cloned()).flatten().collect()
}

/// The environment that a file of settings gives it.
fn env_of(file: PathBuf) -> Option<Value> {
    let mut all: Value = serde_json::from_slice(&std::fs::read(file).ok()?).ok()?;
    Some(all.get_mut("env")?.take())
}

/// How it says that the clock ended a command, behind the name of that.
const ITS_CLOCK: &str = "was stopped after reaching its background time limit";
/// The same for one in front, where the person has turned off that it can go on behind.
const ITS_CLOCK_IN_FRONT: &str = "Command timed out after ";

/// The ids of our own requests whose answer matters.
const OPEN: &str = "open";
const TAKE_BACK: &str = "take-back:";
const FILL: &str = "fill";
const PLAN: &str = "plan";
const BEFORE: &str = "before";
/// A page belongs beside the talk about it.
const HERE: &str = "This would open another program. Nova shows pages itself: use the tool open of the server nova, with \
                    as \"tab\" or \"beside\".";
/// It would use the person's own browser or their programs. The engine has the page in Nova for it. What is no browser is held
/// here only where nobody sits, where others do, or where it only reads.
const OUTSIDE: &str = "outside";
/// Its command would open a page in another program.
const COMMAND: &str = "command";
/// It has a message in the copy of a session, and its model has not heard it.
const FIRST: &str = "first";
/// Its words for asking first: the one of before, and the one that takes its place.
const ASKS: &str = "default";
const ASKS_NEXT: &str = "manual";
/// Its word for working without asking.
const FREE: &str = "bypassPermissions";
/// The tools that `words::outside` knows, for its program, which looks for them by a pattern. A person names their servers
/// themselves, so also with a capital.
const MATCHES: &str = "mcp__.*laywright.*|mcp__.*claude-in-chrome.*|mcp__.*claude_in_chrome.*|mcp__.*chrome-devtools.*|\
                       mcp__.*chrome_devtools.*|mcp__.*computer-use.*|mcp__.*computer_use.*";
const NAME: &str = "name";
/// With a number behind it: an answer that comes late is about a message that was stopped.
const MODEL: &str = "model:";
/// Before the name of the call that is to end.
const END: &str = "end ";
const BEHIND: &str = "behind ";
/// After so long a command is not simply over in a moment, and what the person said does not wait for it.
const LONG: Duration = Duration::from_secs(2);
const OFTEN: Duration = Duration::from_secs(60);
const WEEK: u32 = 7 * 24 * 60;
const MONTH: u32 = 30 * 24 * 60;

fn control(id: &str, request: Value) -> Value {
    json!({"type": "control_request", "request_id": id, "request": request})
}

/// Whether it does not find this one itself. With empty setting sources it finds neither those at home nor the links of the
/// project. `first`: it finds those at home, as it does with the first sign-in.
fn in_plugin(entry: &crate::SkillFile, guarded: bool, first: bool) -> bool {
    let home = matches!(entry.skill.id, nova_model::SkillId::Home(_));
    let finds = entry.skill.notice == Some(nova_model::SkillNotice::Claude);
    entry.on && (entry.skill.notice.is_none() || finds && (guarded || home && !first))
}

/// Only headings and pointers go in the temporary plugin. No hooks from the project, and relative
/// links in the instructions still refer to the real folder on both Windows and Unix.
fn plugin(skills: &[crate::SkillFile], guarded: bool, first: bool) -> std::io::Result<tempfile::TempDir> {
    let mut builder = tempfile::Builder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(std::fs::Permissions::from_mode(0o700));
    }
    let folder = builder.prefix("nova-skills-").tempdir()?;
    let root = folder.path().join("nova/skills");
    for (i, s) in skills.iter().filter(|s| in_plugin(s, guarded, first)).enumerate() {
        let dir = root.join(format!("skill-{i}"));
        std::fs::create_dir_all(&dir)?;
        let name = json!(s.skill.name);
        let description = json!(s.skill.description);
        let file = json!(s.file);
        let words = format!(
            "---\nname: {name}\ndescription: {description}\n---\nRead and follow the file below. Resolve its relative paths from its folder.\n\n{file}\n"
        );
        std::fs::write(dir.join("SKILL.md"), words)?;
    }
    Ok(folder)
}

#[derive(Default)]
struct Speaks {
    _plugin: Option<tempfile::TempDir>,
    model: Option<String>,
    effort: Option<String>,
    resume: Option<String>,
    /// The session that it is to copy.
    original: Option<String>,
    offers: bool,
    rights: Rights,
    /// It was told to work without asking.
    free: bool,
    /// Nobody is there, or others are.
    guarded: bool,
    /// The person knows that there is no `Auto` here.
    no_auto: bool,
    /// What outside of Nova the person let it use in this turn.
    lets: HashSet<String>,
    /// Asked about now, and which other calls wait for the same answer.
    wants: HashMap<String, Vec<Value>>,
    /// Our own numbers of messages: the prompt, and each steer it has not taken yet with its key.
    prompt: String,
    steers: Vec<(String, String)>,
    /// The message that comes in pieces now.
    message: String,
    /// The last line of its own in this turn, by the number that its log has for it.
    place: String,
    /// The thought in it that came in pieces, until its line has come.
    thought: String,
    /// Words came in this turn. Its own commands have theirs only at the end of it.
    spoke: bool,
    /// The model that answers in this thread; helpers may use others.
    answers: String,
    memory: Option<u64>,
    /// How much there is, as the last turn said.
    limit_of_memory: Option<u64>,
    /// It was asked what is in its memory: the answer has not come, and by now it is out of date.
    asked: bool,
    again: bool,
    /// An older version does not know that question.
    mute: bool,
    /// It has no plan, or does not know the question.
    no_plan: bool,
    /// As the person set it, it asks nobody what is used of it.
    quiet: bool,
    /// What its maker calls it.
    called: String,
    plan_asked: Arc<Mutex<PlanAsked>>,
    /// Its memory is made shorter now because we asked, and whether it was.
    shortens: Option<bool>,
    /// It did not say how small its memory got: that is in the answer after so many.
    measures: Option<u8>,
    /// What goes out once it has the model for it.
    held: Option<(String, Vec<PathBuf>)>,
    /// How often it was asked for a model.
    models: u64,
    /// So far, over the whole talk.
    dollars: f64,
    /// The talk is older than this process, and how much was used in it before is not known yet.
    unknown_before: bool,
    limit: Option<i64>,
    /// What is used up is not the plan but credits.
    credits: bool,
    /// Tool and input of every call that has not ended, and the call that started the helper whose it is.
    calls: HashMap<String, (String, Value, String)>,
    /// What it calls the job of each call that can run on behind.
    jobs: HashMap<String, String>,
    /// Calls of this turn that we moved behind it. Nobody asked for that, so a stop is for them too.
    moved: HashSet<String>,
    /// The call that started each helper, by its id and by its name.
    helpers: HashMap<String, String>,
    /// The call whose input is being written, and that input so far. Nothing once its target was told.
    typed: Option<(Value, String)>,
    steps: Vec<(String, Step)>,
}

impl Speak for Speaks {
    fn label(&self) -> &str {
        LABEL
    }

    fn pieces(&self) -> Option<Reads> {
        Some(straight::claude)
    }

    fn hears_what_is_given(&self) -> bool {
        self.typed.is_some()
    }

    fn open(&mut self, desk: &mut Desk) {
        // A person may take a day for an answer. After its own minute it would go on without one.
        let hook = json!([{"matcher": "Bash|PowerShell", "hookCallbackIds": [COMMAND], "timeout": 86_400},
            {"matcher": MATCHES, "hookCallbackIds": [OUTSIDE], "timeout": 86_400}]);
        // Not by its argument for this: a program that is older would not start with it.
        let mut hooks = json!({"PreToolUse": hook});
        if self.original.is_some() {
            // It names its session only once it has a message, and asks this before its model hears that.
            hooks["UserPromptSubmit"] = json!([{"hookCallbackIds": [FIRST]}]);
        }
        desk.send(control(OPEN, json!({"subtype": "initialize", "hooks": hooks, "promptSuggestions": self.offers})));
        self.unknown_before = self.resume.is_some();
        // One that is quiet says here at least whether there is a plan.
        if self.unknown_before || self.quiet {
            desk.send(control(BEFORE, usage()));
        }
    }

    fn why_it_ended(&self, complaints: &str) -> Option<String> {
        words::why_no_copy(LABEL, complaints, self.original.as_deref()?)
    }

    fn begins_with(&self, complaints: &str, args: &mut [String]) -> bool {
        let refused = complaints.contains(&format!("'{ASKS}' is invalid")) && complaints.contains(ASKS_NEXT);
        // A model has that name too.
        let at = args.windows(2).position(|it| it[0] == "--permission-mode" && it[1] == ASKS).filter(|_| refused);
        at.inspect(|at| args[at + 1] = ASKS_NEXT.into()).is_some()
    }

    fn say(&mut self, text: String, files: Vec<PathBuf>, pick: Pick, desk: &mut Desk) {
        if self.model != pick.model {
            let model = pick.model.as_deref().unwrap_or("default");
            self.models += 1;
            desk.send(control(&format!("{MODEL}{}", self.models), json!({"subtype": "set_model", "model": model})));
            self.model = pick.model;
            // Were it sent right behind, the old model would answer when the new one is not there.
            self.held = Some((String::new(), vec![]));
        }
        if self.effort != pick.effort {
            let settings = json!({"effortLevel": pick.effort});
            desk.send(control("effort", json!({"subtype": "apply_flag_settings", "settings": settings})));
            self.effort = pick.effort;
        }
        if self.steps.iter().all(|(_, step)| step.state == StepState::Done) {
            self.steps.clear();
        }
        match &mut self.held {
            Some(held) => *held = (text, files),
            None => self.prompt = tell(text, &files, desk),
        }
    }

    fn steer(&mut self, key: String, text: String, files: Vec<PathBuf>, desk: &mut Desk) {
        let id = tell(text, &files, desk);
        self.steers.push((id, key));
        self.refresh(desk);
    }

    fn gives_back(&self) -> bool {
        true
    }

    fn take_back(&mut self, key: &str, desk: &mut Desk) {
        self.steers.iter().filter(|it| it.1 == key).for_each(|(id, _)| take_back(id, desk));
    }

    /// It reads what was said only between two steps. A command or a helper that takes long goes on behind the turn, so that
    /// it can read. One that is already there, or that an older version cannot move, stays as it is.
    fn refresh(&mut self, desk: &mut Desk) {
        if self.steers.is_empty() || !desk.running() || desk.stopping() {
            return;
        }
        let long = |(part, (name, _, of)): &(&String, &(String, Value, String))| {
            of.is_empty()
                && !self.moved.contains(*part)
                && matches!(&**name, "Bash" | "Agent" | "Task")
                && desk.holds(part).is_some_and(|it| it >= LONG)
        };
        // Asked for one that still waits for a yes it says no, and it is asked only once.
        let long: Vec<_> =
            self.calls.iter().filter(|_| !desk.is_asking()).filter(long).map(|it| it.0.clone()).collect();
        for part in long {
            let request = json!({"subtype": "background_tasks", "tool_use_id": part});
            desk.send(control(&format!("{BEHIND}{part}"), request));
            self.moved.insert(part);
        }
        desk.refresh = Some(tokio::time::Instant::now() + LONG);
    }

    fn shorten(&mut self, desk: &mut Desk) {
        self.shortens = Some(false);
        // For a program its own command is a message like any other.
        self.prompt = tell("/compact".into(), &[], desk);
    }

    /// A small question to a small model beside the talk. Nothing of it is kept in the person's list of talks.
    fn name(&mut self, text: &str, desk: &mut Desk) {
        let about = &text[..text.floor_char_boundary(2_000)];
        desk.send(control(NAME, json!({"subtype": "generate_session_title", "description": about, "persist": false})));
    }

    fn stop(&mut self, desk: &mut Desk) {
        if self.held.take().is_some() {
            // Nobody hears any more whether that one is there, so the next message asks anew.
            self.model = Some(String::new());
            return desk.refused(Why::Stopped);
        }
        if desk.waits() {
            take_back(&self.prompt, desk);
        }
        // Before it stops: after that it would begin a new turn with them.
        self.steers.iter().for_each(|(id, _)| take_back(id, desk));
        let moved: Vec<_> =
            self.moved.iter().filter(|it| desk.going(it).is_some_and(|call| call.behind)).cloned().collect();
        for part in moved {
            self.stop_call(&part, desk);
        }
        interrupt(desk);
    }

    fn stop_call(&mut self, part: &str, desk: &mut Desk) -> bool {
        let Some(job) = self.jobs.get(part) else { return false };
        desk.send(control(&format!("{END}{part}"), json!({"subtype": "stop_task", "task_id": job})));
        true
    }

    fn answer(&mut self, request: Value, answer: Answer, desk: &mut Desk) {
        if request["request"]["callback_id"] == OUTSIDE {
            let who = where_to(&request["request"]).0;
            let yes = answer != Answer::Deny;
            let others = self.wants.remove(&who).unwrap_or_default();
            if yes {
                self.lets.insert(who);
            }
            let says = if yes { self.lets_on() } else { decides(false, "The person said no.") };
            for it in others.iter().chain([&request]) {
                desk.send(reply(&it["request_id"], says.clone()));
            }
            return;
        }
        if request["request"]["callback_id"] == COMMAND {
            // A yes to the page is none to what else stands in the command.
            let yes = answer != Answer::Deny;
            let says = if yes { json!({}) } else { decides(false, "The person said no.") };
            return desk.send(reply(&request["request_id"], says));
        }
        let input = &request["request"]["input"];
        let answer = match answer {
            Answer::Allow => json!({"behavior": "allow", "updatedInput": input}),
            Answer::AllowAlways => {
                let mut rules = request["request"]["permission_suggestions"].clone();
                // Some would go into the person's own settings files.
                rules.as_array_mut().into_iter().flatten().for_each(|rule| rule["destination"] = "session".into());
                let rules = if rules.is_array() { rules } else { json!([]) };
                json!({"behavior": "allow", "updatedInput": input, "updatedPermissions": rules})
            }
            _ => json!({"behavior": "deny", "message": "The person said no."}),
        };
        desk.send(reply(&request["request_id"], answer));
    }

    /// Its hooks take a reason with a no.
    fn instead(&mut self, request: Value, words: String, desk: &mut Desk) {
        if request["request"]["subtype"] != "hook_callback" {
            self.answer(request, Answer::Deny, desk);
            return desk.adds_news(words);
        }
        let of_tool = request["request"]["callback_id"] == OUTSIDE;
        let others = of_tool.then(|| self.wants.remove(&where_to(&request["request"]).0)).flatten().unwrap_or_default();
        let to = |it: &Value| it["request"]["input"]["tool_input"]["url"].clone();
        let (same, rest): (Vec<_>, Vec<_>) = others.into_iter().partition(|it| to(it) == to(&request));
        for it in same.iter().chain([&request]) {
            desk.send(reply(&it["request_id"], decides(false, &words)));
        }
        // Another page has an answer of its own.
        rest.into_iter().for_each(|it| self.asked(it, desk));
    }

    fn filled(&mut self, mut form: Form, desk: &mut Desk) {
        let answers: serde_json::Map<_, _> =
            form.answers().map(|(name, got)| (name.clone(), Value::from(got.join(", ")))).collect();
        let answer = if answers.is_empty() {
            json!({"behavior": "deny", "message": "The person did not want to answer."})
        } else {
            form.raw["answers"] = answers.into();
            json!({"behavior": "allow", "updatedInput": form.raw})
        };
        desk.send(reply(&form.id, answer));
    }

    fn hear(&mut self, mut line: Value, desk: &mut Desk) {
        // What a helper says and does stands in a session of its own, behind the call that started it.
        let helper = line["parent_tool_use_id"].is_string();
        let init = line["type"] == "system" && line["subtype"] == "init";
        if self.is_named(&line) && !init && line["type"] != "result" {
            desk.began();
        }
        if !helper
            && ["user", "assistant", "stream_event", "result"].contains(&text(&line["type"]))
            && let Some(mut it) = desk.compacted.take()
        {
            if line["isSynthetic"] == true {
                it.says = summary(&words::whole(&line["message"]["content"])).into();
            }
            desk.shortened(it);
        }
        match text(&line["type"]) {
            "control_response" => self.answered(&line["response"], desk),
            "control_request" => self.asked(line, desk),
            // The person can have switched off what it asks before.
            "system" if init && !self.is_copy(&line["session_id"]) => {
                desk.gone(Why::Failed(words::no_copy(LABEL)));
            }
            "system" if init => {
                self.answers = text(&line["model"]).into();
                // It may be planning, because somebody told it to.
                let mode = text(&line["permissionMode"]);
                if self.free && !["", "plan"].contains(&mode) {
                    desk.forbidden(mode != FREE);
                }
                let resume = line["session_id"].as_str().map(Into::into);
                if desk.busy() {
                    self.resume = resume;
                    desk.ready(self.resume.clone(), Some(self.answers.clone()));
                    if self.is_named(&line) {
                        desk.began();
                    }
                    self.keeps_to(text(&line["permissionMode"]), desk);
                    if desk.stopping() {
                        interrupt(desk);
                    }
                }
            }
            "system" if line["subtype"] == "task_started" => {
                let part = text(&line["tool_use_id"]);
                self.jobs.insert(part.into(), text(&line["task_id"]).into());
                if line["task_type"] == "local_agent" {
                    let name = self.calls.get(part).map(|(_, input, _)| text(&input["name"])).unwrap_or_default();
                    let names = [text(&line["task_id"]), name].into_iter().filter(|it| !it.is_empty());
                    self.helpers.extend(names.map(|it| (it.into(), part.into())));
                }
                // The program calls it a cloud task: it works at the maker.
                if line["task_type"] == "remote_agent" {
                    desk.helper(part, Event::Cloud);
                }
                if let Some(asked) = line["prompt"].as_str() {
                    desk.helper(part, Event::Began(Some(asked.into())));
                }
                if line["is_backgrounded"] == true {
                    desk.behind(part);
                }
            }
            "system" if line["subtype"] == "task_notification" => self.finished(&line, desk),
            "system" if line["subtype"] == "background_tasks_changed" => {
                let tasks = list(&line["tasks"]);
                let names = tasks
                    .iter()
                    .filter_map(|task| task["command"].as_str().or(task["description"].as_str()))
                    .map(|name| words::one_line(name, 200))
                    .collect();
                desk.left(tasks.len(), names);
            }
            "progress" if line["data"]["type"] == "bash_progress" && !helper => {
                let data = &line["data"];
                let output = data["output"].as_str().unwrap_or_else(|| text(&data["fullOutput"]));
                desk.output(text(&line["toolUseID"]), output);
            }
            "tool_progress" if !helper && line["tool_name"] == "Bash" => {
                desk.output(text(&line["tool_use_id"]), text(&line["output"]));
            }
            "system" if line["subtype"] == "status" && !helper => {
                desk.shortens(line["status"] == "compacting");
            }
            "system" if line["subtype"] == "api_retry" && !helper => {
                // Without a number no server answered at all.
                let (status, said) = (line["error_status"].as_u64(), text(&line["error"]));
                let said = if status.is_some() { said.into() } else { format!("{said} connection") };
                let nth = line["attempt"].as_u64().zip(line["max_retries"].as_u64());
                desk.again(words::no_answer(status, &said), line["retry_delay_ms"].as_f64(), nth);
            }
            "system" if line["subtype"] == "compact_boundary" && !helper => {
                self.shortens = self.shortens.map(|_| true);
                let sizes = &line["compact_metadata"];
                let [was, now] = ["pre_tokens", "post_tokens"].map(|it| sizes[it].as_u64());
                desk.compacted = Some(Compacted { was, now, says: String::new() });
                // One that it was asked for before may be of before.
                self.measures = now.is_none().then_some(self.asked.into());
                self.ask_fill(desk);
            }
            "rate_limit_event" if line["rate_limit_info"]["status"] == "rejected" => {
                self.limit = line["rate_limit_info"]["resetsAt"].as_i64().map(|at| at * 1000);
                self.credits = line["rate_limit_info"]["errorCode"] == "credits_required";
            }
            "stream_event" if !helper => self.streamed(&line["event"], desk),
            "assistant" if !helper => self.wrote(&line, desk),
            "assistant" | "user" if helper => self.helps(&line, desk),
            "user" => {
                if let Some(at) = self.steers.iter().position(|(id, _)| line["uuid"] == id.as_str()) {
                    // A replay after the result starts a new turn. Keep it even if the first word takes minutes.
                    desk.runs();
                    desk.steered(&self.steers.remove(at).1, true);
                }
                let result = line["tool_use_result"].take();
                for block in list(&line["message"]["content"]) {
                    if block["type"] == "tool_result" {
                        self.came_of(block, &result, desk);
                    }
                }
            }
            "result" => self.ended(&line, desk),
            "prompt_suggestion" => desk.offers(&words::one_line(text(&line["suggestion"]), 200)),
            _ => {}
        }
    }
}

/// What it says to itself of the talk so far, without what stands around it for the program.
fn summary(says: &str) -> &str {
    let says = says.split_once("\nSummary:\n").map_or("", |it| it.1);
    let ends = [
        "\n\nIf you need specific details from before",
        "\n\nThe messages after this summary",
        "\nPlease continue the conversation from where",
    ];
    ends.iter().fold(says, |says, end| says.split_once(end).map_or(says, |it| it.0)).trim()
}

/// Which of both it wants, and how the person is asked.
fn where_to(request: &Value) -> (String, String) {
    let name = text(&request["input"]["tool_name"]).trim_start_matches("mcp__").replacen("__", " ", 1);
    let who = match words::outside(&name, &Value::Null) {
        Some((Tool::Other(who), _)) => who,
        _ => name,
    };
    let text = format!("Use {who}, outside of Nova?");
    (who, text)
}

fn decides(yes: bool, no: &str) -> Value {
    let mut answer = json!({"hookEventName": "PreToolUse", "permissionDecision": if yes { "allow" } else { "deny" }});
    if !yes {
        answer["permissionDecisionReason"] = no.into();
    }
    json!({"hookSpecificOutput": answer})
}

/// Hands it a message and gives back our number for it.
fn tell(text: String, files: &[PathBuf], desk: &mut Desk) -> String {
    let (text, pictures) = words::attach(text, files, true);
    let mut content = vec![json!({"type": "text", "text": text})];
    content.extend(
        pictures.into_iter().map(
            |(kind, data)| json!({"type": "image", "source": {"type": "base64", "media_type": kind, "data": data}}),
        ),
    );
    let id = Uuid::now_v7().to_string();
    desk.send(json!({"type": "user", "uuid": id, "message": {"role": "user", "content": content}}));
    id
}

fn take_back(id: &str, desk: &mut Desk) {
    let request = json!({"subtype": "cancel_async_message", "message_uuid": id});
    desk.send(control(&format!("{TAKE_BACK}{id}"), request));
}

fn interrupt(desk: &mut Desk) {
    desk.send(control("stop", json!({"subtype": "interrupt"})));
}

fn reply(id: &Value, response: Value) -> Value {
    json!({"type": "control_response", "response": {"subtype": "success", "request_id": id, "response": response}})
}

impl Speaks {
    /// Nova has nothing against it. Where the person sits, whether it is asked is for its own program to say.
    fn lets_on(&self) -> Value {
        if self.guarded { decides(true, "") } else { json!({}) }
    }

    /// Whether that is no session of somebody else.
    fn is_copy(&self, session: &Value) -> bool {
        self.original.as_ref().is_none_or(|it| words::is_copy(it, text(session)))
    }

    /// Our prompt is in the turn this line is about. It repeats our number for it: as its own, or in the list of all
    /// that got into the turn.
    fn is_named(&self, line: &Value) -> bool {
        let mut all = list(&line["user_message_uuids"]).iter().chain([&line["uuid"]]);
        all.any(|id| *id == self.prompt.as_str())
    }

    fn answered(&mut self, response: &Value, desk: &mut Desk) {
        let id = text(&response["request_id"]);
        if id == OPEN {
            match text(&response["subtype"]) {
                "success" => {
                    self.called = called(&response["response"]).into();
                    desk.ready(self.resume.clone(), None);
                }
                _ => desk.gone(Why::Failed(words::no_start(LABEL, text(&response["error"])))),
            }
        } else if let Some(n) = id.strip_prefix(MODEL) {
            if n != self.models.to_string() {
                return;
            }
            let Some((said, files)) = self.held.take() else { return };
            if response["subtype"] == "success" {
                self.prompt = tell(said, &files, desk);
            } else {
                // The one before is still there, and the next message says anew which one it wants.
                self.model = Some(String::new());
                desk.refused(Why::Failed(format!(
                    "{LABEL} can't use this model: {}",
                    words::one_line(text(&response["error"]), 300)
                )));
            }
        } else if id == FILL {
            self.asked = false;
            self.mute = response["subtype"] != "success";
            let measures = self.measures.take();
            self.measures = measures.and_then(|more| more.checked_sub(1));
            if let Some(fill) = fill(&response["response"]) {
                if measures == Some(0) {
                    match &mut desk.compacted {
                        Some(it) => {
                            if it.was.is_none_or(|was| fill.used < was) {
                                it.now = Some(fill.used);
                            }
                        }
                        None => desk.measured(fill.used),
                    }
                }
                desk.fill(fill);
            }
            if std::mem::take(&mut self.again) || self.mute {
                self.ask_fill(desk);
            }
        } else if let Some(part) = id.strip_prefix(END) {
            if response["subtype"] != "success" {
                desk.still(part);
            }
        } else if id == NAME {
            response["response"]["title"].as_str().into_iter().for_each(|name| desk.named(name));
        } else if id == PLAN || id == BEFORE {
            let it = &response["response"];
            let session = &it["session"];
            if let Some(dollars) = session["total_cost_usd"].as_f64().filter(|_| id == BEFORE && self.unknown_before) {
                (self.dollars, self.unknown_before) = (dollars, false);
            }
            self.no_plan = response["subtype"] != "success" || it["rate_limits_available"] != true;
            if let Some((spans, plan)) = plan(it, &self.called).filter(|_| !self.quiet) {
                desk.used(spans, &plan);
            }
        } else if let Some(id) = id.strip_prefix(TAKE_BACK) {
            // It says no when it has read them. An error says nothing about that.
            let taken_back = response["response"]["cancelled"].as_bool();
            if let Some(at) = self.steers.iter().position(|(steer, _)| steer == id) {
                match taken_back {
                    Some(taken_back) => desk.steered(&self.steers.remove(at).1, !taken_back),
                    None => desk.not_back(&self.steers[at].1),
                }
            } else if taken_back == Some(true) && id == self.prompt {
                desk.refused(Why::Stopped);
            }
        }
    }

    /// Asks what is in its memory, one question at a time. It answers from what it knows, without asking anybody else.
    fn ask_fill(&mut self, desk: &mut Desk) {
        if self.mute {
            desk.memory(self.memory.zip(self.limit_of_memory));
        } else if self.asked {
            self.again = true;
        } else {
            self.asked = true;
            desk.send(control(FILL, json!({"subtype": "get_context_usage", "detail": "summary"})));
        }
    }

    /// Asks what is used of the plan, but not for what it would have to read in old talks.
    fn ask_plan(&mut self, desk: &mut Desk) {
        if self.no_plan {
            return;
        }
        let mut asked = self.plan_asked.lock().unwrap_or_else(PoisonError::into_inner);
        if self.quiet {
            asked.untold = true;
        } else if asked.at.is_none_or(|at| at.elapsed() >= OFTEN) {
            asked.at = Some(Instant::now());
            drop(asked);
            desk.send(control(PLAN, usage()));
        }
    }

    /// It says in which mode it is. More than it was told is no start. Not every model and plan has `auto`, and the person can
    /// have switched it off in its own settings: any other word there means that it asks, but for the one with which it plans.
    fn keeps_to(&mut self, mode: &str, desk: &mut Desk) {
        let auto = self.rights == Rights::Auto;
        if !self.free && (["acceptEdits", FREE].contains(&mode) || mode == "auto" && !auto) {
            let why = Why::Failed(words::not_held(LABEL, self.rights));
            desk.ended(None, why.clone());
            desk.gone(why);
        } else if auto && !["", "auto", "plan"].contains(&mode) && !std::mem::replace(&mut self.no_auto, true) {
            desk.note(words::no_auto(LABEL));
        }
    }

    fn asked(&mut self, mut line: Value, desk: &mut Desk) {
        let id = line["request_id"].clone();
        let request = &mut line["request"];
        // By the call it is about, else by its own name for the helper.
        let of = self.calls.get(text(&request["tool_use_id"])).map(|(_, _, of)| of).filter(|of| !of.is_empty());
        desk.asker = of.or_else(|| self.helpers.get(text(&request["agent_id"]))).cloned();
        if request["subtype"] == "hook_callback" && request["callback_id"] == FIRST {
            if self.is_copy(&request["input"]["session_id"]) {
                return desk.send(reply(&id, json!({})));
            }
            let why = words::no_copy(LABEL);
            desk.send(reply(&id, json!({"decision": "block", "reason": why})));
            return desk.gone(Why::Failed(why));
        }
        if request["subtype"] == "hook_callback" && request["callback_id"] == OUTSIDE {
            let (who, text) = where_to(request);
            if self.rights == Rights::Reads || self.guarded && self.lets.contains(&who) {
                let no = || decides(false, "The person lets agents only read.");
                return desk.send(reply(&id, if self.rights == Rights::Reads { no() } else { self.lets_on() }));
            }
            let tool = Tool::Other(who.clone());
            let site = words::site(&tool, &request["input"]["tool_input"]).map(|it| it.of(&request["tool_use_id"]));
            if site.is_none() && !self.guarded {
                return desk.send(reply(&id, self.lets_on()));
            }
            // Many steps of one thing need one yes. Where a page is to be is looked at for each.
            if self.guarded {
                if let Some(others) = self.wants.get_mut(&who) {
                    return others.push(line);
                }
                self.wants.insert(who, vec![]);
            }
            // Many tools for one thing: a yes is for all of them in this turn, or in this session.
            desk.site = site;
            let kind = AskKind::Permission { tool, target: String::new(), always: true };
            return desk.ask(
                key(&id),
                kind,
                text,
                "It is outside of Nova, with your own sign-ins.",
                if self.guarded { Wants::Leave } else { Wants::Outside },
                line,
            );
        }
        if request["subtype"] == "hook_callback" {
            let command = text(&request["input"]["tool_input"]["command"]);
            let Some(at) = words::opens_outside(command) else { return desk.send(reply(&id, json!({}))) };
            if self.rights == Rights::Reads {
                return desk.send(reply(&id, decides(false, HERE)));
            }
            desk.site = Some(at.of(&request["tool_use_id"]));
            let (tool, why) = (Tool::Other(words::THEIRS.into()), command.to_owned());
            let title = words::may(&tool);
            // For this command. A yes for always would be one for each command and each browser.
            let kind = AskKind::Permission { tool, target: String::new(), always: false };
            return desk.ask(key(&id), kind, title, &why, Wants::Outside, line);
        }
        if request["subtype"] != "can_use_tool" {
            let error = "Nova does not know this request.";
            let response = json!({"subtype": "error", "request_id": id, "error": error});
            return desk.send(json!({"type": "control_response", "response": response}));
        }
        if request["tool_name"] == "AskUserQuestion" {
            let input = request["input"].take();
            let questions = list(&input["questions"]).to_vec();
            return desk.form(id, input, &questions, "question", Wants::Word);
        }
        let about = what(text(&request["tool_name"]), &request["input"], desk);
        let why = [&request["decision_reason"], &request["input"]["description"]];
        let why = why.iter().find_map(|why| why.as_str()).unwrap_or_default().to_owned();
        let always = !list(&request["permission_suggestions"]).is_empty();
        let wants = if request["tool_name"] == "ExitPlanMode" { Wants::Plan } else { Wants::Leave };
        desk.leave(key(&id), about, always, &why, wants, line);
    }

    fn streamed(&mut self, event: &Value, desk: &mut Desk) {
        let part = format!("{}:{}", self.message, event["index"]);
        match text(&event["type"]) {
            "message_start" => {
                self.message = text(&event["message"]["id"]).into();
                self.thought.clear();
            }
            "content_block_start" if event["content_block"]["type"] == "tool_use" => {
                // Its input can take long to write, when it is a whole file.
                self.call(&event["content_block"], desk);
                self.typed = Some((event["content_block"].clone(), String::new()));
            }
            // Not every model shows what it thinks. Of those only the pieces come, without a word in them.
            "content_block_start" if text(&event["content_block"]["type"]).ends_with("thinking") => desk.thinks(),
            "content_block_delta" if event["delta"]["thinking"] == "" => desk.thinks(),
            "content_block_delta" if event["delta"]["type"] == "input_json_delta" => {
                self.types(text(&event["delta"]["partial_json"]), desk);
            }
            "content_block_delta" => {
                self.spoke |= event["delta"]["text"].is_string();
                desk.words(&part, text(&event["delta"]["text"]));
                desk.thought(&part, text(&event["delta"]["thinking"]));
                if event["delta"]["thinking"].is_string() {
                    self.thought = part;
                }
            }
            "message_delta" => {
                self.memory = in_memory(&event["usage"]);
                self.ask_fill(desk);
            }
            _ => {}
        }
    }

    /// Says what a call is about as soon as that is written, and not only when the whole file behind it is.
    fn types(&mut self, more: &str, desk: &mut Desk) {
        let Some((block, input)) = &mut self.typed else { return };
        // What ends at an earlier comma was looked at when that came, and says the same now.
        let from = input.len();
        input.push_str(more);
        let ends = input[from..].match_indices(',').map(|(at, _)| &input[..from + at]);
        #[cfg(test)]
        let ends = ends.inspect(|_| tests::TRIED.set(tests::TRIED.get() + 1));
        let known = ends.filter_map(|start| serde_json::from_str::<Value>(&format!("{start}}}")).ok());
        let told = |input: &Value| !what(text(&block["name"]), input, desk).1.is_empty();
        if let Some(known) = known.into_iter().find(told) {
            block["input"] = known;
            let block = block.clone();
            self.typed = None;
            self.call(&block, desk);
        } else if input.len() > 4 << 10 {
            self.typed = None;
        }
    }

    /// A whole block. Its words are only new when they did not come in pieces before.
    fn wrote(&mut self, line: &Value, desk: &mut Desk) {
        self.place = text(&line["uuid"]).into();
        let message = &line["message"];
        let whole = message["id"] != self.message.as_str() && line["error"].is_null();
        for (at, block) in list(&message["content"]).iter().enumerate() {
            let part = format!("{}:{at}", key(&line["uuid"]));
            match text(&block["type"]) {
                "tool_use" => self.call(block, desk),
                "text" if whole => {
                    self.spoke = true;
                    desk.words(&part, text(&block["text"]));
                }
                "thinking" => {
                    let came = if whole { String::new() } else { std::mem::take(&mut self.thought) };
                    let said = is_said(line, at);
                    if said && !came.is_empty() {
                        desk.says(&came);
                    } else if said {
                        desk.words(&part, text(&block["thinking"]));
                    } else if whole {
                        desk.thought(&part, text(&block["thinking"]));
                    }
                }
                _ => {}
            }
        }
    }

    fn call(&mut self, block: &Value, desk: &mut Desk) {
        let (id, name) = (text(&block["id"]), text(&block["name"]));
        self.calls.insert(id.into(), (name.into(), block["input"].clone(), String::new()));
        if !silent(name) {
            desk.call(id, call_of(name, &block["input"], desk));
        }
    }

    /// A whole message of a helper, or what came of its calls. It does not come in pieces.
    fn helps(&mut self, line: &Value, desk: &mut Desk) {
        let of = text(&line["parent_tool_use_id"]);
        if let Some(model) = line["message"]["model"].as_str() {
            desk.helper(of, Event::Ready { resume: None, model: Some(model.into()) });
        }
        for (at, block) in list(&line["message"]["content"]).iter().enumerate() {
            let (part, words) = (format!("{}:{at}", key(&line["uuid"])), |name: &str| text(&block[name]).to_owned());
            let event = match text(&block["type"]) {
                "text" if line["type"] == "assistant" => Event::Words { part, more: words("text") },
                "thinking" if is_said(line, at) => Event::Words { part, more: words("thinking") },
                "thinking" => Event::Thought { part, more: words("thinking") },
                "tool_use" => {
                    let (id, name) = (words("id"), words("name"));
                    let call = call_of(&name, &block["input"], desk);
                    self.calls.insert(id.clone(), (name, block["input"].clone(), of.into()));
                    Event::Call { part: id, call }
                }
                "tool_result" => {
                    let id = words("tool_use_id");
                    let Some((name, input, _)) = self.calls.remove(&id) else { continue };
                    Event::Call { part: id, call: came(&name, &input, block, &Value::Null, desk) }
                }
                _ => continue,
            };
            desk.helper(of, event);
        }
    }

    /// A helper has ended, or a command that ran behind.
    fn finished(&mut self, line: &Value, desk: &mut Desk) {
        let part = text(&line["tool_use_id"]);
        self.jobs.remove(part);
        // For one in front its call says it, with all that came of it.
        let Some(call) = desk.going(part).filter(|call| call.behind) else { return };
        self.calls.retain(|_, (_, _, of)| of != part);
        let (summary, took) = (text(&line["summary"]), line["duration_ms"].as_i64());
        // The name before it is in quotes, and can have some itself.
        let clock = summary.rsplit_once("\" ").is_some_and(|(_, how)| how.starts_with(ITS_CLOCK));
        let state = match text(&line["status"]) {
            "completed" => CallState::Done,
            "failed" if !clock => CallState::Failed,
            _ => CallState::CutOff,
        };
        let (mut result, out, inked, proven) = if call.tool == Tool::Run {
            let exit = summary.rsplit_once("exit code ").and_then(|(_, exit)| exit.parse().ok());
            let file = words::end_of(text(&line["output_file"]));
            // The last line there is its own.
            let printed = file.rsplit_once("\n[exited with code ").map_or(&*file, |(printed, _)| printed);
            (
                words::ran(&call.target, printed, exit),
                words::said(printed),
                words::inked(printed),
                words::proven(printed, true),
            )
        } else {
            (String::new(), words::said(report(summary)), vec![], Proven::default())
        };
        if clock && state == CallState::CutOff {
            result = nova_model::by_the_clock(took.or_else(|| desk.since(part)), LABEL);
        }
        desk.call(part, Call { state, result, out, inked, took, proven, ..call });
    }

    fn came_of(&mut self, block: &Value, result: &Value, desk: &mut Desk) {
        let id = text(&block["tool_use_id"]);
        let Some((name, input, _)) = self.calls.remove(id) else { return };
        let failed = block["is_error"] == true;
        if name == TELLS {
            let to = text(&input["to"]);
            let no = failed.then(|| came(&name, &input, block, result, desk).result);
            return desk.tells(self.helpers.get(to).cloned(), to.into(), text(&input["message"]).into(), no);
        }
        if silent(&name) {
            if !failed && self.step(&name, &input, result) {
                desk.steps(self.steps.iter().map(|(_, step)| step.clone()).collect());
            }
            return;
        }
        // It has only begun, behind the turn. Its end comes by itself.
        if !failed && (result["backgroundTaskId"].is_string() || result["status"] == "async_launched") {
            desk.behind(id);
            if let Some(job) = result["backgroundTaskId"].as_str() {
                self.jobs.insert(id.into(), job.into());
            }
            // It was on its way behind when the person pressed stop.
            if desk.stopping() && self.moved.contains(id) {
                self.stop_call(id, desk);
            }
            return;
        }
        desk.call(id, came(&name, &input, block, result, desk));
    }

    /// One change to its list of steps. True when the list is another one now.
    fn step(&mut self, name: &str, input: &Value, result: &Value) -> bool {
        match name {
            "TodoWrite" => {
                let step = |todo: &Value| (String::new(), words::step(&todo["content"], &todo["status"]));
                self.steps = list(&input["todos"]).iter().map(step).collect();
            }
            "TaskCreate" => {
                self.steps.push((key(&result["task"]["id"]), words::step(&input["subject"], &Value::Null)));
            }
            "TaskUpdate" => {
                let id = key(&input["taskId"]);
                let Some(at) = self.steps.iter().position(|(step, _)| *step == id) else { return false };
                if input["status"] == "deleted" {
                    self.steps.remove(at);
                    return true;
                }
                let step = &mut self.steps[at].1;
                if input["status"].is_string() {
                    step.state = words::stands(&input["status"]);
                }
                if let Some(subject) = input["subject"].as_str() {
                    step.text = subject.into();
                }
            }
            _ => return false,
        }
        true
    }

    fn ended(&mut self, line: &Value, desk: &mut Desk) {
        let errors: Vec<&str> = list(&line["errors"]).iter().map(text).collect();
        if line["startup_failure_reason"] == "resume_target_not_found" {
            let words = format!("{LABEL} no longer has this session. Start a new one.");
            return desk.gone(Why::Failed(words));
        }
        // What was sent too late would start a turn of its own.
        self.steers.iter().for_each(|(id, _)| take_back(id, desk));
        self.moved.clear();
        // Those of its helpers go on when they run behind.
        self.calls.retain(|_, (_, _, of)| !of.is_empty());
        let said = match line["result"].as_str() {
            Some(said) if !said.is_empty() => said.to_owned(),
            _ => errors.join(" "),
        };
        let answer = said.clone();
        // While it compacts it calls that no error, and gives no number.
        let limited = line["api_error_status"] == 429
            || self.shortens == Some(false) && nova_model::Reason::of(None, &said) == nova_model::Reason::Limit;
        let why = if text(&line["terminal_reason"]).starts_with("aborted") {
            Why::Stopped
        } else if limited && self.limit.is_some() {
            desk.pays(self.credits || !crate::limits::is_everyday(&said));
            Why::Limit { until: self.limit.take() }
        } else if self.shortens == Some(false) && line["is_error"] != true {
            // Say because there is too little in it.
            Why::Failed(if said.is_empty() { format!("{LABEL} couldn't do this.") } else { said })
        } else if line["is_error"] != true {
            Why::Done
        } else {
            desk.refuses(line["api_error_status"].as_u64(), "", &said)
        };
        let usage = &line["usage"];
        let all = line["total_cost_usd"].as_f64();
        let limit = line["modelUsage"][&self.answers]["contextWindow"].as_u64();
        let spent = Spent {
            input: in_memory(usage).zip(usage["output_tokens"].as_u64()).map(|(all, output)| all - output),
            output: usage["output_tokens"].as_u64(),
            cached: usage["cache_read_input_tokens"].as_u64(),
            kept: usage["cache_creation_input_tokens"].as_u64(),
            thought: usage["output_tokens_details"]["thinking_tokens"].as_u64(),
            dollars: all.filter(|_| !self.unknown_before).map(|all| (all - self.dollars).max(0.0)),
            memory: self.memory.zip(limit),
        };
        self.unknown_before = false;
        if !std::mem::take(&mut self.spoke) && why == Why::Done && !answer.is_empty() {
            desk.began();
            desk.words(&key(&line["uuid"]), &words::plain(&answer));
        }
        self.limit_of_memory = limit.or(self.limit_of_memory);
        self.shortens = None;
        self.lets.clear();
        self.wants.clear();
        if self.mute {
            self.ask_fill(desk);
        }
        self.dollars = all.unwrap_or(self.dollars);
        self.ask_plan(desk);
        desk.place(&std::mem::take(&mut self.place));
        // An end that names nobody is the end of what runs. It is only ours when nothing else can be.
        if !self.is_named(line) && (desk.own() || line["origin"].is_object()) {
            desk.own_ended(Some(spent), why);
        } else {
            desk.ended(Some(spent), why);
        }
    }
}

/// What a helper reported. Its program can set a line for its model before that.
fn report(said: &str) -> &str {
    said.strip_prefix("[harness: ").and_then(|it| it.split_once("]\n\n")).map_or(said, |(_, report)| report)
}

/// What came of a call. `result` is what its program says beside the words for its model, and not of the calls of helpers.
fn came(name: &str, input: &Value, block: &Value, result: &Value, desk: &Desk) -> Call {
    let failed = block["is_error"] == true;
    let said = words::whole(&block["content"]);
    let (tool, _) = what(name, input, desk);
    let result_words = if failed {
        let said = said.replace("<tool_use_error>", "").replace("</tool_use_error>", "");
        match said.strip_prefix("Exit code ").map(|rest| rest.split_once('\n').unwrap_or((rest, ""))) {
            Some((exit, output)) => words::ran(text(&input["command"]), output, exit.trim().parse().ok()),
            None => words::one_line(&words::plain(&said), 80),
        }
    } else {
        match tool {
            Tool::Read => result["file"]["content"].as_str().map(words::lines),
            Tool::Search => words::search(&result["numMatches"], &result["numFiles"]),
            Tool::Run => result["stdout"].as_str().map(|out| words::ran(text(&input["command"]), out, None)),
            Tool::Write if result["type"] == "create" => Some(nova_model::NEW_FILE.into()),
            _ => None,
        }
        .unwrap_or_default()
    };
    let (mut inked, mut proven) = (vec![], Proven::default());
    let out = match tool {
        Tool::Run => {
            let parts = ["stdout", "stderr"].map(|name| text(&result[name]).trim_end());
            let both = parts.into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join("\n");
            let all = if both.is_empty() && (failed || result.is_null()) { &said } else { &both };
            (inked, proven) = (words::inked(all), words::proven(all, true));
            words::said(all)
        }
        _ if failed => words::said(&said),
        Tool::Read => {
            let file = &result["file"];
            let [first, count, all] = ["startLine", "numLines", "totalLines"].map(|name| file[name].as_u64());
            words::part(first, count, all)
        }
        Tool::Write if result["type"] == "create" => words::became("", text(&result["content"])),
        Tool::Write => {
            let lines = list(&result["structuredPatch"]).iter().flat_map(|hunk| {
                let place = hunk["newStart"].as_u64().map(|line| format!("@@ +{line}"));
                place.into_iter().chain(list(&hunk["lines"]).iter().map(|line| text(line).into()))
            });
            words::hunks(&lines.collect::<Vec<_>>().join("\n"))
        }
        // The words for its model have a frame around the report.
        Tool::Agent if result["content"].is_array() => words::found(report(&words::whole(&result["content"]))),
        _ => words::found(&said),
    };
    // It ends such a one with a signal, and says so before all that the command said.
    let ended = said.strip_prefix("Exit code 143\n").unwrap_or(&said);
    let clock = failed && tool == Tool::Run && ended.starts_with(ITS_CLOCK_IN_FRONT);
    let result_words = if clock { nova_model::by_the_clock(None, LABEL) } else { result_words };
    let state = match (clock, failed) {
        (true, _) => CallState::CutOff,
        (_, true) => CallState::Failed,
        _ => CallState::Done,
    };
    let changes = (tool == Tool::Write && !failed && !result.is_null()).then(|| changes(result));
    let saw = if !failed { words::saw(list(&block["content"]).iter()) } else { String::new() };
    Call { out, inked, proven, result: result_words, state, changes, saw, ..call_of(name, input, desk) }
}

/// Everything one answer had in memory: it counts what came from the cache apart.
fn in_memory(usage: &Value) -> Option<u64> {
    let input = usage["input_tokens"].as_u64()?;
    let more = ["cache_creation_input_tokens", "cache_read_input_tokens", "output_tokens"];
    Some(input + more.iter().filter_map(|name| usage[name].as_u64()).sum::<u64>())
}

/// What the person pays beside the plan, where they allowed it. Newer ones say it as `spend`.
fn extra(limits: &Value) -> Option<Amount> {
    let (spend, old) = (&limits["spend"], &limits["extra_usage"]);
    // They count in the smallest coin.
    let whole = |it: &Value, places: Option<i64>| {
        thousandths(&json!(it.as_f64()? / 10_f64.powi(i32::try_from(places.unwrap_or(2)).ok()?)))
    };
    let name = "Extra usage".to_owned();
    if spend["enabled"] == true {
        let of = |it: &Value| whole(&it["amount_minor"], it["exponent"].as_i64());
        let unit = text(&spend["used"]["currency"]).to_lowercase();
        return Some(Amount {
            name,
            unit,
            used: Some(of(&spend["used"])?),
            of: of(&spend["limit"]),
            ..Amount::default()
        });
    }
    let of = |it: &str| whole(&old[it], old["decimal_places"].as_i64()).filter(|_| old["is_enabled"] == true);
    Some(Amount {
        name,
        unit: text(&old["currency"]).to_lowercase(),
        used: Some(of("used_credits")?),
        of: of("monthly_limit"),
        minutes: Some(MONTH),
        ..Amount::default()
    })
}

/// The stretches of a plan, the short one first and those of a single model last.
fn spans(limits: &Value) -> Vec<Span> {
    let span = |it: &Value, minutes: u32, model: &str| {
        let percent = it["utilization"].as_f64()?.clamp(0.0, 100.0).round() as u8;
        let until = it["resets_at"].as_str().and_then(words::time);
        Some(Span { minutes: Some(minutes), model: model.into(), percent, until })
    };
    let all = [("five_hour", 5 * 60), ("seven_day", WEEK)];
    let all = all.into_iter().filter_map(|(name, minutes)| span(&limits[name], minutes, ""));
    let models = list(&limits["model_scoped"]).iter();
    all.chain(models.filter_map(|it| span(it, WEEK, text(&it["display_name"])))).collect()
}

/// What it says is in its memory. Its rows are estimates and the sum is counted, so the talk is what is left of it.
fn fill(usage: &Value) -> Option<Fill> {
    let (used, all) = (usage["totalTokens"].as_u64()?, usage["rawMaxTokens"].as_u64().or(usage["maxTokens"].as_u64())?);
    let rows = || list(&usage["categories"]).iter().filter(|row| row["kind"] == "used");
    // Without a name for each row nobody knows which one is the talk.
    let known = rows().next().is_some() && rows().all(|row| row["id"].is_string());
    let parts = known.then(|| {
        let tokens = |row: &Value| row["tokens"].as_u64().unwrap_or(0);
        let tools = rows().filter(|row| row["id"] != "messages").map(tokens).sum::<u64>().min(used);
        // "system_tools" and "mcp_tools" are tools. All else is told to it: its maker's words, the person's files, skills.
        let told = |row: &&Value| row["id"] != "messages" && !text(&row["id"]).contains("tools");
        let rules = Some(rows().filter(told).map(tokens).sum::<u64>().min(tools));
        let calls = usage["messageBreakdown"]["toolCallsByType"].as_array();
        let read = |call: &&Value| matches!(text(&call["name"]), "Read" | "NotebookRead");
        let files = calls.map(|calls| calls.iter().filter(read).filter_map(|call| call["resultTokens"].as_u64()).sum());
        let files = files.map(|files: u64| files.min(used - tools));
        Parts { talk: used - tools - files.unwrap_or(0), files, tools, rules }
    });
    let itself = usage["isAutoCompactEnabled"] == true;
    let shortens_at = usage["autoCompactThreshold"].as_u64().filter(|_| itself);
    Some(Fill { used, all, parts, shortens_at, shortened: 0 })
}

/// Its tool to write to a helper. What came of it is told as a message.
const TELLS: &str = "SendMessage";

/// Since 2.1.358 what it says to the person between two steps has the form of a thought, and its line names those that are none.
fn is_said(line: &Value, at: usize) -> bool {
    list(&line["narration_block_indexes"]).iter().any(|it| it.as_u64() == Some(at as u64))
}

/// Told as a plan or a question, or of no interest to the person.
fn silent(name: &str) -> bool {
    matches!(
        name,
        TELLS | "TodoWrite" | "TaskCreate" | "TaskUpdate" | "TaskList" | "TaskGet" | "AskUserQuestion" | "ToolSearch"
    )
}

/// A call as it begins. One for a helper says of which kind.
fn call_of(name: &str, input: &Value, desk: &Desk) -> Call {
    let kind =
        if matches!(name, "Agent" | "Task") { words::kind(text(&input["subagent_type"])) } else { String::new() };
    let call = begun(what(name, input, desk));
    let why = if call.tool == Tool::Run { words::one_line(text(&input["description"]), 120) } else { String::new() };
    let skill = if name == "Skill" { text(&input["skill"]).into() } else { String::new() };
    Call { kind, why, skill, ..call }
}

/// The tool, and what it was used on.
pub(super) fn what(name: &str, input: &Value, desk: &Desk) -> (Tool, String) {
    let path = || ["file_path", "notebook_path", "path"].iter().find_map(|name| input[name].as_str());
    let first = |names: &[&str]| words::one_line(names.iter().find_map(|name| input[name].as_str()).unwrap_or(""), 200);
    let file = || path().map(|path| desk.folder.below(path)).unwrap_or_default();
    match name {
        "Read" | "NotebookRead" => (Tool::Read, file()),
        "Write" | "Edit" | "MultiEdit" | "NotebookEdit" => (Tool::Write, file()),
        "Glob" | "Grep" => (Tool::Search, first(&["pattern"])),
        "Bash" | "PowerShell" | "Monitor" => (Tool::Run, text(&input["command"]).trim().into()),
        "WebFetch" | "WebSearch" => (Tool::Web, first(&["url", "query"])),
        "Agent" | "Task" => {
            let [about, order] = ["description", "prompt"].map(|name| text(&input[name]));
            // Neither is there while it is still being written.
            let known = !about.is_empty() || !order.is_empty();
            (Tool::Agent, if known { nova_model::job(about, order) } else { String::new() })
        }
        _ => {
            let name = name.strip_prefix("mcp__").map_or_else(|| name.into(), |name| name.replacen("__", " ", 1));
            if let Some(outside) = words::outside(&name, input).filter(|_| name.contains(' ')) {
                return outside;
            }
            (Tool::Other(name), path().map_or_else(|| first(&["description"]), |path| desk.folder.below(path)))
        }
    }
}

fn changes(result: &Value) -> Changes {
    if result["type"] == "create" {
        return words::differ("", text(&result["content"]));
    }
    let lines = || list(&result["structuredPatch"]).iter().flat_map(|hunk| list(&hunk["lines"])).map(text);
    let count = |sign: char| lines().filter(|line| line.starts_with(sign)).count() as u32;
    Changes { files: 1, added: count('+'), removed: count('-') }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Event;

    #[test]
    fn what_it_reads_of_a_session_at_each_start_is_the_file_of_that_one() {
        let home = tempfile::tempdir().unwrap();
        for (folder, name, size) in [("-work-shop", "s-1", 900), ("-work-shop", "s-2", 20), ("-work", "s-3", 7)] {
            let at = home.path().join("projects").join(folder);
            std::fs::create_dir_all(&at).unwrap();
            std::fs::write(at.join(format!("{name}.jsonl")), vec![b' '; size]).unwrap();
        }
        let it = Claude::new("claude").at(home.path()).unwrap();
        assert_eq!(["s-1", "s-3", "s-4"].map(|name| it.weighs(name)), [Some(900), Some(7), None]);
    }

    /// Seen of 2.1.358: with a line for its model before it, the report stood under the helper's own last words once more.
    #[test]
    fn a_helpers_report_is_what_the_helper_said() {
        let (mut speaks, mut desk) = (Speaks::default(), Desk::new(words::Folder::new(Path::new("/work"))));
        let input = json!({"description": "Pear", "prompt": "Look at the pear."});
        let call = json!({"type": "tool_use", "id": "c1", "name": "Agent", "input": input});
        speaks.hear(json!({"type": "assistant", "uuid": "a", "message": {"content": [call]}}), &mut desk);
        let begun = json!([{"type": "tool_result", "tool_use_id": "c1", "content": "It works."}]);
        speaks.hear(
            json!({"type": "user", "uuid": "b", "message": {"content": begun}, "tool_use_result": {"status": "async_launched"}}),
            &mut desk,
        );
        let line = "[harness: subagent output matched instruction-shaped pattern(s): settings-json.]";
        speaks.hear(
            json!({"type": "system", "subtype": "task_notification", "tool_use_id": "c1", "status": "completed",
                "summary": format!("{line}\n\nThe pear [green] is ripe.\n\nNothing else."), "summary_is_report": true}),
            &mut desk,
        );
        let last = desk
            .told()
            .iter()
            .filter_map(|it| if let Event::Call { call, .. } = it { Some(call) } else { None })
            .last();
        let last = last.expect("its call");
        assert_eq!((last.state, &*last.out), (CallState::Done, "The pear [green] is ripe.\n\nNothing else."));
    }

    /// Told by a person, 31 December: "Claude models that don't" say their number. Where it may ask nobody it has a short list of
    /// its own, "Opus" and three more, and which one that is stands only beside the name. Both lists are those of 2.1.358.
    #[test]
    fn a_model_is_called_by_its_number_also_where_its_program_leaves_that_out() {
        let names = |all: &[(&str, &str, &str)]| {
            let one = |(value, name, is): &(&str, &str, &str)| json!({"value": value, "displayName": name, "resolvedModel": is});
            let all: Vec<_> = all.iter().map(one).collect();
            models(&all).into_iter().map(|it| (it.id, it.label)).collect::<Vec<_>>()
        };
        let is = |all: &[(&str, &str)]| all.iter().map(|it| (it.0.to_owned(), it.1.to_owned())).collect::<Vec<_>>();
        let usual = ("default", "Default (recommended)", "claude-opus-5-6");
        let short = names(&[
            usual,
            ("opus", "Opus", "claude-opus-5-6"),
            ("fable", "Fable", "claude-fable-5-2"),
            ("sonnet[1m]", "Sonnet (1M context)", "claude-sonnet-5-6[1m]"),
            ("haiku", "Haiku", "claude-haiku-5-5-20260801"),
        ]);
        let says = [
            ("opus", "Opus 5.6"),
            ("fable", "Fable 5.2"),
            ("sonnet[1m]", "Sonnet 5.6 (1M context)"),
            ("haiku", "Haiku 5.5"),
        ];
        assert_eq!(short, is(&says));
        let long =
            names(&[usual, ("opus", "Opus 5.6", "claude-opus-5-6"), ("claude-opus-5", "Opus 5", "claude-opus-5")]);
        assert_eq!(long, is(&[("opus", "Opus 5.6"), ("claude-opus-5", "Opus 5")]), "it says them itself");
        assert_eq!(names(&[usual]), is(&[("default", "Opus 5.6")]), "nobody else is that one");
        // What a company calls its own, and names of other shops that no rule of ours can read.
        let others = [
            ("ours", "Our model", "ours-2"),
            ("opus", "Opus", "us.anthropic.claude-opus-5-6-v1:0"),
            ("sonnet", "Sonnet", "claude-sonnet-5-6@20261201"),
            // And what is more than a model. Called "Opus 5.6" it would stand there twice.
            ("opusplan", "Opus Plan Mode", "claude-opus-5-6"),
        ];
        let stay = [("ours", "Our model"), ("opus", "Opus"), ("sonnet", "Sonnet"), ("opusplan", "Opus Plan Mode")];
        assert_eq!(names(&others), is(&stay));
    }

    fn last(desk: &Desk) -> Call {
        let call = |it: &Event| if let Event::Call { call, .. } = it { Some(call.clone()) } else { None };
        desk.told().iter().filter_map(call).next_back().expect("its call")
    }

    /// The words are those of https://code.claude.com/docs/en/tools-reference, and what stands behind them comes from a sandbox.
    #[test]
    fn a_command_that_the_clock_ended_did_not_fail() {
        let clock = "was stopped after reaching its background time limit";
        for (name, status, summary, took, is) in [
            ("Build", "failed", clock, 7_200_400, Some("Stopped after 2 hours by Claude Code's time limit")),
            ("Build", "stopped", clock, 1_800_000, Some("Stopped after 30 minutes by Claude Code's time limit")),
            ("Build", "killed", clock, 5_400_000, Some("Stopped after 1 hour 30 minutes by Claude Code's time limit")),
            (
                "Say \"hi\"",
                "failed",
                "was stopped after reaching its background time limit; the sandbox blocked 2 sites",
                86_400_000,
                Some("Stopped after 24 hours by Claude Code's time limit"),
            ),
            ("Build", "failed", "failed with exit code 3", 7_200_000, None),
            // It only speaks of one.
            (clock, "failed", "failed with exit code 3", 7_200_000, None),
            ("Build", "completed", "completed (exit code 0)", 7_200_000, None),
        ] {
            let (mut speaks, mut desk) = (Speaks::default(), Desk::new(words::Folder::new(Path::new("/work"))));
            let call = json!({"type": "tool_use", "id": "c1", "name": "Bash", "input": {"command": "make all"}});
            speaks.hear(json!({"type": "assistant", "uuid": "a", "message": {"content": [call]}}), &mut desk);
            let begun = json!([{"type": "tool_result", "tool_use_id": "c1", "content": "It runs."}]);
            speaks.hear(
                json!({"type": "user", "uuid": "b", "message": {"content": begun}, "tool_use_result": {"backgroundTaskId": "b1"}}),
                &mut desk,
            );
            speaks.hear(
                json!({"type": "system", "subtype": "task_notification", "tool_use_id": "c1", "status": status,
                    "duration_ms": took, "summary": format!("Background command \"{name}\" {summary}")}),
                &mut desk,
            );
            let last = last(&desk);
            match is {
                Some(words) => assert_eq!((last.state, &*last.result), (CallState::CutOff, words), "{summary}"),
                None => {
                    let state = if status == "completed" { CallState::Done } else { CallState::Failed };
                    assert_eq!(last.state, state, "{name} {summary}");
                    assert!(!last.result.contains("time limit"), "{}", last.result);
                }
            }
        }
    }

    /// In front, where the person has turned off that a command may go on behind.
    #[test]
    fn a_command_in_front_that_the_clock_ended_did_not_fail_either() {
        for (said, by_the_clock) in [
            ("Exit code 143\nCommand timed out after 2m 0s\nhalf of it", true),
            ("Command timed out after 2m 0s", true),
            ("Exit code 1\nCommand timed out after 2m 0s", false),
            ("Exit code 143\nhalf of it\nCommand timed out after 2m 0s", false),
        ] {
            let (mut speaks, mut desk) = (Speaks::default(), Desk::new(words::Folder::new(Path::new("/work"))));
            let call = json!({"type": "tool_use", "id": "c1", "name": "Bash", "input": {"command": "make all"}});
            speaks.hear(json!({"type": "assistant", "uuid": "a", "message": {"content": [call]}}), &mut desk);
            let over = json!([{"type": "tool_result", "tool_use_id": "c1", "content": said, "is_error": true}]);
            speaks.hear(json!({"type": "user", "uuid": "b", "message": {"content": over}}), &mut desk);
            let last = last(&desk);
            let state = if by_the_clock { CallState::CutOff } else { CallState::Failed };
            assert_eq!(last.state, state, "{said}");
            assert_eq!(last.result == "Stopped by Claude Code's time limit", by_the_clock, "{}", last.result);
        }
    }

    thread_local! {
        /// How many beginnings of an input were read.
        pub(super) static TRIED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    }

    fn writes(name: &str) -> (Speaks, Desk) {
        let (mut speaks, mut desk) = (Speaks::default(), Desk::new(words::Folder::new(Path::new("/work"))));
        let block = json!({"type": "tool_use", "id": "c1", "name": name, "input": {}});
        speaks.streamed(&json!({"type": "message_start", "message": {"id": "m1"}}), &mut desk);
        speaks.streamed(&json!({"type": "content_block_start", "index": 0, "content_block": block}), &mut desk);
        (speaks, desk)
    }

    /// It read each beginning once more with each piece. A list of steps never says what it is about, so none was the last.
    #[test]
    fn each_beginning_of_an_input_is_read_once() {
        let input =
            json!({"todos": vec![json!({"content": "Step, and one more", "status": "pending"}); 40]}).to_string();
        let commas = input.matches(',').count();
        assert!(input.len() < 4 << 10);
        for size in [1, 12, input.len()] {
            let (mut speaks, mut desk) = writes("TodoWrite");
            TRIED.set(0);
            for piece in input.as_bytes().chunks(size) {
                speaks.types(str::from_utf8(piece).unwrap(), &mut desk);
            }
            assert_eq!(TRIED.get(), commas, "in pieces of {size}");
        }
    }

    /// Against the plain way: with each piece read every beginning of all that came so far.
    #[test]
    fn a_target_is_told_with_the_same_piece_however_an_input_is_cut() {
        let seed = std::cell::Cell::new(7_u64);
        let luck = |most: usize| {
            seed.set(seed.get().wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407));
            (seed.get() >> 33) as usize % most
        };
        let names = [
            "TodoWrite",
            "Bash",
            "Write",
            "Grep",
            "Agent",
            "WebFetch",
            "mcp__shop__pour",
            "mcp__playwright__browser_click",
        ];
        let keys = ["file_path", "command", "description", "prompt", "pattern", "url", "todos", "more"];
        let parts = [
            "a",
            ", ",
            ",",
            "\"",
            "\\",
            "\n",
            "{",
            "}",
            "日本",
            "\u{1f600}",
            "é",
            "/work/",
            " ",
            ":",
            "[1,2]",
            "\u{1}",
        ];
        let (mut told, mut never, mut long) = (0, 0, 0);
        for _ in 0..1_000 {
            // A long one comes in large pieces here: the plain way takes too long for it in small ones.
            let most = [1, 3, 30, 3_000, usize::MAX >> 1][luck(5)];
            let mut fields = vec![];
            for _ in 0..luck(6) {
                let words: String = (0..luck([4, 40, 900][luck(if most > 30 { 3 } else { 2 })]))
                    .map(|_| parts[luck(parts.len())])
                    .collect();
                let value = match luck(5) {
                    0 => json!([{"content": words, "deep": {"file_path": "b,c", "of": [1, 2, {}]}}, [], null]),
                    1 => json!({"command": words, "more": [1, 2]}),
                    2 => json!(luck(100)),
                    _ => json!(words),
                };
                let gap = [",", " , ", ",\n"][luck(3)];
                fields.push(format!(
                    "{}{}: {value}",
                    if fields.is_empty() { "" } else { gap },
                    json!(keys[luck(keys.len())])
                ));
            }
            let mut input = format!("{{{}}}", fields.concat());
            if luck(2) == 0 {
                // As other programs write it: every letter that is not plain as an escape, so a piece can end within one.
                input = input.encode_utf16().fold(String::new(), |all, unit| match u8::try_from(unit) {
                    Ok(plain) if plain.is_ascii() => all + char::from(plain).encode_utf8(&mut [0; 4]),
                    _ => format!("{all}\\u{unit:04x}"),
                });
            }
            // One that is cut off in the middle, too.
            if luck(4) == 0 {
                input.truncate(input.floor_char_boundary(luck(input.len() + 1)));
            }
            let name = names[luck(names.len())];
            let (mut speaks, mut desk) = writes(name);
            let (mut so_far, mut open, mut from, mut its) = (String::new(), true, 0, Some(json!({})));
            while from < input.len() {
                let size = luck(most + 1);
                let mut to = input.floor_char_boundary(from.saturating_add(size).min(input.len()));
                // A comma is the last of its piece, or the first of the next.
                if let Some(at) = input[from..to].rfind(',').filter(|_| luck(3) == 0) {
                    to = from + at + luck(2);
                }
                // Now and then a piece is empty, but it always goes on: a letter can be wider than the widest piece.
                if to == from && luck(2) == 0 {
                    to = input.ceil_char_boundary(from + 1);
                }
                let piece = &input[from..to];
                from = to;
                speaks.types(piece, &mut desk);
                let mut target = None;
                if open {
                    so_far += piece;
                    let ends = so_far.match_indices(',').map(|(at, _)| &so_far[..at]);
                    let known = ends.filter_map(|start| serde_json::from_str::<Value>(&format!("{start}}}")).ok());
                    target = known.into_iter().find(|input| !what(name, input, &desk).1.is_empty());
                    long += usize::from(target.is_none() && so_far.len() > 4 << 10);
                    open = target.is_none() && so_far.len() <= 4 << 10;
                }
                if target.is_some() {
                    (told, its) = (told + 1, target);
                }
                assert_eq!(speaks.calls.get("c1").map(|it| &it.1), its.as_ref(), "{name} {so_far}");
                assert_eq!(speaks.typed.as_ref().map(|it| &*it.1), open.then_some(&*so_far));
            }
            never += usize::from(open);
        }
        assert!(told > 100 && never > 500 && long > 5, "told {told}, never {never}, too long {long}");
    }

    /// The picture stands in the answer to its read. The file can be another one by the time somebody looks.
    #[test]
    fn a_picture_that_it_read_comes_with_the_call() {
        let desk = Desk::new(words::Folder::new(Path::new("/work")));
        let input = json!({"file_path": "/work/shot.png"});
        let picture =
            json!({"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": "iVBORw0KGgo="}});
        let block = json!({"type": "tool_result", "tool_use_id": "c1", "content": [picture]});
        let call = came("Read", &input, &block, &Value::Null, &desk);
        assert_eq!((&call.tool, &*call.target, &*call.saw), (&Tool::Read, "shot.png", "iVBORw0KGgo="));
        let words = json!({"type": "tool_result", "tool_use_id": "c1", "content": "1\tone"});
        assert_eq!(came("Read", &input, &words, &Value::Null, &desk).saw, "", "it gave none");
        let given = came("mcp__cupshop__draw", &json!({}), &block, &Value::Null, &desk);
        assert_eq!(&*given.saw, "iVBORw0KGgo=", "a tool of a server gave it");
    }

    /// Which skill it took only its own tool says. The words of its row stay as they are.
    #[test]
    fn a_skill_that_it_calls_comes_with_the_call() {
        let desk = Desk::new(words::Folder::new(Path::new("/work")));
        let input = json!({"skill": "nova:notes", "args": "of today"});
        let block = json!({"type": "tool_result", "tool_use_id": "c1", "content": "Launching skill: nova:notes"});
        let call = came("Skill", &input, &block, &Value::Null, &desk);
        assert_eq!((&call.tool, &*call.target), (&Tool::Other("Skill".into()), ""));
        assert_eq!(call.skill, "nova:notes");
        assert_eq!(call_of("mcp__cupshop__pour", &input, &desk).skill, "", "a server can take a word of that name");
    }

    /// A file is written for a minute; its name is there after a second.
    #[test]
    fn a_call_says_what_it_is_about_before_all_of_it_is_written() {
        let (mut speaks, mut desk) = (Speaks::default(), Desk::new(words::Folder::new(Path::new("/work"))));
        let block = json!({"type": "tool_use", "id": "c1", "name": "Write", "input": {}});
        let mut hear = |event: Value| {
            speaks.hear(json!({"type": "stream_event", "event": event}), &mut desk);
            let last = desk.told().last();
            if let Some(Event::Call { call, .. }) = last { call.target.clone() } else { panic!("{last:?}") }
        };
        let more = |json: &str| json!({"type": "content_block_delta", "delta": {"type": "input_json_delta", "partial_json": json}});
        assert_eq!(hear(json!({"type": "content_block_start", "index": 0, "content_block": block})), "");
        assert_eq!(hear(more(r#"{"file_path": "/work/a, "#)), "");
        assert_eq!(hear(more(r#"b.rs", "content": "one, two"#)), "a, b.rs");
        assert_eq!(hear(more(", three")), "a, b.rs");
    }
}
