//! OMP as `omp --mode rpc-ui`: one line of JSON for each command and each event. Written from its public page about this
//! protocol (`docs/rpc.md`) and its schema, not from its source.

use crate::{
    Agent, Event, Help, Later, Opened, Session, Start, Tools, limits,
    logs::{self, Are, Logs},
    process::{LOOK, Process, Program, find, home_of, place_of, types},
    reads::{self, Read},
    straight::{self, Reads},
    talk::{self, Desk, Speak, begun, key, text},
    words::{self, list},
};
use base64::Engine;
use nova_model::health::Used as Limits;
use nova_model::{
    AgentInfo, Answer, AskKind, Call, CallState, Can, Changes, Choice, Compacted, ModelInfo, Phase, Pick, Plan, Rights,
    Slash, Spent, Tool, Wants, Why, files,
};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    env, fs, io,
    path::{Path, PathBuf},
    time::{Duration, UNIX_EPOCH},
};
use tokio::time::timeout;
use uuid::Uuid;

pub(super) const LABEL: &str = "OMP";

/// Everything it may tell that is used here.
const EVENTS: [&str; 12] = [
    "agent_start",
    "agent_end",
    "message_start",
    "message_update",
    "message_end",
    "tool_execution_start",
    "tool_execution_update",
    "tool_execution_end",
    "todo_updated",
    "auto_compaction_start",
    "auto_compaction_end",
    "auto_retry_start",
];

pub struct Omp {
    pub program: PathBuf,
}

impl Default for Omp {
    fn default() -> Self {
        Self { program: "omp".into() }
    }
}

impl Agent for Omp {
    fn name(&self) -> &str {
        "omp"
    }

    fn label(&self) -> String {
        LABEL.into()
    }

    fn program(&self) -> Option<&Path> {
        Some(&self.program)
    }

    fn holds(&self, rights: Rights) -> bool {
        // Its modes ask about each command or about none.
        rights != Rights::Auto
    }

    fn keeps_to_the_folder(&self) -> bool {
        true
    }

    fn kept(&self) -> Option<PathBuf> {
        place_of(Some("PI_CODING_AGENT_DIR"), ".omp/agent")
    }

    /// It asks which provider, and takes a key or opens the browser.
    /// https://github.com/can1357/oh-my-pi/blob/main/docs/providers.md.
    fn help(&self) -> Help {
        Help { sign_in: Some(types(&self.program, "login")), no_model: true, ..Help::default() }
    }

    /// Its `logout` would begin a talk.
    fn signs_out_of(&self, plan: String) -> Later<'_, bool> {
        Box::pin(async move {
            let Some(program) = self.found().map(Program::quietly) else { return false };
            program.says(&["auth-broker", "logout", &plan], &env::temp_dir()).await.is_ok()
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
                ends_helper: true,
                tells_helper: true,
                slashes: true,
                patient: true,
                ..Can::default()
            };
            let mut info = crate::unasked("omp", LABEL, can);
            let Some(program) = self.found().map(Program::quietly) else { return info };
            (info.program, info.others) = crate::process::several(&self.program);
            info.sign_in = self.help().sign_in.unwrap_or_default();
            let here = env::temp_dir();
            let (version, all, mut has) = tokio::join!(
                program.print(&["--version"], &here),
                program.print(&["models", "--json"], &here),
                self.has(&[])
            );
            let version = version.unwrap_or_default();
            info.version = Some(version.trim().rsplit(['/', ' ']).next().unwrap_or_default().into());
            if let Some(all) = all.and_then(|all| serde_json::from_str::<Value>(&all).ok()) {
                info.models = models(list(&all["models"]), &has.by_key);
                // By itself it may begin with a key that it found, also when somebody is signed in to a plan.
                let by_key =
                    |it: &String| nova_model::plan_of(it).is_some_and(|who| has.by_key.iter().any(|it| it == who));
                if has.signed_in && has.begins.as_ref().is_some_and(by_key) {
                    has.begins = self.has(&has.by_key).await.begins;
                }
                // Its list goes by letter. First comes what the person set there, else the best of what they are signed in to.
                if let Some(at) = info.models.iter().position(|it| Some(&it.id) == has.begins.as_ref()) {
                    info.models[..=at].rotate_right(1);
                }
                // Somebody can be signed in to many there. What counts is whether any model can be used.
                info.signed_in = Some(!info.models.is_empty());
            }
            info
        })
    }

    /// It says what it does behind `/` as soon as it runs. The rest it says without a talk.
    fn opens(&self, folder: PathBuf, _: bool) -> Later<'_, Option<Opened>> {
        Box::pin(async move {
            let commands =
                |line: &Value| (line["type"] == "available_commands_update").then(|| line["commands"].clone());
            let all = self.says(&folder, &[], &[], |line, _| commands(line)).await?;
            let one = |it: &Value| Slash {
                writes: format!("/{}", text(&it["name"])),
                about: words::one_line(text(&it["description"]), 200),
            };
            let is = |name: &str| !OF_NOVA.contains(&name) && words::offers(self.name(), name);
            let slashes = list(&all).iter().filter(|it| is(text(&it["name"]))).map(one).collect();
            Some(Opened { slashes, ..Opened::default() })
        })
    }

    fn plan(&self) -> Later<'_, Option<Limits>> {
        Box::pin(limits::asks(&self.program, &["usage", "--json"], limits::omp))
    }

    fn logs(&self, _: &Path) -> Option<Logs> {
        let home = home_of(None, "PI_CODING_AGENT_DIR", ".omp/agent")?;
        Some(Logs {
            folders: vec![home.join("sessions")],
            are: Are::Lines(None, logs::omp),
            keeps: None,
            counted: vec![],
        })
    }

    fn plan_after(&self) -> bool {
        true
    }

    /// Not how many, but whether anything can still wake it.
    fn says_what_it_left(&self) -> bool {
        true
    }

    /// Its talk counts as settled while one of them runs on.
    fn says_its_commands(&self) -> bool {
        false
    }

    fn reads(&self) -> Option<&'static str> {
        Some("")
    }

    fn read(&self, question: String, model: Option<String>) -> Later<'_, Option<Read>> {
        Box::pin(async move {
            let alone =
                ["-p", "--mode=json", "--no-tools", "--no-session", "--no-title", "--no-extensions", "--no-skills"];
            let system = format!("--system-prompt={}", reads::ONLY);
            let model = model.map(|it| format!("--model={it}"));
            let more = ["--no-rules", "--no-context-files", &system].into_iter().chain(model.as_deref());
            let args: Vec<_> = alone.into_iter().chain(more).collect();
            // Nothing of Nova's runs in it here, so SuperGrok would borrow the key of xAI.
            let plan = model.as_ref().is_some_and(|it| it.starts_with("--model=xai-oauth/"));
            let program = self.found()?.blank(if plan { &["XAI_API_KEY"] } else { &[] });
            reads::omp(&program.think(&args, question).await?)
        })
    }

    fn start(&self, mut start: Start) -> Later<'_, Session> {
        Box::pin(async move {
            start.pick = ModelInfo::as_listed(&[], false, start.pick);
            let program = find(&self.program);
            let files = match Files::new(start.tools.as_ref(), start.rights, start.guarded, &[]) {
                Ok(files) => files,
                Err(error) => return talk::refuse(format!("Couldn't start {LABEL}: {error}")),
            };
            let mode = match start.rights {
                _ if start.guarded => "always-ask",
                Rights::All => "yolo",
                Rights::Asks | Rights::Auto => "write",
                Rights::Reads => "always-ask",
            };
            let mut args: Vec<String> = ["--mode", "rpc-ui", "--no-title"].map(Into::into).into();
            args.push(format!("--approval-mode={mode}"));
            // Explicit files still work with discovery off. Otherwise it finds the switched-off ones again.
            if start.guarded {
                args.extend(KEPT.map(Into::into));
            } else if start.skills.iter().any(|s| !s.on) {
                args.push("--no-skills".into());
            }
            let mut add = |name: &str, value: &str| args.push(format!("{name}={value}"));
            for entry in start.skills.iter().filter(|s| s.on) {
                add("--skill", &entry.file.to_string_lossy());
            }
            add("--config", &files.0.join("config.yml").to_string_lossy());
            add("--extension", &files.0.join(KEYS).to_string_lossy());
            if start.tools.is_some() {
                add("--extension", &files.0.to_string_lossy());
            }
            if let Some(model) = &start.pick.model {
                add("--model", model);
            }
            if let Some(effort) = &start.pick.effort {
                add("--thinking", effort);
            }
            // Without a word of Nova's it would take that of the person's own file.
            if !start.about.is_empty() || start.guarded {
                let own = if start.guarded { None } else { self.written(&start.folder) };
                let both = own.and_then(|own| files.says(&format!("{}\n\n{own}", start.about)).ok());
                add("--append-system-prompt", both.as_deref().unwrap_or(&start.about));
            }
            let original = start.resume.as_deref().and_then(words::original);
            args.extend(original.into_iter().flat_map(|it| ["--fork".into(), it.into()]));
            let speak = Speaks {
                model: start.pick.model.clone(),
                effort: start.pick.effort.clone(),
                resume: start.resume.clone(),
                kept: start.guarded.then(|| start.folder.clone()),
                reads: start.rights == Rights::Reads && !start.guarded,
                _files: Some(files),
                ..Speaks::default()
            };
            talk::start(speak, program, args, start)
        })
    }
}

/// What it says about itself before a talk.
#[derive(Default)]
struct Has {
    /// The model that it begins with.
    begins: Option<String>,
    /// Somebody signed in there, to a plan or with a key.
    signed_in: bool,
    /// Whose models it has only by a key that it found, in the environment or in a file `.env`. It counts these as signed in.
    by_key: Vec<String>,
}

impl Omp {
    /// It takes a key of Claude wherever it finds one: as if it were the plan, and without a word once a sign-in has ended. This
    /// is for a question. What runs in a session needs the environment as it is, so there `KEYS` sees to it.
    fn found(&self) -> Option<Program> {
        Some(find(&self.program)?.blank(&["ANTHROPIC_API_KEY", "ANTHROPIC_OAUTH_TOKEN", "ANTHROPIC_FOUNDRY_API_KEY"]))
    }

    /// `without`: whose models it leaves out for this answer. An older one does not know all of these questions, and says so.
    async fn has(&self, without: &[String]) -> Has {
        let (mut has, mut waits) = (Has::default(), 2);
        let asks = [json!({"id": OPEN, "type": "get_state"}), json!({"id": PLANS, "type": "get_login_providers"})];
        let hears = |line: &Value, process: &Process| {
            let id = line["id"].as_str().filter(|_| line["type"] == "response")?;
            waits -= 1;
            match (id, &line["data"]) {
                (OPEN, state) => has.begins = works_with(state),
                (PLANS, all) => {
                    for plan in list(&all["providers"]).iter().filter(|it| it["authenticated"] == true) {
                        waits += 1;
                        process
                            .write(&json!({"id": plan["id"], "type": "get_logout_accounts", "providerId": plan["id"]}));
                    }
                }
                (plan, its) => match its["accounts"].as_array() {
                    Some(none) if none.is_empty() => has.by_key.push(plan.into()),
                    all => has.signed_in |= all.is_some(),
                },
            }
            (waits == 0).then_some(())
        };
        self.says(&env::temp_dir(), &asks, without, hears).await;
        has
    }

    /// It starts, and no talk begins. `finds` is in what it says by itself, or in its answers to these.
    async fn says<T>(
        &self,
        folder: &Path,
        asks: &[Value],
        without: &[String],
        mut finds: impl FnMut(&Value, &Process) -> Option<T>,
    ) -> Option<T> {
        let program = self.found()?.quietly();
        let files = Files::new(None, Rights::Reads, false, without).ok()?;
        let mut args: Vec<String> = ["--mode", "rpc-ui", "--no-title"].map(Into::into).into();
        args.push(format!("--config={}", files.0.join("config.yml").to_string_lossy()));
        let mut process = Process::asks(&program, &args, folder).ok()?;
        asks.iter().for_each(|it| process.write(it));
        let (mut speaks, mut found) = (Speaks::default(), None);
        let reads = async {
            while found.is_none() {
                let line = speaks.whole(process.lines.recv().await?);
                found = line.and_then(|line| finds(&line, &process));
            }
            Some(())
        };
        _ = timeout(LOOK, reads).await;
        found
    }

    /// What the person wrote for all of their talks with it: of the project, else their own. It takes that only as long as
    /// nobody else says something there.
    fn written(&self, folder: &Path) -> Option<String> {
        let places = [Some(folder.join(".omp")), self.kept()];
        places.into_iter().flatten().find_map(|at| fs::read_to_string(at.join("APPEND_SYSTEM.md")).ok())
    }
}

/// Each stands behind the plan that pays for it, as with other gateways: "ChatGPT / GPT-6.2 Sol". Or behind the key that
/// does: "Gemini by key / Gemini 4 Neon".
fn models(all: &[Value], by_key: &[String]) -> Vec<ModelInfo> {
    let chat = |model: &&Value| model["kind"].as_str().is_none_or(|kind| kind == "chat");
    let info = |model: &Value| {
        let (who, name) = (nova_model::service(text(&model["provider"])), text(&model["name"]));
        let by = if by_key.iter().any(|it| model["provider"] == **it) { nova_model::BY_KEY } else { "" };
        ModelInfo {
            id: format!("{}/{}", text(&model["provider"]), text(&model["id"])),
            // Not "Claude / Claude Opus 5.6".
            label: format!("{who}{by} / {}", name.strip_prefix("Claude ").filter(|_| who == "Claude").unwrap_or(name)),
            efforts: list(&model["thinking"]).iter().map(|effort| text(effort).into()).collect(),
            usual: None,
            is: None,
        }
    };
    all.iter().filter(chat).map(info).collect()
}

/// The one that it works with, of what it says about itself.
fn works_with(state: &Value) -> Option<String> {
    let model = &state["model"];
    model["id"].as_str().map(|id| format!("{}/{id}", text(&model["provider"])))
}

/// What Nova has a place of its own for. It would not hear that the model is another one now.
const OF_NOVA: [&str; 4] = ["model", "switch", "modelpreset", "session"];

/// Its helpers run without a question, whatever its own talk may do (its `docs/approval-mode.md`).
const ALONE: &str = "Allow another agent? It runs commands without asking.";

/// The end of the choice that keeps a yes until the program ends.
const FOR_THE_TALK: &str = "for this session";
/// Its tool for a browser of its own.
const ITS: &str = "browser";
/// Its tools that change files or run something. The person can have switched on that it uses the computer. Its helpers ask
/// nobody, whatever they do. `lsp` runs the check of a whole project, build scripts too, and it counts that as reading.
const CHANGES: [&str; 9] = ["bash", "eval", "browser", "computer", "write", "edit", "ast_edit", "task", "lsp"];

/// With nobody there, or with others: nothing of what the person wrote, allowed or added for themselves, and nothing that
/// the folder brings to run. Its helpers have no way to ask, so all they do would be refused: it works without them.
const KEPT: [&str; 8] = [
    "--no-rules",
    "--no-context-files",
    "--no-extensions",
    "--no-skills",
    "--no-lsp",
    "--only-mcp=nova",
    // Else the person's own file takes its place. Empty is the usual one.
    "--system-prompt=",
    "--tools=read,grep,glob,bash,eval,write,edit,wait,todo",
];
/// What it uses only after a question then, which Nova answers itself for the files of the folder.
const ASKED: [&str; 11] =
    ["read", "grep", "glob", "bash", "eval", "write", "edit", "ast_edit", "web_search", "browser", "computer"];

/// What runs in it as a session begins, so that no key stands in for a plan there.
const KEYS: &str = "keys.js";

/// Settings for this one run, in a folder of their own. The person's settings stay as they are.
struct Files(PathBuf);

impl Files {
    /// `without`: whose models it leaves out.
    fn new(tools: Option<&Tools>, rights: Rights, guarded: bool, without: &[String]) -> io::Result<Self> {
        let files = Self(env::temp_dir().join(format!("nova-omp-{}", Uuid::now_v7())));
        fs::create_dir(&files.0)?;
        let mut config = json!({
            // Nobody but the person sends a talk to another model.
            "retry": {"modelFallback": false},
            // Shared between threads, Nova's tools would act for the thread that was there first.
            // And with more than twelve tools a server would be one command of its shell.
            "mcp": {"shared": false, "namespaceThreshold": 0},
            // It would ask with a page of HTML. Nova has a tool for that, the same for all agents.
            "ask": {"enabled": false},
            // What each step is for, in the words of the model. It says so by itself only in its own terminal.
            // The tools of a server stand beside its own. As commands of its shell it had to ask each for help first,
            // and had none of them where the shell is shut.
            "tools": {"intentTracing": true, "commands": false},
            // Small pictures of long commands, made by a model for its own window.
            "async": {"widgets": false},
            // A talk could read every other one on this computer and wake it, and nobody saw who spoke. Nova has a tool for it.
            "task": {"crossInstance": false},
            // It reports nothing before its own window asked.
            "dev": {"autoqa": false},
        });
        if guarded {
            let is = |tool| if rights == Rights::Reads && CHANGES.contains(&tool) { "deny" } else { "prompt" };
            let all: Value = ASKED.map(|tool| (tool.to_owned(), Value::from(is(tool)))).into_iter().collect();
            config["tools"]["approval"] = all;
            config["mcp"]["enableProjectConfig"] = false.into();
            config["memory"] = json!({"backend": "off"});
            config["web_search"] = json!({"enabled": false});
        } else if rights == Rights::Reads {
            // What only reads runs by itself. These are not even asked for.
            let no: Value = CHANGES.map(|tool| (tool.to_owned(), Value::from("deny"))).into_iter().collect();
            config["tools"]["approval"] = no;
        } else if rights == Rights::All {
            // It would open a page elsewhere without a word. The engine hears of it, and has the answer. In its other mode it asks
            // about its browser by itself.
            config["tools"]["approval"] = json!({ITS: "prompt"});
        }
        if !without.is_empty() {
            config["disabledProviders"] = json!(without);
        }
        // YAML takes JSON as it is.
        fs::write(files.0.join("config.yml"), config.to_string())?;
        fs::write(files.0.join(KEYS), include_str!("omp/keys.js"))?;
        if let Some(tools) = tools {
            // It keeps the list of tools for 30 days, as long as nothing here changes. What the tools need to know
            // they get from its own environment, so it stands in no file.
            let changed = fs::metadata(&tools.program).and_then(|about| about.modified()).ok();
            let changed = changed.and_then(|at| at.duration_since(UNIX_EPOCH).ok()).unwrap_or_default();
            let built = json!({"NOVA_BUILT": changed.as_millis().to_string()});
            // As long as the others let a call take. An older one gives up after half a minute, a new one after these ten.
            let nova = json!({"command": tools.program, "args": tools.args, "env": built, "timeout": 600_000});
            fs::write(files.0.join(".mcp.json"), json!({"mcpServers": {"nova": nova}}).to_string())?;
            fs::write(files.0.join("package.json"), json!({"name": "nova", "version": "1.0.0"}).to_string())?;
        }
        Ok(files)
    }

    /// Words that are too long for a command line, as a file.
    fn says(&self, words: &str) -> io::Result<String> {
        let at = self.0.join("about.md");
        fs::write(&at, words)?;
        Ok(at.to_string_lossy().into())
    }
}

impl Drop for Files {
    fn drop(&mut self) {
        let folder = std::mem::take(&mut self.0);
        // Now if it can be: Nova itself may be ending. The program may hold it a moment longer.
        if fs::remove_dir_all(&folder).is_ok() {
            return;
        }
        std::thread::spawn(move || {
            (0..50).any(|_| {
                std::thread::sleep(Duration::from_millis(100));
                fs::remove_dir_all(&folder).is_ok()
            })
        });
    }
}

/// The ids of our own commands whose answer matters.
const OPEN: &str = "open";
const PLANS: &str = "plans";
const SWITCH: &str = "switch";
/// With a number behind it: an answer that comes late is about a message that was stopped.
const MODEL: &str = "model:";
const SAY: &str = "say:";
const HELPER: &str = "helper:";
const END: &str = "end:";
const STEER: &str = "steer:";
const TAKE_BACK: &str = "back:";
const TO_HELPER: &str = "to-helper:";
const STOP: &str = "stop";
const SHORTEN: &str = "shorten";
const FILL: &str = "fill:";

/// A line larger than this is not put together again.
const LARGE: usize = 64 << 20;

#[derive(Default)]
struct Speaks {
    model: Option<String>,
    effort: Option<String>,
    resume: Option<String>,
    /// How much the model can keep in mind.
    window: Option<u64>,
    /// The prompt that waits until the model is set.
    held: Option<Value>,
    /// How often it was asked for a model.
    models: u64,
    /// How often it was asked how full its memory got after compacting.
    fills: u64,
    /// Each steer that was not taken yet: its key and its words.
    steers: Vec<(String, String)>,
    /// Pieces of one long line: its name, and what is there of it.
    pieces: (String, Vec<u8>),
    /// Stretches of words that came in pieces.
    streamed: HashSet<String>,
    /// Name and input of every call that has not ended.
    calls: HashMap<String, (String, Value)>,
    helpers: BTreeMap<String, Helper>,
    /// The folder that it is kept to, when nobody is there or others are.
    kept: Option<PathBuf>,
    /// Nothing is changed, and nobody is asked for it.
    reads: bool,
    used: Used,
    /// How the last answer of the model ended.
    last: Option<Why>,
    left: usize,
    /// It works on `/compact` or `/handoff`: the answer comes at once, and its words when it is through.
    late: bool,
    _files: Option<Files>,
}

#[derive(Default)]
struct Helper {
    /// Behind the turn when it goes on after it.
    call: Call,
    /// What it says and does is read from its talk: so far, and whether an answer is on its way or something came since.
    read: u64,
    asked: bool,
    more: bool,
    /// It has ended, and that is told once all of its talk is read.
    over: bool,
    calls: HashMap<String, (String, Value)>,
    /// Its talk began, and that was with what its session asked.
    began: bool,
    /// What the person said to it and its talk does not have yet, each with its key.
    told: Vec<(String, String)>,
    /// What it cost, over its whole life and as far as it is counted already.
    dollars: f64,
    counted: f64,
}

/// What the turn used. A model that does not say makes all of it unknown.
#[derive(Default)]
struct Used {
    any: bool,
    unknown: bool,
    input: u64,
    output: u64,
    cached: u64,
    kept: u64,
    thought: u64,
    dollars: f64,
    memory: Option<u64>,
}

impl Speak for Speaks {
    fn label(&self) -> &str {
        LABEL
    }

    fn pieces(&self) -> Option<Reads> {
        Some(straight::omp)
    }

    fn open(&mut self, desk: &mut Desk) {
        desk.send(json!({"id": "protocol", "type": "negotiate_protocol", "protocolVersion": 2}));
        desk.send(json!({"id": "events", "type": "set_event_filter", "events": EVENTS, "messageUpdates": "delta"}));
        desk.send(json!({"id": "helpers", "type": "set_subagent_subscription", "level": "progress"}));
        // Else it reads only one of several messages after each step.
        desk.send(json!({"id": "steering", "type": "set_steering_mode", "mode": "all"}));
        // A copy it makes as it starts.
        if let Some(resume) = self.resume.as_ref().filter(|it| words::original(it).is_none()) {
            // Asked for here and not at the start: here it says so when the talk is not there any more.
            let mut switch = json!({"id": SWITCH, "type": "switch_session", "sessionId": resume});
            if let Some((who, model)) = self.model.as_deref().and_then(|model| model.split_once('/')) {
                (switch["provider"], switch["modelId"]) = (who.into(), model.into());
            }
            desk.send(switch);
            if let Some(effort) = &self.effort {
                desk.send(json!({"id": "effort", "type": "set_thinking_level", "level": effort}));
            }
        }
        desk.send(json!({"id": OPEN, "type": "get_state"}));
    }

    fn say(&mut self, text: String, files: Vec<PathBuf>, pick: Pick, desk: &mut Desk) {
        let pick = ModelInfo::as_listed(&[], false, pick);
        if let Some(word) = words::loosens("omp", &text, false) {
            return desk.refused(Why::Failed(words::not_passed_on(&word, LABEL)));
        }
        self.late = text.split_whitespace().next().is_some_and(|word| ["/compact", "/handoff"].contains(&word));
        let (text, images) = words::with_images(text, &files, true);
        let id = format!("{SAY}{}", desk.prompt().unwrap_or_default());
        let say = json!({"id": id, "type": "prompt", "message": text, "images": images});
        match pick.model.filter(|model| self.model.as_ref() != Some(model)) {
            Some(model) => {
                let (who, name) = model.split_once('/').unwrap_or_default();
                self.models += 1;
                let id = format!("{MODEL}{}", self.models);
                let mut set = json!({"id": id, "type": "set_model", "provider": who, "modelId": name});
                if let Some(effort) = &pick.effort {
                    set["thinkingLevel"] = effort.as_str().into();
                }
                desk.send(set);
                self.model = Some(model);
                self.effort = pick.effort;
                // Were it sent right behind, the old model would answer when the new one is not there.
                self.held = Some(say);
            }
            None => {
                if let Some(effort) = pick.effort.filter(|effort| self.effort.as_ref() != Some(effort)) {
                    desk.send(json!({"id": "effort", "type": "set_thinking_level", "level": effort}));
                    self.effort = Some(effort);
                }
                desk.send(say);
            }
        }
    }

    fn shorten(&mut self, desk: &mut Desk) {
        desk.send(json!({"id": SHORTEN, "type": "compact"}));
        // It does so at once, and says no more until that is done.
        desk.began();
    }

    fn steer(&mut self, key: String, text: String, files: Vec<PathBuf>, desk: &mut Desk) {
        if words::loosens("omp", &text, false).is_some() {
            return desk.steered(&key, false);
        }
        let (text, images) = words::with_images(text, &files, true);
        desk.send(json!({"id": format!("{STEER}{key}"), "type": "steer", "message": text, "images": images}));
        self.steers.push((key, text));
    }

    fn gives_back(&self) -> bool {
        true
    }

    fn take_back(&mut self, key: &str, desk: &mut Desk) {
        self.steers.iter().filter(|it| it.0 == key).for_each(|(key, words)| take_back(key, words, desk));
        // What a helper was told it gives to nobody.
        if self.helpers.values().any(|it| it.told.iter().any(|(told, _)| told == key)) {
            desk.not_back(key);
        }
    }

    /// There a word behind `/` is a command, as if it was typed into its own box.
    fn tell_helper(&mut self, key: String, part: &str, text: String, desk: &mut Desk) {
        let helper = part.strip_prefix(HELPER).and_then(|id| Some((id, self.helpers.get_mut(id)?)));
        let Some((id, helper)) = helper.filter(|(_, it)| !it.over) else { return desk.steered(&key, false) };
        if text.trim_start().starts_with('/') || words::loosens("omp", &text, false).is_some() {
            return desk.steered(&key, false);
        }
        desk.send(
            json!({"id": format!("{TO_HELPER}{key}"), "type": "steer_subagent", "subagentId": id, "message": text}),
        );
        helper.told.push((key, text));
    }

    /// Its last line names a file that one could write by hand.
    fn why_it_ended(&self, complaints: &str) -> Option<String> {
        let original = self.resume.as_deref().and_then(words::original);
        if let Some(why) = original.and_then(|it| words::why_no_copy(LABEL, complaints, it)) {
            return Some(why);
        }
        // "No default model selected" since 19, and "No model available matching" what the person set there.
        let none = ["No default model", "No model available", "No models available"];
        none.iter()
            .any(|it| complaints.contains(it))
            .then(|| format!("{LABEL} has no model yet. Sign in to a provider, then send again."))
    }

    fn stop_call(&mut self, part: &str, desk: &mut Desk) -> bool {
        let Some(id) = part.strip_prefix(HELPER).filter(|id| self.helpers.contains_key(*id)) else { return false };
        desk.send(json!({"id": format!("{END}{id}"), "type": "cancel_subagent", "subagentId": id}));
        true
    }

    fn stop(&mut self, desk: &mut Desk) {
        if self.held.take().is_some() {
            // Nobody hears any more whether that one is there, so the next message asks anew.
            self.model = None;
            return desk.refused(Why::Stopped);
        }
        // A plain `abort` would start a new turn with the steers that were not taken.
        desk.send(json!({"id": STOP, "type": "abort_and_restore_queue"}));
    }

    fn answer(&mut self, request: Value, answer: Answer, desk: &mut Desk) {
        let id = &request["id"];
        let options: Vec<&str> = list(&request["options"]).iter().map(text).collect();
        let one = |fits: &dyn Fn(&str) -> bool| options.iter().find(|option| fits(option)).copied();
        // Never the one that holds for other talks too.
        let once = || one(&|option| option == "Approve Once").or_else(|| one(&|o| o.starts_with("Approve")));
        let picked = match &answer {
            Answer::Picked(places) if request["method"] == "confirm" => {
                let yes = places.first() == Some(&0);
                return desk.send(json!({"type": "extension_ui_response", "id": id, "confirmed": yes}));
            }
            Answer::Picked(places) => places.first().and_then(|place| options.get(*place as usize)).copied(),
            Answer::Words(words) => Some(&**words),
            Answer::Allow => once(),
            Answer::AllowAlways => one(&|option| option.ends_with(FOR_THE_TALK)).or_else(once),
            Answer::Deny if request["approval"] == true => one(&|option| option == "Deny"),
            Answer::Deny => None,
        };
        desk.send(match picked {
            Some(value) => json!({"type": "extension_ui_response", "id": id, "value": value}),
            None => cancel(id),
        });
    }

    fn hear(&mut self, line: Value, desk: &mut Desk) {
        let Some(line) = self.whole(line) else { return };
        match text(&line["type"]) {
            "response" => self.answered(&line, desk),
            "prompt_result" => self.ended(&line, desk),
            "session_settled" => self.leaves(0, desk),
            // Whose turn it is only the message that starts it can say, when ours is on its way.
            "agent_start" if !desk.busy() => desk.runs(),
            "agent_end" if desk.own() => {
                if line["yielded"].as_bool().unwrap_or(line["isTerminal"] != false) {
                    self.helpers.iter_mut().for_each(|(id, helper)| helper.ends(id, desk));
                    let (spent, why) = (self.spent(), self.last.take().unwrap_or(Why::Done));
                    self.forget();
                    desk.own_ended(spent, why);
                }
            }
            "message_start" if line["message"]["role"] == "user" => self.said(&line["message"], desk),
            "message_update" => self.streamed(&line, desk),
            "message_end" if line["message"]["role"] == "assistant" => self.wrote(&line, desk),
            "tool_execution_start" => {
                let input = meant(line["args"].clone(), &line["intent"]);
                self.call(text(&line["toolCallId"]), text(&line["toolName"]), input, desk);
            }
            "tool_execution_update" => self.progress(&line, desk),
            "tool_execution_end" => self.came_of(&line, desk),
            "auto_compaction_start" => desk.shortens(true),
            "auto_retry_start" => {
                let nth = line["attempt"].as_u64().zip(line["maxAttempts"].as_u64());
                desk.again(words::no_answer(None, text(&line["errorMessage"])), line["delayMs"].as_f64(), nth);
            }
            "auto_compaction_end" if line["result"].is_object() && line["aborted"] != true => {
                self.shortened(&line["result"], desk)
            }
            "auto_compaction_end" => desk.shortens(false),
            "todo_updated" => plan(&line["phases"], desk),
            "subagent_lifecycle" => self.helper(&line["payload"], desk),
            "subagent_progress" => {
                let progress = &line["payload"]["progress"];
                let id = text(&progress["id"]);
                if let Some(helper) = self.helpers.get_mut(id) {
                    helper.dollars = progress["cost"].as_f64().unwrap_or(helper.dollars);
                    helper.look(id, desk);
                }
            }
            "extension_ui_request" => self.asked(&line, desk),
            // What one of its own commands said, such as `/session`.
            "command_output" => {
                desk.began();
                desk.words("command", text(&line["text"]));
                if std::mem::take(&mut self.late) {
                    desk.ended(None, Why::Done);
                }
            }
            // It cannot save this talk.
            "notice" if line["level"] == "error" => desk.note(words::one_line(text(&line["message"]), 400)),
            _ => {}
        }
    }
}

fn in_mind(state: &Value) -> Option<(u64, u64)> {
    let usage = &state["contextUsage"];
    usage["tokens"].as_u64().zip(usage["contextWindow"].as_u64())
}

fn take_back(key: &str, words: &str, desk: &mut Desk) {
    let id = format!("{TAKE_BACK}{key}");
    desk.send(json!({"id": id, "type": "remove_queued_message", "message": words, "queue": "steering"}));
}

fn cancel(id: &Value) -> Value {
    json!({"type": "extension_ui_response", "id": id, "cancelled": true})
}

impl Speaks {
    /// A long line comes in pieces. `None` until the last one is there.
    fn whole(&mut self, line: Value) -> Option<Value> {
        if line["type"] != "rpc_chunk" {
            return Some(line);
        }
        let name = text(&line["chunkId"]);
        if line["index"] == 0 {
            self.pieces = (name.into(), vec![]);
        }
        let (of, whole) = &mut self.pieces;
        let more = base64::prelude::BASE64_STANDARD.decode(text(&line["data"])).ok();
        let more = more.filter(|more| *of == name && whole.len() + more.len() <= LARGE);
        let Some(more) = more else {
            // One is missing, so the rest is of no use.
            self.pieces = Default::default();
            return None;
        };
        whole.extend(more);
        if line["index"].as_u64()? + 1 < line["count"].as_u64()? {
            return None;
        }
        words::parse(&std::mem::take(&mut self.pieces).1)
    }

    fn answered(&mut self, line: &Value, desk: &mut Desk) {
        let (id, data, good) = (text(&line["id"]), &line["data"], line["success"] == true);
        let error = || Why::Failed(text(&line["error"]).into());
        match id {
            SHORTEN if good => {
                self.shortened(data, desk);
                desk.ended(None, Why::Done);
            }
            SHORTEN => desk.ended(None, error()),
            _ if id.strip_prefix(FILL).is_some_and(|n| n == self.fills.to_string()) => {
                let known = in_mind(data);
                known.into_iter().for_each(|(used, _)| desk.measured(used));
                desk.memory(known);
            }
            _ if id.starts_with(FILL) => {}
            OPEN if good
                && let Some(original) = self.resume.as_deref().and_then(words::original)
                && !words::is_copy(original, text(&data["sessionId"])) =>
            {
                desk.gone(Why::Failed(words::no_copy(LABEL)));
            }
            OPEN if good => {
                desk.memory(in_mind(data));
                self.window = data["model"]["contextWindow"].as_u64();
                let model = works_with(data);
                let talk = data["sessionId"].as_str().map(Into::into);
                desk.ready(self.resume.clone(), model.clone());
                // Said again with the first turn: a talk in which nothing was said is not kept.
                self.resume = talk;
                self.model = model.or(self.model.take());
            }
            OPEN => desk.gone(Why::Failed(words::no_start(LABEL, text(&line["error"])))),
            // So it says no to another folder than the one the talk is about.
            SWITCH if data["cancelled"] == true => {
                desk.gone(Why::Failed(format!("{LABEL} can't resume this session in this folder. Start a new one.")))
            }
            SWITCH if !good => {
                let said = text(&line["error"]);
                desk.gone(Why::Failed(if nova_model::other_account(said) {
                    said.into()
                } else if words::no_such_talk(said, self.resume.as_deref().unwrap_or_default()) {
                    format!("{LABEL} no longer has this session. Start a new one.")
                } else {
                    format!("{LABEL} couldn't reopen this session: {said}")
                }));
            }
            _ if id.strip_prefix(MODEL).is_some_and(|n| n != self.models.to_string()) => {}
            _ if id.starts_with(MODEL) => {
                // Without one the prompt was stopped meanwhile.
                let held = self.held.take();
                if good {
                    self.window = data["contextWindow"].as_u64();
                    held.into_iter().for_each(|say| desk.send(say));
                } else {
                    self.model = None;
                    if held.is_some() {
                        desk.refused(error());
                    }
                }
            }
            STOP => {
                // Those it lists were not read. One that was has been told by its message before.
                self.steers.drain(..).for_each(|(key, _)| desk.steered(&key, false));
                if std::mem::take(&mut self.late) {
                    desk.ended(None, Why::Stopped);
                }
            }
            _ => {
                if let Some(id) = id.strip_prefix(END) {
                    let Some(helper) = self.helpers.get_mut(id) else { return };
                    if !good {
                        desk.still(&format!("{HELPER}{id}"));
                    } else if data["cancelled"] != true && helper.call.state == CallState::Running {
                        // It knows it no more, so no word comes about its end.
                        (helper.call.state, helper.over) = (CallState::CutOff, true);
                        helper.look(id, desk);
                    }
                } else if let Some(id) = id.strip_prefix(HELPER) {
                    if let Some(helper) = self.helpers.get_mut(id) {
                        helper.heard(id, data, desk);
                    }
                } else if id.strip_prefix(SAY).is_some_and(|key| desk.prompt() == Some(key)) {
                    if !good {
                        desk.refused(error());
                    } else if self.late {
                        desk.began();
                    } else if data["agentInvoked"] == false {
                        desk.ended(None, Why::Done);
                    }
                } else if let Some(key) = id.strip_prefix(STEER).filter(|_| !good) {
                    self.steers.retain(|(open, _)| open != key);
                    desk.steered(key, false);
                } else if let Some(key) = id.strip_prefix(TO_HELPER) {
                    // One that says neither yes nor no may have it: its talk shows that.
                    let Some(taken) = line["success"].as_bool() else { return };
                    if !taken {
                        self.helpers.values_mut().for_each(|it| it.told.retain(|(told, _)| told != key));
                    }
                    desk.steered(key, taken);
                } else if let Some(key) = id.strip_prefix(TAKE_BACK) {
                    // It says no when it has read them. An error says nothing about that.
                    let Some(removed) = data["removed"].as_bool().filter(|_| good) else { return desk.not_back(key) };
                    self.steers.retain(|(open, _)| open != key);
                    desk.steered(key, !removed);
                }
            }
        }
    }

    /// How full its memory is after that, it says only when asked.
    fn shortened(&mut self, came: &Value, desk: &mut Desk) {
        desk.shortened(Compacted {
            was: came["tokensBefore"].as_u64(),
            now: None,
            says: text(&came["summary"]).into(),
        });
        self.fills += 1;
        desk.send(json!({"id": format!("{FILL}{}", self.fills), "type": "get_state"}));
    }

    /// A message of the person got into the talk: the prompt, or a steer.
    fn said(&mut self, message: &Value, desk: &mut Desk) {
        if message["attribution"] == "agent" || message["synthetic"] == true {
            return;
        }
        if desk.waits() && message["steering"] != true {
            desk.began();
            // From now on the talk can be found again.
            desk.ready(self.resume.clone(), self.model.clone());
        } else {
            let said = words::whole(&message["content"]);
            let same = self.steers.iter().position(|(_, words)| *words == said);
            if let Some(at) = same.or((message["steering"] == true && !self.steers.is_empty()).then_some(0)) {
                desk.steered(&self.steers.remove(at).0, true);
            }
        }
    }

    fn streamed(&mut self, line: &Value, desk: &mut Desk) {
        let event = &line["assistantMessageEvent"];
        let part = format!("{}:{}", text(&line["messageId"]), event["contentIndex"]);
        match text(&event["type"]) {
            "text_delta" => desk.words(&part, text(&event["delta"])),
            "thinking_start" => return desk.thinks(),
            "thinking_delta" => desk.thought(&part, text(&event["delta"])),
            // Its input can take long to write, when it is a whole file.
            "toolcall_start" => {
                let block = &event["block"];
                return self.call(text(&block["id"]), text(&block["name"]), Value::Null, desk);
            }
            // Whole now, but it may have to be allowed before it runs.
            "toolcall_end" => {
                let call = &event["toolCall"];
                return self.call(text(&call["id"]), text(&call["name"]), call["arguments"].clone(), desk);
            }
            _ => return,
        }
        self.streamed.insert(part);
    }

    /// An answer of the model is whole. Its words are only new when they did not come in pieces before.
    fn wrote(&mut self, line: &Value, desk: &mut Desk) {
        let message = &line["message"];
        for (at, block) in list(&message["content"]).iter().enumerate() {
            let part = format!("{}:{at}", text(&line["messageId"]));
            if !self.streamed.remove(&part) {
                desk.words(&part, text(&block["text"]));
                desk.thought(&part, text(&block["thinking"]));
            }
        }
        self.last = match text(&message["stopReason"]) {
            "aborted" => Some(Why::Stopped),
            "error" => Some(Why::Failed(text(&message["errorMessage"]).into())),
            _ => None,
        };
        // It goes over to another one by a word of its own, or because its agent wants to.
        if let (Some(who), Some(model)) = (message["provider"].as_str(), message["model"].as_str()) {
            self.model = Some(format!("{who}/{model}"));
            desk.ready(self.resume.clone(), self.model.clone());
        }
        self.used.add(&message["usage"]);
        desk.memory(self.used.memory.zip(self.window));
    }

    fn call(&mut self, id: &str, name: &str, input: Value, desk: &mut Desk) {
        self.calls.insert(id.into(), (name.into(), input.clone()));
        if !silent(name) {
            desk.call(id, begins(name, &input, desk));
        }
    }

    fn progress(&self, line: &Value, desk: &mut Desk) {
        let id = text(&line["toolCallId"]);
        let Some((name, input)) = self.calls.get(id) else { return };
        if !["bash", "eval"].contains(&&**name) {
            return;
        }
        // Each preview already contains the earlier output.
        let preview = text(&line["partialResult"]["content"][0]["text"]);
        let Some(last) = preview.lines().rev().find(|s| !s.trim().is_empty()) else { return };
        let result = words::one_line(&words::plain(last), 160);
        if !result.is_empty() {
            desk.call(
                id,
                Call { out: words::said(preview), inked: words::inked(preview), result, ..begins(name, input, desk) },
            );
        }
    }

    fn came_of(&mut self, line: &Value, desk: &mut Desk) {
        let id = text(&line["toolCallId"]);
        let Some((name, input)) = self.calls.remove(id) else { return };
        let (result, failed) = (&line["result"], line["isError"] == true);
        let details = &result["details"];
        if name == "todo" && !failed {
            return plan(&details["phases"], desk);
        }
        if name == "task" {
            // Its helpers were told one by one, unless there were none.
            for one in list(&details["results"]) {
                if let Some(helper) = self.helpers.get_mut(text(&one["id"])) {
                    helper.dollars = one["usage"]["cost"]["total"].as_f64().unwrap_or(helper.dollars);
                }
            }
            if !failed {
                return;
            }
        } else if silent(&name) {
            return;
        }
        desk.call(id, came(&name, &input, result, failed, desk));
    }

    /// A helper began or ended.
    fn helper(&mut self, about: &Value, desk: &mut Desk) {
        let id = text(&about["id"]);
        let state = match text(&about["status"]) {
            "started" => CallState::Running,
            "completed" => CallState::Done,
            "aborted" => CallState::CutOff,
            _ => CallState::Failed,
        };
        let helper = self.helpers.entry(id.into()).or_insert_with(|| {
            let target = about["description"].as_str().filter(|words| !words.is_empty()).unwrap_or(id);
            let kind = words::kind(text(&about["agent"]));
            Helper { call: Call { kind, ..begun((Tool::Agent, nova_model::job(target, ""))) }, ..Helper::default() }
        });
        (helper.call.behind, helper.call.state) = (about["detached"] == true, state);
        helper.over = state != CallState::Running;
        if !helper.over {
            helper.tell(id, desk);
        }
        helper.look(id, desk);
        if self.left > 0 {
            self.leaves(1, desk);
        }
    }

    /// `least`: it said that something can wake it, but not what.
    fn leaves(&mut self, least: usize, desk: &mut Desk) {
        let run = |helper: &&Helper| helper.call.behind && helper.call.state == CallState::Running;
        let left = if least == 0 { 0 } else { self.helpers.values().filter(run).count().max(least) };
        if std::mem::replace(&mut self.left, left) != left {
            let names = self.helpers.values().filter(run).take(left).map(|helper| helper.call.target.clone()).collect();
            desk.left(left, names);
        }
    }

    /// Whether this is about its own browser. It opens that out of a piece of code, and such a call has begun nowhere: only its
    /// id says what it is.
    fn is_its_own(&self, request: &Value) -> bool {
        let id = text(&request["toolCallId"]);
        let name = match id.strip_prefix("prelude-") {
            Some(rest) => rest.split('-').next(),
            None => self.calls.get(id).map(|it| it.0.as_str()),
        };
        name == Some(ITS) && request["approval"] == true
    }

    /// Where it wants to go with this. What it opens out of a piece of code has begun nowhere, and then the code says it.
    fn site(&self, tool: &Tool, request: &Value) -> Option<words::Away> {
        let given = |id: &str| self.calls.get(text(&request[id])).map_or(&Value::Null, |(_, input)| input);
        let site = words::site(tool, given("toolCallId"))?;
        let code = text(&given("parentToolCallId")["code"]);
        let site = if site.at.is_empty() {
            words::Away { at: words::only_address(code).unwrap_or_default().into(), ..site }
        } else {
            site
        };
        Some(site.of(&request["toolCallId"]))
    }

    fn asked(&mut self, line: &Value, desk: &mut Desk) {
        let id = &line["id"];
        if line["approval"] == true
            && let Some((name, input)) = self.calls.get(text(&line["toolCallId"]))
            && (name.starts_with(OURS)
                || self.kept.as_ref().is_some_and(|folder| stays(folder, name, input, &desk.folder)))
        {
            return self.answer(line.clone(), Answer::Allow, desk);
        }
        // What it asks for there would change something. The question about its plan is about no call.
        if self.reads && line["approval"] == true && line["toolCallId"].is_string() {
            return self.answer(line.clone(), Answer::Deny, desk);
        }
        let title = words::plain(text(&line["title"]));
        let choices = |labels: &[&str], free| {
            let options = labels.iter().map(|label| Choice { label: (*label).into(), note: String::new() }).collect();
            AskKind::Choice { options, many: false, free }
        };
        match text(&line["method"]) {
            // Its plan. Here stands how it begins, and the file has all of it.
            "select" if line["planFilePath"].is_string() => {
                let (asks, begins) = title.split_once('\n').unwrap_or((&title, ""));
                let whole = fs::read_to_string(text(&line["planFilePath"])).unwrap_or_default();
                let target = if whole.trim().is_empty() {
                    format!("{}\n\nThis is only the beginning. Nova can't read the full file.", begins.trim())
                } else {
                    words::plain(&whole)
                };
                let kind = AskKind::Permission { tool: Tool::Other("the plan".into()), target, always: false };
                desk.ask(key(id), kind, asks.into(), "", Wants::Plan, line.clone());
            }
            "select" if line["approval"] == true => {
                let call = self.calls.get(text(&line["toolCallId"]));
                let about = call.map_or_else(
                    || (Tool::Other(words::one_line(&title, 80)), String::new()),
                    |(name, input)| what(name, input, desk),
                );
                let always = list(&line["options"]).iter().any(|option| text(option).ends_with(FOR_THE_TALK));
                let wants = if call.is_some() { Wants::Leave } else { Wants::Title };
                let own = self.is_its_own(line);
                let theirs = || match (&about.0, call) {
                    (Tool::Other(name), Some((_, input))) => words::outside(name, input).map(|it| it.0),
                    _ => None,
                };
                let tool = if own { Tool::Other(words::ITS_OWN.into()) } else { theirs().unwrap_or(about.0.clone()) };
                desk.site = self.site(&tool, line);
                let why = words::one_line(&title, 200);
                if about.0 != Tool::Agent {
                    return desk.leave(key(id), about, always, &why, wants, line.clone());
                }
                let kind = AskKind::Permission { tool: about.0, target: about.1, always };
                desk.ask(key(id), kind, ALONE.into(), &why, wants, line.clone());
            }
            "select" => {
                let choice = |(at, label): (usize, &Value)| Choice {
                    label: text(label).into(),
                    note: text(&line["optionDetails"][at]["description"]).into(),
                };
                let options = list(&line["options"]).iter().enumerate().map(choice).collect();
                desk.ask(
                    key(id),
                    AskKind::Choice { options, many: false, free: false },
                    title,
                    "",
                    Wants::Leave,
                    line.clone(),
                );
            }
            "confirm" => {
                let message = words::plain(text(&line["message"]));
                desk.ask(key(id), choices(&["Yes", "No"], false), message, &title, Wants::Leave, line.clone());
            }
            // Nova asks for no password and shows none.
            "input" | "editor" if line["secret"] != true => {
                desk.ask(key(id), choices(&[], true), title, text(&line["placeholder"]), Wants::Leave, line.clone());
            }
            "cancel" => desk.withdrawn(&line["targetId"]),
            "notify" | "setStatus" | "setWidget" | "setTitle" | "set_editor_text" | "open_url" => {}
            _ => desk.send(cancel(id)),
        }
    }

    fn ended(&mut self, line: &Value, desk: &mut Desk) {
        if text(&line["id"]).strip_prefix(SAY) != desk.prompt() || desk.prompt().is_none() {
            return;
        }
        // What was sent too late would start a turn of its own. A stop takes them back by itself.
        if !desk.stopping() {
            for (key, words) in self.steers.drain(..) {
                take_back(&key, &words, desk);
            }
        }
        self.helpers.iter_mut().for_each(|(id, helper)| helper.ends(id, desk));
        self.leaves(usize::from(line["sessionSettled"] == false), desk);
        let error = &line["error"];
        let why = match text(&line["status"]) {
            "completed" => Why::Done,
            "aborted" => Why::Stopped,
            _ if error["httpStatus"] == 429 => Why::Limit { until: None },
            _ => desk.refuses(error["httpStatus"].as_u64(), "", text(&error["message"])),
        };
        let spent = self.spent();
        self.forget();
        desk.ended(spent, why);
    }

    /// The turn is over, and nothing in it is open any more.
    fn forget(&mut self) {
        // Not only emptied: they had room for every step of the longest turn.
        (self.calls, self.streamed) = Default::default();
        self.helpers.retain(|_, helper| helper.call.state == CallState::Running || helper.asked);
    }

    fn spent(&mut self) -> Option<Spent> {
        let used = std::mem::take(&mut self.used);
        let mut dollars = used.dollars;
        for helper in self.helpers.values_mut() {
            dollars += (helper.dollars - helper.counted).max(0.0);
            helper.counted = helper.dollars;
        }
        let known = used.any && !used.unknown;
        used.any.then(|| Spent {
            input: known.then_some(used.input),
            output: known.then_some(used.output),
            cached: known.then_some(used.cached),
            kept: known.then_some(used.kept),
            thought: known.then_some(used.thought),
            // It says 0 for a model whose price it does not know, too.
            dollars: Some(dollars).filter(|dollars| known && *dollars > 0.0),
            memory: used.memory.zip(self.window),
        })
    }
}

impl Helper {
    /// Asks for what is new in its talk, one question at a time.
    fn look(&mut self, id: &str, desk: &mut Desk) {
        self.more = self.asked;
        if !std::mem::replace(&mut self.asked, true) {
            let (name, from) = (format!("{HELPER}{id}"), self.read);
            desk.send(json!({"id": name, "type": "get_subagent_messages", "subagentId": id, "fromByte": from}));
        }
    }

    fn heard(&mut self, id: &str, talk: &Value, desk: &mut Desk) {
        let part = format!("{HELPER}{id}");
        for (n, message) in list(&talk["messages"]).iter().enumerate() {
            match text(&message["role"]) {
                "user" => {
                    let said = words::whole(&message["content"]);
                    let first = !std::mem::replace(&mut self.began, true);
                    let own = self.told.iter().position(|(_, it)| !first && *it == said);
                    if let Some((key, said)) = own.map(|at| self.told.remove(at)) {
                        // It has them, whenever its receipt comes.
                        desk.steered(&key, true);
                        desk.helper(&part, Event::Heard(said));
                    } else {
                        desk.helper(&part, Event::Began(Some(said)));
                    }
                }
                "toolResult" => {
                    let id = text(&message["toolCallId"]);
                    if let Some((name, input)) = self.calls.remove(id) {
                        let call = came(&name, &input, message, message["isError"] == true, desk);
                        desk.helper(&part, Event::Call { part: id.into(), call });
                    }
                }
                "assistant" => {
                    let model = format!("{}/{}", text(&message["provider"]), text(&message["model"]));
                    desk.helper(&part, Event::Ready { resume: None, model: Some(model) });
                    for (at, block) in list(&message["content"]).iter().enumerate() {
                        if let Some(event) = self.said(format!("{}:{n}:{at}", self.read), block, desk) {
                            desk.helper(&part, event);
                        }
                    }
                }
                _ => {}
            }
        }
        self.read = talk["nextByte"].as_u64().unwrap_or(self.read);
        self.asked = false;
        if std::mem::take(&mut self.more) {
            self.look(id, desk);
        } else {
            self.ends(id, desk);
        }
    }

    fn said(&mut self, part: String, block: &Value, desk: &Desk) -> Option<Event> {
        let words = |name: &str| text(&block[name]).to_owned();
        Some(match text(&block["type"]) {
            "text" => {
                self.call.out = words::found(text(&block["text"]));
                Event::Words { part, more: words("text") }
            }
            "thinking" => Event::Thought { part, more: words("thinking") },
            "toolCall" if !silent(text(&block["name"])) => {
                let input = meant(block["arguments"].clone(), &block["intent"]);
                let (id, name) = (words("id"), words("name"));
                let call = begins(&name, &input, desk);
                self.calls.insert(id.clone(), (name, input));
                Event::Call { part: id, call }
            }
            _ => return None,
        })
    }

    fn ends(&mut self, id: &str, desk: &mut Desk) {
        if std::mem::take(&mut self.over) {
            self.tell(id, desk);
        }
    }

    fn tell(&self, id: &str, desk: &mut Desk) {
        // Between two turns there is nothing it could belong to, unless it goes on from one before.
        if desk.running() || self.call.behind {
            desk.call(&format!("{HELPER}{id}"), self.call.clone());
        }
    }
}

/// What came of a call, its own or that of a helper.
fn came(name: &str, input: &Value, result: &Value, failed: bool, desk: &Desk) -> Call {
    let (details, said) = (&result["details"], words::whole(&result["content"]));
    let (tool, mut target) = what(name, input, desk);
    if target.is_empty()
        && let Some(path) = details["path"].as_str()
    {
        target = desk.folder.below(path);
    }
    let exit = details["exitCode"].as_i64();
    // Its last line repeats the exit code.
    let printed = said.rsplit_once("[exit code ").map_or(&*said, |(out, _)| out);
    let out = match tool {
        Tool::Run => words::said(printed),
        _ if failed => words::said(&said),
        Tool::Read => String::new(),
        Tool::Write => {
            let each = list(&details["perFileResults"]).iter().map(|file| numbered(text(&file["diff"])));
            match (each.collect::<Vec<_>>(), details["diff"].as_str()) {
                (each, _) if !each.is_empty() => words::found(&each.join("\n")),
                (_, Some(diff)) => numbered(diff),
                _ => words::became("", text(&input["content"])),
            }
        }
        _ => words::found(&said),
    };
    let saw = if !failed { words::saw(list(&result["content"]).iter()) } else { String::new() };
    let clock = tool == Tool::Run && details["timedOut"] == true;
    let result = match tool {
        Tool::Run if clock => {
            nova_model::by_the_clock(details["timeoutSeconds"].as_f64().map(|it| (it * 1_000.0) as i64), LABEL)
        }
        Tool::Run if !failed || exit.is_some() => words::ran(&target, printed, exit),
        _ if failed => words::one_line(&words::plain(&said), 80),
        Tool::Read => words::lines(details["displayContent"]["text"].as_str().unwrap_or(&said)),
        Tool::Search => words::search(&details["matchCount"], &details["fileCount"]).unwrap_or_default(),
        _ => String::new(),
    };
    let state = match (clock, failed) {
        (true, _) => CallState::CutOff,
        (_, true) => CallState::Failed,
        _ => CallState::Done,
    };
    let changes = (tool == Tool::Write && !failed).then(|| changes(name, input, details)).flatten();
    let (inked, proven) = match tool {
        Tool::Run => (words::inked(printed), words::proven(printed, true)),
        _ => Default::default(),
    };
    let holds = holds(name, input);
    Call { out, inked, tool, target, why: why(input), result, state, changes, saw, holds, proven, ..Call::default() }
}

/// Where its model writes what a step is for. It takes that out of what the tool gets.
const MEANT: &str = "i";

fn meant(mut input: Value, intent: &Value) -> Value {
    if let Some(all) = input.as_object_mut().filter(|_| intent.is_string()) {
        all.insert(MEANT.into(), intent.clone());
    }
    input
}

/// "Reading the settings" of "Reading the settings: which model it takes".
fn why(input: &Value) -> String {
    let all = text(&input[MEANT]);
    words::one_line(&words::plain(all.split_once(": ").map_or(all, |it| it.0)), 120)
}

/// Its own browser is open until it closes it.
fn holds(name: &str, input: &Value) -> Option<bool> {
    (name == ITS).then(|| input["action"] != "close")
}

fn begins(name: &str, input: &Value, desk: &Desk) -> Call {
    Call { why: why(input), holds: holds(name, input), ..begun(what(name, input, desk)) }
}

impl Used {
    fn add(&mut self, usage: &Value) {
        let count = |name: &str| usage[name].as_u64().unwrap_or(0);
        self.any |= usage.is_object();
        if usage["tokensMissing"] == true {
            self.unknown = true;
            return;
        }
        self.input += count("input") + count("cacheRead") + count("cacheWrite");
        self.output += count("output");
        self.cached += count("cacheRead");
        self.kept += count("cacheWrite");
        self.thought += count("reasoningTokens");
        self.dollars += usage["cost"]["total"].as_f64().unwrap_or(0.0);
        // An answer that was cut off counts nothing.
        self.memory = usage["totalTokens"].as_u64().filter(|all| *all > 0).or(self.memory);
    }
}

fn plan(phases: &Value, desk: &mut Desk) {
    let step = |task: &Value| {
        let given_up = !["completed", "in_progress", "pending"].contains(&text(&task["status"]));
        (!given_up).then(|| words::step(&task["content"], &task["status"]))
    };
    let phase = |phase: &Value| Phase {
        name: text(&phase["name"]).into(),
        steps: list(&phase["tasks"]).iter().filter_map(step).collect(),
    };
    if let Some(phases) = phases.as_array() {
        desk.plan(Plan { phases: phases.iter().map(phase).collect() });
    }
}

/// Told as a plan, a question or a helper, or of no interest to the person.
fn silent(name: &str) -> bool {
    matches!(name, "todo" | "ask" | "task" | "wait")
}

/// The tool, and what it was used on.
pub(super) fn what(name: &str, input: &Value, desk: &Desk) -> (Tool, String) {
    let first = |names: &[&str]| words::one_line(names.iter().find_map(|name| input[name].as_str()).unwrap_or(""), 200);
    let path = text(&input["path"]);
    match name {
        "read" if path.starts_with("http") => (Tool::Web, first(&["path"])),
        "read" => (Tool::Read, if path.is_empty() { String::new() } else { desk.folder.below(path) }),
        "write" | "edit" | "apply_patch" | "ast_edit" => {
            let path = if path.is_empty() { edited(text(&input["input"])) } else { path };
            (Tool::Write, if path.is_empty() { String::new() } else { desk.folder.below(path) })
        }
        "grep" | "glob" | "find" | "ast_grep" => (Tool::Search, first(&["pattern", "query", "path"])),
        "bash" | "eval" => (Tool::Run, ["command", "code"].map(|name| text(&input[name])).concat().trim().into()),
        "web_search" | "browser" => (Tool::Web, first(&["query", "url"])),
        "task" => {
            let job = |it: &Value| nova_model::job(text(&it["description"]), text(&it["task"]));
            // One order can start several, each with its own.
            let all = list(&input["tasks"]).iter().map(job).collect::<Vec<_>>().join("\n");
            (Tool::Agent, if all.is_empty() { job(input) } else { all })
        }
        _ => {
            let name = name.strip_prefix("mcp__").map_or_else(|| name.into(), |name| name.replacen('_', " ", 1));
            (Tool::Other(name), first(&["path", "description"]))
        }
    }
}

/// The first file a change names, in the ways its models write one.
fn edited<'a>(change: &'a str) -> &'a str {
    let starts = ["@@:open ", "*** Update File: ", "*** Add File: ", "*** Delete File: "];
    let file = |line: &'a str| {
        // `[path#tag]`
        let tagged = || Some(line.strip_prefix('[')?.rsplit_once('#')?.0);
        starts.iter().find_map(|start| line.strip_prefix(start)).or_else(tagged)
    };
    change.lines().find_map(file).unwrap_or_default().trim()
}

/// Nova's own tools. Nova knows by itself what each of them may do, and asks the person where it has to.
const OURS: &str = "mcp__nova_";

/// Whether a call keeps to the files of the folder. Whatever is not plainly so is no: then the person is asked.
fn stays(folder: &Path, name: &str, input: &Value, seen: &words::Folder) -> bool {
    // Another name in there is one that Nova does not know.
    let known: &[&str] = match name {
        "read" => &["path"],
        "grep" => &["pattern", "path", "case", "gitignore", "skip"],
        "glob" => &["path", "hidden", "gitignore", "limit"],
        "write" => &["path", "content"],
        "edit" => &["input"],
        _ => return false,
    };
    if !input.as_object().is_some_and(|all| all.keys().all(|key| known.contains(&&**key))) {
        return false;
    }
    let path = input["path"].as_str();
    match name {
        // A skill that it was given. No sign that leads out of it.
        "read" if path.is_some_and(|it| it.starts_with("skill://")) => {
            path.is_some_and(|it| plainly(&it["skill://".len()..]))
        }
        "grep" if input["path"].is_null() => input["pattern"].is_string(),
        "edit" => changed(text(&input["input"]))
            .is_some_and(|all| !all.is_empty() && all.iter().all(|it| lies(folder, &seen.below(it), true))),
        _ => path.is_some_and(|it| lies(folder, &seen.below(it), name == "write")),
    }
}

/// Every file that a change names. None when something in it could name one in a way that it does not say today.
fn changed(change: &str) -> Option<Vec<&str>> {
    let mut all = vec![];
    for line in change.split(['\n', '\r', '\u{85}', '\u{2028}', '\u{2029}']) {
        if let Some(path) = line.strip_prefix("@@:open ") {
            all.push(path);
            continue;
        }
        let line = line.trim_start_matches(|it: char| !it.is_ascii_graphic());
        let tagged = line.starts_with('[') && line.contains('#');
        if line.starts_with("***") || tagged || line.starts_with("@@") && line.contains("open") {
            return None;
        }
    }
    Some(all)
}

/// A path without a sign that a program may read as something else: another folder, a list, a page, a gap.
fn plainly(path: &str) -> bool {
    let sign = |it: char| it.is_alphanumeric() || "._-/+:*?[]()@=".contains(it);
    path.starts_with(|it: char| it.is_alphanumeric() || "._/*[(".contains(it))
        && path.chars().all(sign)
        && !path.contains("//")
        && !path.to_lowercase().starts_with("www.")
        && path.split(['/', ':']).all(|part| part != "..")
}

/// Whether this lies in the folder, also behind every link. What begins with a dot can be what others run later, such as
/// the hooks of git, so nothing there is changed unasked.
fn lies(folder: &Path, path: &str, changes: bool) -> bool {
    let real = |path: &str| {
        let at = files::within(folder, path)?;
        // One that leads nowhere is there too.
        let there = at.ancestors().find(|it| it.symlink_metadata().is_ok())?;
        let (really, home) = (files::real(there).ok()?, files::real(folder).ok()?);
        let below = files::bare(&really).strip_prefix(files::bare(&home)).ok()?.join(at.strip_prefix(there).ok()?);
        let hidden = below.components().any(|it| it.as_os_str().to_string_lossy().starts_with('.'));
        (!changes || !hidden).then_some(there == at)
    };
    // `a.rs:10-20` is lines of `a.rs`, and it can be a name as well.
    let of = path.split_once(':').map(|(file, _)| file);
    plainly(path) && real(path).is_some() && of.is_none_or(|it| real(it) == Some(true))
}

/// Its diffs have the number of the line behind the sign.
fn numbered(diff: &str) -> String {
    let line = |line: &str| {
        let Some((sign, rest)) = line.split_at_checked(1).filter(|(sign, _)| [" ", "+", "-"].contains(sign)) else {
            return line.to_owned();
        };
        let words = rest.trim_start().trim_start_matches(|char: char| char.is_ascii_digit());
        if words.len() == rest.trim_start().len() {
            return line.to_owned();
        }
        format!("{sign}{}", words.strip_prefix([' ', '|']).unwrap_or(words))
    };
    words::hunks(&diff.lines().map(line).collect::<Vec<_>>().join("\n"))
}

fn changes(name: &str, input: &Value, details: &Value) -> Option<Changes> {
    let each = list(&details["perFileResults"]).iter().map(|file| words::patch(text(&file["diff"])));
    let whole = each.reduce(words::sum).or_else(|| details["diff"].as_str().map(words::patch));
    // A whole file: what was there before it does not say.
    whole.or_else(|| (name == "write").then(|| words::differ("", text(&input["content"]))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_that_it_read_comes_with_the_call() {
        let desk = Desk::new(words::Folder::new(std::path::Path::new("/work")));
        let input = json!({"path": "/work/shot.png"});
        let result = json!({"content": [{"type": "text", "text": "Read image file"},
            {"type": "image", "data": "iVBORw0KGgo=", "mimeType": "image/png"}]});
        let call = came("read", &input, &result, false, &desk);
        assert_eq!((&call.tool, &*call.target, &*call.saw), (&Tool::Read, "shot.png", "iVBORw0KGgo="));
        assert_eq!(came("read", &input, &result, true, &desk).saw, "", "a read that failed saw nothing");
        let given = came("mcp__cupshop_draw", &json!({}), &result, false, &desk);
        assert_eq!(&*given.saw, "iVBORw0KGgo=", "a tool of a server gave it");
    }

    /// Nova hears of it as of a page, and it ends with OMP. A search is no such thing.
    #[test]
    fn a_browser_of_omp_stays_open_until_it_is_closed() {
        let desk = Desk::new(words::Folder::new(std::path::Path::new("/work")));
        let holds = |name, input| came(name, &input, &json!({}), false, &desk).holds;
        assert_eq!(holds("browser", json!({"action": "open", "url": "https://example.com"})), Some(true));
        assert_eq!(holds("browser", json!({"action": "close"})), Some(false));
        assert_eq!(holds("web_search", json!({"query": "tea"})), None);
    }

    /// It marks that in the details, so words that a command printed are not taken for it.
    #[test]
    fn a_command_that_the_clock_ended_did_not_fail() {
        let desk = Desk::new(words::Folder::new(std::path::Path::new("/work")));
        let input = json!({"command": "make all"});
        for (details, is) in [
            (json!({"timedOut": true, "timeoutSeconds": 3600}), "Stopped after 1 hour by OMP's time limit"),
            (json!({"timedOut": true}), "Stopped by OMP's time limit"),
            (json!({"timeoutSeconds": 3600, "exitCode": 3}), "exit 3"),
        ] {
            let result =
                json!({"content": [{"type": "text", "text": "half\n[timed out after 3600s]"}], "details": details});
            let call = came("bash", &input, &result, true, &desk);
            let state = if details["timedOut"] == true { CallState::CutOff } else { CallState::Failed };
            assert_eq!((call.state, &*call.result), (state, is), "{details}");
        }
    }

    /// Without a word of its model a command had five minutes, also behind the turn. A model that says how long is heeded.
    #[test]
    fn a_command_of_omp_has_an_hour_when_its_model_asks_for_nothing() {
        let folder = tempfile::tempdir().expect("a folder");
        fs::write(folder.path().join("keys.mjs"), include_str!("omp/keys.js")).expect("what OMP gets");
        let asks = r#"
            import keys from "./keys.mjs";
            const all = {};
            keys({ on: (name, does) => { all[name] = does; } });
            const calls = [
                ["bash", { command: "make" }], ["bash", { command: "make", timeout: 5 }], ["bash", { command: "make", timeout: 0 }],
                ["bash", { command: "serve", name: "web" }], ["bash", { command: "top", pty: true }], ["read", { path: "a" }],
            ];
            console.log(JSON.stringify(calls.map(([toolName, input]) => all.tool_call?.({ toolName, input }, {})?.input ?? null)));
        "#;
        fs::write(folder.path().join("asks.mjs"), asks).expect("the test");
        let out = std::process::Command::new("node").arg("asks.mjs").current_dir(folder.path()).output().expect("node");
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let got: Value = serde_json::from_slice(&out.stdout).expect("JSON");
        assert_eq!(got, json!([{"command": "make", "timeout": 3600}, null, null, null, null, null]));
    }

    #[test]
    fn no_to_a_choice_picks_nothing_even_when_an_option_is_called_that() {
        let (mut speaks, mut desk) = (Speaks::default(), Desk::new(words::Folder::default()));
        let mut request = json!({"id": "q", "method": "select", "options": ["Approve", "Deny"]});
        speaks.answer(request.clone(), Answer::Deny, &mut desk);
        request["approval"] = true.into();
        speaks.answer(request, Answer::Deny, &mut desk);
        assert_eq!(desk.sent()[0], cancel(&"q".into()));
        assert_eq!(desk.sent()[1]["value"], "Deny");
    }

    #[test]
    fn an_older_compaction_lookup_does_not_overwrite_a_newer_compaction() {
        let (mut speaks, mut desk) = (Speaks::default(), Desk::new(words::Folder::default()));
        speaks.shortened(&json!({"tokensBefore": 180_000, "summary": "first"}), &mut desk);
        let first = desk.sent().last().unwrap()["id"].as_str().unwrap().to_owned();
        speaks.shortened(&json!({"tokensBefore": 100_000, "summary": "second"}), &mut desk);
        let second = desk.sent().last().unwrap()["id"].as_str().unwrap().to_owned();
        assert_ne!(first, second);
        let reply = |id: &str, used: u64| json!({"type": "response", "id": id, "success": true, "data": {"contextUsage": {"tokens": used, "contextWindow": 200_000}}});
        speaks.answered(&reply(&first, 18_000), &mut desk);
        speaks.answered(&reply(&second, 10_000), &mut desk);
        let measured: Vec<_> =
            desk.told().iter().filter_map(|e| if let Event::Measured(u) = e { Some(*u) } else { None }).collect();
        assert_eq!(measured, [10_000]);
    }
}
