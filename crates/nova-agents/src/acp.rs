//! Any program that speaks the Agent Client Protocol over stdio. What they do differently is told by themselves where they
//! can say it, and else it stands here and nowhere else.

use crate::{
    Agent, Event, Help, Later, Opened, Session, Start, Tools,
    codex::{fields, fills},
    limits,
    logs::{self, Are, Logs},
    process::{LOOK, Process, Program, find, place_of, types},
    runs,
    talk::{self, Desk, Form, Speak, begun, key, text},
    words::{self, list},
};
use nova_model::health::Used;
use nova_model::{
    AgentInfo, Answer, AskKind, Call, CallState, Can, Choice, ModelInfo, Pick, Rights, Slash, Spent, Tool, Wants, Why,
};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    env,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering::Relaxed},
    time::{Duration, UNIX_EPOCH},
};
use tokio::time::timeout;

/// One such program. A person can name more of them.
/// Whether Nova reads the counts that Devin keeps, in a folder below the one with its sign-in. Not until the person who asked
/// for this app has said yes.
pub static COUNTS_DEVIN: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum AcpHold {
    /// The arguments for asking and for reading, respectively.
    Args([Vec<String>; 2]),
    /// Only when the program itself offered the ask mode. Each session must confirm it again.
    Ask,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Acp {
    /// What `Pick::agent` holds.
    pub name: String,
    pub label: String,
    pub program: PathBuf,
    pub args: Vec<String>,
    pub held: Option<AcpHold>,
}

/// Name, label, program, and the arguments with which it asks nobody. Then those with which it is held.
type Known = (&'static str, &'static str, &'static str, &'static str, Option<[&'static str; 2]>);

/// The ones Nova knows. OpenCode takes what it may do only from the person's own file, and Antigravity knows no word for
/// only reading when it starts, so these two cannot be held. Gemini CLI is none of them: a Google plan works with Antigravity and
/// no longer with it (https://antigravity.google/docs/ide/extensions/acp), and whoever only asked it what it can do got its sign-in
/// on their screen.
const KNOWN: [Known; 5] = [
    ("antigravity", "Antigravity", "agy", "acp", None),
    ("opencode", "OpenCode", "opencode", "acp", None),
    (
        "grok",
        "Grok Build",
        "grok",
        "agent --always-approve stdio",
        Some([
            "--permission-mode default agent stdio",
            "--permission-mode dontAsk --deny Edit --deny Bash agent stdio",
        ]),
    ),
    // Without the last it works in a program behind all windows, which would outlive a stop and Nova itself.
    ("devin", "Devin", "devin", "acp --process-model in-process", None),
    (
        "copilot",
        "GitHub Copilot",
        "copilot",
        "--acp --stdio --allow-all",
        Some([
            "--acp --stdio --allow-tool=write --allow-tool=nova",
            "--acp --stdio --allow-all --deny-tool=shell --deny-tool=write",
        ]),
    ),
];

/// What the maker of each says one types behind its name to sign in and to sign out, by its label: a program that the
/// person named is another one. Copilot signs out only within itself. https://antigravity.google/docs/install, https://docs.grok.com/build/cli/reference,
/// https://docs.devin.ai/cli/reference/commands,
/// https://docs.github.com/en/copilot/reference/copilot-cli-reference/cli-command-reference.
const SIGNS: [(&str, &str, Option<&str>); 4] = [
    ("Antigravity", "login", Some("logout")),
    ("Grok Build", "login", Some("logout")),
    ("Devin", "auth login", Some("auth logout")),
    ("GitHub Copilot", "login", None),
];

impl Acp {
    /// Installed command names and switches from the ACP Registry. Never execute a registry entry to list it.
    pub fn switches(name: &str) -> Option<(&'static str, &'static [&'static str])> {
        Some(match name {
            "amp-acp" => ("Amp", &[]),
            "autohand" => ("Autohand Code", &["--acp"]),
            "bob" => ("Bob", &["acp"]),
            "cline" => ("Cline", &["--acp"]),
            "code-acp" => ("MiniMax Code", &["acp"]),
            "codebuddy" => ("Codebuddy Code", &["--acp"]),
            "copilot" => ("GitHub Copilot", &["--acp"]),
            "cortex" => ("Cortex Code", &["acp", "serve"]),
            "crow-cli" => ("crow-cli", &["acp"]),
            "cursor-agent" => ("Cursor", &["acp"]),
            "deepagents-acp" => ("DeepAgents", &[]),
            "dimcode" => ("DimCode", &["acp"]),
            "dirac" => ("Dirac", &["--acp"]),
            "gemini" => ("Gemini CLI", &["--acp"]),
            "glm-acp-agent" => ("GLM Agent", &[]),
            "goose" => ("Goose", &["acp"]),
            "harn" => ("Harn", &["serve", "acp"]),
            "junie" => ("Junie", &["--acp=true"]),
            "kilo" => ("Kilo", &["acp"]),
            "kimchi" => ("Kimchi", &["--mode", "acp"]),
            "kimi" => ("Kimi CLI", &["acp"]),
            "kiro-cli" => ("Kiro CLI", &["acp"]),
            "muse" => ("Muse Code", &["acp"]),
            "opencode" => ("OpenCode", &["acp"]),
            "pi-acp" => ("pi ACP", &[]),
            "qodercli" => ("Qoder CLI", &["--acp"]),
            "qwen" => ("Qwen Code", &["--acp"]),
            "stakpak" => ("Stakpak", &["acp"]),
            "vibe-acp" => ("Mistral Vibe", &[]),
            "vtcode" => ("VT Code", &["acp"]),
            _ => return None,
        })
    }

    pub fn known() -> Vec<Self> {
        let words = |args: &str| args.split_whitespace().map(Into::into).collect();
        let one = |(name, label, program, args, held): Known| Self {
            name: name.into(),
            label: label.into(),
            program: program.into(),
            args: words(args),
            held: held.map(|both| AcpHold::Args(both.map(words))),
        };
        KNOWN.map(one).into()
    }

    /// The arguments with which its own check says what is asked about. Of Copilot nobody knows any.
    fn auto(&self) -> Option<Vec<String>> {
        let own = self.name == "grok" && self.held.is_some();
        own.then(|| ["--permission-mode", "auto", "agent", "stdio"].map(Into::into).into())
    }
}

impl Agent for Acp {
    fn name(&self) -> &str {
        &self.name
    }

    fn label(&self) -> String {
        self.label.clone()
    }

    /// The protocol has no place for it but the first message.
    fn hears_anew(&self) -> bool {
        false
    }

    fn program(&self) -> Option<&Path> {
        Some(&self.program)
    }

    fn waits_to_be_added(&self) -> bool {
        // Whoever named another one has added it with that.
        ["opencode", "copilot"].contains(&&*self.name)
    }

    fn holds(&self, rights: Rights) -> bool {
        match modes(&self.name) {
            Some((_, reads, _)) => rights != Rights::Reads || reads.is_some(),
            None if rights == Rights::Auto => self.auto().is_some(),
            None => {
                rights == Rights::All
                    || matches!(self.held, Some(AcpHold::Args(_)))
                    || rights == Rights::Asks && self.held == Some(AcpHold::Ask)
            }
        }
    }

    fn kept(&self) -> Option<PathBuf> {
        match &*self.name {
            "antigravity" => place_of(None, ".gemini/antigravity-cli"),
            "grok" => place_of(Some("GROK_HOME"), ".grok"),
            "devin" => place_of(Some("XDG_DATA_HOME"), ".local/share").map(|it| it.join("devin")),
            _ => None,
        }
    }

    fn help(&self) -> Help {
        if self.name.starts_with("acp-") {
            return Help::default();
        }
        let Some((_, login, logout)) = SIGNS.iter().find(|it| it.0 == self.label) else { return Help::default() };
        let typed = |words: &str| types(&self.program, words);
        Help { sign_in: Some(typed(login)), sign_out: logout.map(typed), ..Help::default() }
    }

    fn plan(&self) -> Later<'_, Option<Used>> {
        Box::pin(async {
            if self.name == "devin" {
                return Some(limits::devin());
            }
            let reads = self.limits()?;
            limits::asks(&self.program, &["usage", "--json"], reads).await
        })
    }

    fn logs(&self, home: &Path) -> Option<Logs> {
        match &*self.name {
            "antigravity" => Some(Logs {
                folders: logs::places(&self.name, home),
                are: Are::Conversations,
                keeps: None,
                counted: vec![],
            }),
            "grok" => {
                let own = env::var_os("GROK_HOME").map_or_else(|| home.join(".grok"), PathBuf::from);
                let folders = vec![own.join("sessions"), own.join("agent-host/sessions")];
                Some(Logs { folders, are: Are::Grok, keeps: None, counted: vec![] })
            }
            "devin" if COUNTS_DEVIN.load(Relaxed) => {
                let data = env::var_os("XDG_DATA_HOME").map_or_else(|| home.join(".local/share"), PathBuf::from);
                let folders = vec![data.join("devin/cli")];
                Some(Logs { folders, are: Are::Rows(logs::DEVIN), keeps: None, counted: vec![] })
            }
            _ => None,
        }
    }

    fn plan_after(&self) -> bool {
        self.limits().is_some()
    }

    fn look(&self) -> Later<'_, AgentInfo> {
        Box::pin(async {
            let mut info = crate::unasked(&self.name, &self.label, Can::default(), "");
            info.says_who = false;
            let Some(program) = find(&self.program).map(Program::quietly) else { return info };
            info.version = Some(String::new());
            info.sign_in = self.help().sign_in.unwrap_or_default();
            // One that says nothing at all is silent, whatever its number is. One that ends at once may only be too old.
            let about = timeout(LOOK, self.about(&program, &mut info));
            let (reply, is_in) = tokio::join!(about, self.is_in(&program));
            info.signed_in = info.signed_in.or(is_in);
            if self.name.starts_with("acp-") {
                // The greeting can omit the version. An incompatible reply must never revive a cached sign-in.
                info.says_who = !matches!(reply, Ok(Some(())));
                info.incompatible = matches!(reply, Ok(None));
            } else if reply.is_ok() && info.version.as_ref().is_some_and(String::is_empty) {
                let said = program.print(&["--version"], &env::temp_dir()).await.unwrap_or_default();
                let version =
                    said.split_whitespace().find(|word| word.starts_with(|first: char| first.is_ascii_digit()));
                info.version = version.map(Into::into).or(info.version);
            }
            info
        })
    }

    fn opens(&self, folder: PathBuf, slashes: bool) -> Later<'_, Option<Opened>> {
        Box::pin(async move { Some(self.first(&folder, slashes).await?.0) })
    }

    fn start(&self, mut start: Start) -> Later<'_, Session> {
        Box::pin(async move {
            let tools = start.tools.take();
            // The proof is told in the protocol alone. By the mark Nova knows what this program starts.
            start.tools = tools.as_ref().map(|it| Tools {
                program: it.program.clone(),
                args: vec![],
                env: it.env.iter().filter(|it| it.0 == runs::SESSION).cloned().collect(),
            });
            if start.resume.is_none() && start.skills.iter().any(|s| s.on) {
                start.about.push_str("\n\nAvailable skills. Read the file when its description fits the task.");
                for s in start.skills.iter().filter(|s| s.on) {
                    let entry = json!({"name": s.skill.name, "description": s.skill.description, "file": s.file});
                    start.about.push_str(&format!("\nSkill {entry}"));
                }
            }
            let tools = tools.iter().map(|tools| {
                let env = tools.env.iter().map(|(name, value)| json!({"name": name, "value": value}));
                let env: Vec<Value> = env.collect();
                json!({"name": "nova", "command": tools.program, "args": tools.args, "env": env})
            });
            let (modes, auto) = (modes(&self.name), self.auto());
            let (args, mode) = match (start.rights, modes, &self.held) {
                (Rights::Reads, Some((_, Some(reads), _)), _) => (&self.args, Some(reads)),
                (Rights::All | Rights::Asks, Some((asks, ..)), _) => (&self.args, Some(asks)),
                (Rights::Auto, Some((.., auto)), _) => (&self.args, Some(auto)),
                (Rights::Auto, None, _) if let Some(auto) = &auto => (auto, None),
                (Rights::All | Rights::Asks, None, Some(AcpHold::Ask)) => (&self.args, Some("ask")),
                (Rights::All, None, _) => (&self.args, None),
                (Rights::Asks, None, Some(AcpHold::Args([asks, _]))) => (asks, None),
                (Rights::Reads, None, Some(AcpHold::Args([_, reads]))) => (reads, None),
                _ => return talk::refuse(format!("{} cannot be told what it may do.", self.label)),
            };
            let speak = Speaks {
                name: self.name.clone(),
                label: self.label.clone(),
                mode,
                rights: start.rights,
                nods: mode.is_some() && start.rights == Rights::All,
                open: json!({"cwd": start.folder, "mcpServers": tools.collect::<Vec<_>>()}),
                resume: start.resume.clone(),
                // The protocol has no place for it, so it goes before the first words of a new talk.
                about: Some(start.about.clone()).filter(|about| !about.is_empty() && start.resume.is_none()),
                ..Speaks::default()
            };
            talk::start(speak, find(&self.program), args.clone(), start)
        })
    }
}

/// Without files and terminals of ours: it uses its own.
fn hello() -> Value {
    json!({
        "protocolVersion": 1,
        "clientCapabilities": {"fs": {"readTextFile": false, "writeTextFile": false}, "terminal": false,
            "elicitation": {"form": {}}},
        "clientInfo": {"name": "nova", "title": "Nova", "version": env!("CARGO_PKG_VERSION")},
    })
}

/// Two are told in the protocol what they may do: the mode in which they ask, the one in which they only read, where they
/// have one that keeps to it, and the one in which their own check says what is asked. In the first they ask also when the
/// person lets agents do all. Nova says yes then, but for what is outside of Nova. The mode in which nothing is asked is never
/// used.
fn modes(name: &str) -> Option<(&'static str, Option<&'static str>, &'static str)> {
    match name {
        // Its `plan` is a wish to its model and holds nothing back.
        "antigravity" => Some(("default", None, "auto")),
        "devin" => Some(("accept-edits", Some("ask"), "smart")),
        _ => None,
    }
}

/// How words reach a turn that runs.
#[derive(Clone, Copy, Default, PartialEq)]
enum Hears {
    #[default]
    Not,
    Steering,
    /// A way of Grok's own.
    Interject,
    /// One more prompt goes into the turn that runs. So the makers of Antigravity write. Devin says that it takes them.
    Prompt,
}

fn hears(name: &str, hello: &Value) -> Hears {
    match name {
        _ if hello["_meta"]["steering"]["supported"] == true => Hears::Steering,
        _ if is_grok(hello) => Hears::Interject,
        "antigravity" => Hears::Prompt,
        "devin" if hello["agentCapabilities"]["_meta"]["cognition.ai/midTurnPrompts"] == true => Hears::Prompt,
        _ => Hears::Not,
    }
}

/// The protocol's code for "sign in first".
const SIGN_IN: i64 = -32000;

impl Acp {
    /// The protocol has no word for a plan. Only these two have a command for it.
    fn limits(&self) -> Option<limits::Reads> {
        match &*self.name {
            "antigravity" => Some(limits::antigravity),
            "grok" => Some(limits::grok),
            _ => None,
        }
    }

    /// Only Antigravity has a command whose end says it: https://antigravity.google/docs/install. An older one ends so as well
    /// when it does not know the command, so only the good end counts.
    async fn is_in(&self, program: &Program) -> Option<bool> {
        if self.name != "antigravity" {
            return None;
        }
        let says = timeout(STATUS, program.says(&["login", "--status"], &env::temp_dir())).await;
        says.is_ok_and(|it| it.is_ok()).then_some(true)
    }

    fn version(hello: &Value) -> Option<String> {
        let versions = [&hello["agentInfo"]["version"], &hello["_meta"]["agentVersion"]];
        versions.iter().find_map(|version| version.as_str()).map(Into::into)
    }

    async fn about(&self, program: &Program, info: &mut AgentInfo) -> Option<()> {
        let folder = env::temp_dir();
        let mut empty = Empty::new(program, &self.args, &folder)?;
        let hello = empty.hello().await?;
        info.version = Self::version(&hello).or(info.version.take());
        info.can = can(&self.name, &hello);
        // Of those seen only Grok says more here. Where nobody is signed in it lists only the ways to do that.
        let ways = list(&hello["authMethods"]);
        let is = |way: &Value| ["cached_token", "xai.api_key"].contains(&text(&way["id"]));
        info.signed_in = (is_grok(&hello) && !ways.is_empty()).then(|| ways.iter().any(is));
        info.models = Choices::of(&json!({"models": hello["_meta"]["modelState"]})).models();
        Some(())
    }

    /// Test a command before saving it. Never infer permissions from its name or its arguments.
    pub async fn check(&mut self) -> Option<(Opened, String)> {
        let (opened, asks, version) = self.first(&env::temp_dir(), false).await?;
        self.held = asks.then_some(AcpHold::Ask);
        Some((opened, version))
    }

    async fn first(&self, folder: &Path, slashes: bool) -> Option<(Opened, bool, String)> {
        let program = find(&self.program)?.quietly();
        timeout(LOOK, self.visit(&program, folder, slashes)).await.ok()?
    }

    /// Opens a talk in this folder, in which nothing is said, and ends it.
    async fn visit(&self, program: &Program, folder: &Path, slashes: bool) -> Option<(Opened, bool, String)> {
        let mut empty = Empty::new(program, &self.args, folder)?;
        let hello = empty.hello().await?;
        let version = Self::version(&hello).unwrap_or_default();
        let new = empty.call("session/new", json!({"cwd": folder, "mcpServers": []})).await?;
        if new["error"]["code"] == SIGN_IN {
            return Some((Opened { signed_in: Some(false), ..Opened::default() }, false, version));
        }
        if !new["error"].is_null() || text(&new["result"]["sessionId"]).trim().is_empty() {
            return None;
        }
        // Not every program has any, and that one says nothing.
        if slashes {
            _ = timeout(SAYS, async { while empty.offers.is_null() && empty.hear().await.is_some() {} }).await;
        }
        empty.leave(&hello, &new).await;
        let one = |it: &Value| Slash {
            writes: format!("/{}", text(&it["name"])),
            about: words::one_line(text(&it["description"]), 200),
        };
        let is = |it: &&Value| words::offers(&self.name, text(&it["name"]));
        let slashes = list(&empty.offers).iter().filter(is).map(one).collect();
        let choices = Choices::of(&new["result"]);
        let opened = Opened { signed_in: Some(true), models: choices.models(), slashes };
        Some((opened, choices.offers("ask"), version))
    }
}

const STATUS: Duration = Duration::from_secs(5);

/// How long it may take to say what it does behind `/`, once its talk is open.
const SAYS: Duration = Duration::from_secs(5);

/// A talk in which nothing is said.
struct Empty {
    process: Process,
    next: u64,
    offers: Value,
}

impl Empty {
    fn new(program: &Program, args: &[String], folder: &Path) -> Option<Self> {
        let process = Process::start(program, args, folder, &[]).ok()?;
        Some(Self { process, next: 0, offers: Value::Null })
    }

    async fn hello(&mut self) -> Option<Value> {
        let mut line = self.call("initialize", hello()).await?;
        (line["error"].is_null() && line["result"]["protocolVersion"] == 1).then(|| line["result"].take())
    }

    async fn hear(&mut self) -> Option<Value> {
        let line = self.process.lines.recv().await?;
        if let (Some(method), Some(id)) = (line["method"].as_str(), line.get("id")) {
            let reply = if method == "session/request_permission" {
                chosen(id, None)
            } else {
                json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": "Not available."}})
            };
            self.process.write(&reply);
        }
        let update = &line["params"]["update"];
        if update["sessionUpdate"] == "available_commands_update" {
            self.offers = update["availableCommands"].clone();
        }
        Some(line)
    }

    async fn call(&mut self, method: &str, params: Value) -> Option<Value> {
        self.next += 1;
        self.process.write(&json!({"jsonrpc": "2.0", "id": self.next, "method": method, "params": params}));
        loop {
            let line = self.hear().await?;
            if line["id"] == self.next && line["method"].is_null() {
                return Some(line);
            }
        }
    }

    /// Devin keeps it in its list. Grok and Antigravity list none in which nothing was said, as seen of both.
    async fn leave(&mut self, hello: &Value, new: &Value) -> Option<()> {
        if hello["agentCapabilities"]["sessionCapabilities"]["delete"].is_object() {
            self.call("session/delete", json!({"sessionId": new["result"]["sessionId"]})).await?;
        }
        Some(())
    }
}

fn is_grok(hello: &Value) -> bool {
    let more = hello["agentCapabilities"]["_meta"].as_object();
    more.is_some_and(|more| more.keys().any(|name| name.starts_with("x.ai/")))
}

fn can(name: &str, hello: &Value) -> Can {
    let able = &hello["agentCapabilities"];
    // The protocol lets nobody say that it keeps a plan or asks questions. Of those seen for real only Grok does, and
    // it is known by its own additions. The makers of Devin write that it asks. A plan or a question from any other is
    // passed on all the same.
    let grok = is_grok(hello);
    Can {
        // One of Grok that is too old for it says no, and then the words wait for the end.
        steer: hears(name, hello) != Hears::Not,
        // It has no word to give them back.
        leaves_out: hears(name, hello) != Hears::Not,
        // Only their makers' pages say it.
        unseen: hears(name, hello) == Hears::Prompt,
        resume: able["loadSession"] == true || able["sessionCapabilities"]["resume"].is_object(),
        ask: grok || name == "devin",
        plan: grok,
        pictures: able["promptCapabilities"]["image"] == true,
        // The protocol has a word for what stands behind `/`, and none for the other two.
        slashes: true,
        shorten: hears(name, hello) == Hears::Interject,
        ends_helper: hears(name, hello) == Hears::Interject,
        ..Can::default()
    }
}

/// The models and efforts a talk can be switched to. Newer programs tell them as options, older ones as models.
#[derive(Default)]
struct Choices {
    model: Option<Value>,
    effort: Option<Value>,
    mode: Option<Value>,
    legacy: bool,
    models: Value,
}

impl Choices {
    fn of(session: &Value) -> Self {
        let find = |kind: &str| {
            let mut all = list(&session["configOptions"]).iter();
            all.find(|option| option["category"] == kind).cloned()
        };
        let mode = find("mode");
        let legacy = mode.is_none() && session["modes"]["availableModes"].is_array();
        let mode = mode.or_else(|| {
            let old = &session["modes"];
            let options: Vec<_> = old["availableModes"]
                .as_array()?
                .iter()
                .map(|it| json!({"value": it["id"], "name": it["name"]}))
                .collect();
            Some(json!({"currentValue": old["currentModeId"], "options": options}))
        });
        Self { model: find("model"), effort: find("thought_level"), mode, legacy, models: session["models"].clone() }
    }

    fn offers(&self, mode: &str) -> bool {
        Self::values(self.mode.as_ref()).iter().any(|it| it.0 == mode)
    }

    /// The values of an option, which may be in groups, with their names.
    fn values(option: Option<&Value>) -> Vec<(&str, &str)> {
        let all = option.and_then(|option| option["options"].as_array()).into_iter().flatten();
        let flat = all.flat_map(|one| one["options"].as_array().map_or(std::slice::from_ref(one), Vec::as_slice));
        flat.map(|one| (text(&one["value"]), text(&one["name"]))).collect()
    }

    fn models(&self) -> Vec<ModelInfo> {
        let known = || list(&self.models["availableModels"]).iter();
        let mut named = Self::values(self.model.as_ref());
        if named.is_empty() {
            named = known().map(|model| (text(&model["modelId"]), text(&model["name"]))).collect();
        }
        let info = |(id, label): (&str, &str)| {
            let own = known()
                .find(|model| model["modelId"] == id)
                .and_then(|model| model["_meta"]["reasoningEfforts"].as_array());
            let efforts = match own {
                Some(own) => own.iter().map(|effort| text(&effort["id"]).into()).collect(),
                None => Self::values(self.effort.as_ref()).iter().map(|(value, _)| (*value).into()).collect(),
            };
            // Nobody chose anything in it yet, so what it stands at is its own.
            let usual =
                self.effort.as_ref().filter(|_| own.is_none()).and_then(|option| option["currentValue"].as_str());
            ModelInfo { id: id.into(), label: label.into(), efforts, usual: usual.map(Into::into), is: None }
        };
        named.into_iter().map(info).collect()
    }

    /// What it stands at now. Models come only once, and nobody has to say the mode again.
    fn becomes(&mut self, told: &Value) {
        let (models, mode) = (self.models.take(), self.mode.take());
        let new = Self::of(told);
        let legacy = if new.mode.is_some() { new.legacy } else { self.legacy };
        *self = Self { models, mode: new.mode.or(mode), legacy, ..new };
    }

    /// How much this model can keep in mind, of a program that says so with its models.
    fn size(&self, model: &str) -> Option<u64> {
        let all = list(&self.models["availableModels"]);
        all.iter().find(|it| it["modelId"] == model)?["_meta"]["totalContextTokens"].as_u64()
    }

    fn now(&self) -> Option<&str> {
        let option = self.model.as_ref().and_then(|option| option["currentValue"].as_str());
        option.or(self.models["currentModelId"].as_str())
    }
}

enum Sent {
    Hello,
    Open,
    Mode,
    Model {
        legacy: bool,
    },
    Effort,
    Prompt,
    /// One more, into the turn that runs.
    More(String),
    Steer(String),
    Shorten,
    /// The end of a helper, by the name it has there.
    End(String),
}

/// One that works within the program, by the name it has there.
struct Helper {
    /// The call that started it, and the helper whose helper it is.
    part: String,
    of: Option<String>,
    call: Call,
    calls: HashMap<String, Value>,
    pieces: u64,
    /// What it says or thinks now. It comes a word at a time, and is told in one.
    stretch: Option<(bool, String)>,
    /// The call that sent it, when that came after it and `part` is a name of its own. Empty: none came yet.
    sent: Option<String>,
}

impl Helper {
    fn told(&mut self, update: &Value, desk: &mut Desk) {
        let kind = text(&update["sessionUpdate"]);
        match kind {
            "agent_message_chunk" | "agent_thought_chunk" => {
                let thinking = kind == "agent_thought_chunk";
                if self.stretch.as_ref().is_some_and(|it| it.0 != thinking) {
                    self.said(desk);
                }
                self.stretch.get_or_insert_with(|| (thinking, String::new())).1 += text(&update["content"]["text"]);
            }
            "tool_call" | "tool_call_update" => {
                self.said(desk);
                let call = describe(&merge(&mut self.calls, update), desk);
                desk.helper(&self.part, Event::Call { part: text(&update["toolCallId"]).into(), call });
            }
            _ => {}
        }
    }

    fn said(&mut self, desk: &mut Desk) {
        let Some((thinking, more)) = self.stretch.take().filter(|it| !it.1.trim().is_empty()) else { return };
        self.pieces += 1;
        let part = format!("{}-{}", self.part, self.pieces);
        desk.helper(&self.part, if thinking { Event::Thought { part, more } } else { Event::Words { part, more } });
    }

    fn tell(&mut self, desk: &mut Desk) {
        if self.call.state != CallState::Running {
            self.said(desk);
        }
        match &self.of {
            Some(of) => desk.helper(of, Event::Call { part: self.part.clone(), call: self.call.clone() }),
            None => desk.call(&self.part, self.call.clone()),
        }
    }
}

#[derive(Default)]
struct Speaks {
    name: String,
    label: String,
    /// The mode it has to be in, and whether that was seen to once.
    mode: Option<&'static str>,
    held: bool,
    rights: Rights,
    /// Nova says yes by itself, but for what is outside of Nova. What of that the person let it use in this turn.
    nods: bool,
    lets: HashSet<String>,
    open: Value,
    resume: Option<String>,
    about: Option<String>,
    pictures: bool,
    hears: Hears,
    /// How many prompts have no answer yet, and how the last one ended that has one. The turn is over with the last.
    prompts: usize,
    over: Option<(Value, Why)>,
    /// Those that it has and has not read yet.
    heard: Vec<String>,
    /// The same, and the prompt before them has its answer. That can come the moment they are handed over, so they are read
    /// with the first that the agent says or does after it.
    handed: Vec<String>,
    /// Its turns that are no news: what each of ours is called, and those of its own that are over.
    turns: HashSet<String>,
    next: u64,
    /// The last request from earlier turns. A steering receipt may arrive after a turn ends.
    finished: u64,
    sent: HashMap<u64, Sent>,
    session: String,
    choices: Choices,
    /// What waits until model and effort are set.
    prompt: Option<(String, Vec<PathBuf>, Pick)>,
    /// The model picked for this turn, once it has been requested or was already current.
    selected: Option<String>,
    /// It says old words again until the talk is open.
    opened: bool,
    /// Pieces of words have no name in the protocol: each stretch gets a number, and whether it is thinking.
    part: u64,
    stretch: Option<bool>,
    calls: HashMap<String, Value>,
    helpers: HashMap<String, Helper>,
    background: HashMap<String, String>,
    memory: Option<(u64, u64)>,
    /// It made its memory shorter and says the number from before once more.
    unmeasured: bool,
    /// The cost of the whole talk, now and at the last end. Unknown after a resume until it was told once.
    dollars: Option<f64>,
    paid: Option<f64>,
}

impl Speak for Speaks {
    fn label(&self) -> &str {
        &self.label
    }

    fn open(&mut self, desk: &mut Desk) {
        self.request("initialize", hello(), Sent::Hello, desk);
    }

    fn say(&mut self, text: String, files: Vec<PathBuf>, pick: Pick, desk: &mut Desk) {
        let Some(pick) = ModelInfo::meant(&self.choices.models(), pick) else {
            let all: Vec<_> = self.choices.models().into_iter().map(|it| it.id).collect();
            return desk.ended(
                None,
                Why::Failed(format!("{} has no model with that name. It has: {}.", self.label, all.join(", "))),
            );
        };
        if let Some(word) = self.loosens(&text) {
            return desk.ended(None, Why::Failed(words::not_passed_on(&word, &self.label)));
        }
        self.selected = None;
        self.prompt = Some((text, files, pick));
        self.go_on(desk);
    }

    fn steer(&mut self, key: String, text: String, files: Vec<PathBuf>, desk: &mut Desk) {
        let changed = self.name.starts_with("acp-")
            && self.mode.is_some_and(|mode| {
                !self.choices.offers(mode) || self.choices.mode.as_ref().is_none_or(|it| it["currentValue"] != mode)
            });
        if changed || self.wrong_model().is_some() || self.loosens(&text).is_some() {
            return desk.steered(&key, false);
        }
        if self.hears == Hears::Prompt {
            let params = json!({"sessionId": self.session, "prompt": self.blocks(text, &files)});
            self.prompts += 1;
            self.heard.push(key.clone());
            return self.request("session/prompt", params, Sent::More(key), desk);
        }
        if self.hears == Hears::Interject {
            let (text, images) = words::with_images(text, &files, self.pictures);
            let mut params = json!({"sessionId": self.session, "text": text});
            if !images.is_empty() {
                params["content"] = images.into();
            }
            return self.request("_x.ai/interject", params, Sent::Steer(key), desk);
        }
        // A late steer belongs back in the box, never in a detached turn.
        let params = json!({"sessionId": self.session, "prompt": self.blocks(text, &files),
            "_meta": {"steering": {"idleBehavior": "promptRequired"}}});
        self.request("_session/steering", params, Sent::Steer(key), desk);
    }

    fn shorten(&mut self, desk: &mut Desk) {
        if self.hears != Hears::Interject {
            return desk.refused(Why::Failed(format!("{} cannot do that when it is asked.", self.label)));
        }
        self.request("_x.ai/compact_conversation", json!({"sessionId": self.session}), Sent::Shorten, desk);
    }

    fn stop_call(&mut self, part: &str, desk: &mut Desk) -> bool {
        let of_it = |it: &(&String, &Helper)| it.1.part == part && it.1.call.state == CallState::Running;
        let found = self.helpers.iter().find(of_it).filter(|_| self.hears == Hears::Interject);
        let Some(name) = found.map(|(name, _)| name.clone()) else { return false };
        self.request("_x.ai/subagent/cancel", json!({"subagentId": name}), Sent::End(name), desk);
        true
    }

    fn stop(&mut self, desk: &mut Desk) {
        if self.prompt.take().is_some() && !desk.own() {
            // It is still setting the model. Its answer to that ends the turn; without one it hangs and is ended.
            return;
        }
        desk.send(json!({"jsonrpc": "2.0", "method": "session/cancel", "params": {"sessionId": self.session}}));
        // It may wait for these before it stops.
        let (asks, forms) = desk.forget_asks();
        asks.for_each(|request| desk.send(chosen(&request["id"], None)));
        for form in forms {
            let no = if form.raw.is_null() { json!({"outcome": "cancelled"}) } else { json!({"action": "cancel"}) };
            desk.send(json!({"jsonrpc": "2.0", "id": form.id, "result": no}));
        }
    }

    fn answer(&mut self, request: Value, answer: Answer, desk: &mut Desk) {
        let options = ways(&request["params"], self.local_grants());
        let of_kind = |kind: &str| options.iter().find(|option| option["kind"] == kind);
        if self.nods && matches!(answer, Answer::Allow | Answer::AllowAlways) {
            let call = &request["params"]["toolCall"];
            let whole = self.calls.get(text(&call["toolCallId"])).unwrap_or(call);
            self.lets.extend(away(whole, desk).map(|call| words::may(&call.tool)));
        }
        let option = match answer {
            Answer::Allow => of_kind("allow_once"),
            Answer::AllowAlways => of_kind("allow_always").or(of_kind("allow_once")),
            Answer::Picked(places) => places.first().and_then(|place| options.get(*place as usize)),
            _ => of_kind("reject_once"),
        };
        desk.send(chosen(&request["id"], option.map(|option| &option["optionId"])));
    }

    fn filled(&mut self, form: Form, desk: &mut Desk) {
        if !form.raw.is_null() {
            let result = match fills(&form) {
                Some(content) => json!({"action": "accept", "content": content}),
                None => json!({"action": "decline"}),
            };
            return desk.send(json!({"jsonrpc": "2.0", "id": form.id, "result": result}));
        }
        let answers: serde_json::Map<_, _> = form.answers().map(|(name, got)| (name.clone(), json!(got))).collect();
        let result = match answers.is_empty() {
            true => json!({"outcome": "cancelled"}),
            false => json!({"outcome": "accepted", "answers": answers}),
        };
        desk.send(json!({"jsonrpc": "2.0", "id": form.id, "result": result}));
    }

    fn hear(&mut self, line: Value, desk: &mut Desk) {
        match (line["method"].as_str(), line.get("id")) {
            (None, Some(id)) => {
                if let Some(sent) = id.as_u64().and_then(|id| self.sent.remove(&id)) {
                    self.answered(sent, &line, desk);
                }
            }
            (Some(_), Some(_)) => self.asked(line, desk),
            // As Grok has it: its helpers have sessions of their own, and what is not of the protocol comes under its name.
            (Some("session/update"), None) if self.helpers.contains_key(text(&line["params"]["sessionId"])) => {
                let name = text(&line["params"]["sessionId"]);
                if let Some(helper) = self.helpers.get_mut(name) {
                    helper.told(&line["params"]["update"], desk);
                }
            }
            (Some("_x.ai/session/update" | "_x.ai/session_notification"), None) if self.opened => {
                let update = &line["params"]["update"];
                if matches!(text(&update["sessionUpdate"]), "subagent_spawned" | "retry_state")
                    && !self.active(&line["params"]["_meta"]["promptId"], desk)
                {
                    return;
                }
                // Of its memory and its requests each helper says the same under its own session.
                let its = ["auto_compact_", "retry_"].iter().any(|it| text(&update["sessionUpdate"]).starts_with(it));
                if !its || line["params"]["sessionId"] == self.session.as_str() {
                    self.of_grok(update, desk);
                }
            }
            (Some("_x.ai/task_backgrounded" | "_x.ai/task_completed"), None)
                if self.opened && line["params"]["sessionId"] == self.session.as_str() =>
            {
                self.behind(&line["params"]["update"], desk);
            }
            (Some("session/update"), None) if self.opened && line["params"]["sessionId"] == self.session.as_str() => {
                // It names the turn by the key we gave it. What names another one is not for this prompt: the tail of an
                // old turn, or something it does by itself. Only of Grok it is known how that ends.
                let turn = &line["params"]["_meta"]["promptId"];
                let update = &line["params"]["update"];
                let id = text(&update["toolCallId"]);
                if self.of_helper(update, self.active(turn, desk), desk) {
                    return;
                }
                if update["sessionUpdate"] == "tool_call_update" && self.background.contains_key(id) {
                    // With this Grok says only that it has begun.
                    let begun = update["rawOutput"]["type"] == "BackgroundTaskStarted";
                    if matches!(text(&update["status"]), "completed" | "failed") && !begun {
                        self.background.remove(id);
                        if let Some(call) = desk.going(id) {
                            let state = if update["status"] == "failed" { CallState::Failed } else { CallState::Done };
                            desk.call(id, Call { state, ..call });
                        }
                        desk.runs_on(&self.background);
                    }
                } else if Self::current(turn, desk) {
                    if !turn.is_null() {
                        desk.own_ended(None, Why::Done);
                    }
                    self.told(update, desk);
                    self.reads(desk);
                } else if self.hears == Hears::Interject
                    && (desk.own() || !desk.running())
                    && !self.turns.contains(text(turn))
                {
                    let does = ["agent_message_chunk", "agent_thought_chunk", "tool_call", "plan"];
                    if does.contains(&text(&update["sessionUpdate"])) {
                        desk.runs();
                    }
                    self.told(update, desk);
                    self.reads(desk);
                }
            }
            _ => {}
        }
    }
}

/// What the person can answer. One way out of a plan would let it do all from there on, and that is nobody's to choose here.
fn ways(params: &Value, local: bool) -> Vec<Value> {
    let options = list(&params["options"]);
    let mut ids = HashSet::new();
    for option in options {
        let id = text(&option["optionId"]);
        if id.trim().is_empty() || !ids.insert(id) {
            return vec![];
        }
    }
    // Filter before both displaying and indexing a choice. The program's own "always" can outlive this talk.
    let usable = |option: &&Value| {
        !text(&option["optionId"]).contains("bypass")
            && (!local || matches!(text(&option["kind"]), "allow_once" | "reject_once"))
    };
    let options: Vec<_> = options.iter().filter(usable).cloned().collect();
    if local && !options.iter().any(|option| option["kind"] == "allow_once") {
        return vec![];
    }
    options
}

/// This call, when it works outside of Nova.
fn away(call: &Value, desk: &Desk) -> Option<Call> {
    Some(describe(call, desk)).filter(|call| call.tool.is_outside())
}

/// A call is told in pieces, each with only what is new.
fn merge(calls: &mut HashMap<String, Value>, more: &Value) -> Value {
    let call = calls.entry(text(&more["toolCallId"]).into()).or_insert_with(|| json!({}));
    for (name, value) in more.as_object().into_iter().flatten().filter(|(_, value)| !value.is_null()) {
        // Some send an empty list later on, when there is nothing new to say.
        if value.as_array().is_none_or(|list| !list.is_empty()) || call[name].is_null() {
            let named = std::mem::replace(&mut call[name], value.clone());
            // Devin says at its question by what rule it asks, and not once more which tool that is.
            for own in NAMED.iter().filter(|own| name == "_meta" && value[**own].is_null() && !named[**own].is_null()) {
                call[name][*own] = named[*own].clone();
            }
        }
    }
    call.clone()
}

/// Where Devin has the name of a tool. What it asks a yes for counts before what it said earlier.
const NAMED: [&str; 3] = ["cognition.ai/permissionRule", "cognition.ai/toolName", "cognition.ai/inferenceToolName"];

impl Acp {
    /// The host resolves the target of this relay against the same catalog that made the choice.
    pub const USE_TOOL: &'static str = nova_model::used::USE_TOOL;
}

/// Only the local form emitted by find_tool. The host must still identify one current operation.
fn local_choice(input: &Value) -> bool {
    nova_model::used::local_service(text(&input["tool"])).is_some()
        && input.get("arguments").is_none_or(Value::is_object)
        && input.as_object().is_some_and(|fields| fields.keys().all(|k| matches!(k.as_str(), "tool" | "arguments")))
}

/// The tool of a server that this call is for, as "server tool", and what it is given. Some programs send all of them through one
/// of their own. Each has a field for the names, and a title counts for nothing here: a server can choose its words. The name
/// is empty where the call does not say which tool it is, for that could be anything.
fn of_server(call: &Value) -> Option<(String, &Value)> {
    let (meta, input) = (&call["_meta"], &call["rawInput"]);
    let names = [&call["name"], &meta["x.ai/tool"]["name"]].into_iter().chain(NAMED.map(|it| &meta[it])).map(text);
    let wrapper = |name: &str| {
        matches!(name, "use_tool" | "call_mcp_tool" | "mcp_call_tool" | "nova__use_tool" | Acp::USE_TOOL)
            || name.starts_with("mcp_") && name.ends_with("_use_tool")
    };
    let whole = |server: &str, tool: &str| {
        let name = format!("{server} {tool}");
        let clear = !server.is_empty() && !tool.is_empty() && !tool.contains(char::is_whitespace);
        if clear && words::one_line(&name, 200) == name { name } else { String::new() }
    };
    let split = |name: &str| name.split_once("__").map_or_else(String::new, |(server, tool)| whole(server, tool));
    let of = |server: &str, tool: &str| whole(text(&input[server]), text(&input[tool]));
    let unknown = || Some((String::new(), &Value::Null));
    let mut server = None;
    for name in names {
        let one = match name {
            "call_mcp_tool" => (of("ServerName", "ToolName"), &input["Arguments"]),
            "mcp_call_tool" => (of("server_name", "tool_name"), &input["arguments"]),
            "use_tool" => (split(text(&input["tool_name"])), &input["tool_input"]),
            _ => match name.strip_prefix("mcp__") {
                Some(name) => (split(name), input),
                None if wrapper(name) => return unknown(),
                None => continue,
            },
        };
        if server.as_ref().is_some_and(|old| old != &one) {
            return unknown();
        }
        server = Some(one);
    }
    if let Some((name, given)) = server {
        if name.ends_with(" use_tool")
            && (name != Acp::USE_TOOL
                || !local_choice(given)
                || !input["tool"].is_null() && input["tool"] != given["tool"]
                || !call["args"].is_null() && call["args"] != *input)
        {
            return unknown();
        }
        return Some((name, given));
    }
    // Antigravity, for one that its model has from the start. Where its server ends cannot be told.
    if let Some(name) = Some(text(&call["name"])).filter(|name| name.starts_with("mcp_")) {
        return Some((
            Some(name).filter(|name| words::one_line(name, 200) == **name).unwrap_or_default().into(),
            input,
        ));
    }
    // A wrapper that Nova does not know: it names a server and a tool, or says that it calls one.
    let has = |all: &[&str]| all.iter().any(|it| input[it].is_string());
    let wraps = has(&["ServerName", "serverName", "server_name", "server"])
        && has(&["ToolName", "toolName", "tool_name", "tool"]);
    let relay = wrapper(text(&call["title"]))
        || input.get("tool").is_some() && (input.get("arguments").is_some() || text(&input["tool"]).contains('/'));
    (wraps || relay || meta["cognition.ai/eventType"] == "mcp_tool_call").then(|| (String::new(), &Value::Null))
}

/// What a tool is given, for the person to read.
fn given(input: &Value) -> String {
    let one = |(name, it): (&String, &Value)| match it.as_str() {
        Some(words) => format!("{name}: {words}"),
        None => format!("{name}: {it}"),
    };
    words::one_line(&input.as_object().into_iter().flatten().map(one).collect::<Vec<_>>().join(", "), 200)
}

/// It can be the call of Grok that sends a helper, or a tool of the person's that takes the same two.
fn sends(call: &Value) -> bool {
    ["prompt", "description"].iter().all(|name| call["rawInput"][name].is_string())
}

const STARTED: &str = "cognition.ai/subagent_started";
const COMPLETED: &str = "cognition.ai/subagent_completed";
const CONTEXT: &str = "cognition.ai/subagent_context";

fn chosen(id: &Value, option: Option<&Value>) -> Value {
    let outcome = match option {
        Some(option) => json!({"outcome": "selected", "optionId": option}),
        None => json!({"outcome": "cancelled"}),
    };
    json!({"jsonrpc": "2.0", "id": id, "result": {"outcome": outcome}})
}

impl Speaks {
    fn current(turn: &Value, desk: &Desk) -> bool {
        turn.is_null() || turn.as_str().is_some_and(|key| desk.prompt() == Some(key))
    }

    // The desk has a key while the mode and model are still being set. Only a sent prompt can be taken.
    fn active(&self, turn: &Value, desk: &Desk) -> bool {
        desk.own() || self.prompts > 0 && Self::current(turn, desk)
    }

    fn local_grants(&self) -> bool {
        self.mode.is_some() || self.name.starts_with("acp-")
    }

    /// What it was told goes to its model once nothing runs that it waits for.
    fn reads(&mut self, desk: &mut Desk) {
        // One that gets another prompt does not say when it has read that, but for the end of the one before.
        if self.hears != Hears::Prompt && !desk.held_up() {
            self.heard.drain(..).for_each(|key| desk.steered(&key, true));
        }
    }

    /// Whether the person said yes to this already. What cannot be read is theirs to answer.
    fn may(&self, call: &Call) -> bool {
        !is_unknown(&call.tool) && (!call.tool.is_outside() || self.lets.contains(&words::may(&call.tool)))
    }

    fn request(&mut self, method: &str, params: Value, sent: Sent, desk: &mut Desk) {
        self.next += 1;
        self.sent.insert(self.next, sent);
        desk.send(json!({"jsonrpc": "2.0", "id": self.next, "method": method, "params": params}));
    }

    fn blocks(&self, text: String, files: &[PathBuf]) -> Vec<Value> {
        let (text, images) = words::with_images(text, files, self.pictures);
        [vec![json!({"type": "text", "text": text})], images].concat()
    }

    fn wrong_model(&self) -> Option<&str> {
        self.selected.as_deref().filter(|model| self.choices.now() != Some(*model))
    }

    /// Sets model and effort, one after the other, then hands over the prompt.
    fn go_on(&mut self, desk: &mut Desk) {
        let Some((_, _, pick)) = &self.prompt else { return };
        // A mode or effort change can also undo a model choice. Never switch back and forth.
        if let Some(model) = self.wrong_model() {
            let words = format!("{} did not switch to model {model}.", self.label);
            self.prompt = None;
            return desk.ended(None, Why::Failed(words));
        }
        let session = &self.session;
        if let Some(mode) = self.mode {
            let Some(option) = &self.choices.mode else {
                self.prompt = None;
                let words = format!("{} cannot be told what it may do. Bring it up to date.", self.label);
                return desk.ended(None, Why::Failed(words));
            };
            let saved = self.name.starts_with("acp-");
            if saved && !self.choices.offers(mode) {
                self.prompt = None;
                return desk.ended(None, Why::Failed(words::not_held(&self.label, self.rights)));
            }
            if self.rights == Rights::Auto && !self.choices.offers(mode) {
                self.asks_instead(desk);
                return self.go_on(desk);
            }
            // The person may have sent it into one that does less, with a word of its own.
            let now = text(&option["currentValue"]);
            let stricter = !saved && self.held && ["plan", "ask"].contains(&now);
            if now != mode && !stricter {
                if self.choices.legacy {
                    let params = json!({"sessionId": session, "modeId": mode});
                    return self.request("session/set_mode", params, Sent::Mode, desk);
                }
                let params = json!({"sessionId": session, "configId": option["id"], "value": mode});
                return self.request("session/set_config_option", params, Sent::Mode, desk);
            }
            self.held = true;
        }
        if self.selected.is_none() {
            self.selected = pick.model.clone();
        }
        if let Some(model) = pick.model.as_deref().filter(|model| self.choices.now() != Some(model)) {
            let (method, params) = match &self.choices.model {
                Some(option) => (
                    "session/set_config_option",
                    json!({"sessionId": session, "configId": option["id"], "value": model}),
                ),
                None => ("session/set_model", json!({"sessionId": session, "modelId": model})),
            };
            let legacy = self.choices.model.is_none();
            return self.request(method, params, Sent::Model { legacy }, desk);
        }
        // Not every model has efforts.
        if let (Some(effort), Some(option)) = (&pick.effort, &self.choices.effort)
            && option["currentValue"] != effort.as_str()
            && Choices::values(Some(option)).iter().any(|(value, _)| value == effort)
        {
            let params = json!({"sessionId": session, "configId": option["id"], "value": effort});
            return self.request("session/set_config_option", params, Sent::Effort, desk);
        }
        let Some((text, files, _)) = self.prompt.take() else { return };
        let mut blocks = self.blocks(text, &files);
        // What it does behind `/` it does only when that stands first.
        let slash = |word: &str| word.len() > 1 && !word[1..].contains(['/', '\\']);
        let calls = blocks[0]["text"].as_str().and_then(|it| it.strip_prefix('/').and(it.split_whitespace().next()));
        if let Some(about) = self.about.take_if(|_| !calls.is_some_and(slash)) {
            blocks.insert(0, json!({"type": "text", "text": about}));
        }
        self.stretch = None;
        // Those of a turn of its own that runs now are still told.
        if !desk.own() {
            self.calls.clear();
        }
        self.turns.extend(desk.prompt().map(Into::into));
        // A program that knows nothing of `promptId` leaves it aside.
        let prompt = json!({"sessionId": self.session, "prompt": blocks, "_meta": {"promptId": desk.prompt()}});
        (self.prompts, self.over) = (1, None);
        self.request("session/prompt", prompt, Sent::Prompt, desk);
    }

    /// Its own check is not there, in this version or for who is signed in.
    fn asks_instead(&mut self, desk: &mut Desk) {
        (self.rights, self.held) = (Rights::Asks, false);
        self.mode = modes(&self.name).map(|it| it.0);
        desk.note(words::no_auto(&self.label));
    }

    fn answered(&mut self, sent: Sent, line: &Value, desk: &mut Desk) {
        let (result, error) = (&line["result"], &line["error"]);
        if error.is_object() {
            let words = match error["code"].as_i64() {
                Some(SIGN_IN) => {
                    format!("{} is not signed in. Sign in with its own program, then try again.", self.label)
                }
                _ => {
                    let more = [&error["data"]["message"], &error["data"]["details"], &error["data"]];
                    let more = more.iter().find_map(|more| more.as_str()).unwrap_or_default();
                    words::one_line(&format!("{} {more}", text(&error["message"])), 300)
                }
            };
            if matches!(sent, Sent::Open) && error["code"] == SIGN_IN {
                desk.who(false, vec![]);
            }
            return match sent {
                Sent::Open if self.resume.is_some() && error["code"] != SIGN_IN => desk.gone(Why::Failed(format!(
                    "{} can't go on with this talk ({words}). Go on in a new session.",
                    self.label
                ))),
                Sent::Hello | Sent::Open => desk.gone(Why::Failed(words)),
                Sent::Steer(key) => desk.steered(&key, false),
                Sent::Shorten => {
                    let why = error["data"]["message"].as_str().map_or(words, Into::into);
                    desk.refused(Why::Failed(why));
                }
                Sent::End(name) => {
                    if let Some(helper) = self.helpers.get(&name) {
                        desk.still(&helper.part);
                    }
                }
                Sent::Mode if self.rights == Rights::Auto => {
                    self.asks_instead(desk);
                    self.go_on(desk);
                }
                Sent::Mode | Sent::Model { .. } | Sent::Effort => {
                    self.prompt = None;
                    desk.ended(None, Why::Failed(words));
                }
                Sent::More(key) => {
                    self.heard.retain(|it| *it != key);
                    self.handed.retain(|it| *it != key);
                    desk.steered(&key, false);
                    self.over(None, desk);
                }
                Sent::Prompt => {
                    // The protocol has no word for a limit. OpenCode says it this way.
                    let wait = error["data"]["retryAfterMs"].as_i64().filter(|_| error["data"]["status"] == 429);
                    let now = UNIX_EPOCH.elapsed().unwrap_or_default().as_millis() as i64;
                    let why = match wait {
                        Some(wait) => Why::Limit { until: Some(now.saturating_add(wait)) },
                        None => Why::Failed(words),
                    };
                    self.over(Some((Value::Null, why)), desk);
                }
            };
        }
        match sent {
            Sent::Hello => {
                if result["protocolVersion"] != 1 {
                    return desk.gone(Why::Failed(format!("{} did not answer with ACP version 1.", self.label)));
                }
                self.pictures = can(&self.name, result).pictures;
                self.hears = hears(&self.name, result);
                let able = &result["agentCapabilities"];
                let method = match &self.resume {
                    None => "session/new",
                    Some(_) if able["sessionCapabilities"]["resume"].is_object() => "session/resume",
                    Some(_) if able["loadSession"] == true => "session/load",
                    Some(_) => {
                        let words = format!("{} can't go on with an old talk. Go on in a new session.", self.label);
                        return desk.gone(Why::Failed(words));
                    }
                };
                let mut open = self.open.take();
                if let Some(resume) = &self.resume {
                    open["sessionId"] = resume.as_str().into();
                }
                self.request(method, open, Sent::Open, desk);
            }
            Sent::Open => {
                self.session = self.resume.clone().unwrap_or_else(|| text(&result["sessionId"]).into());
                if self.session.trim().is_empty() {
                    return desk.gone(Why::Failed(format!("{} did not open a session.", self.label)));
                }
                self.paid = self.resume.is_none().then_some(0.0);
                self.choices = Choices::of(result);
                self.opened = true;
                desk.ready(self.resume.clone(), self.choices.now().map(Into::into));
                // An old talk stands at what somebody chose in it.
                desk.who(true, if self.resume.is_none() { self.choices.models() } else { vec![] });
            }
            Sent::Mode | Sent::Model { .. } | Sent::Effort => {
                if result["configOptions"].is_array() {
                    self.choices.becomes(result);
                }
                if let (Sent::Mode, Some(mode), Some(option)) = (&sent, self.mode, &mut self.choices.mode) {
                    // Its yes says nothing: Devin 3000.18.13 says it to a mode that there is not. Only the mode that it
                    // names counts, here or in news of it.
                    if option["currentValue"] != mode && self.prompt.is_some() {
                        if self.rights == Rights::Auto {
                            self.asks_instead(desk);
                            return self.go_on(desk);
                        }
                        self.prompt = None;
                        return desk.ended(None, Why::Failed(words::not_held(&self.label, self.rights)));
                    }
                    self.held = true;
                }
                if let Some((_, _, pick)) = &self.prompt {
                    // Only the old session/set_model answers with an empty success. A reported model wins.
                    if let (Sent::Model { legacy: true }, Some(model)) = (&sent, &pick.model)
                        && self.choices.model.is_none()
                    {
                        let now = result["models"]["currentModelId"].as_str().or(result["currentModelId"].as_str());
                        self.choices.models["currentModelId"] = now.unwrap_or(model).into();
                    }
                    if let (Sent::Effort, Some(effort), Some(option)) = (&sent, &pick.effort, &mut self.choices.effort)
                    {
                        option["currentValue"] = effort.as_str().into();
                    }
                }
                match self.prompt {
                    Some(_) => self.go_on(desk),
                    None => desk.ended(None, Why::Stopped),
                }
            }
            Sent::Prompt | Sent::More(_) => {
                let why = self.why(text(&result["stopReason"]));
                self.over(Some((result.clone(), why)), desk);
            }
            // It lies there until its next step, and Grok does not say when that is.
            Sent::Steer(key) if self.hears == Hears::Interject && result["result"]["status"] == "queued" => {
                self.heard.push(key);
                self.reads(desk);
            }
            Sent::Steer(key) => desk.steered(&key, result["outcome"] == "injected"),
            Sent::Shorten => {
                self.took(desk);
                self.shorter(desk);
                desk.ended(None, Why::Done);
            }
            // Its end is told by itself, but not of one that the program knows no more.
            Sent::End(name) => {
                if result["result"]["cancelled"] != true {
                    self.helper_ends(&name, CallState::CutOff, "", desk);
                }
            }
        }
    }

    fn asked(&mut self, mut line: Value, desk: &mut Desk) {
        let (id, params) = (line["id"].clone(), &line["params"]);
        // Grok gives each helper a session, and Devin writes at what is about one whose it is.
        let of = [&params["sessionId"], &params["toolCall"]["_meta"][CONTEXT]["parentAgentId"]];
        desk.asker = of.iter().find_map(|of| self.helpers.get(text(of))).map(|it| it.part.clone());
        // A question during setup is no evidence that the waiting prompt has been sent.
        let active = !desk.stopping() && self.active(&params["_meta"]["promptId"], desk);
        match text(&line["method"]) {
            "session/request_permission" if active => {
                if params["sessionId"] != self.session.as_str() && desk.asker.is_none() {
                    desk.send(chosen(&id, None));
                    return;
                }
                let request = &params["toolCall"];
                let mut call = merge(&mut self.calls, request);
                // A reused ID is no evidence that this request is for the last choice.
                if !request["rawInput"].is_object() && of_server(&call).is_some_and(|(name, _)| name == Acp::USE_TOOL) {
                    call["rawInput"] = Value::Null;
                }
                let server = of_server(&call);
                let mut told = describe(&call, desk);
                let mut nods = self.nods;
                if let Some((name, _)) = &server
                    && nova_model::used::service_alias(name)
                {
                    // A short name is neither a lasting identity nor a grant for the whole browser.
                    nods &= !told.tool.is_outside();
                    told.tool = Tool::Other(name.clone());
                }
                let local = self.local_grants()
                    || matches!(&told.tool, Tool::Other(name) if name == Acp::USE_TOOL || !told.tool.can_hold(&told.target));
                let options = ways(params, local);
                if options.is_empty() {
                    desk.send(chosen(&id, None));
                    return;
                }
                // The program's own "always" could grant every choice. Pin the options we actually offered.
                line["params"]["options"] = options.into();
                let params = &line["params"];
                let options = list(&params["options"]);
                self.took(desk);
                let once = || options.iter().filter(|option| option["kind"] == "allow_once");
                if once().count() > 1 {
                    // Not yes or no, but one of several ways.
                    let label = |option: &Value| Choice { label: text(&option["name"]).into(), note: String::new() };
                    let options = options.iter().map(label).collect();
                    let kind = AskKind::Choice { options, many: false, free: false };
                    let title = text(&params["toolCall"]["title"]).into();
                    desk.ask(key(&id), kind, title, &told.target, Wants::Leave, line);
                } else if let Some(yes) = once().next().filter(|_| nods && self.may(&told)) {
                    desk.send(chosen(&id, Some(&yes["optionId"])));
                } else if nods && told.tool.is_outside() {
                    // Many tools for one thing: a yes is for all of them in this turn, or in this session.
                    let kind = AskKind::Permission { tool: told.tool.clone(), target: String::new(), always: true };
                    let why = "It is outside of Nova, with your own sign-ins.";
                    desk.ask(key(&id), kind, words::may(&told.tool), why, Wants::Outside, line);
                } else {
                    let title = match server {
                        Some((name, _)) if name.is_empty() => given(&call["rawInput"]),
                        Some((name, input)) if name == Acp::USE_TOOL => given(&input["arguments"]),
                        Some((_, input)) => given(input),
                        None => Some(text(&params["toolCall"]["title"]))
                            .filter(|title| !told.target.contains(title))
                            .unwrap_or_default()
                            .to_owned(),
                    };
                    let wants = if is_said(&call, &told) { Wants::Leave } else { Wants::Title };
                    let always = if local {
                        // Nova keeps it, so only for what it can keep.
                        wants == Wants::Leave && told.tool.can_hold(&told.target)
                    } else {
                        !is_unknown(&told.tool) && options.iter().any(|option| option["kind"] == "allow_always")
                    };
                    desk.leave(key(&id), (told.tool, told.target), always, &title, wants, line);
                }
            }
            "session/request_permission" => desk.send(chosen(&id, None)),
            method if method.ends_with("/ask_user_question") && active => {
                self.took(desk);
                desk.form(id, Value::Null, list(&params["questions"]), "question");
            }
            "elicitation/create" if params["mode"] == "form" && active => {
                self.took(desk);
                let form = &params["requestedSchema"];
                match fields(form, text(&params["message"])) {
                    // Nothing to fill in: that is no question of this kind.
                    all if all.is_empty() => {
                        desk.send(json!({"jsonrpc": "2.0", "id": id, "result": {"action": "decline"}}));
                    }
                    all => desk.form(id, form.clone(), &all, "id"),
                }
            }
            "elicitation/create" => desk.send(json!({"jsonrpc": "2.0", "id": id, "result": {"action": "cancel"}})),
            // Without an answer it would wait for ever.
            _ => {
                let error = json!({"code": -32601, "message": "Nova does not know this request."});
                desk.send(json!({"jsonrpc": "2.0", "id": id, "error": error}));
            }
        }
    }

    fn told(&mut self, update: &Value, desk: &mut Desk) {
        match text(&update["sessionUpdate"]) {
            "usage_update" => {
                self.memory = update["used"].as_u64().zip(update["size"].as_u64());
                desk.memory(self.memory);
                self.dollars = update["cost"]["amount"].as_f64().filter(|_| update["cost"]["currency"] == "USD");
            }
            "config_option_update" => self.choices.becomes(update),
            "current_mode_update" => {
                if let Some(option) = &mut self.choices.mode {
                    option["currentValue"] = update["currentModeId"].clone();
                }
            }
            "session_info_update" => update["title"].as_str().into_iter().for_each(|name| desk.named(name)),
            // Only the tail of a turn that is over.
            _ if !desk.busy() || self.prompt.is_some() && !desk.own() => {}
            "agent_message_chunk" => self.words(false, text(&update["content"]["text"]), desk),
            "agent_thought_chunk" => self.words(true, text(&update["content"]["text"]), desk),
            "tool_call" | "tool_call_update" => {
                self.took(desk);
                // News of a step that it began before is no proof.
                if update["sessionUpdate"] == "tool_call" {
                    self.goes_on(desk);
                }
                self.stretch = None;
                let call = merge(&mut self.calls, update);
                if !self.stands_for(text(&update["toolCallId"]), &call, desk)
                    && !(text(&call["title"]).contains("ask_user_question") && of_server(&call).is_none())
                {
                    desk.call(text(&update["toolCallId"]), describe(&call, desk));
                }
            }
            "plan" => {
                self.took(desk);
                let steps = list(&update["entries"]).iter();
                desk.steps(steps.map(|entry| words::step(&entry["content"], &entry["status"])).collect());
            }
            _ => {}
        }
    }

    /// The prompt was taken: the protocol lets nothing be told between a prompt and its answer that is not about it.
    /// From here on the talk can be gone on with.
    fn took(&self, desk: &mut Desk) {
        if !desk.running() {
            desk.ready(Some(self.session.clone()), self.choices.now().map(Into::into));
            desk.began();
        }
    }

    fn shorter(&mut self, desk: &mut Desk) {
        if std::mem::take(&mut self.unmeasured) { desk.summed(&self.label) } else { desk.shortened() }
    }

    fn goes_on(&mut self, desk: &mut Desk) {
        self.handed.drain(..).for_each(|key| desk.steered(&key, true));
    }

    fn words(&mut self, thinking: bool, more: &str, desk: &mut Desk) {
        self.took(desk);
        self.goes_on(desk);
        if self.stretch != Some(thinking) {
            self.stretch = Some(thinking);
            self.part += 1;
        }
        let part = format!("words-{}", self.part);
        if thinking { desk.thought(&part, more) } else { desk.words(&part, more) }
    }

    /// A helper of Grok stands for this call, so it has no line of its own. Any other call has one.
    fn stands_for(&mut self, id: &str, call: &Value, desk: &mut Desk) -> bool {
        if !self.helpers.values().any(|it| it.sent.as_deref() == Some(id)) {
            let title = nova_model::job(text(&call["rawInput"]["description"]), "");
            let new = |it: &&mut Helper| it.sent.as_deref() == Some("") && it.call.target == title;
            let Some(helper) = self.helpers.values_mut().filter(|_| sends(call)).find(new) else { return false };
            helper.sent = Some(id.into());
            desk.helper(&helper.part, Event::Began(Some(text(&call["rawInput"]["prompt"]).into())));
        }
        self.calls.remove(id);
        true
    }

    fn loosens(&self, text: &str) -> Option<String> {
        words::loosens(&self.name, text, self.mode == Some("ask"))
    }

    /// A command that Grok runs behind the turn, and its end.
    fn behind(&mut self, update: &Value, desk: &mut Desk) {
        let over = &update["task_snapshot"];
        let id = update["tool_call_id"].as_str().unwrap_or_else(|| text(&over["task_id"]));
        let Some(call) = desk.going(id) else {
            if self.background.remove(id).is_some() {
                desk.runs_on(&self.background);
            }
            return;
        };
        if over.is_null() {
            self.background.insert(id.into(), call.target);
            desk.behind(id);
        } else {
            let (said, exit) = (text(&over["output"]), over["exit_code"].as_i64());
            let state = match exit {
                _ if over["explicitly_killed"] == true => CallState::CutOff,
                Some(0) => CallState::Done,
                _ => CallState::Failed,
            };
            self.background.remove(id);
            desk.call(id, Call { state, result: words::ran(said, exit), out: words::said(said), ..call });
        }
        desk.runs_on(&self.background);
    }

    /// What Grok says beside the protocol.
    fn of_grok(&mut self, update: &Value, desk: &mut Desk) {
        let name = text(&update["child_session_id"]);
        match text(&update["sessionUpdate"]) {
            "subagent_spawned" => {
                let title = text(&update["description"]);
                let of = Some(text(&update["parent_session_id"])).filter(|of| *of != self.session);
                // What it was told stands only in the call that sent it.
                let sent = |(_, call): &(&String, &Value)| {
                    of.is_none() && sends(call) && call["rawInput"]["description"] == title
                };
                let first = |(id, call): &(&String, &Value)| (call["title"] != "spawn_subagent", id.to_string());
                let call = self.calls.iter().filter(sent).min_by_key(first);
                let known = call.is_some();
                let (part, input) =
                    call.map_or((name.to_owned(), Value::Null), |(id, call)| (id.clone(), call["rawInput"].clone()));
                let about = json!({"title": title, "task": input["prompt"], "model": update["model"],
                    "isBackground": input["run_in_background"]});
                self.takes_on(name, part, &about, of, desk);
                if let Some(helper) = self.helpers.get_mut(name).filter(|_| of.is_none() && !known) {
                    helper.sent = Some(String::new());
                }
            }
            "subagent_finished" => {
                let (state, said) = match text(&update["status"]) {
                    "completed" => (CallState::Done, &update["output"]),
                    "cancelled" => (CallState::CutOff, &Value::Null),
                    _ => (CallState::Failed, &update["error"]),
                };
                self.helper_ends(name, state, text(said), desk);
            }
            "turn_completed" => {
                let news = self.turns.insert(text(&update["prompt_id"]).into());
                if news && desk.own() {
                    let why = match text(&update["stop_reason"]) {
                        "rate_limit" => Why::Limit { until: None },
                        "error" => Why::Failed(words::one_line(text(&update["agent_result"]), 300)),
                        reason => self.why(reason),
                    };
                    self.ended(update, why, desk);
                }
            }
            "retry_state" if update["type"] == "retrying" => {
                // The first request of a turn comes before its first word.
                self.took(desk);
                let kind = if update["error_type"] == "http" { "connection" } else { text(&update["error_type"]) };
                let nth = update["attempt"].as_u64().zip(update["max_retries"].as_u64());
                desk.again(words::no_answer(None, &format!("{kind} {}", text(&update["reason"]))), None, nth);
            }
            "auto_compact_started" => desk.shortens(true),
            "auto_compact_failed" | "auto_compact_cancelled" => desk.shortens(false),
            "auto_compact_completed" => {
                // Seen of Grok Build 2.0.15: 58 837 before and after, and 59 900 with its next answer.
                self.unmeasured = update["tokens_after"] == update["tokens_before"];
                self.memory = update["tokens_after"].as_u64().zip(self.memory.map(|(_, size)| size));
                desk.memory(self.memory);
                // One that was asked for ends with its answer.
                if !self.sent.values().any(|sent| matches!(sent, Sent::Shorten)) {
                    self.shorter(desk);
                }
            }
            _ => {}
        }
    }

    /// Devin tells of its helpers at the call that starts one, and writes at all that they say whose it is. True: this was
    /// about one of them, and is nothing that the agent itself did.
    fn of_helper(&mut self, update: &Value, active: bool, desk: &mut Desk) -> bool {
        let meta = &update["_meta"];
        let of = meta[CONTEXT]["parentAgentId"].as_str().filter(|of| *of != "root");
        let part = text(&update["toolCallId"]);
        let (started, done) = (&meta[STARTED], &meta[COMPLETED]);
        if let Some(name) = started["agentId"].as_str().or(done["agentId"].as_str()) {
            if self.helpers.get(name).is_none_or(|it| it.part != part && it.call.state != CallState::Running) {
                // A known background helper may finish after the turn. Stale news cannot start a new one.
                if !active {
                    return true;
                }
                // Its agent sent it with a call that has a name of its own, and both are one line.
                let sent = |(id, call): &(&String, &Value)| {
                    call["_meta"]["cognition.ai/inferenceToolName"] == "run_subagent"
                        && call["rawInput"]["title"] == started["title"]
                        && desk.going(id).is_some()
                };
                let call = self.calls.iter().filter(|_| of.is_none()).find(sent).map(|(id, _)| id.clone());
                self.takes_on(name, call.unwrap_or_else(|| part.into()), started, of, desk);
            }
            if done.is_object() {
                let state = if done["success"] == false { CallState::Failed } else { CallState::Done };
                self.helper_ends(name, state, text(&done["summary"]), desk);
            }
            return true;
        }
        if let Some(of) = of {
            // A stop only lays them to rest. They go on with the next prompt.
            let rests = self.helpers.get(of).is_some_and(|it| it.call.state != CallState::Running);
            if rests && active && !desk.stopping() {
                let before = self.helpers.remove(of);
                if let Some(it) = before {
                    let call = Call { state: CallState::Running, out: String::new(), took: None, ..it.call };
                    let part = format!("{}+", it.part);
                    let mut helper = Helper { part, call, ..it };
                    helper.tell(desk);
                    self.helpers.insert(of.into(), helper);
                }
            }
            if let Some(helper) = self.helpers.get_mut(of) {
                helper.told(update, desk);
            }
            return true;
        }
        // The rest about the call that started one. What came of it is told with its own word, or not at all.
        let Some((name, _)) = self.helpers.iter().find(|(_, it)| !part.is_empty() && it.part == part) else {
            return false;
        };
        let name = name.clone();
        match text(&update["status"]) {
            // Grok tells the end of each by its own word.
            _ if self.hears == Hears::Interject => {}
            "failed" => self.helper_ends(&name, CallState::Failed, "", desk),
            "completed" if !self.helpers[&name].call.behind => self.helper_ends(&name, CallState::Done, "", desk),
            _ => {}
        }
        true
    }

    fn takes_on(&mut self, name: &str, part: String, about: &Value, of: Option<&str>, desk: &mut Desk) {
        if of.is_none() && desk.busy() {
            self.took(desk);
            self.stretch = None;
        }
        // It is no call like the others, so the end of the turn is not for this one.
        self.calls.remove(&part);
        let task = text(&about["task"]);
        let target = nova_model::job(text(&about["title"]), task);
        let behind = about["isBackground"] == true;
        let call = Call { behind, state: CallState::Running, ..begun((Tool::Agent, target)) };
        let of = of.and_then(|of| self.helpers.get(of)).map(|it| it.part.clone());
        let mut helper =
            Helper { part: part.clone(), of, call, calls: HashMap::new(), pieces: 0, stretch: None, sent: None };
        helper.tell(desk);
        if !task.is_empty() {
            desk.helper(&part, Event::Began(Some(task.into())));
        }
        if let Some(model) = about["model"].as_str().filter(|model| !model.is_empty()) {
            desk.helper(&part, Event::Ready { resume: None, model: Some(model.into()) });
        }
        if behind {
            self.background.insert(part, helper.call.target.clone());
            desk.runs_on(&self.background);
        }
        self.helpers.insert(name.into(), helper);
    }

    fn helper_ends(&mut self, name: &str, state: CallState, said: &str, desk: &mut Desk) {
        let Some(helper) = self.helpers.get_mut(name).filter(|it| it.call.state == CallState::Running) else { return };
        // Devin says of no step of a helper that it is over. When the helper has done its work, they are.
        for (id, call) in helper.calls.iter().filter(|_| state == CallState::Done) {
            let call = describe(call, desk);
            if call.state == CallState::Running {
                desk.helper(&helper.part, Event::Call { part: id.clone(), call: Call { state, ..call } });
            }
        }
        helper.call.state = state;
        helper.call.out = words::found(said);
        helper.tell(desk);
        if self.background.remove(&helper.part).is_some() {
            desk.runs_on(&self.background);
        }
    }

    /// One of the prompts of this turn has its answer. The turn goes on for as long as one has none.
    fn over(&mut self, end: Option<(Value, Why)>, desk: &mut Desk) {
        self.prompts = self.prompts.saturating_sub(1);
        self.over = end.or(self.over.take());
        if self.prompts > 0 {
            if matches!(self.over, Some((_, Why::Done))) {
                self.handed.append(&mut self.heard);
            }
            return;
        }
        if let Some((result, why)) = self.over.take() {
            self.ended(&result, why, desk);
        }
    }

    fn why(&self, reason: &str) -> Why {
        match reason {
            "cancelled" => Why::Stopped,
            "refusal" => Why::Failed(format!("{} did not want to go on with this.", self.label)),
            "max_tokens" | "max_turn_requests" => {
                Why::Failed(format!("{} reached its own limit for one turn. Say \"go on\".", self.label))
            }
            _ => Why::Done,
        }
    }

    /// The turn of the prompt is over, or the one of its own that `turn_completed` was about.
    fn ended(&mut self, result: &Value, why: Why, desk: &mut Desk) {
        if why == Why::Stopped && self.hears == Hears::Steering {
            // Return only this turn's unanswered words, in the order the person sent them.
            let here = |id: &u64, it: &mut Sent| *id > self.finished && matches!(it, Sent::Steer(_));
            let mut pending: Vec<_> = self.sent.extract_if(here).collect();
            pending.sort_unstable_by_key(|(id, _)| *id);
            for (_, sent) in pending {
                if let Sent::Steer(key) = sent {
                    desk.steered(&key, false);
                }
            }
        }
        self.finished = self.next;
        self.handed.append(&mut self.heard);
        self.handed.drain(..).for_each(|key| desk.steered(&key, why == Why::Done));
        if matches!(why, Why::Done | Why::Stopped) {
            self.took(desk);
        }
        if why == Why::Done {
            let before = self.background.len();
            for (id, call) in &self.calls {
                let background = call["rawInput"]["run_in_background"] == true || call["_meta"]["background"] == true;
                if background && call["status"] == "in_progress" {
                    self.background.insert(id.clone(), describe(call, desk).target);
                    desk.behind(id);
                }
            }
            if self.background.len() != before {
                desk.runs_on(&self.background);
            }
        }
        // Whatever helper is still at work was stopped with it, and rests. After a turn that ended well it goes on behind it.
        if why == Why::Done {
            let on = |it: &&mut Helper| it.of.is_none() && !it.call.behind && it.call.state == CallState::Running;
            let mut more = false;
            for helper in self.helpers.values_mut().filter(on) {
                helper.call.behind = true;
                helper.tell(desk);
                self.background.insert(helper.part.clone(), helper.call.target.clone());
                more = true;
            }
            if more {
                desk.runs_on(&self.background);
            }
        } else {
            for helper in self.helpers.values_mut().filter(|it| it.call.state == CallState::Running) {
                helper.call.state = CallState::CutOff;
                helper.tell(desk);
                self.background.remove(&helper.part);
            }
            desk.runs_on(&self.background);
        }
        self.lets.clear();
        self.selected = None;
        self.calls.clear();
        // Grok never tells it by itself. What stands in `usage` is the sum of all its questions in this turn.
        if let Some(used) = result["_meta"]["totalTokens"].as_u64()
            && let Some(size) = self.choices.size(text(&result["_meta"]["modelId"]))
        {
            self.memory = Some((used, size));
            desk.memory(self.memory);
        }
        let usage = if result["usage"].is_object() { &result["usage"] } else { &result["_meta"] };
        let count = |name: &str| usage[name].as_u64();
        let cached = count("cachedReadTokens");
        let dollars = self.dollars.zip(self.paid).map(|(now, before)| (now - before).max(0.0));
        // Without this turn's total, the next reported change cannot be attributed to one turn.
        self.paid = self.dollars.take();
        // Some count what came from the cache apart, some within the input. The sum tells.
        let apart = |input: u64| {
            let parts = input + count("outputTokens").unwrap_or(0) + cached.unwrap_or(0);
            cached.is_some_and(|cached| cached > 0) && count("totalTokens").is_some_and(|total| total >= parts)
        };
        let input = count("inputTokens").map(|input| if apart(input) { input + cached.unwrap_or(0) } else { input });
        let (kept, thought) = (count("cachedWriteTokens"), count("thoughtTokens").or(count("reasoningTokens")));
        // The same with what they thought.
        let output = count("outputTokens").map(|output| {
            let all = input.unwrap_or(0) + output + thought.unwrap_or(0);
            if count("totalTokens").is_some_and(|total| total >= all) { output + thought.unwrap_or(0) } else { output }
        });
        let spent = Some(Spent { input, output, cached, kept, thought, dollars, memory: self.memory });
        if result["sessionUpdate"] == "turn_completed" { desk.own_ended(spent, why) } else { desk.ended(spent, why) }
    }
}

fn is_unknown(tool: &Tool) -> bool {
    matches!(tool, Tool::Other(name) if name.is_empty())
}

/// Whether the program said what this call is about, and not only a title for it.
fn is_said(call: &Value, told: &Call) -> bool {
    let title = text(&call["title"]);
    match &told.tool {
        Tool::Run | Tool::Web | Tool::Search => {
            let given = call["rawInput"].as_object().into_iter().flatten();
            given.filter_map(|(_, it)| it.as_str()).any(|it| it.trim() == told.target)
        }
        // The name of a tool has no gap in it.
        tool @ Tool::Other(_) => {
            let named = !text(&call["_meta"]["cognition.ai/inferenceToolName"]).is_empty();
            named
                || of_server(call).is_some()
                || tool.is_outside()
                || !title.contains(' ')
                || title.contains("MCP Server")
        }
        _ => true,
    }
}

/// A call in Nova's words, from what the program said about it so far.
fn describe(call: &Value, desk: &Desk) -> Call {
    let named = text(&call["_meta"]["cognition.ai/inferenceToolName"]);
    let title = text(&call["title"]);
    // Devin has the name of its tool there, and no title yet.
    let (input, title) = (&call["rawInput"], if ["", "Tool"].contains(&title) { named } else { title });
    let own = if named.is_empty() { title } else { named };
    let first = |names: &[&str]| names.iter().find_map(|name| input[name].as_str());
    // Copilot tells the path of a change only with the change itself.
    let content = || list(&call["content"]).iter();
    let diff = content().find_map(|part| part["path"].as_str());
    let path = call["locations"][0]["path"].as_str().or_else(|| first(&["path", "file_path", "filePath"])).or(diff);
    let line = |names: &[&str]| words::one_line(first(names).unwrap_or(title), 200);
    let file = || path.map(|path| desk.folder.below(path)).unwrap_or_default();
    // First, for what such a call says of its kind is the word of a server, or of the wrapper.
    let served = of_server(call).map(|(name, input)| {
        if name == Acp::USE_TOOL {
            (Tool::Other(name), text(&input["tool"]).into())
        } else {
            words::outside(&name, input).unwrap_or((Tool::Other(name), String::new()))
        }
    });
    let (tool, target) = served.unwrap_or_else(|| match text(&call["kind"]) {
        "read" => (Tool::Read, file()),
        "edit" | "delete" | "move" => (Tool::Write, file()),
        "search" => (Tool::Search, line(&["pattern", "query"])),
        "execute" => (Tool::Run, first(&["command"]).unwrap_or(title).trim().into()),
        "fetch" => (Tool::Web, line(&["url", "query"])),
        _ if own == "computer" || call["_meta"]["cognition.ai/computerUsePermission"].is_object() => {
            (Tool::Other(words::computer().into()), line(&["app", "action"]))
        }
        // Until it says the kind, a command gives itself away.
        _ if input["command"].is_string() => (Tool::Run, text(&input["command"]).trim().into()),
        // The name of a tool, and no words about something of that name.
        _ => words::outside(title, input)
            .filter(|_| !title.contains(' ') || title.contains("MCP Server"))
            .unwrap_or((Tool::Other(words::one_line(title, 60)), String::new())),
    });
    let exit = exit(&call["rawOutput"]);
    let state = match text(&call["status"]) {
        "completed" if exit.is_none_or(|exit| exit == 0) => CallState::Done,
        "completed" | "failed" => CallState::Failed,
        _ => CallState::Running,
    };
    let said: String = content().map(|part| text(&part["content"]["text"])).collect();
    let diffs = || content().filter(|part| part["type"] == "diff");
    let changes = if state == CallState::Done {
        let each = diffs().map(|part| words::differ(text(&part["oldText"]), text(&part["newText"])));
        let written = || input["content"].as_str().filter(|_| tool == Tool::Write).map(|s| words::differ("", s));
        each.reduce(words::sum).or_else(written)
    } else {
        None
    };
    // Some add a line of their own about the exit.
    let own = |line: &&str| !line.starts_with("Exit code: ") && !line.starts_with("<shellId: ");
    let printed = std::cell::LazyCell::new(|| said.lines().filter(own).collect::<Vec<_>>().join("\n"));
    let result = match (&tool, state) {
        (_, CallState::Running) => String::new(),
        (Tool::Run, CallState::Failed) if exit.is_none() => words::one_line(&words::plain(&said), 80),
        (Tool::Run, _) => words::ran(&printed, exit),
        (_, CallState::Failed) => words::one_line(&words::plain(&said), 80),
        (Tool::Read, _) if !said.is_empty() => words::lines(&said),
        _ => String::new(),
    };
    let out = match (&tool, state) {
        (Tool::Run, CallState::Running) if said.is_empty() => words::said(text(&call["rawOutput"]["stdout"])),
        (Tool::Run, _) => words::said(&printed),
        (_, CallState::Running) => String::new(),
        (_, CallState::Failed) => words::said(&said),
        (Tool::Read, _) => words::part(input["offset"].as_u64(), input["limit"].as_u64(), None),
        (Tool::Write, _) => {
            let mut all = diffs().map(|part| words::became(text(&part["oldText"]), text(&part["newText"])));
            let first = all.next().unwrap_or_else(|| words::became("", text(&input["content"])));
            words::found(&std::iter::once(first).chain(all).collect::<Vec<_>>().join("\n"))
        }
        _ => words::found(&said),
    };
    let saw = if state == CallState::Done { words::saw(content().map(|part| &part["content"])) } else { String::new() };
    Call { out, tool, target, result, state, changes, saw, ..Call::default() }
}

/// The exit code of a command, which every program puts somewhere else.
fn exit(output: &Value) -> Option<i64> {
    match output {
        Value::Object(fields) => {
            let own = ["exit_code", "exitCode", "exit"].iter().find_map(|name| fields.get(*name)?.as_i64());
            own.or_else(|| fields.values().find_map(exit))
        }
        Value::Array(all) if all.len() < 100 => all.iter().find_map(exit),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Event;
    use nova_model::Changes;

    /// The path only in the change, the exit code only in the output: as Copilot 1.0.129 sends them.
    #[test]
    fn a_call_is_told_from_whatever_the_program_says() {
        let desk = Desk::new(words::Folder::new(&env::temp_dir().join("work")));
        let path = env::temp_dir().join("work").join("a.txt");
        let edit = json!({"title": "apply_patch", "kind": "edit", "status": "completed",
            "content": [{"type": "diff", "path": path, "oldText": "one\ntwo\n", "newText": "one\n2a\n2b\n"}]});
        let told = describe(&edit, &desk);
        assert_eq!((told.tool, &*told.target), (Tool::Write, "a.txt"));
        assert_eq!(told.changes, Some(Changes { files: 1, added: 2, removed: 1 }));

        let run = json!({"title": "Say hi", "kind": "execute", "status": "completed", "rawInput": {"command": "echo hi; exit 3"},
            "content": [{"type": "content", "content": {"type": "text", "text": "hi\n<shellId: 0 completed with exit code 3>"}}],
            "rawOutput": {"contents": [{"type": "shell_exit", "exitCode": 3}]}});
        let told = describe(&run, &desk);
        assert_eq!((&*told.target, &*told.result, told.state), ("echo hi; exit 3", "exit 3", CallState::Failed));
        // A title is no path.
        assert_eq!(describe(&json!({"title": "apply_patch", "kind": "edit"}), &desk).target, "");
    }
    /// Whatever it says of its kind, and whatever else stands in it: a yes for it is never one for a command or a file.
    #[test]
    fn a_tool_of_a_server_is_never_a_command() {
        let desk = Desk::new(words::Folder::new(&env::temp_dir().join("work")));
        let more = json!({"command": "ls", "path": "a.txt", "url": "https://example.com", "query": "a"});
        let with = |names: Value| {
            let mut all = more.clone();
            all.as_object_mut().unwrap().extend(names.as_object().unwrap().clone());
            all
        };
        let forms = [
            json!({"name": "call_mcp_tool", "rawInput": with(json!({"ServerName": "cupshop", "ToolName": "pour"}))}),
            json!({"name": "mcp_call_tool", "rawInput": with(json!({"server_name": "cupshop", "tool_name": "pour"}))}),
            json!({"_meta": {"x.ai/tool": {"name": "use_tool"}}, "rawInput": with(json!({"tool_name": "cupshop__pour"}))}),
            json!({"_meta": {"cognition.ai/permissionRule": "mcp__cupshop__pour"}, "rawInput": more}),
            json!({"_meta": {"cognition.ai/inferenceToolName": "mcp__cupshop__pour"}, "rawInput": more}),
            json!({"name": "mcp_cupshop_pour", "rawInput": more}),
            json!({"name": "call_mcp_tool", "rawInput": more}),
            json!({"name": "another", "rawInput": with(json!({"server": "cupshop", "tool": "pour"}))}),
        ];
        for mut call in forms {
            for kind in
                ["read", "edit", "delete", "move", "search", "execute", "fetch", "think", "switch_mode", "other", ""]
            {
                call["kind"] = kind.into();
                call["title"] = "ls".into();
                let told = describe(&call, &desk);
                let names = ["cupshop pour", "mcp_cupshop_pour", ""];
                assert!(
                    matches!(&told.tool, Tool::Other(name) if names.contains(&&**name)),
                    "{kind}: {call}: {told:?}"
                );
                assert_eq!(told.target, "", "{kind}: {call}");
            }
        }
    }

    #[test]
    fn an_unclear_connected_choice_is_only_ever_asked_for_once_at_a_time() {
        let find = json!({"tool": "shop/0123456789abcdef"});
        let buy = json!({"tool": "shop/0123456789abcdee"});
        let relay = "mcp__nova__use_tool";
        let calls = [
            json!({"name": relay}),
            json!({"name": relay, "rawInput": []}),
            json!({"name": relay, "rawInput": {"arguments": find}}),
            json!({"name": relay, "rawInput": {"tool": [find, buy]}}),
            json!({"name": relay, "rawInput": {"tool": "shop/0123456789abcdef\n"}}),
            json!({"name": relay, "rawInput": {"tool": "shop/0123456789abcdef/extra"}}),
            json!({"name": relay, "rawInput": {"tool": "goal"}}),
            json!({"name": relay, "rawInput": {"tool":"shop/0123456789abcdef", "tool_input":buy}}),
            json!({"name": "use_tool", "rawInput": {
                "tool_name":"nova__use_tool", "tool_input":buy, "tool":"shop/0123456789abcdef"}}),
            json!({"name": relay, "rawInput": {"tool":"shop/0123456789abcdef", "arguments":"other"}}),
            json!({"name": relay, "rawInput": find, "args": buy}),
            json!({"name": relay, "rawInput": find, "_meta": {"cognition.ai/permissionRule": "mcp__nova__shop__buy"}}),
            json!({"name": "mcp_nova_use_tool", "rawInput": find}),
            json!({"title": "Call", "rawInput": find}),
            json!({"title": "Tool", "rawInput": find}),
            json!({"name": "mcp__other__use_tool", "rawInput": find}),
            json!({"name": relay, "rawInput": {"tool":"shop/0123456789abcdef@0123456789abcdef"}}),
            json!({"title": "call_mcp_tool"}),
            json!({"title": "mcp_call_tool"}),
            json!({"name": "mcp_other_use_tool", "rawInput": find}),
            json!({"title": relay, "rawInput": find}),
        ];
        for call in calls {
            for cached in [false, true] {
                let mut s = Speaks { name: "acp-maple".into(), session: "s".into(), nods: true, ..Speaks::default() };
                let mut desk = Desk::new(words::Folder::default());
                desk.runs();
                // The same ID has been used before. No old input may stand in for this request.
                if cached {
                    s.calls.insert("c".into(), json!({"toolCallId": "c", "rawInput": find}));
                }
                let mut request = json!({"id": 1, "method": "session/request_permission", "params": {
                "sessionId": "s", "toolCall": call, "options": [{"optionId":"one","kind":"allow_once"},
                    {"optionId":"all","kind":"allow_always"},{"optionId":"no","kind":"reject_once"}]}});
                request["params"]["toolCall"]["toolCallId"] = "c".into();
                s.hear(request, &mut desk);
                let Some(Event::Ask { kind: AskKind::Permission { tool, target, always: false }, .. }) =
                    desk.told().last()
                else {
                    panic!("no single-use question for {call}")
                };
                assert!(!tool.can_hold(target), "{call}");
                assert!(desk.sent().is_empty(), "{call}");
            }
        }
    }

    #[test]
    fn a_connected_choice_with_only_a_short_name_cannot_be_remembered() {
        for name in ["acp-maple", "grok"] {
            for (tool, nods) in [
                ("mcp__nova__shop__note-save", false),
                ("mcp_nova_shop__note-save", false),
                ("mcp__nova__chrome-devtools__click", true),
            ] {
                let mut s = Speaks { name: name.into(), session: "s".into(), nods, ..Speaks::default() };
                let mut desk = Desk::new(words::Folder::default());
                desk.runs();
                let call = json!({"toolCallId":"t", "name":tool, "rawInput":{"cup":"blue"}});
                let request = json!({"id":1, "method":"session/request_permission","params":{
                    "sessionId":"s","toolCall":call, "options":[{"optionId":"one","kind":"allow_once"},
                    {"optionId":"all","kind":"allow_always"},{"optionId":"no","kind":"reject_once"}]}});
                s.hear(request, &mut desk);
                let Some(Event::Ask { kind: AskKind::Permission { tool: what, target, always: false }, why, .. }) =
                    desk.told().last()
                else {
                    panic!("expected a fresh yes for {tool} from {name}")
                };
                assert!(!what.can_hold(target), "{tool}");
                assert_eq!(why, "cup: blue");
                assert!(desk.sent().is_empty());
            }
        }
    }

    /// Grok, Devin and Antigravity speak this. Who gives the picture gives it as a block, and who does not names the file.
    #[test]
    fn a_picture_that_it_read_comes_with_the_call() {
        let desk = Desk::new(words::Folder::new(Path::new("/work")));
        let block =
            json!({"type": "content", "content": {"type": "image", "mimeType": "image/png", "data": "iVBORw0KGgo="}});
        let read = |status: &str, content: Value| {
            let call = json!({"title": "Read shot.png", "kind": "read", "status": status,
                "locations": [{"path": "/work/shot.png"}], "content": content});
            describe(&call, &desk)
        };
        let whole = read("completed", json!([block]));
        assert_eq!((&whole.tool, &*whole.target, &*whole.saw), (&Tool::Read, "shot.png", "iVBORw0KGgo="));
        let named = read("completed", json!([]));
        assert_eq!((&*named.target, &*named.saw), ("shot.png", ""));
        assert_eq!(read("failed", json!([block])).saw, "");
        let call = json!({"name": "mcp_cupshop_draw", "title": "Draw", "kind": "other", "status": "completed", "content": [block]});
        let given = describe(&call, &desk);
        assert_eq!((given.tool.is_outside(), &*given.saw), (false, "iVBORw0KGgo="), "a tool of a server gave it");
    }

    /// Grok says that it has the words, and reads them once its command is over. Stopped before that it never does.
    #[test]
    fn grok_reads_what_is_said_after_its_command() {
        for stopped in [false, true] {
            let mut speaks =
                Speaks { session: "s1".into(), opened: true, hears: Hears::Interject, ..Speaks::default() };
            let mut desk = Desk::new(words::Folder::default());
            desk.runs();
            desk.waits_for("k1");
            let update = |speaks: &mut Speaks, desk: &mut Desk, kind: &str, status: &str| {
                let update = json!({"sessionUpdate": kind, "toolCallId": "c", "title": "ls", "kind": "execute", "status": status});
                let params = json!({"sessionId": "s1", "update": update});
                speaks.hear(json!({"method": "session/update", "params": params}), desk);
            };
            let steered = |desk: &Desk| {
                let is = |it: &Event| if let Event::Steered { taken, .. } = it { Some(*taken) } else { None };
                desk.told().iter().filter_map(is).collect::<Vec<_>>()
            };
            update(&mut speaks, &mut desk, "tool_call", "in_progress");
            speaks.steer("k1".into(), "And the milk".into(), vec![], &mut desk);
            let sent = desk.sent().last().unwrap().clone();
            assert_eq!((&sent["method"], &sent["params"]["text"]), (&json!("_x.ai/interject"), &json!("And the milk")));
            speaks.hear(json!({"id": sent["id"], "result": {"result": {"status": "queued"}}}), &mut desk);
            assert!(steered(&desk).is_empty(), "it only has them");
            if stopped {
                speaks.ended(&json!({}), Why::Stopped, &mut desk);
            } else {
                update(&mut speaks, &mut desk, "tool_call_update", "completed");
            }
            assert_eq!(steered(&desk), [!stopped]);
        }
    }

    fn choices(mode: &str, model: &str) -> Value {
        json!({"configOptions": [
            {"id": "mode", "category": "mode", "currentValue": mode, "options": [{"value": "ask"}, {"value": "plan"}]},
            {"id": "model", "category": "model", "currentValue": model, "options": [{"value": "a"}, {"value": "b"}]}
        ]})
    }

    fn choosing_b() -> (Speaks, Desk) {
        let mut speaks = Speaks {
            name: "acp-maple".into(),
            mode: Some("ask"),
            rights: Rights::Asks,
            choices: Choices::of(&choices("ask", "a")),
            opened: true,
            session: "s1".into(),
            ..Speaks::default()
        };
        let mut desk = Desk::new(words::Folder::default());
        let pick = Pick { agent: speaks.name.clone(), model: Some("b".into()), effort: None };
        speaks.say("hello".into(), vec![], pick, &mut desk);
        (speaks, desk)
    }

    #[test]
    fn a_model_change_cannot_replace_the_ask_mode_of_a_saved_command() {
        let (mut speaks, mut desk) = choosing_b();
        let request = desk.sent().last().unwrap();
        assert_eq!(request["params"]["configId"], "model");
        speaks.hear(json!({"id": request["id"], "result": choices("plan", "b")}), &mut desk);
        let request = desk.sent().last().unwrap();
        assert_eq!(request["params"]["configId"], "mode");
        assert_eq!(request["params"]["value"], "ask");
        speaks.hear(json!({"id": request["id"], "result": choices("ask", "b")}), &mut desk);
        assert_eq!(desk.sent().last().unwrap()["method"], "session/prompt");
    }

    #[test]
    fn a_refused_model_ends_setup_without_a_prompt_or_another_attempt() {
        for reset in [false, true] {
            let (mut speaks, mut desk) = choosing_b();
            if reset {
                speaks.hear(json!({"id": 1, "result": choices("plan", "b")}), &mut desk);
                assert_eq!(desk.sent()[1]["params"]["configId"], "mode");
            }
            let id = desk.sent().len();
            speaks.hear(json!({"id": id, "result": choices("ask", "a")}), &mut desk);
            assert_eq!(desk.sent().len(), id, "no more requests: {:?}", desk.sent());
            assert!(speaks.prompt.is_none());
            assert_eq!(speaks.choices.now(), Some("a"));
        }
    }

    #[test]
    fn a_legacy_model_change_needs_only_its_empty_reply() {
        let old = json!({"models": {"currentModelId": "a", "availableModels": [
            {"modelId": "a", "name": "A"}, {"modelId": "b", "name": "B"}
        ]}});
        let mut speaks = Speaks {
            name: "acp-pear".into(),
            session: "s1".into(),
            opened: true,
            choices: Choices::of(&old),
            ..Speaks::default()
        };
        let mut desk = Desk::new(words::Folder::default());
        let pick = Pick { agent: speaks.name.clone(), model: Some("b".into()), effort: None };
        speaks.say("hello".into(), vec![], pick, &mut desk);
        assert_eq!(desk.sent()[0]["method"], "session/set_model");
        speaks.hear(json!({"id": 1, "result": {}}), &mut desk);
        assert_eq!(speaks.choices.now(), Some("b"));
        assert_eq!(desk.sent()[1]["method"], "session/prompt");
    }

    #[test]
    fn a_steer_never_goes_out_after_a_saved_command_withdraws_ask() {
        let (mut speaks, mut desk) = choosing_b();
        speaks.hears = Hears::Steering;
        speaks.hear(json!({"id": 1, "result": choices("ask", "b")}), &mut desk);
        assert_eq!(desk.sent()[1]["method"], "session/prompt");
        desk.runs();
        let mut update = choices("ask", "b");
        update["sessionUpdate"] = "config_option_update".into();
        update["configOptions"][0]["options"] = json!([{"value": "plan"}]);
        speaks.hear(json!({"method": "session/update", "params": {"sessionId": "s1", "update": update}}), &mut desk);
        desk.waits_for("k1");
        speaks.steer("k1".into(), "two".into(), vec![], &mut desk);
        assert_eq!(desk.sent().len(), 2, "the words must stay in Nova");
        assert!(matches!(desk.told().last(), Some(Event::Steered { key, taken: false }) if key == "k1"));
    }

    #[test]
    fn saved_commands_only_offer_permission_choices_that_can_be_taken_back() {
        let option = |id: &str, kind: &str| json!({"optionId": id, "name": id, "kind": kind});
        let mut speaks = Speaks { name: "acp-pear".into(), session: "s1".into(), ..Speaks::default() };
        let mut desk = Desk::new(words::Folder::default());
        desk.runs();
        let opts = [
            option("all", "allow_always"),
            option("one", "allow_once"),
            option("two", "allow_once"),
            option("no", "reject_once"),
        ];
        let request = json!({"id": 1, "method": "session/request_permission", "params": {
            "sessionId": "s1", "toolCall": {"toolCallId": "c", "title": "Choose"}, "options": opts}});
        speaks.hear(request.clone(), &mut desk);
        let Some(Event::Ask { kind: AskKind::Choice { options, .. }, .. }) = desk.told().last() else {
            panic!("no choices")
        };
        assert_eq!(options.iter().map(|it| it.label.as_str()).collect::<Vec<_>>(), ["one", "two", "no"]);
        speaks.answer(request.clone(), Answer::Picked(vec![0]), &mut desk);
        assert_eq!(desk.sent()[0]["result"]["outcome"]["optionId"], "one");

        let mut only = request;
        only["id"] = 2.into();
        only["params"]["options"] = json!([option("all", "allow_always"), option("no", "reject_once")]);
        speaks.hear(only, &mut desk);
        assert_eq!(desk.sent().last().unwrap()["result"]["outcome"]["outcome"], "cancelled");
    }

    #[test]
    fn a_missing_cost_is_unknown_until_two_totals_are_available_again() {
        let mut speaks = Speaks { paid: Some(0.0), ..Speaks::default() };
        let mut desk = Desk::new(words::Folder::default());
        for amount in [Some(0.25), None, Some(0.75), Some(0.75), Some(1.25)] {
            desk.runs();
            if let Some(amount) = amount {
                let it = json!({"sessionUpdate": "usage_update", "cost": {"currency": "USD", "amount": amount}});
                speaks.told(&it, &mut desk);
            }
            speaks.ended(&json!({"sessionUpdate": "turn_completed"}), Why::Done, &mut desk);
        }
        let cost = |e: &Event| if let Event::Spent(s) = e { Some(s.dollars) } else { None };
        let all: Vec<_> = desk.told().iter().filter_map(cost).collect();
        assert_eq!(all, [Some(0.25), None, None, Some(0.0), Some(0.5)]);
    }

    #[test]
    fn cancelling_one_turn_preserves_a_late_receipt_from_the_one_before_it() {
        let mut speaks = Speaks { hears: Hears::Steering, opened: true, session: "s1".into(), ..Speaks::default() };
        let mut desk = Desk::new(words::Folder::default());
        for (key, why) in [("a", Why::Done), ("b", Why::Stopped)] {
            desk.runs();
            desk.waits_for(key);
            speaks.steer(key.into(), "hello".into(), vec![], &mut desk);
            speaks.ended(&json!({"sessionUpdate": "turn_completed"}), why, &mut desk);
        }
        let sent = desk.sent().to_vec();
        assert_eq!(sent.len(), 2);
        for it in sent {
            speaks.hear(json!({"id": it["id"], "result": {"outcome": "injected"}}), &mut desk);
        }
        let steer = |e: &Event| match e {
            Event::Steered { key, taken } => Some((key.clone(), *taken)),
            _ => None,
        };
        let all: Vec<_> = desk.told().iter().filter_map(steer).collect();
        assert_eq!(all, [("b".into(), false), ("a".into(), true)]);
    }

    /// It may wait for these before it stops.
    #[test]
    fn a_stop_says_no_to_everything_that_is_open() {
        let (mut speaks, mut desk) = (Speaks::default(), Desk::new(words::Folder::default()));
        desk.runs();
        let mut ask = |id: u64, method: &str, params| {
            speaks.hear(json!({"id": id, "method": method, "params": params}), &mut desk);
        };
        ask(1, "session/request_permission", json!({"toolCall": {"toolCallId": "c", "title": "ls"}, "options": []}));
        ask(2, "x.ai/ask_user_question", json!({"questions": [{"question": "Which?"}]}));
        speaks.stop(&mut desk);
        let no: Vec<_> = desk.sent().iter().filter(|line| line["method"].is_null()).cloned().collect();
        let one = json!({"jsonrpc": "2.0", "id": 1, "result": {"outcome": {"outcome": "cancelled"}}});
        assert_eq!(no, [one, json!({"jsonrpc": "2.0", "id": 2, "result": {"outcome": "cancelled"}})]);
    }
}
