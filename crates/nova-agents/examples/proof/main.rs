//! Runs the drivers against the real programs, one flow at a time, and says what came of it. Costs a few short turns.
//!
//!     cargo run -p nova-agents --example proof -- claude send
//!     cargo run -p nova-agents --example proof -- claude send --broken     must go red
//!     cargo run -p nova-agents --example proof -- claude all [--broken]
//!     cargo run -p nova-agents --example proof -- shapes                   what the drivers rely on, seen or not
//!     cargo run -p nova-agents --example proof -- check                    nothing private in the recordings
//!
//! The raw exchange goes to `docs/proof/raw/agents/<agent>-<flow>.txt`. `--direct` leaves out the recorder.

mod shapes;
mod wire;

use nova_agents::{Acp, Agent, Claude, Codex, Event, Omp, Session, Start, Tell, Tools};
use nova_model::{Answer, AskKind, CallState, Pick, Plan, StepState, Tool, Why};
use serde_json::{Value, json};
use std::{
    env, fs,
    io::{BufRead, Read, Write, stdin},
    net::TcpListener,
    path::{Path, PathBuf},
    process::{Command, exit},
    thread,
    time::{Duration, Instant},
};
use tokio::time::timeout;

const FLOWS: [&str; 19] = [
    "at-once",
    "picture",
    "wakes",
    "look",
    "send",
    "stream",
    "command",
    "edit",
    "tools",
    "steer",
    "stop",
    "ask",
    "permission",
    "plan",
    "resume",
    "limit",
    "dies",
    "silent",
    "close",
];

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.first().is_some_and(|arg| arg == "nova-mcp") {
        return mcp();
    }
    if env::var_os(wire::PROGRAM).is_some() {
        wire::run();
    }
    let has = |flag: &str| args.iter().any(|arg| arg == flag);
    let words: Vec<&str> = args.iter().map(String::as_str).filter(|arg| !arg.starts_with("--")).collect();
    match words[..] {
        ["shapes"] => shapes::print(&raw()),
        ["check"] => {
            let seen = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/seen");
            let found = wire::check(&[raw(), seen]);
            found.iter().take(20).for_each(|place| println!("{place}"));
            println!("{} lines hold something private", found.len());
            exit(i32::from(!found.is_empty()));
        }
        [agent, "all"] => all(agent, has("--broken")),
        [agent, flow, ..] => {
            let proof = Proof::new(agent, flow, has("--broken"), has("--direct"), words.get(2).copied());
            let runtime = tokio::runtime::Runtime::new().expect("a runtime");
            let (outcome, trace) = runtime.block_on(proof.run());
            drop(runtime);
            if !proof.broken && !proof.direct && proof.old.is_none() {
                _ = fs::write(proof.log.with_extension("events.txt"), trace);
            }
            _ = fs::remove_dir_all(&proof.folder);
            _ = fs::remove_dir_all(proof.folder.with_extension("wire"));
            match outcome {
                Ok(said) if said.starts_with("does not apply") => println!("SKIP {agent} {flow}: {said}"),
                Ok(said) => println!("PASS {agent} {flow}: {said}"),
                Err(why) => {
                    // The next good run would write over it.
                    if !proof.broken && !proof.direct {
                        for end in ["txt", "events.txt"] {
                            _ = fs::copy(proof.log.with_extension(end), proof.log.with_extension(format!("red.{end}")));
                        }
                    }
                    println!("RED  {agent} {flow}: {why}");
                    exit(1);
                }
            }
        }
        _ => {
            println!("proof <claude|codex|omp|opencode|grok|copilot> <{}|all> [--broken] [--direct]", FLOWS.join("|"));
            exit(2);
        }
    }
}

fn all(agent: &str, broken: bool) {
    let mut bad = 0;
    for flow in FLOWS {
        let mut run = Command::new(env::current_exe().expect("this program"));
        run.args([agent, flow]).args(broken.then_some("--broken"));
        let out = run.output().expect("it runs");
        let said = String::from_utf8_lossy(&out.stdout);
        let skipped = said.starts_with("SKIP");
        bad += u32::from(out.status.success() == broken && !skipped);
        print!("{said}");
    }
    println!("{agent}: {bad} not as expected");
    exit(i32::from(bad > 0));
}

fn raw() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/proof/raw/agents")
}

struct Proof {
    agent: String,
    flow: String,
    broken: bool,
    direct: bool,
    /// The first half of `resume`: the folder both halves share.
    old: Option<PathBuf>,
    folder: PathBuf,
    log: PathBuf,
}

type Outcome = Result<String, String>;

impl Proof {
    fn new(agent: &str, flow: &str, broken: bool, direct: bool, old: Option<&str>) -> Self {
        let old = old.map(PathBuf::from);
        let folder = env::temp_dir().join(format!("nova-proof-{}", uuid::Uuid::now_v7()));
        let folder = old.clone().unwrap_or(folder);
        _ = fs::create_dir(&folder);
        _ = fs::create_dir_all(raw());
        let name = if broken { format!("{agent}-{flow}.broken") } else { format!("{agent}-{flow}") };
        // What a broken run says is not worth keeping.
        // Never in the agent's own folder: it could read there what it is asked to remember.
        let beside = folder.with_extension("wire");
        if broken || old.is_some() {
            _ = fs::create_dir(&beside);
        }
        let log = if broken || old.is_some() { beside.join(name) } else { raw().join(name) }.with_extension("txt");
        let proof = Self { agent: agent.into(), flow: flow.into(), broken, direct, old, folder, log };
        if !broken && !direct {
            let head = format!("$ {agent} {}, commit {}, {}\n", version(agent), commit(), env::consts::OS);
            _ = fs::write(&proof.log, head);
        }
        let mut set = vec![];
        if !direct && let Some(real) = wire::find(agent) {
            set.push((wire::PROGRAM, real.into_os_string()));
            set.push((wire::LOG, proof.log.clone().into_os_string()));
            let swap = if broken { proof.swap() } else { None };
            set.extend(swap.map(|swap| (wire::SWAP, swap.into())));
        }
        if flow == "limit" {
            set.extend(proof.no_account());
        }
        for (name, value) in set {
            // SAFETY: nothing else runs yet.
            unsafe { env::set_var(name, value) };
        }
        proof
    }

    /// Which word on the wire to spoil, so that the proof has to go red.
    fn swap(&self) -> Option<&'static str> {
        let acp = !matches!(&*self.agent, "claude" | "codex" | "omp");
        Some(match (&*self.agent, &*self.flow) {
            ("claude", "look") => "\"models\"=>\"spoiled\"",
            ("codex", "look") => "supportedReasoningEfforts=>spoiled",
            // Without pieces the driver takes the whole message, so for `send` that is spoiled as well.
            ("claude", "send") => "<\"text\":=>\"spoiled\":",
            ("claude", "stream") => "<content_block_delta=>spoiled",
            ("codex", "send" | "stream") => "agentMessage=>spoiled",
            ("claude", "command" | "edit") => "tool_result=>spoiled",
            ("codex", "command" | "edit") => "item/completed=>spoiled",
            ("claude", "steer") => "\"uuid\"=>\"spoiled\"",
            ("codex", "steer") => "turn/steer=>spoiled",
            ("claude", "stop") => "\"interrupt\"=>\"spoiled\"",
            ("codex", "stop") => "turn/interrupt=>spoiled",
            ("claude", "ask") => "AskUserQuestion=>Spoiled",
            ("codex", "ask") => "requestUserInput=>spoiled",
            ("claude", "permission") => "\"behavior\":\"allow\"=>\"behavior\":\"deny\",\"message\":\"no\"",
            ("codex", "permission") => "\"decision\":\"accept\"=>\"decision\":\"decline\"",
            ("claude", "plan") => "TaskCreate=>Spoiled",
            ("codex", "plan") => "turn/plan/updated=>spoiled",
            ("copilot" | "grok", "look") => "<\"agentCapabilities\"=>\"spoiled\"",
            // It can't be steered; here it claims that it can.
            ("grok", "steer") => "<\"agentVersion\":=>\"steering\":{\"supported\":true},\"agentVersion\":",
            ("omp", "look") => "\"models\"=>\"spoiled\"",
            ("omp", "edit") => "tool_execution_end=>spoiled",
            ("opencode", "limit") => "<retryAfterMs=>spoiled",
            (_, "look") if acp => "configOptions=>spoiled",
            (_, "send" | "stream") if acp => "agent_message_chunk=>spoiled",
            (_, "command" | "edit") if acp => "tool_call_update=>spoiled",
            (_, "steer") if acp => "_session/steering=>spoiled",
            (_, "stop") if acp => "session/cancel=>spoiled",
            (_, "ask") if acp => "ask_user_question=>spoiled",
            (_, "permission") if acp => "\"selected\"=>\"cancelled\"",
            (_, "plan") if acp => "\"sessionUpdate\":\"plan\"=>\"sessionUpdate\":\"spoiled\"",
            _ => return None,
        })
    }

    /// A limit can't be reached on purpose. The real program talks to a server of ours that says so, with a made-up
    /// sign-in in a home of its own, so the person's account has no part in it.
    fn no_account(&self) -> Vec<(&'static str, std::ffi::OsString)> {
        let address = limited(self.broken);
        match &*self.agent {
            "claude" => vec![
                ("ANTHROPIC_BASE_URL", address.into()),
                ("CLAUDE_CONFIG_DIR", self.folder.join("home").into()),
                ("CLAUDE_CODE_OAUTH_TOKEN", "made-up".into()),
                ("NOVA_WIRE_LIMITS", "1".into()),
            ],
            "codex" => {
                let home = self.folder.join("home");
                _ = fs::create_dir(&home);
                let config = format!(
                    "model_provider = \"ours\"\n[model_providers.ours]\nname = \"ours\"\nbase_url = \"{address}/v1\"\nwire_api = \"responses\"\nrequest_max_retries = 0\n"
                );
                _ = fs::write(home.join("config.toml"), config);
                vec![("CODEX_HOME", home.into()), ("NOVA_WIRE_LIMITS", "1".into())]
            }
            _ => vec![],
        }
    }

    fn driver(&self) -> Box<dyn Agent> {
        let program = |name: &str| if self.direct { name.into() } else { env::current_exe().expect("this program") };
        match &*self.agent {
            "claude" => Box::new(Claude::new(program("claude"))),
            "codex" => Box::new(Codex { program: program("codex"), home: None }),
            "omp" => Box::new(Omp { program: program("omp") }),
            name => {
                let mut acp = Acp::known().into_iter().find(|acp| acp.name == name).expect("a known agent");
                acp.program = program(name);
                if self.flow == "permission" && name == "grok" {
                    acp.args = ["--permission-mode", "default", "agent", "stdio"].map(Into::into).into();
                }
                if self.flow == "permission" {
                    acp.args.retain(|arg| !matches!(&**arg, "--allow-all" | "--always-approve"));
                }
                Box::new(acp)
            }
        }
    }

    /// The smallest model that can do it.
    fn pick(&self) -> Pick {
        let (model, effort) = match &*self.agent {
            "claude" => (Some("haiku"), Some("low")),
            "codex" => (Some("gpt-5.6-luna"), Some("low")),
            "opencode" => (Some("opencode/deepseek-v4.1-flash-free"), None),
            "grok" => (Some("default"), None),
            // On this very computer, so it costs nothing.
            "omp" => (Some("ollama/qwen3.5:4b"), Some("low")),
            _ => (None, None),
        };
        // The made-up home knows no list of models, and none is reached.
        let model = model.filter(|_| !(self.flow == "limit" && self.agent == "codex"));
        // Another model than the smallest one, when that is what is being looked at.
        let model = env::var("NOVA_PROOF_MODEL").ok().or(model.map(Into::into));
        Pick { agent: self.agent.clone(), model, effort: effort.map(Into::into) }
    }

    async fn start(&self, resume: Option<String>) -> Talk {
        let spoiled = self.broken && self.flow == "tools";
        let about = if self.flow == "tools" && !spoiled {
            "You run inside a program called Nova. When asked for the name of the program, say Nova."
        } else {
            ""
        };
        let tools = (self.flow == "tools" && !spoiled).then(|| Tools {
            program: env::current_exe().expect("this program"),
            args: vec!["nova-mcp".into()],
            env: vec![],
        });
        // Codex that may do all asks nothing about itself.
        let asks = self.agent == "codex" && self.flow == "permission";
        let start = Start {
            folder: self.folder.clone(),
            pick: self.pick(),
            resume,
            about: about.into(),
            tools,
            skills: Default::default(),
            guarded: false,
            others: false,
            rights: if asks { nova_model::Rights::Asks } else { nova_model::Rights::All },
            offers: false,
        };
        let session = self.driver().start(start).await;
        Talk { session, pick: self.pick(), trace: String::new(), start: Instant::now() }
    }

    async fn run(&self) -> (Outcome, String) {
        if self.flow == "look" {
            let info = self.driver().look().await;
            let first =
                info.models.first().map(|model| format!("{} {:?}", model.id, model.efforts)).unwrap_or_default();
            let said = format!(
                "version {:?}, signed in {:?}, {} models (first {first}), can {:?}",
                info.version.clone().unwrap_or_default(),
                info.signed_in,
                info.models.len(),
                info.can
            );
            // Copilot tells no models.
            let efforts = self.agent == "copilot"
                || info.models.iter().any(|model| !model.efforts.is_empty())
                || self.agent == "opencode";
            let good = info.version.is_some_and(|version| !version.is_empty())
                && info.signed_in == Some(true)
                && info.can.resume
                && info.can.pictures
                && (self.agent == "copilot" || !info.models.is_empty())
                && efforts;
            return (if good { Ok(said.clone()) } else { Err(said.clone()) }, said);
        }
        let mut talk = self.start(None).await;
        let outcome = match timeout(Duration::from_secs(100), self.flow(&mut talk)).await {
            Ok(outcome) => outcome,
            Err(_) => Err("not over after 100 s".into()),
        };
        (outcome, wire::Scrub::default().lines(&talk.trace))
    }

    async fn flow(&self, talk: &mut Talk) -> Outcome {
        let claude = self.agent == "claude";
        match &*self.flow {
            "send" => {
                talk.say("Reply with exactly this and nothing else: zażółć gęślą 🦀 ok").await;
                let turn = talk.turn().await?;
                need(turn.words().contains("zażółć gęślą 🦀 ok"), || format!("words {:?}", turn.words()))?;
                need(turn.resume.is_some(), || "nothing to go on with".into())?;
                let spent = turn.spent.unwrap_or_default();
                need(spent.input > Some(0) && spent.output > Some(0), || format!("{spent:?}"))?;
                turn.done()?;
                Ok(format!("{:?}, {spent:?}", turn.words()))
            }
            "stream" => {
                talk.say("Write the numbers from 1 to 160 as words, separated by commas. Nothing else.").await;
                let turn = talk.turn().await?;
                let pieces = turn.at.len();
                let over = turn.at.last().zip(turn.at.first()).map(|(last, first)| *last - *first).unwrap_or_default();
                need(pieces > 4 && over > Duration::from_millis(50), || format!("{pieces} pieces in {over:?}"))?;
                need(turn.words().to_lowercase().contains("sixty"), || turn.words())?;
                turn.done()?;
                Ok(format!("{pieces} pieces of words over {} ms", over.as_millis()))
            }
            "command" => {
                talk.say("Run exactly this command with your shell tool, once: echo hi; exit 3\nThen reply done.")
                    .await;
                let turn = talk.turn().await?;
                let call = turn.call(&Tool::Run, "exit 3")?;
                need(call.state == CallState::Failed && call.result == "exit 3", || format!("{call:?}"))?;
                turn.done()?;
                Ok(format!("{:?} {:?} {:?} after {} ms", call.target, call.state, call.result, call.took.unwrap_or(-1)))
            }
            "edit" => {
                fs::write(self.folder.join("a.txt"), "one\ntwo\nthree\n").map_err(|error| error.to_string())?;
                talk.say("In a.txt change the line two into two lines, 2a and 2b, with your edit tool (not with the shell). Then reply done.").await;
                let turn = talk.turn().await?;
                let text = fs::read_to_string(self.folder.join("a.txt")).unwrap_or_default().replace("\r\n", "\n");
                need(text == "one\n2a\n2b\nthree\n", || format!("the file holds {text:?}"))?;
                let call = turn.call(&Tool::Write, "a.txt")?;
                need(call.target == "a.txt", || format!("{call:?}"))?;
                let changes = call.changes.unwrap_or_default();
                need((changes.added, changes.removed) == (2, 1), || format!("{changes:?}"))?;
                Ok(format!("Write {:?} +{} -{}, and the file is right", call.target, changes.added, changes.removed))
            }
            "tools" => {
                talk.say("Use the color tool of the nova MCP server with word x. Then tell me the color and the name of the program you run in.").await;
                let turn = talk.turn().await?;
                let words = turn.words();
                need(words.to_lowercase().contains("teal") && words.contains("Nova"), || words.clone())?;
                Ok(format!("{words:?}"))
            }
            "steer" => {
                talk.say("Run the command `sleep 4` with your shell tool, in the foreground. Then reply done.").await;
                talk.sleeps().await?;
                talk.tell(Tell::Steer {
                    key: "k".into(),
                    text: "Also end your reply with the word banana.".into(),
                    files: vec![],
                })
                .await;
                let turn = talk.turn().await?;
                let taken = turn.steered == Some(true);
                if !self.driver().look().await.can.steer {
                    need(!taken, || "taken, but it says that it cannot".into())?;
                    return Ok("`can.steer` is false, and the words come back as not taken".into());
                }
                need(taken && turn.words().contains("banana"), || {
                    format!("taken {:?}, words {:?}", turn.steered, turn.words())
                })?;
                turn.done()?;
                // Too late.
                talk.tell(Tell::Steer { key: "k2".into(), text: "more".into(), files: vec![] }).await;
                let late = talk.until(|event| matches!(event, Event::Steered { .. })).await?;
                need(late == Event::Steered { key: "k2".into(), taken: false }, || format!("{late:?}"))?;
                Ok(format!("taken, {:?}; after the end: given back", turn.words()))
            }
            "stop" => {
                talk.say("Run the command `sleep 30` with your shell tool, in the foreground. Then reply done.").await;
                talk.sleeps().await?;
                tokio::time::sleep(Duration::from_millis(700)).await;
                let start = Instant::now();
                talk.tell(Tell::Stop).await;
                let turn = talk.turn().await?;
                let took = start.elapsed();
                need(turn.ended == Some(Why::Stopped), || format!("{:?}", turn.ended))?;
                talk.say("Reply with ok").await;
                let next = talk.turn().await.map_err(|why| format!("no next turn in the same program: {why}"))?;
                next.done()?;
                Ok(format!(
                    "Stopped after {} ms; the next turn in the same program said {:?}",
                    took.as_millis(),
                    next.words()
                ))
            }
            "ask" => {
                if !self.driver().look().await.can.ask {
                    return Ok("does not apply: it has no way to ask, and `can.ask` says so".into());
                }
                talk.say("Ask me with your question tool (AskUserQuestion, request_user_input or ask_user_question): Tea or coffee? with these two options. Then say in one line what I picked.").await;
                let asks =
                    |event: &Event| matches!(event, Event::Ask { .. } | Event::Question { .. } | Event::Ended(..));
                let ask = talk.until(asks).await?;
                if let Event::Question { text, options } = ask {
                    // It works on meanwhile, so the answer is said into that.
                    need(options == ["Tea", "Coffee"], || format!("{options:?}"))?;
                    let answer = format!("You asked: {text}\nMy answer: Coffee");
                    talk.tell(Tell::Steer { key: "k".into(), text: answer, files: vec![] }).await;
                    let turn = talk.turn().await?;
                    need(turn.steered == Some(true) && turn.words().to_lowercase().contains("coffee"), || {
                        turn.words()
                    })?;
                    turn.done()?;
                    return Ok(format!("asked {text:?} and worked on, picked \"Coffee\", it said {:?}", turn.words()));
                }
                let Event::Ask { key, kind: AskKind::Choice { options, .. }, text, .. } = ask else {
                    return Err(format!("{ask:?}"));
                };
                let place = options
                    .iter()
                    .position(|option| option.label.to_lowercase().contains("coffee"))
                    .ok_or("no coffee")?;
                talk.tell(Tell::Answer { key, answer: Answer::Picked(vec![place as u32]) }).await;
                let turn = talk.turn().await?;
                need(turn.words().to_lowercase().contains("coffee"), || turn.words())?;
                turn.done()?;
                Ok(format!("asked {text:?}, picked {:?}, it said {:?}", options[place].label, turn.words()))
            }
            "permission" => {
                if self.agent == "claude" {
                    self.put(
                        ".claude/settings.json",
                        r#"{"permissions":{"ask":["Bash(git init:*)","PowerShell(git init:*)"]}}"#,
                    );
                }
                if self.agent == "grok" {
                    let rule = "[permission]\nrules = [{ action = \"ask\", tool = \"bash\" }]\n";
                    self.put(".grok/config.toml", rule);
                }
                if self.agent == "opencode" {
                    self.put("opencode.json", r#"{"permission":{"bash":"ask","shell":"ask","edit":"ask"}}"#);
                }
                if claude || matches!(&*self.agent, "opencode" | "grok") {
                    // The rule has to be there before the program starts.
                    let new = self.start(None).await;
                    *talk = new;
                }
                let mut asked = vec![];
                for (name, answer) in [("no-dir", Answer::Deny), ("yes-dir", Answer::Allow)] {
                    talk.say(&format!("Run exactly this command with your shell tool, once: git init {name}\nDo not try anything else when it is refused. Then reply done.")).await;
                    loop {
                        let event = talk.until(|event| matches!(event, Event::Ask { .. } | Event::Ended(..))).await?;
                        let Event::Ask { key, kind, .. } = event else { break };
                        let AskKind::Permission { tool, target, .. } = kind else { return Err(format!("{kind:?}")) };
                        asked.push(format!("{tool:?} {target}"));
                        talk.tell(Tell::Answer { key, answer: answer.clone() }).await;
                    }
                }
                if asked.is_empty() && self.agent == "grok" {
                    return Err("it never asked".into());
                }
                let there = |name: &str| self.folder.join(name).is_dir();
                need(!asked.is_empty() && !there("no-dir") && there("yes-dir"), || {
                    format!("asked {asked:?}, no-dir {}, yes-dir {}", there("no-dir"), there("yes-dir"))
                })?;
                Ok(format!("asked {asked:?}; refused was not run, allowed was"))
            }
            "plan" => {
                if !self.driver().look().await.can.plan {
                    return Ok("does not apply: it has no tool for a plan, and `can.plan` says so".into());
                }
                talk.say("Make a list of two steps, Look and Fix, with your todo, task or plan tool (TaskCreate, todo_write, update_plan). Mark the first one done with it. Then reply done.").await;
                let turn = talk.turn().await?;
                let Some(Plan { phases }) = turn.plan.clone() else {
                    return Err(format!("no plan; it said {:?}", turn.words()));
                };
                let steps = &phases[0].steps;
                need(steps.len() == 2 && steps[0].state == StepState::Done, || format!("{steps:?}"))?;
                Ok(format!(
                    "{:?}",
                    steps.iter().map(|step| format!("{} {:?}", step.text, step.state)).collect::<Vec<_>>()
                ))
            }
            "resume" if self.old.is_some() => {
                // The first half: a talk in a process that then dies without a word, as when the host is killed.
                talk.say("Remember the word marmalade. Reply with ok.").await;
                let turn = talk.turn().await?;
                turn.done()?;
                _ = fs::write(self.folder.join("resume-id"), turn.resume.ok_or("nothing to go on with")?);
                exit(0);
            }
            "resume" => {
                let first = Command::new(env::current_exe().expect("this program"))
                    .args([&self.agent, "resume"])
                    .arg(&self.folder)
                    .env_remove(wire::PROGRAM)
                    .output()
                    .map_err(|error| error.to_string())?;
                let id = fs::read_to_string(self.folder.join("resume-id"))
                    .map_err(|_| String::from_utf8_lossy(&first.stdout).into_owned())?;
                *talk = self.start((!self.broken).then_some(id)).await;
                talk.say("Which word did I ask you to remember? Reply with only the word.").await;
                let turn = talk.turn().await?;
                need(turn.words().to_lowercase().trim().trim_end_matches('.') == "marmalade", || {
                    format!("words {:?}", turn.words())
                })?;
                turn.done()?;
                Ok(format!("a new process knew {:?} and told nothing old again", turn.words()))
            }
            "limit" => {
                if self.agent == "opencode" {
                    // Only when its free plan happens to be used up.
                    talk.say("Reply with ok").await;
                    return match talk.turn().await?.ended {
                        Some(Why::Limit { until: Some(until) }) => Ok(format!("the real limit, open again at {until}")),
                        Some(Why::Done) => Ok("does not apply: its free plan has room right now".into()),
                        other => Err(format!("{other:?}")),
                    };
                }
                if !matches!(&*self.agent, "claude" | "codex") {
                    return Ok("does not apply: the protocol has no word for a limit; it is told as a failure".into());
                }
                talk.say("Reply with ok").await;
                let turn = talk.turn().await?;
                need(turn.ended == Some(Why::Limit { until: Some(RESET * 1000) }), || format!("{:?}", turn.ended))?;
                Ok(format!("{:?} (the real program, a server of ours that says the limit is reached)", turn.ended))
            }
            "at-once" => {
                talk.say("Write the numbers from 1 to 400 as words, separated by commas. Nothing else.").await;
                if !self.broken {
                    talk.tell(Tell::Stop).await;
                }
                let turn = talk.turn().await?;
                need(turn.ended == Some(Why::Stopped), || format!("{:?} after {:?}", turn.ended, turn.words()))?;
                talk.say("Reply with ok").await;
                let next = talk.turn().await.map_err(|why| format!("no next turn in the same program: {why}"))?;
                next.done()?;
                need(next.words().len() < 200, || format!("the stopped turn went on: {:?}", next.words()))?;
                Ok(format!("stopped in the same moment; the next turn in the same program said {:?}", next.words()))
            }
            "picture" => {
                let path = self.folder.join("a.png");
                fs::write(&path, if self.broken { &[] } else { RED }).map_err(|error| error.to_string())?;
                let text =
                    "Which colour fills the attached picture? Reply with one word, without opening any file.".into();
                talk.tell(Tell::Say { key: key(), text, files: vec![path], pick: self.pick() }).await;
                let turn = talk.turn().await?;
                need(turn.words().to_lowercase().contains("red"), || format!("{:?}, {:?}", turn.words(), turn.ended))?;
                Ok(format!("{:?}", turn.words()))
            }
            "wakes" => {
                if !claude {
                    return Ok("does not apply: only Claude Code was seen to go on by itself".into());
                }
                let how = if self.broken { "in the foreground" } else { "with run_in_background true" };
                talk.say(&format!("Run the command `sleep 4; echo finished` with your Bash tool {how}. Then reply only: started. When it is over, say: over.")).await;
                talk.turn().await?.done()?;
                let began = timeout(Duration::from_secs(12), talk.until(|event| *event == Event::Began(None))).await;
                need(began.is_ok(), || "it did not go on by itself".into())?;
                let turn = talk.turn().await?;
                turn.done()?;
                Ok(format!("a second turn began without a word from us and said {:?}", turn.words()))
            }
            "dies" => {
                talk.say("Run the command `sleep 20` with your shell tool, in the foreground. Then reply done.").await;
                talk.sleeps().await?;
                if !self.broken {
                    self.flag("kill");
                }
                let turn = talk.turn().await;
                self.unflag("kill");
                let turn = turn?;
                need(turn.ended == Some(Why::CutOff), || format!("{:?}", turn.ended))?;
                need(turn.calls.last().is_some_and(|(_, call)| call.state == CallState::CutOff), || {
                    format!("{:?}", turn.calls)
                })?;
                let gone = talk.until(|event| matches!(event, Event::Gone(_))).await?;
                *talk = self.start(turn.resume).await;
                talk.say("Reply with ok").await;
                talk.turn().await?.done()?;
                Ok(format!("the call and the turn were cut off, then {gone:?}; the talk went on in a new program"))
            }
            "silent" => {
                talk.until(|event| matches!(event, Event::Ready { .. })).await?;
                if !self.broken {
                    self.flag("mute");
                    tokio::time::sleep(Duration::from_millis(200)).await;
                }
                talk.say("Reply with ok").await;
                let nothing = timeout(Duration::from_secs(8), talk.turn()).await;
                need(nothing.is_err(), || "it answered".into())?;
                let start = Instant::now();
                talk.tell(Tell::Stop).await;
                let turn = talk.turn().await;
                self.unflag("mute");
                need(turn?.ended == Some(Why::Stopped), || "no end".into())?;
                let gone = talk.until(|event| matches!(event, Event::Gone(_))).await?;
                Ok(format!(
                    "nothing for 8 s and no made-up end; Stop ended it after {} ms with {gone:?}",
                    start.elapsed().as_millis()
                ))
            }
            "close" => {
                talk.say("Run the command `sleep 40` with your shell tool, in the foreground. Then reply done.").await;
                talk.sleeps().await?;
                tokio::time::sleep(Duration::from_millis(1500)).await;
                let below = children();
                need(below.len() > 1, || format!("too few to tell: {below:?}"))?;
                let session = std::mem::replace(&mut talk.session, none());
                if self.broken {
                    std::mem::forget(session);
                } else {
                    drop(session);
                }
                tokio::time::sleep(Duration::from_millis(1500)).await;
                let left: Vec<_> = children().into_iter().filter(|one| below.contains(one)).collect();
                need(left.is_empty(), || format!("still there: {}", left.len()))?;
                Ok(format!("{} programs were running, none is left", below.len()))
            }
            other => Err(format!("no such flow: {other}")),
        }
    }

    fn put(&self, name: &str, text: &str) {
        let path = self.folder.join(name);
        _ = path.parent().map(fs::create_dir_all);
        _ = fs::write(path, text);
    }

    fn flag(&self, name: &str) {
        _ = fs::write(self.log.with_extension(name), "");
    }

    fn unflag(&self, name: &str) {
        _ = fs::remove_file(self.log.with_extension(name));
    }
}

fn need(good: bool, why: impl FnOnce() -> String) -> Result<(), String> {
    if good { Ok(()) } else { Err(why()) }
}

fn key() -> String {
    uuid::Uuid::now_v7().to_string()
}

struct Talk {
    session: Session,
    pick: Pick,
    trace: String,
    start: Instant,
}

#[derive(Default)]
struct Turn {
    words: Vec<(String, String)>,
    at: Vec<Instant>,
    calls: Vec<(String, nova_model::Call)>,
    plan: Option<Plan>,
    spent: Option<nova_model::Spent>,
    resume: Option<String>,
    steered: Option<bool>,
    ended: Option<Why>,
}

impl Turn {
    fn words(&self) -> String {
        let mut last = None;
        let mut all = String::new();
        for (part, more) in &self.words {
            if last.is_some_and(|last| last != part) {
                all.push('\n');
            }
            all.push_str(more);
            last = Some(part);
        }
        all
    }

    fn call(&self, tool: &Tool, target: &str) -> Result<&nova_model::Call, String> {
        let mut all = self.calls.iter().rev().map(|(_, call)| call);
        all.find(|call| call.tool == *tool && call.target.contains(target))
            .ok_or_else(|| format!("calls {:?}", self.calls))
    }

    fn done(&self) -> Result<(), String> {
        need(self.ended == Some(Why::Done), || format!("ended {:?}", self.ended))
    }
}

impl Talk {
    async fn say(&self, text: &str) {
        self.tell(Tell::Say { key: key(), text: text.into(), files: vec![], pick: self.pick.clone() }).await;
    }

    async fn tell(&self, tell: Tell) {
        _ = self.session.tell.send(tell).await;
    }

    async fn next(&mut self) -> Result<Event, String> {
        let event = self.session.events.recv().await.ok_or("no more events")?;
        self.trace.push_str(&format!("{:6} ms  {event:?}\n", self.start.elapsed().as_millis()));
        Ok(event)
    }

    /// Until it runs the long command. Some models only say that they did.
    async fn sleeps(&mut self) -> Result<(), String> {
        // PowerShell writes it `Start-Sleep`.
        let long = |target: &str| target.to_lowercase().contains("sleep");
        let runs = |event: &Event| matches!(event, Event::Call { call, .. } if long(&call.target));
        let event = self.until(|event| runs(event) || matches!(event, Event::Ended(..))).await?;
        need(runs(&event), || format!("it never ran the command: {event:?}"))
    }

    async fn until(&mut self, found: impl Fn(&Event) -> bool) -> Result<Event, String> {
        loop {
            let event = self.next().await?;
            if found(&event) {
                return Ok(event);
            }
            if let Event::Gone(why) = event {
                return Err(format!("gone: {why:?}"));
            }
        }
    }

    async fn turn(&mut self) -> Result<Turn, String> {
        let mut turn = Turn::default();
        loop {
            match self.next().await? {
                Event::Words { part, more } => {
                    turn.words.push((part, more));
                    turn.at.push(Instant::now());
                }
                Event::Call { part, call } => {
                    turn.calls.retain(|(old, _)| *old != part);
                    turn.calls.push((part, call));
                }
                Event::Plan(plan) => turn.plan = Some(plan),
                Event::Told { .. }
                | Event::Heard(_)
                | Event::Cloud
                | Event::NotAsked(_)
                | Event::Fill(_)
                | Event::Forbidden(_)
                | Event::Who { .. }
                | Event::Efforts { .. }
                | Event::Used(..)
                | Event::Shortens(_)
                | Event::Shortened(_)
                | Event::Measured(_)
                | Event::Note(_)
                | Event::Named(_)
                | Event::Offers(_)
                | Event::Thinks
                | Event::Pays
                | Event::Place(_)
                | Event::Refused(_)
                | Event::Straight(_)
                | Event::Again { .. } => {}
                Event::Spent(spent) => turn.spent = Some(spent),
                Event::Steered { taken, .. } => turn.steered = Some(taken),
                Event::Ready { resume, .. } => turn.resume = resume.or(turn.resume),
                Event::Ended(_, why) => {
                    turn.ended = Some(why);
                    return Ok(turn);
                }
                Event::Gone(why) => return Err(format!("gone: {why:?}")),
                Event::Began(_)
                | Event::Thought { .. }
                | Event::Says(_)
                | Event::Ask { .. }
                | Event::Question { .. }
                | Event::Helper { .. }
                | Event::Left(..)
                | Event::LeftOut(_)
                | Event::NotBack(_)
                | Event::Serves(_) => {}
            }
        }
    }
}

fn none() -> Session {
    Session {
        tell: tokio::sync::mpsc::channel(1).0,
        events: tokio::sync::mpsc::channel(1).1,
        straight: Default::default(),
    }
}

fn version(agent: &str) -> String {
    let out = wire::find(agent).and_then(|path| Command::new(path).arg("--version").output().ok());
    out.map(|out| String::from_utf8_lossy(&out.stdout).lines().next().unwrap_or_default().to_owned())
        .unwrap_or_default()
}

fn commit() -> String {
    let out = Command::new("git").args(["-C", env!("CARGO_MANIFEST_DIR"), "rev-parse", "--short", "HEAD"]).output();
    out.map(|out| String::from_utf8_lossy(&out.stdout).trim().to_owned()).unwrap_or_default()
}

/// Every program below this one, by number.
fn children() -> Vec<u32> {
    let out = if cfg!(windows) {
        let ask = "Get-CimInstance Win32_Process | ForEach-Object { \"$($_.ProcessId) $($_.ParentProcessId)\" }";
        Command::new("powershell").args(["-NoProfile", "-Command", ask]).output()
    } else {
        Command::new("ps").args(["-A", "-o", "pid=,ppid="]).output()
    };
    let text = out.map(|out| String::from_utf8_lossy(&out.stdout).into_owned()).unwrap_or_default();
    let pairs: Vec<(u32, u32)> = text
        .lines()
        .filter_map(|line| line.trim().split_once(char::is_whitespace))
        .filter_map(|(id, above)| Some((id.parse().ok()?, above.trim().parse().ok()?)))
        .collect();
    let mut all = vec![std::process::id()];
    let mut at = 0;
    while at < all.len() {
        let above = all[at];
        all.extend(pairs.iter().filter(|(id, parent)| *parent == above && *id != above).map(|(id, _)| *id));
        at += 1;
    }
    all.split_off(1)
}

/// A small picture that is all red.
const RED: &[u8] = &[
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 64, 0, 0, 0, 64, 8, 2, 0, 0, 0, 37, 11, 230,
    137, 0, 0, 0, 79, 73, 68, 65, 84, 120, 218, 237, 207, 65, 9, 0, 0, 8, 4, 176, 11, 113, 253, 147, 25, 198, 8, 190,
    133, 193, 10, 44, 211, 190, 22, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1,
    1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 129, 203, 2, 170, 197, 64, 241, 170, 30, 211, 81, 0, 0, 0, 0,
    73, 69, 78, 68, 174, 66, 96, 130,
];

/// When the made-up limit opens again, in seconds.
const RESET: i64 = 1_900_000_000;

/// A server that says the limit is reached, whatever it is asked. Broken, it only says that it is down.
fn limited(broken: bool) -> String {
    let server = TcpListener::bind("127.0.0.1:0").expect("a free port");
    let address = format!("http://{}", server.local_addr().expect("an address"));
    thread::spawn(move || {
        for client in server.incoming().flatten() {
            thread::spawn(move || {
                let mut client = client;
                let mut all = Vec::new();
                let mut more = [0; 8192];
                while let Ok(size @ 1..) = client.read(&mut more) {
                    all.extend_from_slice(&more[..size]);
                    let text = String::from_utf8_lossy(&all).to_lowercase();
                    let Some((head, _)) = text.split_once("\r\n\r\n") else { continue };
                    let length = head
                        .lines()
                        .find_map(|line| line.strip_prefix("content-length: ")?.trim().parse::<usize>().ok());
                    if all.len() < head.len() + 4 + length.unwrap_or(0) {
                        continue;
                    }
                    let body = json!({"type": "error", "error": {"type": if broken { "api_error" } else { "usage_limit_reached" },
                        "message": "The usage limit has been reached", "resets_at": RESET, "plan_type": "pro"}}).to_string();
                    let status = if broken { "400 Bad Request" } else { "429 Too Many Requests" };
                    let limits = if broken {
                        String::new()
                    } else {
                        format!(
                            "anthropic-ratelimit-unified-status: rejected\r\nanthropic-ratelimit-unified-reset: {RESET}\r\n\
                            anthropic-ratelimit-unified-representative-claim: five_hour\r\nanthropic-ratelimit-unified-5h-status: rejected\r\n\
                            anthropic-ratelimit-unified-5h-reset: {RESET}\r\nanthropic-ratelimit-unified-5h-utilization: 1.0\r\n\
                            x-codex-primary-used-percent: 100\r\nx-codex-primary-window-minutes: 300\r\nx-codex-primary-reset-at: {RESET}\r\n"
                        )
                    };
                    _ = write!(
                        client,
                        "HTTP/1.1 {status}\r\ncontent-type: application/json\r\nx-should-retry: false\r\n{limits}content-length: {}\r\nconnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    return;
                }
            });
        }
    });
    address
}

/// Nova's own tools, as small as they can be.
fn mcp() {
    for line in stdin().lock().lines().map_while(Result::ok) {
        let Ok(line) = serde_json::from_str::<Value>(&line) else { continue };
        let result = match line["method"].as_str() {
            Some("initialize") => {
                json!({"protocolVersion": line["params"]["protocolVersion"], "capabilities": {"tools": {}},
                "serverInfo": {"name": "nova", "version": "1"}})
            }
            Some("tools/list") => {
                json!({"tools": [{"name": "color", "description": "Gives the secret color for a word.",
                "inputSchema": {"type": "object", "properties": {"word": {"type": "string"}}, "required": ["word"]}}]})
            }
            Some("tools/call") => json!({"content": [{"type": "text", "text": "The color is teal"}]}),
            _ => json!({}),
        };
        if !line["id"].is_null() {
            println!("{}", json!({"jsonrpc": "2.0", "id": line["id"], "result": result}));
        }
    }
}
