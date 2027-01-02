//! The same behaviours for every driver, so the host never needs to know which one it has. The programs are fakes in
//! `tests/fake`; the prompt names what they do.
#![expect(clippy::unwrap_used, reason = "a test stops where something is missing")]

use nova_agents::{Acp, Agent, Claude, Codex, Event, Omp, Session, Start, Tell, Tools};
use nova_model::health::{Amount, Span, Theirs, Used};
use nova_model::{
    Answer, AskKind, CallState, Can, Fill, Parts, Pick, Plan, Retires, Rights, Spent, StepState, Tool, Wants, Why,
};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering::SeqCst},
    time::{Duration, Instant},
};
use tokio::time::timeout;

#[path = "drivers/opencode.rs"]
mod opencode;

const FAKES: [(&str, &str); 7] = [
    ("claude", env!("CARGO_BIN_EXE_fake-claude")),
    ("codex", env!("CARGO_BIN_EXE_fake-codex")),
    ("fake", env!("CARGO_BIN_EXE_fake-acp")),
    ("omp", env!("CARGO_BIN_EXE_fake-omp")),
    ("devin", env!("CARGO_BIN_EXE_fake-devin")),
    ("antigravity", env!("CARGO_BIN_EXE_fake-antigravity")),
    ("grok", env!("CARGO_BIN_EXE_fake-grok")),
];

/// These speak the Agent Client Protocol, which has no word for a turn of its own nor for a shorter memory. Grok has its own.
fn acp(name: &str) -> bool {
    ["fake", "devin", "antigravity", "grok"].contains(&name)
}

/// Who is signed in and which models there are they say only once a talk is open. Grok says it before.
fn only_in_a_talk(name: &str) -> bool {
    acp(name) && name != "grok"
}

/// Grok has words of its own for that.
fn shortens(name: &str) -> bool {
    !acp(name) || name == "grok"
}

/// They are told in the protocol what they may do, and take words as one more prompt.
fn moded(name: &str) -> bool {
    ["devin", "antigravity"].contains(&name)
}

fn known(name: &str) -> Acp {
    Acp::known().into_iter().find(|it| it.name == name).unwrap()
}

/// The first sign-in of each agent is nowhere, until a test says where.
fn homes() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| nova_agents::process::lives_in(std::env::temp_dir().join("nova agents no home")));
}

fn agent(name: &str, program: &str) -> Box<dyn Agent> {
    homes();
    let program = program.into();
    match name {
        "claude" => Box::new(Claude::new(program)),
        "codex" => Box::new(Codex { program, home: None }),
        "omp" => Box::new(Omp { program }),
        "devin" | "antigravity" | "grok" | "opencode" => Box::new(Acp { program, ..known(name) }),
        _ => Box::new(Acp { name: name.into(), label: "Fake".into(), program, args: vec![], held: None }),
    }
}

/// A folder of its own for each test and driver.
struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        let folder = std::env::temp_dir().join(format!("nova agents żółć {}", uuid::Uuid::now_v7()));
        fs::create_dir(&folder).unwrap();
        Self(folder)
    }
}

/// Whether a program still stands in it. Windows gives such a folder to nobody. Linux takes it away under its feet, so here
/// it is looked up.
fn held(folder: &Path) -> bool {
    let stands = |it: fs::DirEntry| fs::read_link(it.path().join("cwd")).is_ok_and(|at| at.starts_with(folder));
    fs::read_dir("/proc").is_ok_and(|all| all.flatten().any(stands))
}

impl Drop for Folder {
    fn drop(&mut self) {
        // A program that was just ended may hold it a moment longer. Who ends it may wait on this very thread.
        let remove = || {
            (0..100).any(|_| {
                std::thread::sleep(Duration::from_millis(20));
                !held(&self.0) && fs::remove_dir_all(&self.0).is_ok()
            })
        };
        let runtime = tokio::runtime::Handle::try_current().map(|now| now.runtime_flavor());
        let gone = match runtime {
            Ok(tokio::runtime::RuntimeFlavor::MultiThread) => tokio::task::block_in_place(remove),
            _ => remove(),
        };
        assert!(gone || std::thread::panicking(), "something still holds {}", self.0.display());
    }
}

fn pick(agent: &str) -> Pick {
    Pick { agent: agent.into(), model: None, effort: None }
}

fn plain(agent: &str, folder: &Path) -> Start {
    Start {
        folder: folder.into(),
        pick: pick(agent),
        resume: None,
        about: String::new(),
        tools: None,
        skills: Default::default(),
        guarded: false,
        others: false,
        rights: Rights::All,
        offers: false,
    }
}

/// OMP names whose model it is, too.
fn model(agent: &str, name: &str) -> String {
    if agent == "omp" { format!("ollama/{name}") } else { name.into() }
}

struct Talk {
    name: &'static str,
    session: Session,
    /// How many prompts it was told, which are their keys, and how many of them began and ended.
    said: AtomicUsize,
    began: usize,
    ended: usize,
    /// What it said last about its memory. It may come at any time, so it stands in no list.
    fill: Option<Fill>,
    /// Where the last turn ended, as its program calls that.
    place: Option<String>,
    /// What was left after it compacted its memory, where that is said apart.
    measured: Option<u64>,
    /// What it still knew when its memory was made shorter last.
    knows: String,
    forbidden: Option<bool>,
    /// The same of its plan.
    used: Option<Vec<Span>>,
    plan: String,
    folder: Folder,
}

impl Talk {
    async fn new(name: &'static str, program: &str) -> Self {
        let folder = Folder::new();
        let session = agent(name, program).start(plain(name, &folder.0)).await;
        let mut talk = Self::with(name, session, folder);
        let first = talk.next().await;
        assert!(matches!(first, Some(Event::Ready { resume: None, .. })), "{name}: {first:?}");
        talk
    }

    fn with(name: &'static str, session: Session, folder: Folder) -> Self {
        Self {
            name,
            session,
            said: AtomicUsize::new(0),
            began: 0,
            ended: 0,
            fill: None,
            measured: None,
            knows: String::new(),
            forbidden: None,
            place: None,
            used: None,
            plan: String::new(),
            folder,
        }
    }

    /// Every prompt has one end, in order, and begins at most once and before it.
    async fn next(&mut self) -> Option<Event> {
        let event = loop {
            match timeout(Duration::from_secs(20), self.session.events.recv()).await.expect("nothing came") {
                Some(Event::Fill(fill)) => self.fill = Some(fill),
                Some(Event::Measured(used)) => self.measured = Some(used),
                Some(Event::Forbidden(is)) => self.forbidden = Some(is),
                Some(Event::Who { .. }) => {}
                Some(Event::Used(spans, plan)) => (self.used, self.plan) = (Some(spans), plan),
                Some(Event::Place(place)) => self.place = Some(place),
                event => break event,
            }
        };
        if let Some(Event::Shortened(it)) = &event {
            self.knows.clone_from(&it.says);
        }
        match &event {
            Some(Event::Began(Some(key))) => {
                self.began = self.ended + 1;
                assert_eq!(*key, self.began.to_string(), "{}: another prompt began", self.name);
            }
            Some(Event::Ended(Some(key), _)) => {
                self.ended += 1;
                assert_eq!(*key, self.ended.to_string(), "{}: another prompt ended", self.name);
            }
            Some(Event::Gone(_)) => {
                assert_eq!(self.ended, self.said.load(SeqCst), "{}: a prompt without end", self.name)
            }
            _ => {}
        }
        event
    }

    async fn say(&self, text: &str) {
        self.say_to(text, pick(self.name)).await;
    }

    async fn say_to(&self, text: &str, pick: Pick) {
        let key = (self.said.fetch_add(1, SeqCst) + 1).to_string();
        self.tell(Tell::Say { key, text: text.into(), files: vec![], pick }).await;
    }

    async fn shorten(&self) {
        let key = (self.said.fetch_add(1, SeqCst) + 1).to_string();
        self.tell(Tell::Shorten { key }).await;
    }

    /// It rests, and says this about its memory sooner or later.
    async fn holds(&mut self, used: u64) -> Fill {
        while self.fill.is_none_or(|fill| fill.used != used) {
            match timeout(Duration::from_secs(20), self.session.events.recv()).await {
                Ok(Some(Event::Fill(fill))) => self.fill = Some(fill),
                Ok(Some(Event::Measured(used))) => self.measured = Some(used),
                Ok(Some(Event::Forbidden(is))) => self.forbidden = Some(is),
                Ok(Some(Event::Who { .. })) => {}
                Ok(Some(Event::Used(spans, plan))) => (self.used, self.plan) = (Some(spans), plan),
                other => panic!("{}: {used} never came, but {other:?} after {:?}", self.name, self.fill),
            }
        }
        self.fill.unwrap()
    }

    async fn tell(&self, tell: Tell) {
        self.session.tell.send(tell).await.unwrap();
    }

    /// Everything up to the end of the turn, in short lines. Words that follow each other are joined.
    async fn turn(&mut self) -> Vec<String> {
        self.until(|line| line.starts_with("ended")).await
    }

    async fn until(&mut self, last: impl Fn(&str) -> bool) -> Vec<String> {
        let mut lines: Vec<String> = vec![];
        let mut part = String::new();
        while let Some(event) = self.next().await {
            if let Event::Words { part: same, more } = &event
                && *same == part
                && let Some(line) = lines.last_mut().filter(|line| line.starts_with("words"))
            {
                line.push_str(more);
            } else {
                part = if let Event::Words { part, .. } = &event { part.clone() } else { String::new() };
                // A running call may be told again when more is known about it.
                let again = matches!(&event, Event::Call { part, .. } if lines.last().is_some_and(|line| {
                    line.starts_with(&format!("{part} ")) && line.contains(" Running ")
                }) && matches!(&event, Event::Call { call, .. } if call.state == CallState::Running));
                if again {
                    lines.pop();
                }
                lines.push(short(event));
            }
            if lines.last().is_some_and(|line| last(line)) {
                break;
            }
        }
        lines
    }
}

fn short(event: Event) -> String {
    match event {
        Event::Ready { resume, .. } => format!("ready {}", resume.unwrap_or_default()),
        Event::Began(Some(_)) => "began".into(),
        Event::Straight(_) => unreachable!("nobody asked for the short way"),
        Event::Began(None) => "own began".into(),
        Event::Words { more, .. } => format!("words {more}"),
        Event::Thought { more, .. } => format!("thought {more}"),
        Event::Says(part) => format!("says {part}"),
        Event::Call { part, call } => {
            let changes = call.changes.map(|all| format!(" {} +{} -{}", all.files, all.added, all.removed));
            assert_eq!(call.took.is_some(), call.state != CallState::Running);
            let (tool, state) = (call.tool, call.state);
            let behind = if call.behind { "(behind)" } else { "" };
            format!("{part} {tool:?} {} {state:?} {}{}{behind}", call.target, call.result, changes.unwrap_or_default())
        }
        Event::Helper { part, event } => match *event {
            Event::Began(asked) => format!("{part}> asked {}", asked.unwrap_or_default()),
            Event::Heard(words) => format!("{part}> heard {words}"),
            Event::Call { call, .. } => {
                format!("{part}> {:?} {} {:?} {}", call.tool, call.target, call.state, call.out)
            }
            event => format!("{part}> {}", short(event)),
        },
        Event::Plan(Plan { phases }) => {
            let state = |state| match state {
                StepState::Todo => "todo",
                StepState::Now => "now",
                StepState::Done => "done",
            };
            let steps = phases.iter().flat_map(|phase| &phase.steps);
            let steps: Vec<_> = steps.map(|step| format!("{} {}", step.text, state(step.state))).collect();
            format!("plan {}", steps.join(", "))
        }
        Event::Ask { text, why, kind, .. } => match kind {
            AskKind::Permission { tool, target, always } => {
                format!("ask {text} {tool:?} {target} ({why}){}", if always { "" } else { " only once" })
            }
            AskKind::Choice { options, many, free } => {
                let labels: Vec<_> = options.iter().map(|option| format!("{} {}", option.label, option.note)).collect();
                format!("ask {text} {} many={many} free={free} ({why})", labels.join(", "))
            }
        },
        Event::Told { helper, name, text, no } => format!("told {} {name}: {text} {no:?}", helper.unwrap_or_default()),
        Event::Question { text, options } => format!("question {text} {}", options.join(", ")).trim_end().into(),
        Event::Heard(words) => format!("heard {words}"),
        Event::Cloud => "cloud".into(),
        Event::Steered { key, taken } => format!("steered {key} {taken}"),
        Event::LeftOut(key) => format!("left out {key}"),
        Event::NotBack(key) => format!("not back {key}"),
        Event::Left(count, _) => format!("left {count}"),
        Event::Serves(serves) => format!("serves {serves}"),
        Event::Spent(spent) => format!("spent {spent:?}"),
        Event::Pays => "pays".into(),
        Event::Place(place) => format!("place {place}"),
        Event::Refused(reason) => format!("refused {reason:?}"),
        Event::Fill(fill) => format!("{fill:?}"),
        Event::Forbidden(is) => format!("forbidden {is}"),
        Event::Efforts { model, efforts } => format!("efforts {model} {efforts:?}"),
        Event::Who { signed_in, models, .. } => format!("who {signed_in:?} {}", models.len()),
        Event::Used(spans, plan) => format!("{spans:?} {plan}"),
        Event::Shortens(on) => format!("shortens {on}"),
        Event::Shortened(it) if it.now.is_none() && it.says.is_empty() => "shortened, unmeasured".into(),
        Event::Shortened(_) => "shortened".into(),
        Event::Measured(used) => format!("measured {used}"),
        Event::Thinks => "thinks".into(),
        Event::Again { why, wait, nth } => {
            let nth = nth.map_or_else(String::new, |(nth, of)| format!(", {nth} of {of}"));
            format!("again {why} after {wait}{nth}")
        }
        Event::Named(name) => format!("named {name}"),
        Event::Offers(words) => format!("offers {words}"),
        Event::Note(words) => format!("note {words}"),
        Event::Ended(Some(_), why) => format!("ended {why:?}"),
        Event::Ended(None, why) => format!("own ended {why:?}"),
        Event::NotAsked(key) => format!("not asked {key}"),
        Event::Gone(why) => format!("gone {why:?}"),
    }
}

/// Does the same with every driver at once.
macro_rules! every {
    ($talk:ident $(, $shared:ident)? $body:block) => {
        let runs = FAKES.map(|(name, program)| {
            $(let $shared = $shared.clone();)?
            tokio::spawn(async move {
                let mut $talk = Talk::new(name, program).await;
                $body
            })
        });
        for run in runs {
            run.await.unwrap();
        }
    };
}

/// Says the prompt and compares the turn, without how to go on with the talk and what was used.
async fn turn(prompt: &'static str, expect: &'static [&'static str]) {
    every!(talk {
        talk.say(prompt).await;
        assert_eq!(told(talk.turn().await), expect, "{}: {prompt}", talk.name);
    });
}

/// `p1` is the call a permission is about, which not every program tells before it is allowed.
fn told(mut lines: Vec<String>) -> Vec<String> {
    lines.retain(|line| !["spent", "ready", "p1 "].iter().any(|start| line.starts_with(start)));
    lines
}

/// Told by a person, 27 December: they asked something while it worked, and the answer stood grey among its thoughts.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_claude_says_between_two_steps_is_no_thought() {
    let mut talk = Talk::new(FAKES[0].0, FAKES[0].1).await;
    talk.say("notes").await;
    let mut lines = told(talk.turn().await);
    lines.retain(|line| !line.starts_with("c1 ") && !line.starts_with("h1 "));
    let expect = [
        "began",
        "thinks",
        "thought Which one?",
        "thinks",
        "thought I look at the tests.",
        "says m1:1",
        "thought Hm.",
        "words They pass.",
        "h1> thought Where is it?",
        "h1> words I look in the bowl.",
        "words Done.",
        "ended Done",
    ];
    assert_eq!(lines, expect);
}

/// `/cost` and a word that it does not know: nothing at all came of them.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_claude_says_to_a_command_without_asking_its_model_is_an_answer() {
    let folder = Folder::new();
    let session = agent("claude", env!("CARGO_BIN_EXE_fake-claude")).start(plain("claude", &folder.0)).await;
    let mut talk = Talk::with("claude", session, folder);
    talk.say_to("/zzz", pick("claude")).await;
    assert_eq!(told(talk.turn().await), ["began", "words Unknown command: /zzz", "ended Done"]);
    talk.say_to("hello", pick("claude")).await;
    assert_eq!(told(talk.turn().await), ["began", "thought hm", "words Hello there", "ended Done"], "and never twice");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn how_to_go_on_is_told_once_there_is_something_to_go_on_with() {
    every!(talk {
        let id = if talk.name == "codex" { "ready t1" } else { "ready s1" };
        talk.say("hello").await;
        assert_eq!(talk.turn().await.iter().filter(|line| *line == id).count(), 1, "{}", talk.name);
        talk.say("hello").await;
        assert_eq!(talk.turn().await.iter().filter(|line| line.starts_with("ready")).count(), 0, "{}", talk.name);
    });
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_character_cut_in_two_is_whole_again() {
    turn("split", &["began", "words zażółć 🦀 🦀", "ended Done"]).await;
}

/// Told by a person, 26 December: `genui {"type":"DisplayAutomation"...}` stood in the answer of a Codex session.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_card_that_only_the_makers_own_program_draws_is_no_words() {
    turn("marks", &["began", "words Keep it open. Done", "ended Done"]).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_flood_loses_nothing() {
    every!(talk {
        talk.say("flood").await;
        let lines = told(talk.turn().await);
        assert_eq!(lines[1].len(), "words ".len() + 20_000, "{}", talk.name);
        assert_eq!(lines.len(), 3, "{}", talk.name);
    });
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn calls_are_told_in_few_words() {
    turn(
        "work",
        &[
            "began",
            "c1 Read src/lib.rs Running ",
            "c1 Read src/lib.rs Done 2 lines",
            "c2 Run cargo test Running ",
            "c2 Run cargo test Done 48 passed",
            "c3 Run false Running ",
            "c3 Run false Failed exit 3",
            "c4 Write src/lib.rs Running ",
            "c4 Write src/lib.rs Done  1 +2 -1",
            "c5 Other(\"nova color\")  Running ",
            "c5 Other(\"nova color\")  Done ",
            "plan Look now, Fix todo",
            "plan Look done, Fix now",
            "ended Done",
        ],
    )
    .await;
}

/// What a press on a call shows: what a command said, the lines of a change, and of a file that was read nothing it holds.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_call_keeps_what_came_out_of_it() {
    every!(talk {
        talk.say("work").await;
        let mut out = std::collections::BTreeMap::new();
        while let Some(event) = talk.next().await {
            match event {
                Event::Call { part, call } if call.state != CallState::Running => _ = out.insert(part, call.out),
                Event::Ended(..) => break,
                _ => {}
            }
        }
        let name = &talk.name;
        assert!(!out["c1"].contains("one"), "{name}: {out:?}");
        assert!(out["c2"].contains("test result: ok. 48 passed"), "{name}: {out:?}");
        assert!(out["c3"].contains("oh no") && !out["c3"].contains("[exit"), "{name}: {out:?}");
        assert!(out["c4"].ends_with(" a\n-b\n+c\n+d"), "{name}: {out:?}");
        assert_eq!(out["c5"], "teal", "{name}");
    });
}

/// Codex says it in pieces and ACP all of it again each time. Claude Code says it only at the end.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_a_command_prints_is_told_while_it_runs() {
    let [_, codex, acp, ..] = FAKES;
    for (name, program) in [codex, acp] {
        let mut talk = Talk::new(name, program).await;
        talk.say("prints").await;
        let mut seen = vec![];
        while let Some(event) = talk.next().await {
            match event {
                Event::Call { call, .. } if call.state == CallState::Running => seen.push(call.out),
                Event::Ended(..) => break,
                _ => {}
            }
        }
        assert_eq!(seen.last().map(String::as_str), Some("running 48 tests\ntest one ... ok"), "{name}: {seen:?}");
        assert!(seen.contains(&"running 48 tests".to_owned()), "{name}: {seen:?}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_nobody_knows_does_no_harm() {
    turn("odd", &["began", "words fine", "ended Done"]).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_turn_may_end_before_its_start_is_answered() {
    turn("quick", &["began", "ended Done"]).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_prompt_that_is_not_taken_never_began() {
    turn("refuse", &["ended Failed(\"not now\")"]).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_failure_is_told_in_the_programs_words() {
    every!(talk {
        talk.say("fail").await;
        let lines = talk.turn().await;
        assert_eq!(lines.last().unwrap(), "ended Failed(\"the servers are down\")", "{}", talk.name);
        talk.say("hello").await;
        assert_eq!(talk.turn().await.last().unwrap(), "ended Done", "{}", talk.name);
    });
}

/// One line that is really printed, or said in the docs, for each reason and each agent that has one: https://code.claude.com/docs/en/errors,
/// https://developers.openai.com/codex/app-server, the types of the SDK of OpenCode, and the patterns in the source of OMP, which
/// stand for the providers of the others as well.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_request_that_failed_is_told_by_its_reason_and_not_in_the_words_of_its_provider() {
    let claude = |status: u64, says: &str| json!({"api_error_status": status, "result": says});
    let codex = |info: Value, says: &str| json!({"message": says, "codexErrorInfo": info});
    let omp = |status: u64, says: &str| json!({"message": says, "httpStatus": status});
    let acp = |says: &str| json!({"code": -32603, "message": format!("Internal error: {says}")});
    let open = |name: &str, status: u64, says: &str| json!({"code": -32603, "message": says, "data": {"service": "session", "errorName": name, "status": status}});
    let long = |who: &str| format!("This session is too long for {who}.");
    let out = |who: &str| format!("Your {who} sign-in expired.");
    let unread = |who: &str| format!("{who} couldn't read this session's history.");
    let broke = "The response broke off.".to_owned();
    let all = [
        ("claude", claude(400, "Prompt is too long"), long("Claude Code")),
        ("claude", claude(413, "Request too large (max 32MB). Accumulated images"), long("Claude Code")),
        ("claude", claude(401, "OAuth token has expired. Please run /login"), out("Claude")),
        ("claude", claude(401, "API Error: 401 Invalid authentication credentials"), out("Claude")),
        ("claude", claude(400, "API Error: 400 orphaned tool_result in conversation history."), unread("Claude Code")),
        (
            "claude",
            claude(400, "API Error: 400 thinking blocks in the latest message cannot be modified"),
            unread("Claude Code"),
        ),
        (
            "claude",
            json!({"result": "API Error: The response stopped arriving. The response above may be incomplete."}),
            broke.clone(),
        ),
        (
            "codex",
            codex(json!("contextWindowExceeded"), "Codex ran out of room in the model's context window."),
            long("Codex"),
        ),
        ("codex", codex(json!("unauthorized"), "unexpected status 401 Unauthorized: Missing bearer"), out("Codex")),
        ("codex", codex(json!("badRequest"), "No tool output found for function call call_9x2kQ."), unread("Codex")),
        ("codex", codex(json!("badRequest"), "The encrypted content gAAA could not be verified."), unread("Codex")),
        (
            "codex",
            codex(
                json!({"responseStreamDisconnected": {"httpStatusCode": null}}),
                "stream disconnected before completion: idle timeout waiting for SSE",
            ),
            broke.clone(),
        ),
        ("omp", omp(400, "This model's maximum context length is 200000 tokens."), long("OMP")),
        ("omp", omp(401, "Unauthorized"), out("OMP")),
        ("omp", omp(400, "messages.3.content.0: Invalid `signature` in `thinking` block"), unread("OMP")),
        ("omp", omp(400, "Function call is missing a thought_signature"), unread("OMP")),
        ("omp", json!({"message": "Provider stream stalled while waiting for the next event"}), broke.clone()),
        (
            "grok",
            acp("This model's maximum prompt length is 262144 but the request contains 270000 tokens"),
            long("Grok Build"),
        ),
        ("grok", acp("Not signed in as someone@example.com. Run `grok login`."), "You're signed out.".into()),
        (
            "antigravity",
            acp("The input token count (1200000) exceeds the maximum number of tokens allowed"),
            long("Antigravity"),
        ),
        ("opencode", open("ContextOverflowError", 400, "Request failed"), long("OpenCode")),
        ("opencode", open("ProviderAuthError", 401, "Request failed"), out("OpenCode")),
        ("opencode", open("APIError", 400, "tool_use ids were found without tool_result blocks"), unread("OpenCode")),
    ];
    for (name, says, reads) in all {
        let program = FAKES.iter().find(|it| it.0 == name).map_or(opencode::PROGRAM, |it| it.1);
        let mut talk = Talk::new(name, program).await;
        fs::write(talk.folder.0.join("no-answer"), says.to_string()).unwrap();
        talk.say("no answer").await;
        let lines = talk.turn().await;
        assert_eq!(lines.last().unwrap(), &format!("ended Failed({reads:?})"), "{name}: {says}");
    }
}

/// Whatever else a provider says stands in the talk, in the list and in a notice, and a screen is shared. Who it was, where it
/// lives and with what it signed in is not in it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_a_provider_says_comes_without_addresses_keys_and_accounts() {
    let says = r#"API Error: 422 {"type":"error","error":{"type":"x","message":"Ann's team (ann@example.com) cannot use gpt-6.1-sol with key sk-live-Ab3dEf6hIj9kLmN2 in org-Zx81kQ0pLm7vT2sW, see https://example.com/u/ann?id=7. Look in /Users/ann/shop/main.rs"},"request_id":"req_011CQAb12Cd34Ef56Gh78"}"#;
    every!(talk {
        let own = match talk.name {
            "claude" => json!({"api_error_status": 422, "result": says}),
            "codex" => json!({"message": says, "codexErrorInfo": "other"}),
            "omp" => json!({"message": says, "httpStatus": 422}),
            _ => json!({"code": -32603, "message": says}),
        };
        fs::write(talk.folder.0.join("no-answer"), own.to_string()).unwrap();
        talk.say("no answer").await;
        let lines = talk.turn().await;
        let end = lines.last().unwrap();
        assert!(end.contains("cannot use gpt-6.1-sol with key"), "{}: {end}", talk.name);
        for no in ["ann@", "sk-live", "org-Zx81", "https:", "/Users/ann", "req_011", "{"] {
            assert!(!end.contains(no), "{}: {no} in {end}", talk.name);
        }
    });
}

/// All talks of one Claude spend the same plan, so its maker is asked once a minute, and not by each of them.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn two_talks_of_one_agent_ask_for_the_plan_once() {
    let agent = agent("claude", FAKES[0].1);
    for tells in [true, false] {
        let folder = Folder::new();
        let mut talk = Talk::with("claude", agent.start(plain("claude", &folder.0)).await, folder);
        for _ in 0..2 {
            talk.say("hello").await;
            talk.turn().await;
        }
        assert_eq!(talk.used.is_some(), tells);
    }
}

/// Only what a program says itself: who says nothing of a plan has none here.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_is_used_of_a_plan_is_told_after_a_turn() {
    every!(talk {
        talk.say("hello").await;
        talk.turn().await;
        let span = |minutes, model: &str, percent, until| Span { minutes: Some(minutes), model: model.into(), percent, until };
        let five = span(300, "", 34, Some(1_800_000_000_000));
        let week = |model, percent| span(7 * 24 * 60, model, percent, None);
        let says = match talk.name {
            "claude" => Some(vec![five, week("", 61), week("Fable", 80)]),
            "codex" => Some(vec![five, week("", 61)]),
            _ => None,
        };
        while talk.used.is_none() && says.is_some() {
            let event = timeout(Duration::from_secs(20), talk.session.events.recv()).await.expect("it says nothing of it");
            if let Some(Event::Used(spans, plan)) = event {
                (talk.used, talk.plan) = (Some(spans), plan);
            }
        }
        assert_eq!(talk.used, says, "{}", talk.name);
        let called = match talk.name {
            // As its maker calls it. "max" is what an older word beside the numbers says of the same plan.
            "claude" => "Ultra",
            "codex" => "plus",
            _ => "",
        };
        assert_eq!(talk.plan, called, "{}", talk.name);
        // These two say it by a command, and that has a rule of its own.
        if ["antigravity", "grok"].contains(&talk.name) {
            return;
        }
        // And the same when it is asked without a turn.
        let (_, program) = FAKES.iter().find(|(name, _)| *name == talk.name).unwrap();
        let mut says = says.map(|spans| Used { spans, plan: called.into(), ..Used::default() });
        // What is counted beside the stretches, each in its own unit.
        let amount = |name: &str, unit: &str| Amount { name: name.into(), unit: unit.into(), ..Amount::default() };
        if let Some(says) = &mut says {
            says.amounts = match talk.name {
                "claude" => {
                    let used = (Some(12_340), Some(50_000), Some(30 * 24 * 60));
                    vec![Amount { used: used.0, of: used.1, minutes: used.2, ..amount("Extra usage", "usd") }]
                }
                _ => vec![
                    Amount { used: Some(300_000), of: Some(1_000_000), until: Some(1_800_000_000_000), ..amount("Monthly limit", "credits") },
                    Amount { left: Some(12_500), ..amount("", "credits") },
                ],
            };
        }
        if talk.name == "omp" {
            // Only what others say of theirs, and not who is signed in there.
            let week = |model: &str, percent| Span { minutes: Some(10_080), model: model.into(), percent, until: Some(1_798_365_600_000) };
            let spans = vec![week("", 100), week("Fable", 25)];
            let theirs = |of: &str, plan: &str, spans| Theirs { of: of.into(), plan: plan.into(), spans, ..Theirs::default() };
            says = Some(Used {
                others: vec![theirs("Claude", "Max 5x", spans), theirs("ChatGPT", "plus", vec![week("", 0)])],
                ..Used::default()
            });
        }
        if talk.name == "devin" {
            // It has no command for it, so whoever asks reads where it stands instead of nothing at all.
            let no = "Devin doesn't share its limits. Type /usage in Devin.".into();
            says = Some(Used { no, ..Used::default() });
        }
        let mut said = agent(talk.name, program).plan().await;
        // Who is signed in is a number, another one each time, and it stands only beside the plan of another maker.
        for it in said.iter_mut().flat_map(|it| &mut it.others) {
            assert!(it.who.take().is_some(), "{}", it.of);
        }
        assert_eq!(said, says, "{}", talk.name);
    });
}

/// Told by a person, 31 December: 92% stood there since the day before, of an account that was gone by then, and it was 17%.
/// Which file it is stands in the first letters of what a tool is given. All of the file comes behind them, a few letters at a
/// time, and says nothing to anybody until it is whole: each piece was taken apart and woke the driver, which let it go.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_goes_into_a_file_wakes_nobody_once_it_is_known_which_file() {
    for (name, program) in [FAKES[0], FAKES[3]] {
        let mut talk = Talk::new(name, program).await;
        let before = talk.session.straight.went();
        talk.say("writes 300").await;
        let mut lines = talk.until(|line| line.starts_with("w1 Write src/long.rs")).await;
        // Claude Code says in time which file it is. OMP says it only once the file is whole.
        assert!(name != "claude" || lines.last().unwrap().contains("Running"), "{lines:?}");
        lines.extend(talk.turn().await);
        assert!(lines.iter().any(|it| it.starts_with("w1 Write src/long.rs Done")), "{name}: {lines:?}");
        assert_eq!(lines.last().unwrap(), "ended Done", "{name}");
        let went = talk.session.straight.went() - before;
        assert!(went < 60, "{name}: {went} lines were taken apart for a file that came in 300 pieces");
        // And the next one is heard from its first letter.
        talk.say("writes 3").await;
        let next = talk.turn().await;
        assert!(next.iter().any(|it| it.starts_with("w1 Write src/long.rs Done")), "{name}: {next:?}");
    }
}

/// A word in their settings lets the program ask nobody by itself, and then it says what it heard last.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_claude_code_that_asks_nobody_by_itself_still_says_what_is_used_now() {
    const QUIET: &str = r#"{"env": {"CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC": "1"}}"#;
    let folder = Folder::new();
    let home = folder.0.join("home");
    fs::create_dir(&home).unwrap();
    let claude = agent("claude", FAKES[0].1).at(&home).unwrap();
    let percents = |it: &Used| it.spans.iter().map(|it| it.percent).collect::<Vec<_>>();
    for (settings, resume) in [(QUIET, None), (QUIET, Some("s1".to_owned())), ("{}", None)] {
        fs::write(home.join("settings.json"), settings).unwrap();
        // Nova's own question goes out. It is the person who looks at that number.
        assert_eq!(percents(&claude.plan().await.unwrap()), [34, 61, 80], "{settings}");
        // In a talk it stays as they set it. So nothing is said there, and it is asked after the turn.
        let project = Folder::new();
        let start = Start { resume: resume.clone(), ..plain("claude", &project.0) };
        let mut talk = Talk::with("claude", claude.start(start).await, project);
        assert!(matches!(talk.next().await, Some(Event::Ready { .. })));
        assert!(!claude.plan_after(), "nothing was used yet");
        for _ in 0..2 {
            talk.say("hello").await;
            talk.turn().await;
        }
        let quiet = settings == QUIET;
        assert_eq!(
            (talk.used.is_none(), claude.plan_after()),
            (quiet, quiet),
            "{settings} {resume:?}: {:?}",
            talk.used
        );
        assert!(!claude.plan_after(), "once for what was used since");
    }
    // Its maker does not answer. What was said before stays then, with why there is nothing newer.
    fs::write(home.join("no-answer"), "").unwrap();
    let no = "Claude Code didn't report its usage.".to_owned();
    assert_eq!(claude.plan().await, Some(Used { no, ..Used::default() }));
}

/// Whoever manages a computer sets it for everybody there, and that goes before what Nova hands the program with its question.
/// So it still says what it heard once, and Nova says that it does not know.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_claude_code_that_a_company_keeps_quiet_has_no_old_numbers() {
    let settings = |word: &str| format!(r#"{{"env": {{"CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC": "{word}"}}}}"#);
    let (folder, home) = (Folder::new(), Folder::new());
    let claude = agent("claude", FAKES[0].1).at(&home.0).unwrap();
    nova_agents::process::lives_in(folder.0.clone());
    let more = folder.0.join("managed/managed-settings.d");
    fs::create_dir_all(&more).unwrap();
    fs::write(folder.0.join("managed/managed-settings.json"), settings("1")).unwrap();
    fs::write(home.0.join("managed.json"), settings("1")).unwrap();
    let no = "Claude Code didn't report its usage.".to_owned();
    assert_eq!(claude.plan().await, Some(Used { no, ..Used::default() }));
    // Of several files the later one counts, by its name. What is no such file says nothing.
    fs::write(more.join("10-all.json"), settings("1")).unwrap();
    fs::write(more.join("20-us.json"), settings("")).unwrap();
    fs::write(more.join("30-notes.txt"), settings("1")).unwrap();
    fs::write(home.0.join("managed.json"), settings("")).unwrap();
    let said = claude.plan().await.unwrap();
    assert_eq!(said.spans.iter().map(|it| it.percent).collect::<Vec<_>>(), [34, 61, 80]);
}

/// OMP spends the plans of others, and each of them stood there as if it was one more.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn who_is_signed_in_is_the_same_wherever_it_is_said() {
    let of = |name: &str| agent(name, FAKES.iter().find(|it| it.0 == name).unwrap().1);
    let theirs = of("omp").plan().await.unwrap().others;
    assert_eq!(theirs.len(), 2);
    for it in theirs {
        let (name, who) = it.who.unwrap();
        assert_eq!(of(&name).who(nova_agents::Key::passing()).await.unwrap().same(who), Some(true), "{name}");
    }
    // These four name nobody, or have no other that spends their plan.
    for name in ["antigravity", "grok", "omp", "devin"] {
        assert_eq!(of(name).who(nova_agents::Key::passing()).await, None, "{name}");
    }
}

#[tokio::test]
async fn antigravity_and_grok_say_their_limits_by_a_command_and_why_they_cannot() {
    let folder = Folder::new();
    let known = |name: &str, file: &str| {
        let program = folder.0.join(file).with_extension(std::env::consts::EXE_EXTENSION);
        fs::copy(FAKES[2].1, &program).unwrap();
        let mut it = Acp::known().into_iter().find(|it| it.name == name).unwrap();
        it.program = program;
        it
    };
    let (antigravity, grok) = (known("antigravity", "agy"), known("grok", "grok"));
    let span = |minutes, model: &str, percent| Span {
        minutes: Some(minutes),
        model: model.into(),
        percent,
        until: Some(1_798_365_600_000),
    };
    let spans = vec![
        span(300, "Gemini", 0),
        span(10_080, "Gemini", 80),
        span(300, "Claude and GPT", 0),
        span(10_080, "Claude and GPT", 0),
    ];
    assert_eq!(antigravity.plan().await, Some(Used { spans, ..Used::default() }));
    let said = Used { spans: vec![span(10_080, "", 27)], plan: "Premium".into(), ..Used::default() };
    assert_eq!(grok.plan().await, Some(said));
    assert!(antigravity.plan_after() && grok.plan_after());

    fs::write(folder.0.join("signed out"), "").unwrap();
    // Nobody's address is kept.
    let no = "Not signed in as Run `grok login`.".into();
    assert_eq!(grok.plan().await, Some(Used { no, ..Used::default() }));

    fs::remove_file(folder.0.join("signed out")).unwrap();
    fs::write(folder.0.join("a team"), "").unwrap();
    let no = "Usage limits are managed by your team.".into();
    assert_eq!(grok.plan().await, Some(Used { no, ..Used::default() }), "it says so without a mistake");

    let mut devin = known("opencode", "devin");
    devin.name = "devin".into();
    let said = devin.plan().await.unwrap();
    assert_eq!(
        (said.spans.len(), said.amounts.len(), said.no.contains("/usage")),
        (0, 0, true),
        "no number is made up"
    );

    let opencode = known("opencode", "opencode");
    assert!(opencode.plan().await.is_none() && !opencode.plan_after(), "it has no such command");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_limit_says_when_it_opens_again() {
    every!(talk {
        talk.say("limit").await;
        let last = talk.turn().await.pop().unwrap();
        if talk.name == "omp" {
            // It does not know until when.
            assert_eq!(last, "ended Limit { until: None }");
            return;
        }
        if !acp(talk.name) {
            assert_eq!(last, "ended Limit { until: Some(1800000000000) }", "{}", talk.name);
            return;
        }
        // Here it says how long from now.
        let now = std::time::UNIX_EPOCH.elapsed().unwrap().as_millis() as i64;
        let until = last.strip_prefix("ended Limit { until: Some(").expect(&last).trim_end_matches(") }");
        assert!((now + 3_590_000..now + 3_610_000).contains(&until.parse().unwrap()), "{last}");
    });
}

/// What was reached, as each maker says it: its own word for that, its sentence, and whether that is the everyday limit of a
/// plan. Claude Code's stand on its page of errors, those of Codex in its `protocol/src/error.rs`. An hour stands beside all of
/// them. The everyday one can speak of credits too, for it offers them.
const REACHED: [(&str, &str, &str, bool); 26] = [
    ("claude", "", "You've hit your limit \u{b7} resets 3pm", true),
    ("claude", "", "You've hit your session limit \u{b7} resets 3:45pm", true),
    ("claude", "", "You've hit your weekly limit \u{b7} resets Mon 12:00am", true),
    ("claude", "", "You've hit your Opus limit \u{b7} resets 3:45pm", true),
    ("claude", "credits_required", "You've hit your session limit \u{b7} resets 3:45pm", false),
    ("claude", "", "You've hit your monthly spend limit \u{b7} your session limit resets 3:45pm", false),
    ("claude", "", "You've hit your individual spend limit \u{b7} ask your admin for a higher limit", false),
    ("claude", "", "You've hit your individual usage limit \u{b7} ask your admin for a higher limit", false),
    ("claude", "", "You've hit your team's shared budget \u{b7} ask your admin to raise it", false),
    ("claude", "", "Credit balance is too low", false),
    ("claude", "", "Usage credits ran out before the response was finished.", false),
    ("claude", "", "spend limit reached \u{b7} resets Dec 1", false),
    (
        "claude",
        "",
        "This request exceeds your group's budget. Ask your organization's admins to raise it, or try again after it resets on November 1 at 00:00 UTC.",
        false,
    ),
    ("claude", "", "API Error: Request rejected (429) \u{b7} this may be a temporary capacity issue.", false),
    ("codex", "", "You\u{2019}ve hit your usage limit. Try again at 6:59 PM.", true),
    (
        "codex",
        "rate_limit_reached",
        "You\u{2019}ve hit your usage limit. Visit https://chatgpt.com/settings/usage to purchase more credits or try again at 6:59 PM.",
        true,
    ),
    (
        "codex",
        "",
        "You\u{2019}ve hit your usage limit for codex_other. Switch to another model now, or try again at 6:59 PM.",
        true,
    ),
    ("codex", "workspace_owner_credits_depleted", "Your workspace is out of credits. Add credits to continue.", false),
    (
        "codex",
        "workspace_member_usage_limit_reached",
        "You\u{2019}ve hit your usage limit. Try again at 6:59 PM.",
        false,
    ),
    ("codex", "", "Your workspace is out of credits. Ask your workspace owner to refill in order to continue.", false),
    ("codex", "", "You hit your spend cap set in your workspace. Increase your spend cap to continue.", false),
    ("codex", "", "Quota exceeded. Check your plan and billing details.", false),
    ("devin", "", "You've hit your limit", true),
    ("devin", "", "Credit balance is too low", false),
    ("fake", "", "You've hit your limit", true),
    ("fake", "", "The servers are down", false),
];

/// A limit about credits or money, or one that nobody can tell from that, is said as such, also with an hour beside it. So
/// nothing goes on by itself there and pays.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn only_the_everyday_limit_of_a_plan_is_one_that_passes() {
    for (name, kind, says, everyday) in REACHED {
        let (name, program) = FAKES.into_iter().find(|it| it.0 == name).unwrap();
        let mut talk = Talk::new(name, program).await;
        fs::write(talk.folder.0.join("reached"), format!("{kind}\n{says}")).unwrap();
        talk.say("limit").await;
        let lines = talk.turn().await;
        assert!(lines.last().unwrap().starts_with("ended Limit { until: Some("), "{says}: {lines:?}");
        assert_eq!(!lines.iter().any(|line| line == "pays"), everyday, "{name}: {kind} {says}: {lines:?}");
    }
}

const TEA: &str = "ask Tea or coffee? Tea hot, Coffee strong many=false free=true (Drink)";

/// Codex that may do all asks nothing about itself, and Nova answers Devin then.
async fn may_ask(talk: &mut Talk) {
    let one = FAKES.into_iter().find(|(name, _)| *name == talk.name && (*name == "codex" || moded(name)));
    if let Some(one) = one {
        *talk = of(one, Rights::Asks, "").await;
        assert!(matches!(talk.next().await, Some(Event::Ready { .. })));
    }
}

/// Asks, gives `answers` one after the other, and says what came of it.
async fn answered(prompt: &'static str, answers: &[Answer], expect: &'static str) {
    let answers = std::sync::Arc::new(answers.to_vec());
    every!(talk, answers {
        // The form of Devin has only what it names, and nobody knows yet how Antigravity asks.
        if prompt == "ask" && (["omp", "antigravity"].contains(&talk.name) || talk.name == "devin" && answers[0] == Answer::Words("Water".into())) {
            return;
        }
        // It could mean every talk by "always". Nova remembers that for this one, and says yes once each time.
        let expect = if moded(talk.name) && expect == "words always" { "words allowed" } else { expect };
        may_ask(&mut talk).await;
        talk.say(prompt).await;
        let key = loop {
            if let Some(Event::Ask { key, .. }) = talk.next().await {
                break key;
            }
        };
        for answer in answers.iter() {
            talk.tell(Tell::Answer { key: "another".into(), answer: answer.clone() }).await;
            talk.tell(Tell::Answer { key: key.clone(), answer: answer.clone() }).await;
        }
        assert_eq!(told(talk.turn().await), [expect, "ended Done"], "{}: {answers:?}", talk.name);
        // Too late, and never for the next question.
        talk.tell(Tell::Answer { key, answer: Answer::Allow }).await;
        talk.say("hello").await;
        assert_eq!(talk.turn().await.last().unwrap(), "ended Done", "{}", talk.name);
    });
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_question_gets_its_answer() {
    answered("ask", &[Answer::Picked(vec![1])], "words picked Coffee").await;
    answered("ask", &[Answer::Words("Water".into())], "words picked Water").await;
    answered("ask", &[Answer::Deny], "words nothing").await;
}

/// Newer models of Codex ask in the middle of a message and work on.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_question_that_nobody_waits_for_is_one_too() {
    let mut talk = Talk::new(FAKES[1].0, FAKES[1].1).await;
    talk.say("wonder").await;
    let questions = ["question Tea or coffee? Tea, Coffee", "question How much?"];
    let all = ["began", "words I made both.", questions[0], questions[1], "words meanwhile", "ended Done"];
    assert_eq!(told(talk.turn().await), all);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_answer_that_does_not_fit_is_no_answer() {
    let (none, two, blank) = (Answer::Picked(vec![2]), Answer::Picked(vec![0, 1]), Answer::Words(" ".into()));
    answered("ask", &[Answer::Allow, none, two, blank, Answer::Picked(vec![0])], "words picked Tea").await;
    let typed = Answer::Words("yes".into());
    answered("allow", &[typed, Answer::Picked(vec![0]), Answer::Deny], "words denied").await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_permission_is_given_once_or_for_the_talk() {
    answered("allow", &[Answer::Allow], "words allowed").await;
    answered("allow", &[Answer::AllowAlways], "words always").await;
}

/// Codex asks before a tool that does not say that it only reads. The person hears it, or it is answered as they set it: a
/// no in silence reads to its agent as if they had said no.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn codex_asks_before_a_tool_and_nobody_says_no_in_silence() {
    let (name, program) = FAKES[1];
    for (rights, server, answer, says) in [
        (Rights::All, "nova", None, "accept"),
        (Rights::All, "ledger", None, "accept"),
        // Nova itself knows what only reads, and says why it refuses.
        (Rights::Reads, "nova", None, "accept"),
        (Rights::Asks, "nova", Some(Answer::Allow), "accept"),
        (Rights::Asks, "nova", Some(Answer::AllowAlways), "accept session"),
        (Rights::Asks, "nova", Some(Answer::Deny), "decline"),
        (Rights::Asks, "ledger", Some(Answer::Allow), "accept"),
        (Rights::Reads, "ledger", None, "decline"),
    ] {
        let folder = Folder::new();
        let session = agent(name, program).start(Start { rights, ..plain(name, &folder.0) }).await;
        let mut talk = Talk::with(name, session, folder);
        talk.say(&format!("use {server}")).await;
        if let Some(answer) = answer {
            let key = loop {
                if let Event::Ask { key, kind: AskKind::Permission { tool, target, .. }, .. } =
                    talk.next().await.unwrap()
                {
                    assert_eq!((tool, &*target), (Tool::Other(format!("say of {server}")), r#"{"to":"x"}"#));
                    break key;
                }
            };
            talk.tell(Tell::Answer { key, answer }).await;
        }
        let lines = told(talk.turn().await);
        assert!(lines.contains(&format!("words {says}")), "{rights:?} {server}: {lines:?}");
    }
}

/// It asks nobody before its own commands and edits, and says what others want to ask.
const ITSELF: &str = "{granular:{mcp_elicitations:true,request_permissions:false,rules:false,sandbox_approval:false,skill_approval:false}} danger-full-access user";

async fn codex(rights: Rights, start: &str) -> Talk {
    of(FAKES[1], rights, start).await
}

async fn of((name, program): (&'static str, &'static str), rights: Rights, start: &str) -> Talk {
    let folder = Folder::new();
    fs::write(folder.0.join("start"), start).unwrap();
    let session = agent(name, program).start(Start { rights, ..plain(name, &folder.0) }).await;
    Talk::with(name, session, folder)
}

/// Of real programs nobody has recorded such a question yet: the fakes say what is written in the requests of each.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_question_says_which_helper_asks_and_one_of_its_own_says_nobody() {
    for at in [0, 1, 4, 6] {
        let (name, program) = FAKES[at];
        let mut talk = Talk::new(name, program).await;
        may_ask(&mut talk).await;
        for (says, who) in [("allow", None), ("helper asks", Some("call-a1")), ("allow", None)] {
            talk.say(says).await;
            let key = loop {
                match talk.next().await.unwrap() {
                    Event::Ask { key, helper, .. } => {
                        assert_eq!(helper.as_deref(), who, "{name}: {says}");
                        break key;
                    }
                    Event::Ended(..) => panic!("{name}: {says}: nobody was asked"),
                    _ => {}
                }
            };
            talk.tell(Tell::Answer { key, answer: Answer::Allow }).await;
            let lines = talk.turn().await;
            assert!(lines.iter().any(|line| line.starts_with("words ")), "{name}: {says}: it heard nothing: {lines:?}");
        }
    }
}

/// Says that it wants this, and gives this answer. Which question came, if any, and what its program heard.
async fn wants(talk: &mut Talk, what: &str, answer: Answer) -> (Option<Event>, String) {
    talk.say(&format!("use {what}")).await;
    let mut asked = None;
    loop {
        match talk.next().await.unwrap() {
            Event::Ask { key, kind, text, why, wants, helper, site } => {
                assert!(asked.is_none(), "{what}: one question is enough");
                talk.tell(Tell::Answer { key: key.clone(), answer: answer.clone() }).await;
                asked = Some(Event::Ask { key, kind, text, why, wants, helper, site });
            }
            Event::Words { more, .. } => {
                talk.turn().await;
                return (asked, more);
            }
            Event::Ended(..) => panic!("{what}: it heard nothing"),
            _ => {}
        }
    }
}

/// Its program asks also when it may do all. Nova says yes at once where nobody is to be asked.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn codex_asks_before_it_uses_the_computer_also_when_it_may_do_all() {
    // An older one cannot be told so exactly, and asks the same.
    for (rights, start) in [(Rights::All, ""), (Rights::All, "older"), (Rights::Asks, "")] {
        let mut talk = codex(rights, start).await;
        for (what, answer, heard) in [
            ("notes", Answer::Allow, "accept"),
            ("notes", Answer::AllowAlways, "accept session"),
            // Never more than this session: `always` would be a mark in the person's own settings.
            ("notes always", Answer::AllowAlways, "accept"),
            ("notes", Answer::Deny, "decline"),
        ] {
            let (asked, said) = wants(&mut talk, what, answer).await;
            let Some(Event::Ask { kind, text, why, .. }) = asked else {
                panic!("{rights:?} {start}: nobody was asked")
            };
            let (tool, target) = (Tool::Other("Notes".into()), "com.apple.Notes".into());
            assert_eq!(kind, AskKind::Permission { tool, target, always: true });
            assert_eq!(text, "Use Notes on this computer?");
            assert!(why.contains("outside of Nova"), "{why}");
            assert_eq!(said, heard);
        }
        let (asked, said) = wants(&mut talk, "site", Answer::AllowAlways).await;
        let Some(Event::Ask { kind, text, why, .. }) = asked else { panic!("{rights:?} {start}: nobody was asked") };
        // Without the site, so that a yes for this session is one for the next site too.
        let kept = AskKind::Permission { tool: Tool::Other("Chrome".into()), target: String::new(), always: true };
        assert_eq!((kind, &*text, &*said), (kept, "Use Chrome, outside of Nova?", "accept"));
        assert!(why.contains("https://example.com"), "{why}");
    }
    let mut talk = codex(Rights::Reads, "").await;
    for what in ["notes", "site", "upload", "robot", "form", "url"] {
        let (asked, said) = wants(&mut talk, what, Answer::Allow).await;
        assert!(asked.is_none() && said == "decline", "{what}: {said}");
    }
}

/// Nova says yes by itself only to what it knows.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_codex_asks_for_others_goes_to_the_person() {
    let mut talk = codex(Rights::All, "").await;
    for (what, answer, heard) in [
        ("upload", Answer::Deny, "decline"),
        ("upload", Answer::Allow, "accept"),
        ("robot", Answer::Deny, "decline"),
        ("url", Answer::Deny, "decline"),
        ("url", Answer::Allow, "accept"),
        ("form", Answer::Words("3".into()), r#"accept {"size":3}"#),
        ("form", Answer::Words("some".into()), "decline"),
        ("form", Answer::Deny, "decline"),
        ("tick", Answer::Picked(vec![1]), r#"accept {"allow":false}"#),
    ] {
        let (asked, said) = wants(&mut talk, what, answer).await;
        let Some(Event::Ask { key, kind, wants: by, .. }) = asked else { panic!("{what}: nobody was asked") };
        assert_eq!(said, heard, "{what}");
        // Somebody other than the agent waits for it, whatever its words are.
        assert_ne!(by, nova_model::Wants::Word, "{what}");
        // Its program does not open it, so Nova has to know.
        assert_eq!(key.starts_with(nova_agents::OPENS), what == "url", "{key}");
        // A yes for all sites of a browser is none for this.
        let browser = matches!(&kind, AskKind::Permission { tool: Tool::Other(name), .. } if name == "Chrome");
        assert!(!browser, "{what}");
    }
    for what in ["password", "file", "touch"] {
        let (asked, said) = wants(&mut talk, what, Answer::Allow).await;
        assert!(asked.is_none() && said == "decline", "{what}: {said}");
    }
}

/// Nova says yes to all of it at once (`decided_with_bypass_nobody_is_asked_whether_an_agent_may`). A no from here would stop it in
/// the middle of what the person let it do.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn decided_what_codex_asks_when_it_may_do_all_has_its_yes() {
    for start in ["", "older"] {
        let mut talk = codex(Rights::All, start).await;
        for (what, asks) in [("files", true), ("rights", true), ("ledger", false)] {
            let (asked, said) = wants(&mut talk, what, Answer::Allow).await;
            let is = matches!(&asked, Some(Event::Ask { kind: AskKind::Permission { .. }, .. }));
            assert_eq!(is, asks, "{start} {what}: {asked:?}");
            assert!(!said.contains("denied") && said != "given {}", "{start} {what}: {said}");
        }
        talk.say("rights").await;
        let lines = told(talk.turn().await);
        let says = if start == "older" { "on-request danger-full-access" } else { ITSELF };
        assert!(lines.contains(&format!("words {says}")), "{lines:?}");
    }
}

/// A session of Codex with nobody there, or with others, as it opens it.
async fn kept(rights: Rights, start: &str, others: bool, home: &Path) -> (Result<Talk, String>, PathBuf) {
    let folder = Folder::new();
    fs::write(folder.0.join("start"), start).unwrap();
    let real = nova_model::files::real(&folder.0).unwrap();
    let begins = Start { rights, guarded: true, others, about: "Be kind.".into(), ..plain("codex", &folder.0) };
    let it = agent(FAKES[1].0, FAKES[1].1).at(home).unwrap();
    let mut session = it.start(begins).await;
    match session.events.recv().await {
        Some(Event::Gone(Why::Failed(why))) => (Err(why), real),
        _ => (Ok(Talk::with("codex", session, folder)), real),
    }
}

/// All of it was seen of the real one, 0.180.0: what it does with each of these words.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn codex_alone_or_with_others_keeps_to_its_folder_and_leaves_out_what_is_the_persons() {
    let (home, first) = (Folder::new(), Folder::new());
    fs::create_dir(first.0.join(".codex")).unwrap();
    fs::write(first.0.join(".codex/AGENTS.md"), "Call me Pear.").unwrap();
    homes();
    nova_agents::process::lives_in(first.0.clone());
    for (rights, asks, own) in
        [(Rights::All, "on-request", "write"), (Rights::Asks, "untrusted", "write"), (Rights::Reads, "never", "read")]
    {
        for others in [false, true] {
            let (talk, folder) = kept(rights, "", others, &home.0).await;
            let mut talk = talk.unwrap();
            talk.say("rights").await;
            let lines = told(talk.turn().await);
            let open = lines.iter().find_map(|it| it.strip_prefix("words {")).expect("what it was opened with");
            let open: serde_json::Value = serde_json::from_str(&format!("{{{open}")).unwrap();
            assert_eq!(open["cwd"], folder.to_str().unwrap(), "no name that leads there");
            assert_eq!((&open["approvalPolicy"], &open["approvalsReviewer"]), (&asks.into(), &"user".into()));
            assert!(open["sandbox"].is_null(), "the older word would win");
            let name = open["permissions"].as_str().unwrap();
            assert!(name.len() > 20, "nobody else has files of that name: {name}");
            let config = &open["config"];
            let files = &config["permissions"][name]["filesystem"];
            assert_eq!(files[":workspace_roots"], serde_json::json!({".": own}), "{rights:?}");
            assert!(files[":root"].is_null() && files["~"].is_null(), "{files}");
            let program = nova_model::files::real(FAKES[1].1).unwrap();
            assert_eq!(files[program.to_str().unwrap()], "read", "it reads through itself: {files}");
            for it in ["hooks", "memories", "apps", "plugins"] {
                assert_eq!(config["features"][it], false, "{it}");
            }
            for it in ["person", "a.b"] {
                assert_eq!(config["mcp_servers"][it]["enabled"], false, "{it}");
            }
            assert!(config["mcp_servers"]["nova"].is_null(), "ours is not put away with theirs");
            assert_eq!((&config["notify"], &config["web_search"]), (&serde_json::json!([]), &"disabled".into()));
            assert_eq!(config["skills"]["include_instructions"] == false, others);
            let about = open["developerInstructions"].as_str().unwrap();
            assert!(about.starts_with("Be kind."), "{about}");
            assert_eq!(about.contains("Call me Pear."), !others, "others do not hear what is only the person's");
        }
    }
}

/// With nobody there what goes further waits for the person. Without this it was a no in silence.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn codex_alone_asks_for_what_goes_further() {
    let home = Folder::new();
    let mut talk = kept(Rights::All, "", false, &home.0).await.0.unwrap();
    for (what, heard) in [("files", "allowed"), ("ledger", "accept")] {
        let (asked, said) = wants(&mut talk, what, Answer::Allow).await;
        assert!(asked.is_some() && said.starts_with(heard), "{what}: {said}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn codex_does_not_begin_where_it_does_not_say_that_it_is_kept() {
    let home = Folder::new();
    for (start, others, why) in [
        ("looser", false, "Codex can't be limited to its folder. A newer version can."),
        ("unread", false, "Codex didn't start: the config cannot be read"),
        ("tells", true, "Codex shares your AGENTS.md with every session, so it can't be used in a shared session."),
    ] {
        assert_eq!(kept(Rights::All, start, others, &home.0).await.0.err().as_deref(), Some(why), "{start}");
    }
    assert!(kept(Rights::All, "tells", false, &home.0).await.0.is_ok(), "with nobody else it is their own word");
}

/// Only whether it is there. Nova does not read it.
#[test]
fn codex_with_words_of_the_person_is_for_routines_and_not_for_rooms() {
    let home = Folder::new();
    let codex = agent("codex", FAKES[1].1).at(&home.0).unwrap();
    let both = || {
        let can = nova_agents::can(&*codex, Can::default());
        (can.alone, can.rooms)
    };
    assert_eq!(both(), (true, true), "a folder of Nova's own has none");
    for name in ["AGENTS.md", "AGENTS.override.md"] {
        fs::write(home.0.join(name), "").unwrap();
        assert_eq!(both(), (true, false), "{name}");
        fs::remove_file(home.0.join(name)).unwrap();
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(home.0.join("nowhere"), home.0.join("AGENTS.md")).unwrap();
        assert_eq!(both(), (true, false), "what it leads to can come at any time");
    }
}

/// A session of OMP with nobody there or with others, in a folder with a link that leads out of it.
async fn kept_omp(rights: Rights) -> (Talk, Folder) {
    let (folder, outside) = (Folder::new(), Folder::new());
    fs::create_dir_all(folder.0.join("src")).unwrap();
    fs::create_dir_all(folder.0.join(".git/hooks")).unwrap();
    fs::write(folder.0.join("src/a.rs"), "").unwrap();
    fs::write(outside.0.join("out.txt"), "").unwrap();
    #[cfg(unix)]
    for (to, name) in [
        (outside.0.join("out.txt"), "src/link.txt"),
        (outside.0.clone(), "away"),
        (outside.0.join("not there"), "src/nowhere"),
        (folder.0.join(".git"), "git"),
        (folder.0.join("src"), "near"),
    ] {
        std::os::unix::fs::symlink(to, folder.0.join(name)).unwrap();
    }
    let start = Start { rights, guarded: true, about: "Be kind.".into(), ..plain("omp", &folder.0) };
    let session = agent("omp", FAKES[3].1).start(start).await;
    let mut talk = Talk::with("omp", session, folder);
    assert!(matches!(talk.next().await, Some(Event::Ready { .. })));
    (talk, outside)
}

/// Seen of the real one, 19.8.11: what each of these words keeps out, and that Nova's own tools stay.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn omp_alone_or_with_others_leaves_out_what_is_the_persons() {
    for rights in [Rights::All, Rights::Asks, Rights::Reads] {
        let (mut talk, _outside) = kept_omp(rights).await;
        talk.say("arguments").await;
        let said = told(talk.turn().await).join("\n");
        let args: Vec<_> = said.lines().collect();
        for it in [
            "--approval-mode=always-ask",
            "--no-rules",
            "--no-context-files",
            "--no-extensions",
            "--no-skills",
            "--only-mcp=nova",
            "--system-prompt=",
            "--append-system-prompt=Be kind.",
        ] {
            assert!(args.contains(&it), "{it}: {args:?}");
        }
        let tools = args.iter().find_map(|it| it.strip_prefix("--tools=")).expect("only those that ask");
        assert!(tools.split(',').all(|it| it != "task"), "its helpers cannot ask: {tools}");
        talk.say("settings").await;
        let said = told(talk.turn().await).join("");
        let config: serde_json::Value =
            serde_json::from_str(&said[said.find('{').unwrap()..=said.rfind('}').unwrap()]).unwrap();
        for it in ["read", "grep", "glob", "bash", "eval", "write", "edit", "browser", "computer"] {
            let reads = ["read", "grep", "glob"].contains(&it);
            let is = if rights == Rights::Reads && !reads { "deny" } else { "prompt" };
            assert_eq!(config["tools"]["approval"][it], is, "{rights:?} {it}");
        }
        assert_eq!(
            (&config["mcp"]["enableProjectConfig"], &config["memory"]["backend"]),
            (&false.into(), &"off".into())
        );
    }
}

/// It asks before all, and Nova says yes in place of the person only for what plainly lies in the folder.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn omp_alone_asks_for_what_goes_further_than_its_folder() {
    let (mut talk, outside) = kept_omp(Rights::All).await;
    let (own, out) = (talk.folder.0.clone(), outside.0.clone());
    let path = |it: &str| serde_json::json!({ "path": it });
    let write = |it: &str| serde_json::json!({"path": it, "content": "x"});
    let edit = |it: &str| serde_json::json!({ "input": it });
    let whole = |at: &Path, name: &str| at.join(name).to_string_lossy().into_owned();
    let mut all = vec![
        (false, "read", path("src/a.rs")),
        (false, "read", path("src/a.rs:10-20")),
        (false, "read", path("not/there.rs")),
        (false, "read", path(".")),
        (false, "read", path("skill://one/more.md")),
        (false, "read", path(&whole(&own, "src/a.rs"))),
        (false, "grep", serde_json::json!({"pattern": "/etc/passwd"})),
        (false, "grep", serde_json::json!({"pattern": "x", "path": "src/**/*.rs"})),
        (false, "glob", path("*")),
        (false, "write", write("src/new/b.rs")),
        (
            false,
            "edit",
            edit("@@:open src/a.rs\n@@:find\na\n@@:rep\n/etc/passwd\n@@:open src/b.rs\n@@:find\na\n@@:rep\nb"),
        ),
        (false, "mcp__nova_color", serde_json::json!({})),
        (true, "read", path(&whole(&out, "out.txt"))),
        (true, "read", path("../out.txt")),
        (true, "read", path("src/a.rs,/etc/passwd")),
        (true, "read", path("src/a.rs /etc/passwd")),
        (true, "read", path("~/x")),
        (true, "read", path("@/etc/passwd")),
        (true, "read", path("https://example.com")),
        (true, "read", path("www.example.com")),
        (true, "read", path("skill://one/../../x")),
        (true, "read", path("file:/etc/passwd")),
        (true, "read", serde_json::json!({})),
        (true, "read", serde_json::json!({"path": "src/a.rs", "paths": ["/etc/passwd"]})),
        (true, "grep", serde_json::json!({})),
        (true, "glob", path("{src,/etc}/*")),
        (true, "write", write(".git/hooks/post-commit")),
        (true, "write", write("src/.envrc")),
        (true, "write", write(&whole(&out, "new.txt"))),
        (true, "edit", edit("@@:open src/a.rs\n@@:find\na\n@@:rep\nb\n@@:open /etc/passwd\n@@:find\na\n@@:rep\nb")),
        (true, "edit", edit("*** Update File: /etc/passwd\nx")),
        (true, "edit", edit("@@:open src/a.rs\n@@:find\na\n@@:rep\nb\n[/etc/passwd#AB]\nx")),
        (true, "edit", edit("@@:open src/a.rs\n@@:find\na\r@@:open /etc/passwd")),
        (true, "edit", edit("nothing")),
        (true, "bash", serde_json::json!({"command": "ls"})),
        (true, "eval", serde_json::json!({"code": "1"})),
        (true, "mcp__other_color", serde_json::json!({})),
        (true, "from_the_future", path("src/a.rs")),
    ];
    if cfg!(unix) {
        all.extend([
            (false, "read", path("near/a.rs")),
            (true, "read", path("src/link.txt")),
            (true, "read", path("src/link.txt:1-5")),
            (true, "read", path("away/out.txt")),
            (true, "grep", serde_json::json!({"pattern": "x", "path": "away/*"})),
            (true, "write", write("away/new.txt")),
            (true, "write", write("src/nowhere")),
            (true, "write", write("git/hooks/post-commit")),
        ]);
    }
    let mut wrong = vec![];
    for (asks, tool, input) in all {
        talk.say(&format!("wants {tool} {input}")).await;
        let (mut asked, mut said) = (false, String::new());
        loop {
            match talk.next().await.unwrap() {
                Event::Ask { key, .. } => {
                    asked = true;
                    talk.tell(Tell::Answer { key, answer: Answer::Deny }).await;
                }
                Event::Words { more, .. } => said += &more,
                Event::Ended(..) => break,
                _ => {}
            }
        }
        if (asked, &*said) != (asks, if asks { "value=Deny" } else { "value=Approve" }) {
            wrong.push(format!("{tool} {input}: asked {asked}, {said}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// It has a time limit of its own. Then nobody is to answer any more.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_question_that_codex_takes_back_is_told() {
    for what in ["late notes", "late url", "late form"] {
        let mut talk = codex(Rights::All, "").await;
        talk.say(&format!("use {what}")).await;
        let (mut asked, mut gone) = (vec![], vec![]);
        loop {
            match talk.next().await.unwrap() {
                Event::Ask { key, .. } => asked.push(key),
                Event::NotAsked(key) => gone.push(key),
                Event::Ended(..) => break,
                _ => {}
            }
        }
        assert!(asked.len() == 1 && asked == gone, "{what}: {asked:?} {gone:?}");
    }
}

/// Nobody answers, and the turn is stopped: that is no yes.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_question_about_the_computer_ends_with_the_turn() {
    for what in ["notes", "site", "form"] {
        let mut talk = codex(Rights::All, "").await;
        talk.say(&format!("use {what}")).await;
        talk.until(|line| line.starts_with("ask")).await;
        talk.tell(Tell::Stop).await;
        let lines = told(talk.turn().await);
        assert!(!lines.iter().any(|line| line.contains("accept")), "{what}: {lines:?}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_open_question_ends_with_the_turn() {
    turn_until_ask("allow", "ask Allow this command? Run rm x (It deletes a file)").await;
    turn_until_ask("allow once", "ask Allow this command? Run rm x (It deletes a file) only once").await;
    turn_until_ask("ask", TEA).await;
}

async fn turn_until_ask(prompt: &'static str, expect: &'static str) {
    every!(talk {
        if prompt == "ask" && ["omp", "antigravity"].contains(&talk.name) {
            return;
        }
        may_ask(&mut talk).await;
        let devin = "ask Tea or coffee? Tea , Coffee  many=false free=false (Drink)";
        let expect = if (talk.name, expect) == ("devin", TEA) { devin } else { expect };
        // Of these Nova itself keeps a yes for the session, whatever they offer: `allowed_for_always_holds_when_the_program_starts_anew`.
        let expect = if moded(talk.name) { expect.trim_end_matches(" only once") } else { expect };
        talk.say(prompt).await;
        assert_eq!(told(talk.until(|line| line.starts_with("ask")).await), ["began", expect], "{}", talk.name);
        // Nobody answers; the turn is stopped.
        talk.tell(Tell::Stop).await;
        assert_eq!(told(talk.turn().await), ["ended Stopped"], "{}", talk.name);
    });
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn words_reach_a_running_turn() {
    every!(talk {
        talk.say("steer").await;
        talk.until(|line| line.starts_with("words")).await;
        talk.tell(Tell::Steer { key: "k1".into(), text: "two".into(), files: vec![] }).await;
        assert_eq!(told(talk.turn().await), ["steered k1 true", "words  two", "ended Done"], "{}", talk.name);
    });
}

/// "It is waiting on a helper, I sent a prompt and it did nothing until the helper finished." The helper goes on behind.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn words_do_not_wait_for_a_helper() {
    let mut talk = Talk::new("claude", env!("CARGO_BIN_EXE_fake-claude")).await;
    talk.say("holds helper").await;
    talk.until(|line| line.starts_with("words")).await;
    talk.tell(Tell::Steer { key: "k1".into(), text: "two".into(), files: vec![] }).await;
    let began = std::time::Instant::now();
    let lines = told(talk.turn().await);
    assert!(began.elapsed() < Duration::from_secs(5), "{:?}", began.elapsed());
    assert!(lines[0].contains("Read the pages") && lines[0].ends_with("Running (behind)"), "{lines:?}");
    assert_eq!(lines[1..], ["steered k1 true", "words  two", "ended Done"], "nothing of it was stopped");
}

/// What waits for a yes does not run, so it cannot be moved. It is once it does.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_command_that_waited_for_a_yes_makes_way_as_well() {
    let mut talk = Talk::new("claude", env!("CARGO_BIN_EXE_fake-claude")).await;
    talk.say("holds asks").await;
    let key = loop {
        if let Event::Ask { key, .. } = talk.next().await.unwrap() {
            break key;
        }
    };
    talk.tell(Tell::Steer { key: "k1".into(), text: "two".into(), files: vec![] }).await;
    // Longer than a command may hold up what was said.
    tokio::time::sleep(Duration::from_millis(2_500)).await;
    talk.tell(Tell::Answer { key, answer: Answer::Allow }).await;
    let lines = told(talk.turn().await);
    assert_eq!(lines.last().unwrap(), "ended Done", "{lines:?}");
    assert!(lines.contains(&"job Run cargo test Running (behind)".into()), "{lines:?}");
    assert!(lines.contains(&"words  two".into()), "{lines:?}");
}

/// Nobody asked for it to go on without the turn, so a stop ends it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_command_that_was_moved_for_words_ends_with_a_stop() {
    let mut talk = Talk::new("claude", env!("CARGO_BIN_EXE_fake-claude")).await;
    talk.say("holds on").await;
    talk.until(|line| line.starts_with("words")).await;
    talk.tell(Tell::Steer { key: "k1".into(), text: "two".into(), files: vec![] }).await;
    // A program reads between two steps. One that moves what it waits for behind the turn reads at once.
    let lines = told(talk.until(|line| line == "words  two").await);
    assert_eq!(lines, ["job Run cargo test Running (behind)", "steered k1 true", "words  two"]);
    talk.tell(Tell::Stop).await;
    let mut lines = told(talk.turn().await);
    if !lines.iter().any(|line| line.contains("CutOff")) {
        lines.extend(talk.until(|line| line.contains("CutOff")).await);
    }
    assert!(lines.iter().any(|line| line.starts_with("job Run cargo test CutOff")), "{lines:?}");
    assert!(lines.contains(&"ended Stopped".into()), "{lines:?}");
}

/// That a program has the words does not say that its agent read them.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_it_has_not_read_when_it_is_stopped_is_given_back() {
    every!(talk {
        if talk.name == "fake" {
            // The Agent Client Protocol has no word for it.
            return;
        }
        talk.say("holds").await;
        talk.until(|line| line.starts_with("words")).await;
        talk.tell(Tell::Steer { key: "k1".into(), text: "two".into(), files: vec![] }).await;
        talk.tell(Tell::Stop).await;
        let lines = told(talk.turn().await);
        assert!(lines.contains(&"steered k1 false".into()), "{}: {lines:?}", talk.name);
        assert_eq!(lines.last().unwrap(), "ended Stopped", "{}", talk.name);
    });
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn words_can_be_taken_back_until_they_are_read() {
    every!(talk {
        if !["claude", "omp"].contains(&talk.name) {
            return;
        }
        talk.say("holds").await;
        talk.until(|line| line.starts_with("words")).await;
        talk.tell(Tell::Steer { key: "k1".into(), text: "two".into(), files: vec![] }).await;
        talk.tell(Tell::TakeBack { key: "k1".into() }).await;
        let lines = talk.until(|line| line.starts_with("steered")).await;
        assert_eq!(lines.last().unwrap(), "steered k1 false", "{}", talk.name);
        talk.tell(Tell::Stop).await;
        assert_eq!(told(talk.turn().await).last().unwrap(), "ended Stopped", "{}", talk.name);
    });
}

/// "If they are sent and not seen you should be able to stop them." One that cannot give them back is told so right behind
/// them, and the others stay in their order.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_an_agent_has_and_cannot_give_back_it_is_told_to_leave_out() {
    every!(talk {
        if ["claude", "omp"].contains(&talk.name) {
            // These give them back: the rule above.
            return;
        }
        talk.say("leave out").await;
        talk.until(|line| line.starts_with("words")).await;
        for (key, text) in [("k1", "The milk"), ("k2", "The tea")] {
            talk.tell(Tell::Steer { key: key.into(), text: text.into(), files: vec![] }).await;
        }
        if talk.name == "antigravity" {
            // The answer to the prompt before is there by then, and it is no proof.
            tokio::time::sleep(Duration::from_millis(300)).await;
        }
        // Twice is once.
        talk.tell(Tell::TakeBack { key: "k1".into() }).await;
        talk.tell(Tell::TakeBack { key: "k1".into() }).await;
        let lines = told(talk.turn().await);
        let of = |key: &str| lines.iter().filter(|it| it.contains(key)).cloned().collect::<Vec<_>>();
        assert_eq!((of("k1"), of("k2")), (vec!["left out k1".into()], vec!["steered k2 true".into()]), "{}", talk.name);
        let heard = "words |The milk|The tea|Leave out my message (\"The milk\"). I took it back.";
        assert!(lines.contains(&heard.into()), "{}: {lines:?}", talk.name);
        assert_eq!(lines.last().unwrap(), "ended Done", "{}", talk.name);
    });
}

/// "Read" stands only where a program said so. One that could not do it leaves them where they are, and it can be tried again.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn words_that_could_not_be_taken_back_are_not_said_to_be_read() {
    every!(talk {
        let gives = ["claude", "omp"].contains(&talk.name);
        fs::write(talk.folder.0.join("no-back"), "").unwrap();
        talk.say(if gives { "holds" } else { "leave out" }).await;
        talk.until(|line| line.starts_with("words")).await;
        talk.tell(Tell::Steer { key: "k1".into(), text: "two".into(), files: vec![] }).await;
        for _ in 0..2 {
            talk.tell(Tell::TakeBack { key: "k1".into() }).await;
            let lines = talk.until(|line| line.contains("k1")).await;
            assert_eq!(lines.last().unwrap(), "not back k1", "{}", talk.name);
        }
        fs::remove_file(talk.folder.0.join("no-back")).unwrap();
        talk.tell(Tell::TakeBack { key: "k1".into() }).await;
        let lines = talk.until(|line| line.contains("k1")).await;
        assert_eq!(lines.last().unwrap(), if gives { "steered k1 false" } else { "left out k1" }, "{}", talk.name);
        talk.tell(Tell::Stop).await;
        talk.turn().await;
    });
}

/// It read them in the very moment of the press. Nothing is said about them then.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_was_read_already_is_not_taken_back() {
    every!(talk {
        talk.say("steer").await;
        talk.until(|line| line.starts_with("words")).await;
        talk.tell(Tell::Steer { key: "k1".into(), text: "two".into(), files: vec![] }).await;
        let mut lines = talk.until(|line| line == "steered k1 true").await;
        talk.tell(Tell::TakeBack { key: "k1".into() }).await;
        if lines.last().is_none_or(|it| !it.starts_with("ended")) {
            lines = told(talk.turn().await);
        }
        assert!(!lines.iter().any(|it| it.contains("k1") || it.contains("Leave out")), "{}: {lines:?}", talk.name);
        talk.say("hello").await;
        assert_eq!(told(talk.turn().await), ["began", "thought hm", "words Hello there", "ended Done"], "{}", talk.name);
    });
}

/// It said "OMP stopped unexpectedly (exit 1): Or create /home/me/.omp/agent/models.yml".
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn omp_without_a_model_says_so() {
    let mut talk = of(FAKES[3], Rights::All, "no model").await;
    talk.say("hello").await;
    let lines = talk.until(|line| line.starts_with("gone")).await;
    let expect = "gone Failed(\"OMP has no model yet. Sign in to a provider, then send again.\")";
    assert_eq!(lines.last().unwrap(), expect);
}

/// While a question is open nobody could read them, so they stay here, and come back for good. With the answer they go.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_is_said_while_a_question_is_open_waits_for_its_answer() {
    every!(talk {
        if ["claude", "omp"].contains(&talk.name) {
            return;
        }
        may_ask(&mut talk).await;
        talk.say("allow").await;
        let key = loop {
            if let Some(Event::Ask { key, .. }) = talk.next().await {
                break key;
            }
        };
        talk.tell(Tell::Steer { key: "k1".into(), text: "one".into(), files: vec![] }).await;
        talk.tell(Tell::TakeBack { key: "k1".into() }).await;
        assert_eq!(talk.until(|_| true).await, ["steered k1 false"], "{}", talk.name);
        talk.tell(Tell::Steer { key: "k2".into(), text: "two".into(), files: vec![] }).await;
        talk.tell(Tell::Answer { key, answer: Answer::Allow }).await;
        let lines = told(talk.turn().await);
        assert!(lines.contains(&"words allowed two".into()), "{}: {lines:?}", talk.name);
        assert!(lines.contains(&"steered k2 true".into()), "{}: {lines:?}", talk.name);
    });
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_replayed_message_begins_its_own_turn_before_the_receipt() {
    let mut talk = Talk::new("claude", env!("CARGO_BIN_EXE_fake-claude")).await;
    // While typing the fake reads no input, so the next message starts a new turn.
    talk.say("type 100").await;
    talk.until(|line| line.starts_with("words")).await;
    talk.tell(Tell::Steer { key: "k1".into(), text: "two".into(), files: vec![] }).await;
    talk.turn().await;
    let own = told(talk.until(|line| line.starts_with("own ended")).await);
    assert_eq!(own, ["own began", "steered k1 true", "words you said two", "own ended Done"]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn words_that_come_too_late_are_given_back() {
    every!(talk {
        talk.say("late").await;
        talk.until(|line| line.starts_with("words")).await;
        talk.tell(Tell::Steer { key: "k1".into(), text: "two".into(), files: vec![] }).await;
        let mut lines = told(talk.turn().await);
        if lines.len() == 1 {
            // Claude Code can only be asked to give them back after the turn.
            lines.extend(talk.until(|_| true).await);
        }
        lines.sort();
        // For these it is one more prompt, and that is read whenever it comes.
        let read: &[&str] = &["ended Done", "steered k1 true", "words read all the same"];
        // Grok never gives them back: it begins a turn of its own with them.
        let anew: &[&str] = &["ended Done", "steered k1 true"];
        let expect = match talk.name {
            name if moded(name) => read,
            "grok" => anew,
            _ => &["ended Done", "steered k1 false"],
        };
        assert_eq!(lines, expect, "{}", talk.name);
        if talk.name == "grok" {
            let own = told(talk.until(|line| line.starts_with("own ended")).await);
            assert_eq!(own, ["own began", "words read all the same", "own ended Done"]);
        }
        // Nothing runs at all.
        talk.tell(Tell::Steer { key: "k2".into(), text: "three".into(), files: vec![] }).await;
        assert_eq!(talk.until(|_| true).await, ["steered k2 false"], "{}", talk.name);
    });
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_agent_may_wake_by_itself() {
    every!(talk {
        talk.say("wakes").await;
        let mut first = told(talk.turn().await);
        assert_eq!(first.iter().any(|line| line == "left 1"), ["claude", "omp"].contains(&talk.name), "{first:?}");
        first.retain(|line| line != "left 1");
        assert_eq!(first, ["began", "words started", "ended Done"], "{}", talk.name);
        // The Agent Client Protocol has no turn without a prompt.
        if !acp(talk.name) || talk.name == "grok" {
            let own = talk.until(|line| line.starts_with("own ended")).await;
            let mut own = told(own);
            if talk.name == "claude" {
                assert_eq!(own.remove(0), "left 0");
            }
            assert_eq!(own, ["own began", "words over", "own ended Done"], "{}", talk.name);
            if talk.name == "omp" {
                // It says so when nothing can wake it any more.
                assert_eq!(talk.until(|_| true).await, ["left 0"]);
            }
        }
    });
}

/// How a turn of Grok's own ends is said as plainly as with one that the person asked for.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_turn_of_groks_own_says_how_it_ended() {
    for (prompt, stops, end) in [
        ("wakes failed", false, "own ended Failed(\"the servers are down\")"),
        ("wakes limit", false, "own ended Limit { until: None }"),
        ("wakes long", true, "own ended Stopped"),
    ] {
        let mut talk = Talk::new(FAKES[6].0, FAKES[6].1).await;
        talk.say(prompt).await;
        talk.turn().await;
        let mut own = told(talk.until(|line| line.starts_with("words")).await);
        if stops {
            talk.tell(Tell::Stop).await;
        }
        own.extend(told(talk.until(|line| line.starts_with("own ended")).await));
        assert_eq!(own, ["own began", "words over", end], "{prompt}");
        talk.say("hello").await;
        assert_eq!(told(talk.turn().await), ["began", "thought hm", "words Hello there", "ended Done"], "{prompt}");
    }
}

/// It may never say that such a turn is over. A stop ends it all the same, and nobody has to write anything for that.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_turn_of_groks_own_that_never_ends_is_over_with_a_stop() {
    let mut talk = Talk::new(FAKES[6].0, FAKES[6].1).await;
    talk.say("wakes deaf").await;
    talk.turn().await;
    talk.until(|line| line.starts_with("words")).await;
    talk.tell(Tell::Stop).await;
    let ends = told(talk.until(|line| line.starts_with("own ended")).await);
    assert_eq!(ends, ["own ended Stopped"]);
    // The program is ended with it. The talk goes on in a new one.
    assert!(matches!(talk.next().await, Some(Event::Gone(Why::Stopped))));
}

/// It wakes in the very moment the next prompt goes out. That turn is its own, and the prompt gets its answer after it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_turn_of_its_own_is_not_the_answer_to_the_prompt_behind_it() {
    every!(talk {
        talk.say("crosses").await;
        talk.turn().await;
        for _ in 0..2 {
            talk.say("hello").await;
        }
        let own: &[&str] = &["own began", "words by myself", "own ended Done"];
        let hello: &[&str] = &["began", "thought hm", "words Hello there", "ended Done"];
        // What a program of the Agent Client Protocol does by itself is not told, but for Grok.
        let first = if acp(talk.name) && talk.name != "grok" { hello.to_vec() } else { [own, hello].concat() };
        assert_eq!(told(talk.turn().await), first, "{}", talk.name);
        assert_eq!(told(talk.turn().await), hello, "{}", talk.name);
    });
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_prompt_that_gets_into_a_turn_of_its_own_ends_that_one_and_begins() {
    every!(talk {
        if acp(talk.name) {
            return;
        }
        talk.say("joins").await;
        talk.turn().await;
        talk.say("two").await;
        let expect =
            ["own began", "words by myself", "own ended Done", "began", "words you said two", "ended Done"];
        assert_eq!(told(talk.turn().await), expect, "{}", talk.name);
        talk.say("hello").await;
        assert_eq!(talk.turn().await.last().unwrap(), "ended Done", "{}", talk.name);
    });
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_stop_ends_a_turn_of_its_own_and_the_prompt_behind_it() {
    every!(talk {
        if acp(talk.name) {
            return;
        }
        talk.say("crosses long").await;
        talk.turn().await;
        talk.say("silence").await;
        talk.until(|line| line.starts_with("words")).await;
        talk.tell(Tell::Stop).await;
        let mut lines = told(talk.turn().await);
        // Claude Code gives the prompt back, Codex begins it and is stopped again.
        lines.retain(|line| line != "began");
        assert_eq!(lines, ["own ended Stopped", "ended Stopped"], "{}", talk.name);
        talk.say("hello").await;
        assert_eq!(talk.turn().await.last().unwrap(), "ended Done", "{}", talk.name);
    });
}

/// A server never ends by itself, so nobody waits for it. The system knows who listens, not the program.
#[cfg(any(windows, target_os = "macos"))]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_listens_at_a_port_after_a_turn_is_a_server() {
    let one = |what: &'static str, says: &'static [&'static str]| async move {
        let mut talk = Talk::new("claude", FAKES[0].1).await;
        talk.say(&format!("leaves {what}")).await;
        talk.turn().await;
        for says in says {
            let next = tokio::time::timeout(Duration::from_secs(14), talk.next()).await.expect("it never looked");
            assert_eq!(next.map(short).as_deref(), Some(*says), "{what}");
        }
    };
    tokio::join!(
        one("serve", &["serves true"]),
        one("run", &["serves false"]),
        one("serve run", &["serves false"]),
        one("serve serve", &["serves true"]),
        // Not at the first look, at the second.
        one("late", &["serves false", "serves true"]),
        // One is a helper within the program, which has no process.
        one("serve helper", &["serves false"]),
        async {
            if cfg!(windows) {
                one("orphan", &["serves true"]).await;
            }
        },
    );
}

/// Else nobody sees it in Nova, and nobody can stop it.
#[cfg(any(windows, target_os = "macos"))]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_server_that_any_of_them_leaves_is_known_as_its_sessions() {
    use nova_agents::runs;
    let one = |(name, program): (&'static str, &'static str)| async move {
        let (folder, id) = (Folder::new(), uuid::Uuid::now_v7());
        let env = vec![(runs::SESSION.to_owned(), id.to_string())];
        let tools = Some(Tools { program: "nova.exe".into(), args: vec![], env });
        let session = agent(name, program).start(Start { tools, ..plain(name, &folder.0) }).await;
        let mut talk = Talk::with(name, session, folder);
        talk.say("leaves serve").await;
        talk.turn().await;
        let end = std::time::Instant::now() + Duration::from_secs(20);
        let serves = loop {
            let all = tokio::task::spawn_blocking(runs::all).await.unwrap();
            if let Some(it) = all.into_iter().find(|it| it.session == id && !it.ports.is_empty()) {
                break it;
            }
            assert!(std::time::Instant::now() < end, "{name}: nobody knows whose server it is");
            tokio::time::sleep(Duration::from_millis(50)).await;
        };
        assert!(tokio::task::spawn_blocking(move || runs::stop(&serves)).await.unwrap(), "{name}: it is stopped");
    };
    let [claude, codex, _, omp, devin, antigravity, grok] = FAKES;
    tokio::join!(one(claude), one(codex), one(omp), one(devin), one(antigravity), one(grok));
}

/// So Devin leaves a command: the shell over it is gone in a moment, it has a group of its own, and a Mac shows no
/// environment of its own programs. What stood there before anybody said anything is the agent's own helper.
#[cfg(target_os = "macos")]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_command_that_shows_no_mark_is_known_by_who_started_it() {
    use nova_agents::runs;
    let (folder, id) = (Folder::new(), uuid::Uuid::now_v7());
    fs::write(folder.0.join("start"), "bare helper").unwrap();
    let env = vec![(runs::SESSION.to_owned(), id.to_string())];
    let tools = Some(Tools { program: "nova".into(), args: vec![], env });
    let session = agent("devin", FAKES[4].1).start(Start { tools, ..plain("devin", &folder.0) }).await;
    let mut talk = Talk::with("devin", session, folder);
    talk.say("leaves bare").await;
    talk.turn().await;
    let look = || async move {
        let all = tokio::task::spawn_blocking(runs::all).await.unwrap();
        all.into_iter().filter(|it| it.session == id).collect::<Vec<_>>()
    };
    let end = std::time::Instant::now() + Duration::from_secs(10);
    let mut ran = look().await;
    while ran.is_empty() {
        assert!(std::time::Instant::now() < end, "nobody knows whose command it is");
        tokio::time::sleep(Duration::from_millis(50)).await;
        ran = look().await;
    }
    let lines: Vec<_> = ran.iter().map(|it| it.line.join(" ")).collect();
    assert_eq!(lines, ["/bin/sleep 31"], "and not the helper, which sleeps 32");
    let ran = ran.pop().unwrap();
    assert!(tokio::task::spawn_blocking(move || runs::stop(&ran)).await.unwrap());
    assert!(look().await.is_empty());
}

async fn nothing_left(talk: &mut Talk) {
    // The independent process check can answer before Codex reports the last command gone.
    let mut event = talk.next().await;
    while matches!(event, Some(Event::Serves(_))) {
        event = talk.next().await;
    }
    assert_eq!(event, Some(Event::Left(0, vec![])));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_command_output_precedes_the_final_summary() {
    for (name, program) in &FAKES[..3] {
        let mut talk = Talk::new(name, program).await;
        talk.say("preview").await;
        let mut preview = String::new();
        while let Some(event) = talk.next().await {
            match event {
                // Claude announces the tool before streaming its arguments. Output must have the object.
                Event::Call { part, call }
                    if part == "c1" && call.state == CallState::Running && !call.out.is_empty() =>
                {
                    assert_eq!(call.tool, nova_model::Tool::Run);
                    assert_eq!(call.target, "cargo test");
                    preview = call.out;
                }
                Event::Words { more, .. } if more == "still building" => break,
                Event::Ended(..) => panic!("{name}: no live command"),
                _ => {}
            }
        }
        assert_eq!(preview, "compiling", "{name}");
        let end = talk.turn().await;
        assert!(end.iter().any(|l| l == "c1 Run cargo test Done 48 passed"), "{name}: {end:?}");
        talk.say("background").await;
        let mut reported = None;
        while let Some(event) = talk.next().await {
            match event {
                Event::Left(count, names) => reported = Some((count, names)),
                Event::Ended(..) => break,
                _ => {}
            }
        }
        let command = if *name == "claude" { "sleep" } else { "cargo test" };
        assert_eq!(reported, Some((1, vec![command.into()])), "{name}");
        if *name == "codex" {
            nothing_left(&mut talk).await;
            assert_eq!(talk.next().await.map(short).unwrap(), "job Run cargo test Done (behind)");
        }
    }
}

/// It runs on when its turn is over, and ends when it is told to, by itself. A program that does not end it says so: then
/// it is told again as it is, and can be stopped another time.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_command_behind_a_turn_is_stopped_by_itself() {
    for (name, program) in FAKES.into_iter().filter(|it| ["claude", "codex"].contains(&it.0)) {
        let mut talk = Talk::new(name, program).await;
        talk.say("server 2").await;
        assert_eq!(talk.turn().await.last().unwrap(), "ended Done", "{name}");
        for state in [" Running ", " Running ", " CutOff "] {
            talk.tell(Tell::StopCall("job".into())).await;
            let told = tokio::time::timeout(Duration::from_secs(5), async {
                loop {
                    let it = short(talk.next().await.unwrap());
                    if it.starts_with("job ") {
                        break it;
                    }
                }
            });
            let told = told.await.unwrap_or_else(|_| panic!("{name} never said{state}"));
            assert!(told.contains(state) && told.ends_with("(behind)"), "{name}: {told}");
        }
        talk.say("hello").await;
        assert_eq!(talk.turn().await.last().unwrap(), "ended Done", "{name}");
    }
}

/// A helper that its session waits for, or that works beside it as those of Codex do, is ended by itself too, and the turn goes on without it. The person did that, so it
/// did not fail.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_helper_in_front_is_stopped_by_itself() {
    for ((name, program), part) in [(FAKES[0], "job"), (FAKES[1], "job"), (FAKES[6], "job"), (FAKES[3], "helper:job")] {
        ends_by_itself(Talk::new(name, program).await, part).await;
    }
}

async fn ends_by_itself(mut talk: Talk, part: &str) {
    talk.say("sends").await;
    let mut all: Vec<String> = vec![];
    let mut until = async |talk: &mut Talk, what: &str| {
        while all.last().is_none_or(|it| !it.contains(what)) {
            let next = tokio::time::timeout(Duration::from_secs(5), talk.next()).await;
            all.push(short(next.unwrap_or_else(|_| panic!("never {what}: {all:?}")).unwrap()));
        }
    };
    until(&mut talk, "asked Look at the pear.").await;
    // It refuses once, and says so. Then it can be told again.
    talk.tell(Tell::StopCall(part.into())).await;
    until(&mut talk, &format!("{part} Agent Pear Running ")).await;
    talk.tell(Tell::StopCall(part.into())).await;
    let over = format!("{part} Agent Pear CutOff ");
    // The last words of a helper of OMP are asked for before its end is told, and its session goes on meanwhile. That is
    // one question to the program on this computer, so nobody sees it work on.
    if talk.name != "omp" {
        until(&mut talk, &over).await;
        until(&mut talk, "I go on").await;
    }
    until(&mut talk, "ended Done").await;
    for what in [&*over, "I go on"] {
        assert!(all.iter().any(|it| it.contains(what)), "never {what}: {all:?}");
    }
}

/// Seen of Codex 0.180.0: the command of a stopped helper ran on for 80 s behind "Stopped", and its session waited for the
/// helper for more than a minute.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_stopped_helper_takes_its_command_along_and_its_session_is_told() {
    let mut talk = Talk::new(FAKES[1].0, FAKES[1].1).await;
    talk.say("sends work").await;
    talk.until(|line| line.starts_with("job> Run sleep 80 Running")).await;
    talk.tell(Tell::StopCall("job".into())).await;
    // The command does not end at the first try, so the helper is not over.
    let lines = talk.until(|line| line.starts_with("job Agent Pear ")).await;
    assert!(lines.last().unwrap().contains(" Running Could not stop it"), "{lines:?}");
    talk.tell(Tell::StopCall("job".into())).await;
    let lines = talk.turn().await;
    assert!(lines.iter().any(|line| line.starts_with("job Agent Pear CutOff")), "{lines:?}");
    let heard = "words heard Nova: the person stopped the helper \"Pear\". Do not wait for it, go on without it.";
    assert!(lines.iter().any(|line| line == heard), "{lines:?}");
    assert!(!lines.iter().any(|line| line.starts_with("steered")), "nobody wrote that: {lines:?}");
    assert_eq!(lines.last().unwrap(), "ended Done");
}

/// What Grok 2.0.15 sent. It said nothing of how full it is but there, and "completed" of a command that had only begun.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_the_real_grok_runs_behind_its_turn_ends_when_it_ends() {
    let mut talk = Talk::new(FAKES[6].0, FAKES[6].1).await;
    talk.say("seen grok-behind").await;
    let turn = talk.turn().await;
    let runs = "id-1 Run sleep 8; echo done";
    assert!(turn.contains(&format!("{runs} Running (behind)")), "{turn:#?}");
    assert!(!turn.iter().any(|line| line.starts_with(&format!("{runs} Done"))), "{turn:#?}");
    assert!(turn.contains(&"left 1".into()), "{turn:#?}");
    let fill = Fill { used: 32_235, all: 200_000, ..Fill::default() };
    assert_eq!(talk.fill, Some(fill), "{turn:#?}");
    let after = talk.until(|line| line.starts_with("own ended")).await;
    assert!(after.contains(&format!("{runs} Done 1 line(behind)")), "{after:#?}");
    for line in ["left 0", "own began", "own ended Done"] {
        assert!(after.contains(&line.into()), "{line}: {after:#?}");
    }
}

/// What Devin 3000.18.13 sent. Its call for a helper and the helper have two names, and no step of a helper gets an end.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_real_helper_of_devin_stands_once_and_its_steps_are_done() {
    let mut talk = Talk::new(FAKES[4].0, FAKES[4].1).await;
    talk.say("seen devin-helper").await;
    let lines = talk.turn().await;
    let part = "call-4ecc1f73-4d10-4e5a-94f8-1ed33ee8ed15";
    assert!(!lines.iter().any(|line| line.starts_with("7eff2fa6")), "{lines:#?}");
    assert!(lines.contains(&format!("{part} Agent Read a.txt and b.txt Done ")), "{lines:#?}");
    for file in ["a.txt", "b.txt"] {
        assert!(lines.contains(&format!("{part}> Read {file} Done ")), "{file}: {lines:#?}");
    }
}

/// Grok ends its turn while a helper is still at work. That one goes on behind it, and can be ended there too.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_helper_that_outlives_its_turn_goes_on_behind_it() {
    let mut talk = Talk::new(FAKES[6].0, FAKES[6].1).await;
    talk.say("sends on").await;
    let expect = [
        "began",
        "job Agent Pear Running ",
        "job> asked Look at the pear.",
        "job> ready ",
        "job Agent Pear Running (behind)",
        "left 1",
        "ended Done",
    ];
    assert_eq!(told(talk.turn().await), expect);
    talk.tell(Tell::StopCall("job".into())).await;
    let lines = told(talk.until(|line| line == "left 0").await);
    assert_eq!(lines, ["job Agent Pear CutOff (behind)", "left 0"]);
}

/// What it does behind `/` counts only where the prompt begins, so what Nova tells a new talk waits for the next one. And
/// no word lets it do more than was chosen.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_word_behind_a_slash_is_heard_and_none_lets_it_loose() {
    let words = [
        (3, "/add-dir"),
        (3, "/CD"),
        (3, "/mcp"),
        (3, "/plugin"),
        (3, "/computer"),
        (4, "/bypass"),
        (4, "/Smart"),
        (4, "/bypass-permissions"),
        (4, "/YOLO"),
        (5, "/permissions"),
        (5, "/mode"),
        (6, "/ALWAYS-APPROVE"),
        (6, "/yolo"),
        (6, "/plugin"),
        (6, "/hooks-trust"),
    ];
    for (at, word) in words {
        let (name, program) = FAKES[at];
        let folder = Folder::new();
        let start = Start { about: "Be kind.".into(), ..plain(name, &folder.0) };
        let mut talk = Talk::with(name, agent(name, program).start(start).await, folder);
        talk.say("/review").await;
        assert!(told(talk.turn().await).contains(&"words you said /review".into()), "{name}");
        talk.say(&format!("{word} go on")).await;
        let label = if name == "omp" { "OMP".into() } else { known(name).label };
        let no = format!("Nova doesn't pass on {word}. Set permissions for {label} in Nova.");
        assert_eq!(told(talk.turn().await), [format!("ended Failed({no:?})")]);
        talk.say("about").await;
        let lines = talk.turn().await;
        assert!(lines.iter().any(|line| line.starts_with("words about=Be kind.")), "{name}: {lines:?}");
    }
}

/// OMP takes a colon for the space behind the word. And what goes into a running turn is no way around it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn no_word_of_omp_lets_it_loose_by_another_way() {
    let mut talk = Talk::new(FAKES[3].0, FAKES[3].1).await;
    talk.say("/mcp:add more").await;
    let no = "Nova doesn't pass on /mcp. Set permissions for OMP in Nova.";
    assert_eq!(told(talk.turn().await), [format!("ended Failed({no:?})")]);
    talk.say("/force:read go on").await;
    assert!(told(talk.turn().await).contains(&"words you said /force:read go on".into()));
    talk.say("steer").await;
    talk.until(|line| line.starts_with("words")).await;
    talk.tell(Tell::Steer { key: "k1".into(), text: "/computer on".into(), files: vec![] }).await;
    assert_eq!(talk.until(|_| true).await, ["steered k1 false"]);
}

/// One that is only to read is not sent into a mode in which it writes. Else that is the mode it is in.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn one_that_only_reads_is_not_told_to_write_with_a_word() {
    for (rights, goes) in [(Rights::Reads, false), (Rights::Asks, true)] {
        let mut talk = of(FAKES[4], rights, "").await;
        talk.say("/Code write it").await;
        let lines = talk.turn().await;
        assert_eq!(lines.contains(&"words you said /Code write it".into()), goes, "{lines:?}");
        assert_eq!(lines.last().unwrap() == "ended Done", goes, "{lines:?}");
    }
}

/// No act is hidden: a tool of the person's that takes the same as the call for a helper has its own line. And a helper that
/// is told of before its call has one line, not two.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn only_a_call_that_a_helper_stands_for_has_no_line() {
    let mut talk = Talk::new(FAKES[6].0, FAKES[6].1).await;
    talk.say("tells before").await;
    let expect = [
        "began",
        "m1 Other(\"art__draw\")  Running ",
        "m1 Other(\"art__draw\")  Done ",
        "a5 Agent Pear Running ",
        "a5> ready ",
        "a5> asked Look at the pear.",
        "a5 Agent Pear Done ",
        "ended Done",
    ];
    assert_eq!(told(talk.turn().await), expect);
}

/// Its line said "Running server.py 8m 13s" when the answer was long there, and the next message waited for it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_command_that_prints_for_ever_holds_no_message_back() {
    for on in [false, true] {
        every!(talk {
            // Without a process that could be the command it is over with its turn. Codex has a list of what runs, and it is
            // over as soon as that does not name it.
            talk.say(if on { "chatters on" } else { "chatters" }).await;
            let mut all = talk.turn().await;
            assert_eq!(all.last().unwrap(), "ended Done", "{}", talk.name);
            if talk.name == "codex" {
                assert!(all.iter().any(|line| line.starts_with("srv ") && line.ends_with("(behind)")), "{all:?}");
                all = talk.until(|line| line.starts_with("srv ") && !line.contains(" Running")).await;
                assert!(all.last().unwrap().contains(" Done"), "{all:?}");
            } else {
                let left = all.iter().rfind(|line| line.starts_with("srv ")).unwrap();
                assert!(if on { left.ends_with("(behind)") } else { left.contains(" CutOff") }, "{}: {all:?}", talk.name);
            }
            for _ in 0..2 {
                tokio::time::sleep(Duration::from_millis(200)).await;
                talk.say("hello").await;
                let all = talk.turn().await;
                assert!(!all.iter().any(|line| line.starts_with("own")), "{}: {all:?}", talk.name);
                assert_eq!(all.last().unwrap(), "ended Done", "{}: {all:?}", talk.name);
            }
        });
    }
}

/// Nobody says that it ended, and something else runs on beside it. Its own process counts, not all of them.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_command_without_a_word_ends_with_its_own_process() {
    let one = |(name, program): (&'static str, &'static str)| async move {
        let mut talk = Talk::new(name, program).await;
        talk.say("ends one").await;
        let all = talk.turn().await;
        assert!(
            all.iter().any(|line| line.starts_with("srv ") && line.ends_with("Running (behind)")),
            "{name}: {all:?}"
        );
        let call = loop {
            match talk.next().await {
                Some(Event::Call { part, call }) if part == "srv" && call.state != CallState::Running => break call,
                Some(_) => {}
                None => panic!("{name} is gone"),
            }
        };
        assert!(call.behind && call.exit_unknown, "{name}: nobody knows how it ended");
    };
    let [_, _, _, omp, devin, antigravity, _] = FAKES;
    tokio::join!(one(omp), one(devin), one(antigravity));
}

/// It woke by itself, runs a command and says nothing. The host says that this turn is over; the command goes on behind it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_turn_that_nobody_asked_for_is_over_when_the_host_says_so() {
    every!(talk {
        // The Agent Client Protocol has no turn without a prompt.
        if acp(talk.name) {
            return;
        }
        talk.say("hangs").await;
        assert_eq!(talk.turn().await.last().unwrap(), "ended Done", "{}", talk.name);
        talk.until(|line| line.starts_with("own Run cargo test Running")).await;
        talk.tell(Tell::Over).await;
        let all = talk.until(|line| line.starts_with("own ended")).await;
        assert!(all.iter().any(|line| line.starts_with("own Run cargo test Running") && line.ends_with("(behind)")), "{}: {all:?}", talk.name);
        assert_eq!(all.last().unwrap(), "own ended Done", "{}", talk.name);
        // With no such turn it is nothing.
        talk.tell(Tell::Over).await;
    });
}

/// One command in the middle of a turn is ended with all that it started, and the agent goes on.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_command_is_stopped_in_the_middle_of_a_turn_and_the_agent_goes_on() {
    every!(talk {
        talk.say("held").await;
        let said = talk.until(|line| line.starts_with("words")).await.pop().unwrap();
        let parent = said.trim_start_matches("words ");
        let child = fs::read_to_string(talk.folder.0.join("grandchild")).unwrap();
        assert!(alive(parent) && alive(&child));
        talk.tell(Tell::StopCall("one".into())).await;
        let all = talk.turn().await;
        assert!(all.iter().any(|line| line.starts_with("one Run cargo test CutOff")), "{}: {all:?}", talk.name);
        assert!(all.iter().any(|line| line.ends_with("I go on")), "{}: {all:?}", talk.name);
        assert_eq!(all.last().unwrap(), "ended Done", "{}", talk.name);
        // The system takes a moment to bury what was ended.
        for _ in 0..40 {
            if !alive(parent) && !alive(&child) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("{} left it running", talk.name);
    });
}

/// Two run and nothing says which is which: neither is touched, and the line says so.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn no_command_is_ended_that_may_be_another_one() {
    every!(talk {
        talk.say("held more").await;
        let said = talk.until(|line| line.starts_with("words")).await.pop().unwrap();
        let first = said.trim_start_matches("words ");
        let child = fs::read_to_string(talk.folder.0.join("grandchild")).unwrap();
        talk.tell(Tell::StopCall("one".into())).await;
        let told = talk.until(|line| line.starts_with("one ")).await.pop().unwrap();
        assert_eq!(told, format!("one Run cargo test Running {}", nova_model::NOT_ENDED), "{}", talk.name);
        assert!(alive(first) && alive(&child), "{}", talk.name);
        talk.tell(Tell::Stop).await;
        assert_eq!(talk.turn().await.last().unwrap(), "ended Stopped", "{}", talk.name);
    });
}

/// What comes behind a turn, until it says this. A turn must not begin.
async fn behind(talk: &mut Talk, what: &str) -> String {
    let all = async {
        loop {
            let it = talk.next().await.unwrap();
            assert!(!matches!(it, Event::Began(_)), "nobody asked for a turn");
            let printed = matches!(&it, Event::Call { call, .. } if call.out.contains(what));
            let it = short(it);
            if printed || it.contains(what) {
                return it;
            }
        }
    };
    timeout(Duration::from_secs(5), all).await.unwrap_or_else(|_| panic!("never: {what}"))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_late_exit_survives_an_empty_or_failed_list() {
    let (name, program) = FAKES.into_iter().find(|it| it.0 == "codex").unwrap();
    for ask in ["server 73", "server 74"] {
        let mut talk = Talk::new(name, program).await;
        talk.say(ask).await;
        talk.turn().await;
        // Two complete absences end the line first. Only the actual exit carries a code.
        if ask == "server 73" {
            assert_eq!(late_exit(&mut talk).await, None);
        }
        loop {
            if let Event::Call { part, call } = talk.next().await.unwrap()
                && part == "job"
                && call.state != CallState::Running
            {
                assert_eq!(call.report_exit, Some(3), "{ask}");
                break;
            }
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_late_exit_corrects_an_unknown_status_once() {
    let (name, program) = FAKES.into_iter().find(|it| it.0 == "codex").unwrap();
    let mut talk = Talk::new(name, program).await;
    talk.say("server 79").await;
    talk.turn().await;
    nothing_left(&mut talk).await;
    let Some(Event::Call { part, call }) = talk.next().await else { panic!("missing command") };
    assert_eq!(part, "job");
    assert!(call.behind && call.exit_unknown);
    assert_eq!((call.state, call.report_exit), (CallState::Done, None));
    assert_eq!(late_exit(&mut talk).await, Some(3));
    talk.say("hello").await;
    assert!(!talk.turn().await.iter().any(|line| line.starts_with("job ")));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_late_exit_counts_only_complete_lists_including_the_last_page() {
    let (name, program) = FAKES.into_iter().find(|it| it.0 == "codex").unwrap();
    for ask in ["server 80", "server 81"] {
        let mut talk = Talk::new(name, program).await;
        talk.say(ask).await;
        talk.turn().await;
        assert_eq!(late_exit(&mut talk).await, Some(3), "{ask}");
    }
}

async fn late_exit(talk: &mut Talk) -> Option<i64> {
    loop {
        if let Event::Call { part, call } = talk.next().await.unwrap()
            && part == "job"
            && call.state != CallState::Running
        {
            assert!(call.behind, "{}", talk.name);
            return call.report_exit;
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_late_exit_is_reported_only_by_drivers_that_need_a_turn() {
    for (name, program) in FAKES {
        let mut talk = Talk::new(name, program).await;
        talk.say(if name == "codex" { "server 78" } else { "background" }).await;
        talk.turn().await;
        if matches!(name, "claude" | "omp") {
            talk.say("hello").await;
            loop {
                match talk.next().await.unwrap() {
                    Event::Call { call, .. } => assert_eq!(call.report_exit, None, "{name}"),
                    Event::Ended(Some(_), Why::Done) => break,
                    _ => {}
                }
            }
            continue;
        }
        let expected = match name {
            "codex" => Some(0),
            "grok" => None,
            _ => Some(3),
        };
        assert_eq!(late_exit(&mut talk).await, expected, "{name}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_late_exit_of_grok_respects_its_own_wake() {
    let (name, program) = FAKES.into_iter().find(|it| it.0 == "grok").unwrap();
    for (ask, report) in [("server 77", Some(3)), ("server 76", None)] {
        let mut talk = Talk::new(name, program).await;
        talk.say(ask).await;
        talk.turn().await;
        assert_eq!(late_exit(&mut talk).await, report, "{ask}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_late_exit_after_a_list_error_needs_a_retry() {
    let (name, program) = FAKES.into_iter().find(|it| it.0 == "codex").unwrap();
    let mut talk = Talk::new(name, program).await;
    talk.say("server 75").await;
    talk.turn().await;
    assert_eq!(late_exit(&mut talk).await, Some(3));
}

/// On 25 December a server that Codex had started printed on after the answer. Each of its lines looked like work, so a turn
/// began that nobody ended, and the next message waited for it for eight minutes.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_server_that_prints_after_the_answer_begins_no_turn_and_can_be_stopped() {
    let (name, program) = FAKES.into_iter().find(|it| it.0 == "codex").unwrap();
    let mut talk = Talk::new(name, program).await;
    talk.say("lives").await;
    let turn = talk.turn().await;
    assert_eq!(turn.last().unwrap(), "ended Done");
    assert!(!turn.iter().any(|it| it.contains("CutOff")), "it runs on, so nothing was cut off: {turn:?}");
    let printed = behind(&mut talk, "a page was asked for").await;
    assert!(printed.contains(" Running ") && printed.ends_with("(behind)"), "{printed}");
    talk.tell(Tell::StopCall("job".into())).await;
    behind(&mut talk, " CutOff ").await;
    talk.say("hello").await;
    assert_eq!(talk.turn().await.last().unwrap(), "ended Done");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_silent_turn_can_be_stopped() {
    every!(talk {
        talk.say("silence").await;
        tokio::time::sleep(Duration::from_millis(300)).await;
        talk.tell(Tell::Stop).await;
        assert_eq!(told(talk.turn().await), ["began", "ended Stopped"], "{}", talk.name);
        talk.say("hello").await;
        assert_eq!(talk.turn().await.last().unwrap(), "ended Done", "{}", talk.name);
    });
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_stop_may_come_with_the_prompt() {
    every!(talk {
        for _ in 0..20 {
            talk.say("silence").await;
            talk.tell(Tell::Stop).await;
            assert_eq!(talk.turn().await.last().unwrap(), "ended Stopped", "{}", talk.name);
        }
        // A stop with nothing to stop is nothing.
        talk.tell(Tell::Stop).await;
        talk.say("hello").await;
        assert_eq!(talk.turn().await.last().unwrap(), "ended Done", "{}", talk.name);
    });
}

/// The first says yes to its model only when the second waits for another one, which is not there.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_yes_to_the_model_of_a_stopped_message_is_none_to_the_next() {
    for (at, before) in [(0, ""), (3, "ollama/")] {
        let (name, program) = FAKES[at];
        let mut talk = Talk::new(name, program).await;
        let with = |model: &str| Pick { model: Some(format!("{before}{model}")), ..pick(name) };
        talk.say_to("hello", with("slow")).await;
        talk.tell(Tell::Stop).await;
        assert_eq!(told(talk.turn().await), ["ended Stopped"], "{name}");
        talk.say_to("hello", with("gone")).await;
        let lines = told(talk.turn().await);
        assert!(lines.len() == 1 && lines[0].starts_with("ended Failed"), "{name}: {lines:?}");
        // Nor does one that was stopped leave a model behind that nobody has said yes to.
        talk.say_to("hello", with("gone")).await;
        talk.tell(Tell::Stop).await;
        assert_eq!(told(talk.turn().await).len(), 1, "{name}");
        talk.say_to("hello", with("gone")).await;
        let lines = told(talk.turn().await);
        assert!(lines.len() == 1 && lines[0].starts_with("ended Failed"), "{name}: {lines:?}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_prompt_may_be_a_megabyte_and_the_next_waits_for_its_end() {
    every!(talk {
        let long = "ż".repeat(500_000);
        talk.say(&long).await;
        talk.say("hello").await;
        let lines = told(talk.turn().await);
        assert_eq!(lines.len(), 3, "{}", talk.name);
        assert_eq!(lines[1].len(), "words you said ".len() + long.len(), "{}", talk.name);
        assert_eq!(talk.turn().await.last().unwrap(), "ended Done", "{}", talk.name);
    });
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_stop_that_is_ignored_ends_the_program() {
    every!(talk {
        talk.say("deaf").await;
        talk.until(|line| line.starts_with("words")).await;
        let start = Instant::now();
        talk.tell(Tell::Stop).await;
        let lines = talk.until(|line| line.starts_with("gone")).await;
        assert_eq!(told(lines), ["ended Stopped", "gone Stopped"], "{}", talk.name);
        assert!(start.elapsed() < Duration::from_secs(12));
        assert_eq!(talk.next().await, None);
    });
}

/// ACP sets the model with a request of its own before the prompt.
/// The one before would answer under the name of the new one.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_model_that_is_gone_is_answered_by_no_other() {
    let mut talk = Talk::new("claude", env!("CARGO_BIN_EXE_fake-claude")).await;
    let with = |model: &str| Pick { model: Some(model.into()), ..pick("claude") };
    talk.say_to("hello", with("gone")).await;
    assert_eq!(told(talk.turn().await), ["ended Failed(\"Claude Code can't use this model: There is no model gone\")"]);
    talk.say_to("hello", with("big")).await;
    assert_eq!(told(talk.turn().await).last().unwrap(), "ended Done");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_stop_while_the_model_is_set_spares_only_a_program_that_answers() {
    let (name, program) = FAKES[2];
    let mut talk = Talk::new(name, program).await;
    let with = |model: &str| Pick { model: Some(model.into()), ..pick(name) };
    talk.say_to("silence", with("big")).await;
    talk.tell(Tell::Stop).await;
    assert_eq!(told(talk.turn().await).last().unwrap(), "ended Stopped");
    talk.say_to("hello", with("big")).await;
    assert_eq!(told(talk.turn().await).last().unwrap(), "ended Done");
    let mut talk = Talk::new(name, program).await;
    talk.say_to("hello", with("deaf")).await;
    talk.tell(Tell::Stop).await;
    assert_eq!(told(talk.until(|line| line.starts_with("gone")).await), ["ended Stopped", "gone Stopped"]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_death_in_the_middle_ends_the_turn_and_says_why() {
    every!(talk {
        talk.say("die").await;
        talk.say("hello").await;
        let mut lines = told(talk.until(|line| line.starts_with("gone")).await);
        let last = lines.pop().unwrap();
        assert!(last.contains("stopped unexpectedly (exit 7): disk on fire"), "{last}");
        let begin = ["began", "c1 Run cargo test Running ", "c1 Run cargo test CutOff "];
        assert_eq!(lines, [&begin[..], &["ended CutOff", "ended CutOff"]].concat(), "{}", talk.name);
        assert_eq!(talk.next().await, None);
    });
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn neither_an_old_complaint_nor_a_warning_is_the_reason_of_a_death() {
    for prompt in ["die later", "die warned"] {
        every!(talk {
            talk.say(prompt).await;
            let last = talk.until(|line| line.starts_with("gone")).await.pop().unwrap();
            assert!(last.ends_with("stopped unexpectedly (exit 7)\")"), "{last}");
        });
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stop_reaps_the_command_and_its_children_but_keeps_the_session() {
    every!(talk {
        talk.say("child").await;
        let before = talk.turn().await.into_iter().find(|line| line.starts_with("words ")).unwrap();
        let before = before.trim_start_matches("words ");
        assert!(alive(before));
        talk.say("survivor").await;
        let said = talk.until(|line| line.starts_with("words")).await.pop().unwrap();
        let parent = said.trim_start_matches("words ");
        let child = fs::read_to_string(talk.folder.0.join("grandchild")).unwrap();
        assert!(alive(parent) && alive(&child));
        let at = Instant::now();
        talk.tell(Tell::Stop).await;
        assert_eq!(talk.turn().await.last().unwrap(), "ended Stopped");
        while alive(parent) || alive(&child) {
            assert!(at.elapsed() < Duration::from_secs(2), "{} left a command running", talk.name);
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert!(at.elapsed() < Duration::from_secs(2), "{} took too long", talk.name);
        assert!(alive(before), "a child of the previous turn must survive Stop");
        talk.say("again").await;
        assert!(talk.turn().await.contains(&"words you said again".to_owned()));
    });
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn nothing_is_left_running() {
    every!(talk {
        talk.say("child").await;
        let said = talk.until(|line| line.starts_with("words")).await.pop().unwrap();
        let id = said.trim_start_matches("words ").to_owned();
        assert!(alive(&id), "{}: {id}", talk.name);
        let Talk { session, folder: _folder, name, .. } = talk;
        drop(session);
        let start = Instant::now();
        while alive(&id) {
            assert!(start.elapsed() < Duration::from_secs(5), "{name}");
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    });
}

#[cfg(windows)]
fn alive(id: &str) -> bool {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows_sys::Win32::{
        Foundation::{ERROR_INVALID_PARAMETER, WAIT_TIMEOUT},
        System::Threading::*,
    };
    // Starting tasklist for every sample could itself take longer than the two second limit.
    // SAFETY: wait only on our own valid handle. A missing process has already exited.
    unsafe {
        let process = OpenProcess(PROCESS_SYNCHRONIZE, 0, id.parse().unwrap());
        if process.is_null() {
            assert_eq!(std::io::Error::last_os_error().raw_os_error(), Some(ERROR_INVALID_PARAMETER as i32));
            return false;
        }
        let process = OwnedHandle::from_raw_handle(process);
        WaitForSingleObject(process.as_raw_handle(), 0) == WAIT_TIMEOUT
    }
}

#[cfg(unix)]
fn alive(id: &str) -> bool {
    // SAFETY: signal zero tests for existence without sending a signal.
    unsafe { libc::kill(id.parse().unwrap(), 0) == 0 }
}

/// Each program gets our own tools in the way it takes them, with the same proof, and never in a place where others can read it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_it_is_started_with_reaches_the_program() {
    for (name, program) in FAKES {
        let folder = Folder::new();
        let id = uuid::Uuid::now_v7();
        let env = [("NOVA_PROOF", "s3cret".into()), (nova_agents::runs::SESSION, id.to_string())];
        let env = env.map(|(name, value)| (name.to_owned(), value)).to_vec();
        let tools = Some(Tools { program: "nova.exe".into(), args: vec!["mcp".into()], env });
        let own = |model: &str, effort: &str| Pick {
            model: Some(self::model(name, model)),
            effort: Some(effort.into()),
            ..pick(name)
        };
        let about = "You are in Nova.\nBe \"kind\".".to_owned();
        let start = Start { pick: own("big", "high"), about, tools, ..plain(name, &folder.0) };
        let session = agent(name, program).start(start).await;
        let mut talk = Talk::with(name, session, folder);
        talk.say_to("about", own("big", "high")).await;
        let lines = told(talk.turn().await);
        let expect = format!(
            "words about=You are in Nova.\nBe \"kind\". tools=nova.exe mcp s3cret model=big effort=high resume="
        );
        assert_eq!(lines, ["began", &*expect, "ended Done"], "{name}");
        // Else a server that it leaves behind is nobody's, and nobody can stop it.
        assert!(nova_agents::runs::programs().iter().any(|it| it.0 == id), "{name}: whose program it is");
        talk.say_to("about", own("small", "low")).await;
        let lines = told(talk.turn().await);
        assert!(lines[1].contains("model=small effort=low"), "{name}: {lines:?}");
    }
}

/// A whole start, as the engine puts it together (a test there holds it to this file), and what a person says without a word
/// about how. What each program gets with it holds what it needs to go the right way at once.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_a_person_says_finds_its_way_with_what_each_program_was_told() {
    const START: &str = include_str!("../../nova-host/tests/start.md");
    let web = "For the web use Nova's browser: `open` an address, then `read` and `run`";
    let signed_in = "You have their sign-ins";
    let done = "What they said to do is done, without a question";
    let sentences: [(&str, &[&str]); 20] = [
        ("Open the browser and look at my orders", &[web, signed_in]),
        ("Look this up on the web", &[web]),
        ("Log in to my bank and tell me the balance", &[web, signed_in]),
        ("Check this site in a real browser", &[web, "No other one"]),
        ("Fetch my invoice from the portal", &[web, "no curl where a sign-in is needed"]),
        ("Order the same beans again", &[web, done, "a price they did not name"]),
        ("Cancel my newsletter", &[web, done]),
        ("Use my computer", &["other programs", "`borrow`"]),
        ("Click through that program for me", &["other programs", "`borrow`"]),
        ("Which computer are you on?", &["in Nova on MacBook (macOS)"]),
        ("Do this on my PC", &["Desktop (connected)", "on another they start a session"]),
        ("Send it to my phone", &["iPhone (closed)"]),
        ("What plan am I on?", &["on their plan Max"]),
        ("Which model are you?", &["as Opus 5.6 of Claude Code"]),
        ("May you just do it?", &["nobody checks", "pay only as asked"]),
        ("Answer that mail", &["Inbox with mail", "`inbox`", "words in their name"]),
        ("When is my next meeting?", &["Inbox with mail and meetings", "`inbox`"]),
        ("Which tickets are open?", &["connected: linear and stripe", "`find_tool`"]),
        ("Draw me how that hangs together", &["a canvas (`draw`)"]),
        ("Let somebody else look at it too", &["helpers (`start`)"]),
    ];
    for (says, needs) in sentences {
        let lost: Vec<_> = needs.iter().filter(|it| !START.contains(**it)).collect();
        assert!(lost.is_empty(), "\"{says}\" needs {lost:?}");
    }
    for (name, program) in FAKES {
        let folder = Folder::new();
        let start = Start { about: START.trim_end().into(), ..plain(name, &folder.0) };
        let mut talk = Talk::with(name, agent(name, program).start(start).await, folder);
        talk.say("about").await;
        let heard = told(talk.turn().await).join("\n");
        assert!(heard.contains(START.trim_end()), "{name}: not letter for letter: {heard}");
    }
}

/// Two leave out what a server can until their model searches. An older one of them does not know the word and starts as before.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_tools_of_nova_are_at_hand_from_the_start() {
    for (name, start, at_hand) in [
        ("codex", "", "nova"),
        ("codex", "knows no later", ""),
        ("antigravity", "", "nova"),
        ("antigravity", "older", ""),
        ("devin", "", ""),
        ("grok", "", ""),
    ] {
        for rights in [Rights::All, Rights::Asks] {
            let (_, program) = FAKES.into_iter().find(|it| it.0 == name).unwrap();
            let folder = Folder::new();
            fs::write(folder.0.join("start"), start).unwrap();
            let env = vec![("NOVA_PROOF".to_owned(), "s3cret".to_owned())];
            let tools = Some(Tools { program: "nova.exe".into(), args: vec!["mcp".into()], env });
            let session = agent(name, program).start(Start { tools, rights, ..plain(name, &folder.0) }).await;
            let mut talk = Talk::with(name, session, folder);
            talk.say("at hand").await;
            let lines = told(talk.turn().await);
            assert!(lines.contains(&format!("words at hand: {at_hand}")), "{name} {start}: {lines:?}");
            talk.say("rights").await;
            let said = told(talk.turn().await);
            // What it is told anew has all that the first try had.
            let known = !(name == "codex" && rights == Rights::All);
            assert!(known || said.contains(&format!("words {ITSELF}")), "{name} {start}: {said:?}");
            talk.say("about").await;
            assert!(told(talk.turn().await)[1].contains("tools=nova.exe mcp s3cret"), "{name} {start}");
        }
    }
}

/// Its maker says that the word for it goes. What stands in its place asks as before, and what would ask less is no start.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_codex_that_refuses_the_old_word_asks_before_commands_all_the_same() {
    for resume in [None, Some("t1".to_owned())] {
        let folder = Folder::new();
        fs::write(folder.0.join("start"), "newer").unwrap();
        let start = Start { rights: Rights::Asks, resume, ..plain("codex", &folder.0) };
        let mut talk = Talk::with("codex", agent("codex", FAKES[1].1).start(start).await, folder);
        talk.say("rights").await;
        let lines = told(talk.turn().await);
        assert!(lines.contains(&"words untrusted workspace-write user".into()), "{lines:?}");
    }
    for start in ["loose", "granular", "unknown"] {
        let mut talk = of(FAKES[1], Rights::Asks, start).await;
        talk.say("rights").await;
        let lines = talk.until(|line| line.starts_with("gone")).await;
        let expect = "gone Failed(\"Codex can't be set to ask before commands. Choose another agent, or set Agent permissions to Bypass in Settings.\")";
        assert_eq!(lines.last().unwrap(), expect, "{start}");
    }
}

/// Each program has words of its own for what it may do. `held` is how one that Nova only knows by its arguments is told.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_agents_may_do_is_said_in_the_words_of_each_program() {
    let google = known("antigravity");
    assert_eq!(
        (google.program.to_str(), google.args.join(" ")),
        (Some("agy"), "acp".into()),
        "it is never started so that it asks nothing"
    );
    assert!(!google.holds(Rights::Reads), "nobody is told that it only reads while it does not");
    // Nothing: it cannot be told so, and does nothing then.
    let all: [(&str, [&str; 3]); 7] = [
        ("antigravity", ["default", "default", ""]),
        ("devin", ["accept-edits", "accept-edits", "ask"]),
        ("claude", ["bypassPermissions no=", "default files no=", "dontAsk no=Edit,Write,NotebookEdit"]),
        ("codex", [ITSELF, "untrusted workspace-write user", "never read-only"]),
        // Its helpers ask nobody. With a yes to one of them it moved a file. `lsp` runs the check of a whole project, and it
        // counts that as reading.
        ("omp", ["yolo no=", "write no=", "always-ask no=ast_edit,bash,browser,computer,edit,eval,lsp,task,write"]),
        (
            "grok",
            [
                "agent --always-approve stdio",
                "--permission-mode default agent stdio",
                "--permission-mode dontAsk --deny Edit --deny Bash agent stdio",
            ],
        ),
        (
            "copilot",
            [
                "--acp --stdio --allow-all",
                "--acp --stdio --allow-tool=write --allow-tool=nova",
                "--acp --stdio --allow-all --deny-tool=shell --deny-tool=write",
            ],
        ),
    ];
    for (name, says) in all {
        let fake = FAKES.iter().find(|(it, _)| *it == name);
        let it: Box<dyn Agent> = match fake {
            Some((name, program)) => agent(name, program),
            None => Box::new(Acp { program: env!("CARGO_BIN_EXE_fake-acp").into(), ..known(name) }),
        };
        for (rights, says) in [Rights::All, Rights::Asks, Rights::Reads].into_iter().zip(says) {
            assert_eq!(it.holds(rights), !says.is_empty(), "{name}");
            let folder = Folder::new();
            let mut session = it.start(Start { rights, ..plain(name, &folder.0) }).await;
            if says.is_empty() {
                assert!(matches!(session.events.recv().await, Some(Event::Gone(Why::Failed(_)))), "{name}");
                continue;
            }
            let mut talk = Talk::with(name, session, folder);
            talk.say("rights").await;
            let lines = told(talk.turn().await);
            assert!(lines.contains(&format!("words {says}")), "{name} {rights:?}: {lines:?}");
        }
    }
    // Who cannot be told so says it, and never works with more than the person allowed.
    let open = Acp { program: env!("CARGO_BIN_EXE_fake-acp").into(), ..known("opencode") };
    assert!(open.holds(Rights::All) && open.holds(Rights::Asks) && !open.holds(Rights::Reads));
    let folder = Folder::new();
    let mut session = open.start(Start { rights: Rights::Reads, ..plain("opencode", &folder.0) }).await;
    assert!(matches!(session.events.recv().await, Some(Event::Gone(Why::Failed(_)))));
}

/// OpenCode joins the first agents. Its own fake has different commands from the shared scripts.
fn builtins() -> Vec<(&'static str, Box<dyn Agent>)> {
    homes();
    let all = nova_agents::agents(vec![]).into_iter().filter(|it| !it.waits_to_be_added());
    let fake = |it: std::sync::Arc<dyn Agent>| {
        if it.name() == "opencode" {
            let program = opencode::PROGRAM.into();
            let open: Box<dyn Agent> = Box::new(Acp { program, ..known("opencode") });
            return ("opencode", open);
        }
        let (name, program) = *FAKES.iter().find(|(name, _)| *name == it.name()).expect("a pretended one");
        (name, agent(name, program))
    };
    all.map(fake).collect()
}

async fn chose(it: &dyn Agent, name: &'static str, rights: Rights, start: &str) -> Talk {
    let folder = Folder::new();
    fs::write(folder.0.join("start"), start).unwrap();
    let rights = nova_agents::told(it, rights, false);
    Talk::with(name, it.start(Start { rights, ..plain(name, &folder.0) }).await, folder)
}

/// Ask before commands, Auto and Bypass, and what each program is started with or told for it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_choices_in_the_words_of_each_first_agent_including_opencode() {
    let all: [(&str, bool, [&str; 3]); 7] = [
        ("claude", true, ["default files no=", "auto files no=", "bypassPermissions no="]),
        ("codex", true, ["untrusted workspace-write user", "on-request workspace-write auto_review", ITSELF]),
        ("omp", false, ["write no=", "write no=", "yolo no="]),
        ("antigravity", true, ["default", "auto", "default"]),
        (
            "grok",
            true,
            [
                "--permission-mode default agent stdio",
                "--permission-mode auto agent stdio",
                "agent --always-approve stdio",
            ],
        ),
        ("devin", true, ["accept-edits", "smart", "accept-edits"]),
        (
            "opencode",
            true,
            [
                "commands ask outside ask edits ask",
                "commands ask outside ask edits allow",
                "commands allow outside allow edits allow",
            ],
        ),
    ];
    let mut names: Vec<_> = builtins().iter().map(|it| it.0).collect();
    let mut told_of: Vec<_> = all.iter().map(|it| it.0).collect();
    (names.sort_unstable(), told_of.sort_unstable());
    assert_eq!(names, told_of);
    for (name, it) in builtins() {
        let (_, own, says) = all.iter().find(|it| it.0 == name).unwrap();
        // What only its program can tell, OpenCode has told here.
        let took = Can { holds_auto: true, ..Can::default() };
        assert_eq!(nova_agents::can(&*it, took).holds_auto, *own, "{name}");
        assert_eq!(nova_agents::told(&*it, Rights::Auto, true), Rights::Asks, "{name}: alone or with others");
        for (rights, says) in [Rights::Asks, Rights::Auto, Rights::All].into_iter().zip(says) {
            if says.is_empty() {
                assert!(!it.holds(rights), "{name} {rights:?}");
                let folder = Folder::new();
                let mut session = it.start(Start { rights, ..plain(name, &folder.0) }).await;
                assert!(matches!(session.events.recv().await, Some(Event::Gone(Why::Failed(_)))));
                continue;
            }
            let mut talk = chose(&*it, name, rights, "").await;
            talk.say("rights").await;
            let lines = told(talk.turn().await);
            assert!(lines.contains(&format!("words {says}")), "{name} {rights:?}: {lines:?}");
            assert!(!lines.iter().any(|it| it.starts_with("note ")), "{name} {rights:?}: {lines:?}");
        }
    }
}

/// Not every plan, model or version has it. Then it is as if the person had chosen that it asks, and never more.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn where_auto_is_not_there_it_asks_and_says_so_once() {
    for (name, start, says) in [
        ("claude", "no auto", "default files no="),
        ("claude", "says manual", "manual files no="),
        ("claude", "says another", "careful files no="),
        ("codex", "no auto", "untrusted workspace-write user"),
        ("codex", "knows no check", "untrusted workspace-write user"),
        ("antigravity", "no auto", "default"),
        ("devin", "no auto", "accept-edits"),
    ] {
        let (_, it) = builtins().into_iter().find(|it| it.0 == name).unwrap();
        let mut talk = chose(&*it, name, Rights::Auto, start).await;
        let note = format!("note {} has no Auto mode here, so it asks before commands.", it.label());
        for notes in [1, 0] {
            talk.say("rights").await;
            let lines = told(talk.turn().await);
            assert!(lines.contains(&format!("words {says}")), "{name} {start}: {lines:?}");
            assert_eq!(lines.iter().filter(|it| **it == note).count(), notes, "{name} {start}: {lines:?}");
        }
    }
}

/// While it plans it says so in the place where it says "auto" else. Nothing is missing then.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_claude_that_plans_is_not_without_auto() {
    let (_, it) = builtins().into_iter().find(|it| it.0 == "claude").unwrap();
    let mut talk = chose(&*it, "claude", Rights::Auto, "plans").await;
    talk.say("rights").await;
    let lines = told(talk.turn().await);
    assert!(lines.contains(&"words plan files no=".to_owned()), "{lines:?}");
    assert!(!lines.iter().any(|it| it.starts_with("note ")), "{lines:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn who_would_do_more_than_auto_does_nothing() {
    for (name, rights, start) in [
        ("claude", Rights::Auto, "widens"),
        ("claude", Rights::Asks, "widens"),
        ("claude", Rights::Asks, "goes by itself"),
        ("devin", Rights::Auto, "stubborn"),
        ("antigravity", Rights::Auto, "says no mode"),
    ] {
        let (_, it) = builtins().into_iter().find(|it| it.0 == name).unwrap();
        let mut talk = chose(&*it, name, rights, start).await;
        talk.say("rights").await;
        let lines = told(talk.turn().await);
        let no = format!("{} can't be set to ask", it.label());
        assert!(lines.iter().any(|it| it.contains(&no)), "{name}: {lines:?}");
        assert!(!lines.iter().any(|it| it.starts_with("words bypass")), "{name}: {lines:?}");
    }
}

/// Its help names another word for asking first, and still takes this one. The day it does not, it begins with the other.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_claude_that_took_the_new_word_for_asking_is_told_that_one() {
    let (_, it) = builtins().into_iter().find(|it| it.0 == "claude").unwrap();
    let mut talk = chose(&*it, "claude", Rights::Asks, "knows no default").await;
    talk.say("rights").await;
    let lines = told(talk.turn().await);
    assert!(lines.contains(&"words manual files no=".to_owned()), "{lines:?}");
    assert!(!lines.iter().any(|it| it.starts_with("note ")), "{lines:?}");
}

/// Where neither word is there, nothing runs.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_claude_that_does_not_know_how_to_ask_does_not_work() {
    let (_, it) = builtins().into_iter().find(|it| it.0 == "claude").unwrap();
    let folder = Folder::new();
    fs::write(folder.0.join("start"), "knows neither").unwrap();
    let mut session = it.start(Start { rights: Rights::Asks, ..plain("claude", &folder.0) }).await;
    let say = Tell::Say { key: "1".into(), text: "say Hello".into(), files: vec![], pick: pick("claude") };
    _ = session.tell.send(say).await;
    let mut all = vec![];
    while let Some(event) = session.events.recv().await {
        all.push(short(event));
    }
    assert!(all.last().is_some_and(|it| it.starts_with("gone Failed(")), "{all:?}");
    assert!(!all.iter().any(|it| it.starts_with("words ")), "{all:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_private_routine_still_has_the_enabled_links_when_claude_ignores_its_settings() {
    use nova_agents::SkillFile;
    use nova_model::{Skill, SkillId, SkillNotice};
    let mut folder = Folder::new();
    let link = |name: &str, on| {
        let dir = folder.0.join(".agents/skills").join(name);
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("SKILL.md");
        let description = "Sort paper.".to_owned();
        fs::write(&file, format!("---\nname: {name}\ndescription: {description}\n---\n{name}\n")).unwrap();
        let skill = Skill {
            id: SkillId::Project(name.into()),
            name: name.into(),
            description,
            notice: Some(SkillNotice::Claude),
        };
        SkillFile { file, skill, on }
    };
    let skills = [link("blue", true), link("green", false)];
    // With its settings it finds them by itself, and is offered none of them twice.
    for (guarded, words) in [(true, "words read blue"), (false, "words read ")] {
        let start = Start { guarded, skills: skills.clone().into(), ..plain("claude", &folder.0) };
        let session = agent("claude", env!("CARGO_BIN_EXE_fake-claude")).start(start).await;
        let mut talk = Talk::with("claude", session, folder);
        talk.say_to("skills", pick("claude")).await;
        assert_eq!(told(talk.turn().await), ["began", words, "ended Done"], "guarded: {guarded}");
        folder = talk.folder;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn one_project_supplies_the_same_skill_to_each_program_and_keeps_the_other_off() {
    use nova_agents::SkillFile;
    use nova_model::{Skill, SkillId};
    let mut folder = Folder::new();
    let write = |name: &str, body: &str, on| {
        let dir = folder.0.join(".agents/skills").join(name);
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("SKILL.md");
        let description = format!("Sort {name}: a list.");
        fs::write(&file, format!("---\nname: {name}\ndescription: '{description}'\n---\n{body}\n")).unwrap();
        SkillFile {
            file,
            skill: Skill { id: SkillId::Project(name.into()), name: name.into(), description, notice: None },
            on,
        }
    };
    let skills = [write("notes", "By day.", true), write("pages", "By page.", false)];
    let before = skills.each_ref().map(|s| fs::read(&s.file).unwrap());
    let mut results = vec![];
    for (name, program) in FAKES {
        let start = Start { skills: skills.clone().into(), ..plain(name, &folder.0) };
        let session = agent(name, program).start(start).await;
        let mut talk = Talk::with(name, session, folder);
        talk.say_to("skills", pick(name)).await;
        results.push((name, told(talk.turn().await)));
        folder = talk.folder;
    }
    assert_eq!(skills.each_ref().map(|s| fs::read(&s.file).unwrap()), before);
    assert!(results.iter().all(|(_, lines)| lines == &["began", "words read By day.", "ended Done"]), "{results:?}");
    for dir in [".claude", ".codex", ".omp"] {
        assert!(!folder.0.join(dir).exists());
    }
    let plugin = fs::read_to_string(folder.0.join("plugin-path")).unwrap();
    assert!(!Path::new(&plugin).exists(), "the one-run plugin stayed behind");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_old_talk_goes_on_without_being_told_again() {
    for (name, program) in FAKES {
        let folder = Folder::new();
        let old = if name == "codex" { "t1" } else { "s1" };
        let start = Start { resume: Some(old.into()), ..plain(name, &folder.0) };
        let session = agent(name, program).start(start).await;
        let mut talk = Talk::with(name, session, folder);
        talk.say("about").await;
        let lines = talk.turn().await;
        assert_eq!(lines[0], format!("ready {old}"), "{name}");
        let lines = told(lines);
        assert_eq!(lines.len(), 3, "{name}: {lines:?}");
        assert!(lines[1].ends_with(&format!("resume={old}")), "{name}: {lines:?}");
    }
}

/// Somebody else began that session. Its program goes on in a copy, and until it has one the name of the original stays marked,
/// so no start ever goes on in the original itself.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_session_of_another_program_goes_on_in_a_copy() {
    for (name, program) in &FAKES[..2] {
        let folder = Folder::new();
        let start = Start { resume: Some("fork:original".into()), ..plain(name, &folder.0) };
        let mut talk = Talk::with(name, agent(name, program).start(start).await, folder);
        talk.say("about").await;
        let lines = talk.turn().await;
        assert_eq!(lines[0], "ready fork:original", "{name}: {lines:?}");
        let copy = if *name == "codex" { "ready t1" } else { "ready s1" };
        assert!(lines.iter().any(|line| line == copy), "{name}: {lines:?}");
        assert!(told(lines.clone())[1].ends_with("resume=copy of original"), "{name}: {lines:?}");
        assert!(talk.folder.0.join("heard").exists(), "{name}");
        // The next message goes into the same copy.
        talk.say("hello").await;
        assert_eq!(told(talk.turn().await).last().map(String::as_str), Some("ended Done"), "{name}");
    }
}

/// The person forks a session of Nova: the copy goes up to the end of a turn, also when the original went on since. What its
/// program is started with for that stands here as it gets it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_copy_goes_up_to_the_place_at_which_a_turn_ended() {
    let mut can = vec![];
    for (name, program) in FAKES {
        let mut talk = Talk::new(name, program).await;
        talk.say("work").await;
        talk.turn().await;
        let (place, forks) = (talk.place.take(), agent(name, program).forks());
        let told = match name {
            "claude" => {
                assert_eq!(place.as_deref(), Some("t2"), "the last message of the turn");
                "copy of original at t2"
            }
            "codex" => {
                assert_eq!(place.as_deref(), Some("u1"), "the turn itself");
                "copy of original at u1"
            }
            // It copies all of it, so the engine sees to it that nothing was said there since.
            "omp" => "copy of original",
            _ => "",
        };
        assert_eq!(forks, !told.is_empty(), "{name}");
        assert!(place.is_none() || forks, "{name}: nobody asks for that place");
        if !forks {
            continue;
        }
        can.push(name);
        let resume = place.map_or_else(|| nova_agents::copy_of("original"), |it| nova_agents::copy_at("original", &it));
        let folder = Folder::new();
        let start = Start { resume: Some(resume.clone()), ..plain(name, &folder.0) };
        let mut talk = Talk::with(name, agent(name, program).start(start).await, folder);
        talk.say("about").await;
        let lines = talk.turn().await;
        assert_eq!(lines[0], format!("ready {resume}"), "{name}: {lines:?}");
        assert!(self::told(lines.clone())[1].ends_with(&format!("resume={told}")), "{name}: {lines:?}");
        assert!(lines.iter().any(|it| ["ready s1", "ready t1"].contains(&&**it)), "{name}: {lines:?}");
    }
    assert_eq!(can, ["claude", "codex", "omp"]);
}

/// The next message after that would go into the original, and somebody may still work in it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_program_that_makes_no_copy_hears_nothing() {
    for (name, program, starts) in [
        (FAKES[0].0, FAKES[0].1, "the same"),
        (FAKES[0].0, FAKES[0].1, "without a name"),
        // It does not ask before its model hears it, but says which session it is in before that begins.
        (FAKES[0].0, FAKES[0].1, "the same, unasked"),
        (FAKES[1].0, FAKES[1].1, "the same"),
        (FAKES[1].0, FAKES[1].1, "without a name"),
        (FAKES[3].0, FAKES[3].1, "the same"),
    ] {
        let folder = Folder::new();
        fs::write(folder.0.join("start"), starts).unwrap();
        let start = Start { resume: Some("fork:original".into()), ..plain(name, &folder.0) };
        let session = agent(name, program).start(start).await;
        let mut talk = Talk::with(name, session, folder);
        _ = talk
            .session
            .tell
            .send(Tell::Say { key: "k".into(), text: "about".into(), files: vec![], pick: pick(name) })
            .await;
        let mut all = vec![];
        while let Some(event) = talk.session.events.recv().await {
            if let Event::Ready { resume, .. } = &event {
                assert_eq!(resume.as_deref(), Some("fork:original"), "{name}, {starts}");
            }
            assert!(!matches!(event, Event::Words { .. }), "{name}, {starts}: it answered");
            all.push(event);
        }
        let Some(Event::Gone(Why::Failed(why))) = all.last() else { panic!("{name}, {starts}: {all:?}") };
        assert!(why.contains("made no copy"), "{name}, {starts}: {why}");
        if !starts.ends_with("unasked") {
            assert!(!talk.folder.0.join("heard").exists(), "{name}, {starts}: its model heard it");
        }
    }
}

/// Its program was let go while nobody needed it. The next one is told the same model, effort and rights as the first.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_old_talk_goes_on_with_its_model_and_its_rights() {
    for (name, program) in FAKES {
        let old = if name == "codex" { "t1" } else { "s1" };
        let pick = Pick { model: Some(model(name, "big")), effort: Some("high".into()), ..pick(name) };
        let holds = [Rights::All, Rights::Asks, Rights::Reads].into_iter().filter(|it| agent(name, program).holds(*it));
        for rights in holds {
            let mut said = vec![];
            for resume in [None, Some(old.to_owned())] {
                let folder = Folder::new();
                let start = Start { pick: pick.clone(), rights, resume, ..plain(name, &folder.0) };
                let mut talk = Talk::with(name, agent(name, program).start(start).await, folder);
                talk.say_to("about", pick.clone()).await;
                let about = told(talk.turn().await).swap_remove(1);
                assert!(about.contains("model=big effort=high"), "{name}: {about}");
                talk.say_to("rights", pick.clone()).await;
                said.push(told(talk.turn().await));
            }
            assert_eq!(said[0], said[1], "{name}, {rights:?}");
            // The one without a maker is told nothing of its rights.
            let tells = said[0].iter().any(|line| line.starts_with("words "));
            assert!(tells || name == "fake", "{name}, {rights:?}: {said:?}");
        }
    }
}

/// Its counts go on where they were, and what was used before was told before.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_talk_that_goes_on_does_not_count_its_old_turns_again() {
    // An older program does not say how much it was before: then the price of the first turn is not known.
    for (start, dollars) in [("", Some(0.25)), ("old", None)] {
        let folder = Folder::new();
        fs::write(folder.0.join("start"), start).unwrap();
        let session =
            agent("claude", FAKES[0].1).start(Start { resume: Some("s1".into()), ..plain("claude", &folder.0) }).await;
        let mut talk = Talk::with("claude", session, folder);
        for dollars in [dollars, Some(0.25)] {
            talk.say("hello").await;
            let lines = talk.turn().await;
            // Each model by itself is not counted any more, so the sum alone has to be right.
            let memory = Some((105, 1000));
            let (kept, thought) = (Some(4), Some(2));
            let spent = Spent { input: Some(100), output: Some(5), cached: Some(90), kept, thought, dollars, memory };
            assert!(lines.contains(&format!("spent {spent:?}")), "{start}: {lines:?}");
        }
    }
}

/// Starts a program that does not get far, and gives back the only thing it says.
async fn gone(name: &str, program: &str, start: &str) -> String {
    let folder = Folder::new();
    fs::write(folder.0.join("start"), start).unwrap();
    let start = Start {
        resume: matches!(start, "lost" | "elsewhere" | "another").then(|| "s1".into()),
        ..plain(name, &folder.0)
    };
    let mut session = agent(name, program).start(start).await;
    let mut first = session.events.recv().await;
    if matches!(first, Some(Event::Who { signed_in: Some(false), .. })) {
        first = session.events.recv().await;
    }
    let Some(Event::Gone(Why::Failed(words))) = first else { panic!("{name}: not gone") };
    assert_eq!(session.events.recv().await, None);
    words
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_start_that_fails_says_why() {
    for (name, program) in FAKES {
        let words = gone(name, program, "dies").await;
        assert!(words.ends_with("stopped unexpectedly (exit 9): no room left"), "{name}: {words}");
        assert!(!nova_agents::talk_is_gone(&words), "{name}: nobody knows why");
        let words = gone(name, program, "lost").await;
        assert!(words.ends_with("Start a new one."), "{name}: {words}");
        assert!(nova_agents::talk_is_gone(&words), "{name}: {words}");
        let words = gone(name, "nova-no-such-program", "").await;
        assert!(words.ends_with("isn't installed on this computer."), "{name}: {words}");
        let start = plain(name, Path::new("nova-no-such-folder"));
        let first = agent(name, program).start(start).await.events.recv().await;
        assert!(
            matches!(&first, Some(Event::Gone(Why::Failed(words))) if words.contains("doesn't exist")),
            "{first:?}"
        );
    }
    let words = gone("fake", FAKES[2].1, "signed out").await;
    assert!(words.contains("isn't signed in"), "{words}");
    let words = gone(FAKES[1].0, FAKES[1].1, "another").await;
    assert!(nova_model::other_account(&words) && !nova_agents::talk_is_gone(&words), "{words}");
    let words = gone("omp", FAKES[3].1, "elsewhere").await;
    assert!(words.contains("in this folder. Start a new one."), "{words}");
    assert!(nova_agents::talk_is_gone(&words), "{words}");
}

/// Then the fork is told what was said. For any other reason it keeps what it knew, and tries it again.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_program_says_that_it_cannot_open_a_copy() {
    for (name, program) in [FAKES[0], FAKES[1], FAKES[3]] {
        // "older": Claude Code without an option for the place, and a Codex that would pass over it and copy all there is.
        for (start, cannot) in [("lost", true), ("older", name != "omp"), ("dies", false)] {
            if start == "older" && !cannot {
                continue;
            }
            let folder = Folder::new();
            fs::write(folder.0.join("start"), start).unwrap();
            let start = Start { resume: Some("fork:original at p1".into()), ..plain(name, &folder.0) };
            let mut session = agent(name, program).start(start).await;
            let words = loop {
                match session.events.recv().await {
                    Some(Event::Gone(Why::Failed(words))) => break words,
                    Some(_) => {}
                    None => panic!("{name}: it did not say why"),
                }
            };
            assert_eq!(nova_agents::opens_no_copy(&words), cannot, "{name}: {words}");
        }
    }
    assert!(!nova_agents::opens_no_copy("Codex isn't signed in."));
}

#[tokio::test]
async fn an_old_talk_is_gone_only_when_its_program_says_just_that() {
    for (said, gone) in [
        ("Session s1 not found", true),
        ("Session not found", true),
        ("No such session: s1", true),
        ("credentials not found", false),
        ("Session s1: credentials not found", false),
        ("Account not found", false),
        ("This session was started with another account: credentials not found", false),
        ("The model of session s1 was not found", false),
        ("Session \"s1\" does not exist.", true),
        ("Resource not found: s1", true),
        ("Resource not found", false),
        ("Session s1: workspace not found", false),
        ("The folder of session s1 does not exist", false),
    ] {
        let folder = Folder::new();
        fs::write(folder.0.join("start"), format!("refuses {said}")).unwrap();
        let start = Start { resume: Some("s1".into()), ..plain("fake", &folder.0) };
        let first = agent("fake", FAKES[2].1).start(start).await.events.recv().await;
        let Some(Event::Gone(Why::Failed(words))) = first else { panic!("{said}: {first:?}") };
        assert_eq!(nova_agents::talk_is_gone(&words), gone, "{said}: {words}");
        assert_eq!(nova_model::other_account(&words), said.starts_with("This session"), "{said}: {words}");
    }
}

#[tokio::test]
async fn a_program_that_never_answers_is_given_up() {
    let all = FAKES.map(|(name, program)| (name, tokio::spawn(gone(name, program, "silent"))));
    // The time of each begins once its program has started, and that may be after such a jump.
    while all.iter().any(|(_, it)| !it.is_finished()) {
        tokio::time::sleep(Duration::from_millis(100)).await;
        tokio::time::pause();
        tokio::time::advance(Duration::from_secs(61)).await;
        tokio::time::resume();
    }
    for (name, words) in all {
        let words = words.await.unwrap();
        assert!(words.ends_with("didn't respond when it started."), "{name}: {words}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_a_turn_used_is_counted_alike() {
    every!(talk {
        for _ in 0..2 {
            talk.say("hello").await;
            let spent = loop {
                if let Some(Event::Spent(spent)) = talk.next().await {
                    break spent;
                }
            };
            talk.turn().await;
            let dollars = ["claude", "omp"].contains(&talk.name).then_some(0.25);
            // Some count what they thought within what they wrote, and some beside it.
            let expect = Spent {
                input: Some(100),
                output: Some(5),
                cached: Some(90),
                kept: Some(4),
                thought: Some(2),
                dollars,
                memory: Some((105, 1000)),
            };
            assert_eq!(spent, expect, "{}", talk.name);
        }
    });
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn how_full_its_memory_is_and_with_what_as_far_as_it_says() {
    every!(talk {
        talk.say("hello").await;
        talk.turn().await;
        let mut expect = Fill { used: 105, all: 1000, ..Fill::default() };
        if talk.name == "claude" {
            // Tools that it would first have to load are not in there, nor is what it keeps free.
            expect.parts = Some(Parts { talk: 45, files: Some(30), tools: 30, rules: Some(15) });
            expect.shortens_at = Some(900);
        }
        assert_eq!(talk.holds(105).await, expect, "{}", talk.name);
    });
}

/// Nova said that its memory was shorter, and the number stood where it was. It says that it was compacted, and no size.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_grok_that_does_not_look_how_full_it_is_now_gives_no_new_size() {
    let mut talk = of(FAKES[6], Rights::All, "unmeasured").await;
    talk.say("hello").await;
    talk.turn().await;
    talk.shorten().await;
    let lines = told(talk.turn().await);
    assert!(lines.contains(&"shortened, unmeasured".into()) && !lines.contains(&"shortened".into()), "{lines:?}");
    assert_eq!(lines.last().unwrap(), "ended Done");
}

/// Then it waits for the hour like any other turn. Claude Code calls that end no error.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_claude_at_its_limit_while_it_compacts_says_until_when() {
    let mut talk = of(FAKES[0], Rights::All, "no plan").await;
    talk.say("hello").await;
    talk.turn().await;
    talk.shorten().await;
    assert_eq!(talk.turn().await.last().unwrap(), "ended Limit { until: Some(1800000000000) }");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn its_memory_gets_shorter_when_it_is_asked_and_it_says_when_not() {
    every!(talk {
        let ends = |lines: Vec<String>| {
            let counts = |line: &String| !line.starts_with("spent");
            lines.into_iter().filter(counts).collect::<Vec<_>>()
        };
        talk.shorten().await;
        let lines = ends(talk.turn().await);
        if !shortens(talk.name) {
            let label = if talk.name == "fake" { "Fake".into() } else { known(talk.name).label };
            assert_eq!(lines, [format!("ended Failed(\"{label} can't do that on request.\")")]);
            return;
        }
        assert_eq!(lines.last().unwrap(), "ended Failed(\"Not enough messages to compact.\")", "{}", talk.name);
        assert!(!lines.contains(&"shortened".into()), "{}: {lines:?}", talk.name);

        talk.say("hello").await;
        talk.turn().await;
        talk.holds(105).await;
        // What is said meanwhile comes after it.
        talk.shorten().await;
        talk.say("again").await;
        let lines = ends(talk.turn().await);
        assert_eq!(lines, ["began", "shortened", "ended Done"], "{}", talk.name);
        let lines = ends(talk.turn().await);
        assert_eq!(lines[1], "words you said again", "{}: {lines:?}", talk.name);

        talk.shorten().await;
        talk.turn().await;
        let now = talk.holds(40).await;
        let parts = (talk.name == "claude").then_some(Parts { talk: 10, files: Some(0), tools: 30, rules: Some(15) });
        assert_eq!((now.all, now.parts), (1000, parts), "{}", talk.name);
    });
}

/// From how much to how much, and what it still knows, as far as its program says it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn it_says_from_how_much_to_how_much_and_what_it_still_knows() {
    every!(talk {
        if !shortens(talk.name) {
            return;
        }
        talk.say("hello").await;
        talk.turn().await;
        talk.holds(105).await;
        talk.shorten().await;
        let mut all = String::new();
        while let Some(event) = talk.next().await {
            all += &format!("{event:?}\n");
            if matches!(event, Event::Ended { .. }) {
                break;
            }
        }
        let knows = ["claude", "omp"].contains(&talk.name);
        assert_eq!(all.matches("They said hello.").count(), usize::from(knows), "{}: {all}", talk.name);
        assert!(all.contains("was: Some(105)"), "{}: {all}", talk.name);
        // Oh My Pi says the new size only when it is asked how full it is.
        let now = if talk.name == "omp" { "now: None" } else { "now: Some(40)" };
        assert!(all.contains(now), "{}: {all}", talk.name);
        talk.holds(40).await;
        assert_eq!(talk.measured, (talk.name == "omp").then_some(40), "{}", talk.name);
    });
}

/// It says how full it was and no more. What it is asked then stands in the same line, or comes after it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_claude_that_does_not_say_how_small_its_memory_got_is_asked() {
    let mut talk = of(FAKES[0], Rights::All, "unsized").await;
    talk.say("hello").await;
    talk.turn().await;
    talk.holds(105).await;
    talk.shorten().await;
    let mut now = None;
    // The measurement may follow the turn's spending and end.
    loop {
        match talk.next().await.unwrap() {
            Event::Shortened(it) => now = Some(it.now),
            Event::Ended(..) => break,
            _ => {}
        }
    }
    talk.holds(40).await;
    assert_eq!(now.expect("it was compacted").or(talk.measured), Some(40));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn one_that_makes_its_memory_shorter_by_itself_says_so_once() {
    every!(talk {
        talk.say("full").await;
        let lines = talk.turn().await;
        let times = lines.iter().filter(|line| *line == "shortened").count();
        assert_eq!(times, usize::from(shortens(talk.name)), "{}: {lines:?}", talk.name);
        // Of these two it is known what they know now: whoever goes on after them can be told.
        let knows = if ["claude", "omp"].contains(&talk.name) { "They said hello." } else { "" };
        assert_eq!(talk.knows, knows, "{}: {lines:?}", talk.name);
        // Until then it says that it is at it.
        let at = |what: &str| lines.iter().rposition(|line| line == what);
        let (on, off) = (at("shortens true"), at("shortens false"));
        assert!(!shortens(talk.name) || on.is_some() && on < off && off < at("shortened"), "{}: {lines:?}", talk.name);
        assert_eq!(lines.last().unwrap(), "ended Done", "{}", talk.name);
    });
}

/// What it still knows comes with its next line, and there is none.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_claude_that_ends_right_after_it_compacted_its_memory_still_said_so() {
    let mut talk = Talk::new(FAKES[0].0, FAKES[0].1).await;
    talk.say("full and die").await;
    let lines = told(talk.until(|line| line.starts_with("gone")).await);
    assert_eq!(lines.iter().filter(|line| *line == "shortened").count(), 1, "{lines:?}");
    assert!(lines.iter().position(|line| line == "shortened") < lines.iter().position(|line| line == "ended CutOff"));
}

/// While a turn runs, and without a turn of its own. An older one does not know the question.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn claude_says_what_it_would_call_a_talk() {
    for old in [false, true] {
        let folder = Folder::new();
        fs::write(folder.0.join("start"), if old { "old" } else { "" }).unwrap();
        let (name, program) = FAKES[0];
        let session = agent(name, program).start(plain(name, &folder.0)).await;
        let mut talk = Talk::with(name, session, folder);
        talk.say("hello").await;
        talk.session.tell.send(Tell::Name("do some research on OpenDive".into())).await.unwrap();
        let mut lines = talk.turn().await;
        if !old && !lines.iter().any(|line| line.starts_with("named")) {
            lines.extend(talk.next().await.map(short));
        }
        let named: Vec<_> = lines.iter().filter(|line| line.starts_with("named")).collect();
        assert_eq!(named.len(), usize::from(!old), "{lines:?}");
        assert!(old || named[0] == "named About: do some research on OpenDive", "{named:?}");
    }
}

/// In a thread of its own that is not seen, not counted, and gone when the name is there. An older one, which would keep
/// that thread or give it a shell, is not asked; one that thinks for ever is stopped, and what it says then is no name.
#[tokio::test]
async fn codex_thinks_of_a_name_apart_from_the_talk() {
    for how in ["", "old", "slow"] {
        let folder = Folder::new();
        fs::write(folder.0.join("start"), how).unwrap();
        let left = folder.0.join("left");
        let (name, program) = FAKES[1];
        let session = agent(name, program).start(plain(name, &folder.0)).await;
        let mut talk = Talk::with(name, session, folder);
        talk.say("hello").await;
        talk.session.tell.send(Tell::Name("do some research on OpenDive".into())).await.unwrap();
        let mut lines = talk.turn().await;
        // Nova asks three things until it thinks of a name, and by the end of each of these turns one more has its answer.
        for _ in 0..3 {
            talk.say("hello").await;
            lines.extend(talk.turn().await);
        }
        if how == "slow" {
            tokio::time::pause();
            tokio::time::advance(Duration::from_secs(11)).await;
            tokio::time::resume();
        }
        for _ in 0..50 {
            // It is there a moment before the word in it.
            if fs::read_to_string(&left).is_ok_and(|it| !it.is_empty()) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        assert_eq!(fs::read_to_string(&left).unwrap(), "n1", "{how}: it is let go");
        // One more turn, so that all of the above was heard.
        talk.say("hello").await;
        lines.extend(talk.turn().await);
        let is =
            |begin: &'static str| lines.iter().filter(move |line| line.starts_with(begin)).cloned().collect::<Vec<_>>();
        // Nothing is an answer, too: whoever waits for a name knows then that none comes.
        let expect: &[&str] = match how {
            "" => &["named About: do some research on OpenDive"],
            "slow" => &["named "],
            _ => &[],
        };
        assert_eq!(is("named"), expect, "{how}: {lines:?}");
        assert_eq!((is("ended").len(), is("began").len()), (5, 5), "{how}: {lines:?}");
        assert!(
            !lines.iter().any(|line| line.contains("7777") || line.contains("7000") || line.contains("Too late")),
            "{how}: {lines:?}"
        );
        assert_eq!(talk.holds(105).await.used, 105, "{how}");
        // On one thread nobody else ends its program while the folder waits for that.
        let Talk { session, folder: _folder, .. } = talk;
        session.ends().await;
    }
}

/// It costs a request, so it is asked for only when somebody wants it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn claude_offers_what_to_say_next_after_a_turn() {
    for offers in [true, false] {
        let (folder, (name, program)) = (Folder::new(), FAKES[0]);
        let session = agent(name, program).start(Start { offers, ..plain(name, &folder.0) }).await;
        let mut talk = Talk::with(name, session, folder);
        for _ in 0..2 {
            talk.say("hello").await;
            assert_eq!(talk.turn().await.last().unwrap(), "ended Done");
            if offers {
                talk.until(|line| line == "offers run the test").await;
            }
        }
        talk.say("hello").await;
        let lines = talk.turn().await;
        assert!(!lines.iter().any(|line| line.starts_with("offers")), "{lines:?}");
    }
}

/// It cannot say what is in its memory, but its turns say how much.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_older_claude_says_only_how_full_it_is() {
    let folder = Folder::new();
    fs::write(folder.0.join("start"), "old").unwrap();
    let (name, program) = FAKES[0];
    let session = agent(name, program).start(plain(name, &folder.0)).await;
    let mut talk = Talk::with(name, session, folder);
    for _ in 0..2 {
        talk.say("hello").await;
        talk.turn().await;
    }
    assert_eq!(talk.holds(105).await, Fill { used: 105, all: 1000, ..Fill::default() });
}

/// A page belongs into Nova, and a command would show it in another program. It is not opened before the host has said so, and a
/// yes to the page is none to the command.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn claude_opens_no_page_with_a_command() {
    let page = "http://localhost:3000/shop";
    for (rights, yes) in [(Rights::All, false), (Rights::Asks, false), (Rights::All, true)] {
        let mut talk = of(FAKES[0], rights, "").await;
        talk.say("browse").await;
        let (mut said, mut asked) = (String::new(), 0);
        loop {
            match talk.next().await.unwrap() {
                Event::Ask { key, why, site, wants, .. } => {
                    assert_eq!((site.map(|it| it.at).as_deref(), wants), (Some(page), Wants::Outside));
                    assert_eq!(why, format!("open {page}"), "whoever is asked sees the whole command");
                    asked += 1;
                    let words = "Nova says this no, not the person: it is open here.".into();
                    let no = Tell::Instead { key: key.clone(), words };
                    talk.tell(if yes { Tell::Answer { key, answer: Answer::Allow } } else { no }).await;
                }
                Event::Words { more, .. } => said += &more,
                Event::Ended(..) => break,
                _ => {}
            }
        }
        assert_eq!(asked, 1, "the other command shows no page");
        assert_eq!(said.matches("It runs.").count(), if yes { 2 } else { 1 }, "{said}");
        assert_eq!(said.contains("No: Nova says this no, not the person: it is open here."), !yes, "{said}");
    }
    let mut talk = of(FAKES[0], Rights::Reads, "").await;
    talk.say("browse").await;
    let all = told(talk.turn().await);
    assert!(all.iter().any(|it| it.contains("the tool open")), "{all:?}");
}

/// Each of the six reaches for another browser. The host hears where it wants to go, and the agent hears the host's no with
/// what to do in its place: Claude Code with the no itself, the others right behind it, in the same turn.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn each_agent_that_reaches_for_another_browser_hears_what_to_do_in_its_place() {
    let whole = "https://example.com/a";
    let all = [
        (0, "chrome", "https://example.com"),
        (0, "playwright", "https://example.com"),
        // Codex says only the site.
        (1, "site", "https://example.com"),
        (1, "playwright", whole),
        (3, "browser", "https://example.com"),
        (4, "server devin playwright browser_navigate", whole),
        (5, "server wrapped chrome-devtools navigate_page", whole),
        (6, "server grok playwright browser_navigate", whole),
        // A command, where its program asks before it.
        (0, "command open https://example.com/a", whole),
        (4, "command open https://example.com/a", whole),
        (5, "command open https://example.com/a", whole),
        (6, "command open https://example.com/a", whole),
    ];
    for (who, what, at) in all {
        let name = FAKES[who].0;
        // Grok asks nothing when it may do all. Else it asks before everything, and this is one of its questions.
        let rights = if who == 6 { Rights::Asks } else { Rights::All };
        // These say so without a question of their program, and the engine asks nobody for them.
        let is = match (who, what) {
            (0, _) | (1, "playwright") => Wants::Outside,
            // OMP opens it out of a piece of code. That call began nowhere, so a yes to it is for no other one.
            (3, _) => Wants::Title,
            _ => Wants::Leave,
        };
        let mut talk = of(FAKES[who], rights, "").await;
        talk.say(&format!("reach {what}")).await;
        let (mut said, mut asked) = (String::new(), 0);
        loop {
            match talk.next().await.unwrap() {
                Event::Ask { key, kind, site, wants, .. } => {
                    // What Nova itself asks about a command is for that one, and never for each other one.
                    let AskKind::Permission { always, target, .. } = kind else { panic!("{name}: {what}") };
                    let all = always && target.is_empty();
                    assert!(!(all && what.starts_with("command")), "{name}: {what}");
                    let away = site.expect(what);
                    assert_eq!((&*away.at, wants), (at, is), "{name}: {what}");
                    // Codex does not say which step of its own browser it is about, nor of a server.
                    assert!(who == 1 || !away.call.is_empty(), "{name}: {what}: {away:?}");
                    asked += 1;
                    let words = "Nova says this no, not the person. Open already: a1.".into();
                    talk.tell(Tell::Instead { key, words }).await;
                }
                Event::Words { more, .. } => said += &more,
                Event::Ended(_, why) => break assert_eq!(why, Why::Done, "{name}: {what}"),
                _ => {}
            }
        }
        assert_eq!(asked, 1, "{name}: {what}");
        assert!(said.contains("Open already: a1."), "{name}: {what}: {said}");
        // The talk goes on as any other.
        talk.say("hello").await;
        assert!(talk.turn().await.iter().any(|it| it == "ended Done"), "{name}: {what}");
    }
}

/// It can reach for two pages at once. Each gets the words about its own.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn claude_hears_of_each_page_that_it_reached_for_at_once() {
    let mut talk = of(FAKES[0], Rights::All, "").await;
    talk.say("reach chrome three").await;
    let (mut said, mut asked) = (String::new(), vec![]);
    loop {
        match talk.next().await.unwrap() {
            Event::Ask { key, site, .. } => {
                let at = site.unwrap().at;
                talk.tell(Tell::Instead { key, words: format!("Open already: {at}.") }).await;
                asked.push(at);
            }
            Event::Words { more, .. } => said += &more,
            Event::Ended(..) => break,
            _ => {}
        }
    }
    // Two for one page are asked about once when both are here before the answer, and else one after the other.
    asked.dedup();
    assert_eq!(asked, ["https://example.com", "https://example.com/other"]);
    assert_eq!(said.matches("Open already: https://example.com. ").count(), 2, "{said}");
    assert_eq!(said.matches("Open already: https://example.com/other. ").count(), 1, "{said}");
}

/// Also where the person is asked about everything: the host hears that it is a browser.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn who_asks_about_everything_says_too_that_it_is_a_browser() {
    let all = [
        (0, "chrome"),
        (1, "playwright"),
        (1, "command open https://example.com/a"),
        (3, "browser"),
        (3, "server playwright browser_navigate"),
        (3, "command open https://example.com/a"),
        (4, "server devin playwright browser_navigate"),
        (5, "command open https://example.com/a"),
    ];
    for (who, what) in all {
        let mut talk = of(FAKES[who], Rights::Asks, "").await;
        let (asked, _) = wants(&mut talk, what, Answer::Deny).await;
        let Some(Event::Ask { site: Some(site), .. }) = asked else { panic!("{} {what}: {asked:?}", FAKES[who].0) };
        assert!(site.at.starts_with("https://example.com"), "{site:?}");
    }
    // The computer is no browser, nor is a command that opens no page: a project's own tests run as they did.
    for (who, what) in [(1, "notes"), (4, "computer"), (5, "command npx playwright test")] {
        let mut talk = of(FAKES[who], if who == 5 { Rights::Asks } else { Rights::All }, "").await;
        let (asked, _) = wants(&mut talk, what, Answer::Deny).await;
        assert!(matches!(asked, Some(Event::Ask { site: None, .. })), "{} {what}: {asked:?}", FAKES[who].0);
    }
}

/// Whoever manages a computer can forbid it. The person hears that, and is not left to wonder why they are asked.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_program_that_may_not_work_without_asking_says_so() {
    for name in ["claude", "codex"] {
        let fake = *FAKES.iter().find(|it| it.0 == name).unwrap();
        for (rights, start, says) in [
            (Rights::All, "managed", Some(true)),
            (Rights::All, "", Some(false)),
            (Rights::Asks, "", None),
            (Rights::Reads, "", None),
        ] {
            let mut talk = of(fake, rights, start).await;
            talk.say("hello").await;
            talk.turn().await;
            assert_eq!(talk.forbidden, says, "{name} {rights:?} {start}");
        }
    }
}

/// Each works as its own maker made it. Its browser, the person's and the computer are asked about only where its program does.
/// Decided: Nova adds no permission question of its own. Only what the maker's program asks is asked, and in Bypass nothing.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn decided_nova_asks_nothing_of_its_own_about_what_is_outside() {
    for rights in [Rights::All, Rights::Auto, Rights::Asks] {
        let mut talk = of(FAKES[0], rights, "").await;
        for what in ["chrome", "playwright", "devtools", "plugin", "computer"] {
            let (asked, said) = wants(&mut talk, what, Answer::Allow).await;
            // The engine hears of a browser, for the page in Nova. Where it has nothing against it, its program does as ever.
            let hears = matches!(&asked, Some(Event::Ask { wants: Wants::Outside, site: Some(_), .. }));
            assert_eq!(
                (hears, asked.is_some()),
                (what != "computer", what != "computer"),
                "{rights:?} {what}: {asked:?}"
            );
            assert_eq!(said, "It runs.", "{rights:?} {what}: that is no yes to its own question");
        }
        // Again in the same turn: each page is looked at by itself.
        talk.say("reach chrome three").await;
        let mut asked = vec![];
        loop {
            match talk.next().await.unwrap() {
                Event::Ask { key, site, .. } => {
                    asked.push(site.unwrap().at);
                    talk.tell(Tell::Answer { key, answer: Answer::Allow }).await;
                }
                Event::Ended(..) => break,
                _ => {}
            }
        }
        assert_eq!(asked.len(), 3, "{rights:?}: {asked:?}");
    }
    // These two ask in each mode. What they ask has its yes in the engine, by what counts at that moment.
    for at in [4, 5] {
        let mut talk = of(FAKES[at], Rights::All, "").await;
        let form = if at == 4 { "devin" } else { "wrapped" };
        for what in ["computer", "nothing", "title", &format!("server {form} chrome-devtools browser_click")] {
            let (asked, heard) = wants(&mut talk, what, Answer::Allow).await;
            let its = matches!(&asked, Some(Event::Ask { kind: AskKind::Permission { .. }, .. }));
            assert!(its && heard == "allowed", "{at} {what}: {asked:?} {heard}");
        }
    }
}

/// Its Chrome is the person's own, with all they are signed in to. Where nobody is there, or others are, it is asked about.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn claude_that_is_guarded_asks_once_before_it_uses_chrome_or_the_computer() {
    for rights in [Rights::All, Rights::Asks] {
        let folder = Folder::new();
        let start = Start { rights, guarded: true, ..plain("claude", &folder.0) };
        let mut talk = Talk::with("claude", agent(FAKES[0].0, FAKES[0].1).start(start).await, folder);
        for (what, answer, heard) in [
            ("chrome", Answer::Deny, "No: The person said no. "),
            ("chrome", Answer::Allow, "It may."),
            // A yes for once is one for that turn.
            ("chrome twice", Answer::Allow, "It may."),
            ("computer", Answer::Allow, "It may."),
            // It says "It may." without a question where no pattern of ours holds it back.
            ("playwright", Answer::Allow, "It may."),
            ("devtools", Answer::Allow, "It may."),
            ("plugin", Answer::Allow, "It may."),
        ] {
            let (asked, said) = wants(&mut talk, what, answer).await;
            let Some(Event::Ask { kind, text, wants, .. }) = asked else {
                panic!("{rights:?} {what}: nobody was asked")
            };
            assert_eq!(wants, Wants::Leave);
            let AskKind::Permission { tool: Tool::Other(who), target, always } = kind else { panic!("{what}") };
            let is = if ["playwright", "plugin"].contains(&what) { "Playwright's browser" } else { "Chrome" };
            assert_eq!(who == is, what != "computer", "{who}");
            // The host keeps such a yes for the session.
            assert!(target.is_empty() && always && text.contains("outside of Nova"), "{text}");
            assert_eq!(said, heard, "{what}");
        }
    }
    let mut talk = of(FAKES[0], Rights::Reads, "").await;
    let (asked, said) = wants(&mut talk, "chrome", Answer::Allow).await;
    assert!(asked.is_none() && said.starts_with("No: "), "{said}");
}

/// The person reads it first, also where agents work without asking.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_plan_of_claude_is_known_as_one() {
    for rights in [Rights::All, Rights::Asks] {
        let mut talk = of(FAKES[0], rights, "").await;
        let (asked, _) = wants(&mut talk, "a plan", Answer::Allow).await;
        assert!(matches!(&asked, Some(Event::Ask { wants: Wants::Plan, .. })), "{rights:?}: {asked:?}");
    }
}

/// It sends the beginning. Whoever says yes to that has not read what is done then.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_plan_of_omp_is_there_to_be_read_whole() {
    for (rights, answer, heard) in
        [(Rights::All, Answer::Allow, "value=Approve and execute"), (Rights::Asks, Answer::Deny, "cancelled=true")]
    {
        let mut talk = of(FAKES[3], rights, "").await;
        let (asked, said) = wants(&mut talk, "a plan", answer).await;
        let Some(Event::Ask { kind, text, wants, .. }) = asked else { panic!("{rights:?}: nobody was asked") };
        assert_eq!((wants, &*text), (Wants::Plan, "Approve plan \"Cache\" and start implementation?"), "{rights:?}");
        let AskKind::Permission { target, always: false, .. } = kind else { panic!("{kind:?}") };
        assert!(target.starts_with("# Plan\n1. Step") && target.ends_with("20. Step"), "{target}");
        assert_eq!(said, heard);
    }
    // Where the file cannot be read there is only the beginning, and one hears that.
    let mut talk = of(FAKES[3], Rights::Asks, "").await;
    let (asked, _) = wants(&mut talk, "a lost plan", Answer::Deny).await;
    let Some(Event::Ask { kind: AskKind::Permission { target, .. }, .. }) = asked else { panic!("{asked:?}") };
    assert!(target.starts_with("# Plan\n1. Step"), "{target}");
    assert!(target.ends_with("11. Step\n…\n\nThis is only the beginning. Nova can't read the full file."), "{target}");
}

/// Of the real one a helper ran a command that its session would have asked for (`docs/approval-mode.md` says the same).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn before_omp_starts_a_helper_one_reads_that_it_asks_nobody() {
    // One order can start several, and it does so by default.
    let two = r#"{"context": "A shop", "tasks": [{"name": "One", "agent": "task", "task": "Read the prices", "solutionSpace": "any"},
        {"name": "Two", "agent": "task", "task": "Order the cups", "solutionSpace": "any"}]}"#;
    for (order, says) in
        [(r#"{"task": "Read the opening hours"}"#, "Read the opening hours"), (two, "Read the prices\nOrder the cups")]
    {
        let mut talk = of(FAKES[3], Rights::Asks, "").await;
        talk.say(&format!("wants task {order}")).await;
        let (text, kind) = loop {
            if let Event::Ask { text, kind, .. } = talk.next().await.unwrap() {
                break (text, kind);
            }
        };
        assert_eq!(text, "Allow another agent? It runs commands without asking.");
        let AskKind::Permission { target, .. } = kind else { panic!("{kind:?}") };
        assert_eq!(target, says);
    }
}

#[test]
fn a_command_that_opens_a_page_is_known() {
    let page = "http://localhost:3000/a?b=1&c=2";
    let opens = [
        format!("open {page}"),
        format!("open -a \"Some Browser\" '{page}'"),
        format!("cd shop && xdg-open \"{page}\" >/dev/null 2>&1 &"),
        format!("start {page}"),
        format!("cmd /c start \"\" \"{page}\""),
        format!("cmd.exe //c start {page}; echo done"),
        format!("powershell -Command \"Start-Process '{page}'\""),
        format!("npm run dev &\nsleep 2\n/usr/bin/open {page}"),
        format!("explorer.exe {page}"),
    ];
    for command in &opens {
        assert_eq!(nova_agents::opens_outside(command).map(|it| it.at).as_deref(), Some(page), "{command}");
    }
    // The whole path, and the program that it names.
    for (command, at, app) in [
        ("open out/report.html", "out/report.html", ""),
        (r#"open "/Users/a/July sales.html""#, "/Users/a/July sales.html", ""),
        (r"open /Users/a/July\ sales.html", "/Users/a/July sales.html", ""),
        (r#"Start-Process "C:\Reports\July sales.html""#, r"C:\Reports\July sales.html", ""),
        (r#"powershell -Command "Start-Process 'C:\Reports\July sales.html'""#, r"C:\Reports\July sales.html", ""),
        ("open -a 'Google Chrome' https://a.test", "https://a.test", "Google Chrome"),
        ("open -a Safari https://a.test", "https://a.test", "Safari"),
        ("cmd /c start chrome https://a.test", "https://a.test", "chrome"),
        ("open -a Firefox --env TEST=1 https://a.test", "https://a.test", "Firefox"),
        ("open -n --env TEST=1 https://a.test", "https://a.test", ""),
    ] {
        let is = nova_agents::opens_outside(command).expect(command);
        assert_eq!((&*is.at, &*is.app), (at, app), "{command}");
    }
    for command in [
        format!("curl {page}"),
        format!("npm start -- {page}"),
        format!("echo open {page}"),
        format!("git commit -m \"open {page}\""),
        format!("open notes.txt && curl {page}"),
        "open .".into(),
        "start-server".into(),
    ] {
        assert_eq!(nova_agents::opens_outside(&command), None, "{command}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_look_says_what_is_there() {
    for (name, program) in FAKES {
        let can = Can {
            steer: true,
            take_back: ["claude", "omp"].contains(&name),
            resume: true,
            leaves_out: !["claude", "omp"].contains(&name),
            unseen: moded(name),
            ask: name != "antigravity",
            plan: name != "codex" && !moded(name),
            pictures: true,
            shorten: shortens(name),
            thinks: ["claude", "codex"].contains(&name),
            offers: name == "claude",
            ends_helper: ["claude", "codex", "omp", "grok"].contains(&name),
            tells_helper: name == "omp",
            slashes: true,
            names: ["claude", "codex"].contains(&name),
            patient: ["claude", "codex", "omp"].contains(&name),
            // The rest is not for the program to say.
            ..Can::default()
        };
        let mut info = agent(name, program).look().await;
        assert_eq!((info.name.as_str(), info.version.as_deref()), (name, Some("1.2.3")));
        if only_in_a_talk(name) {
            // Antigravity has a command for it, and names no models with it.
            let is_in = (name == "antigravity").then_some(true);
            assert_eq!((info.signed_in, info.models.len()), (is_in, 0), "{name}: the rest it says in a talk");
            let folder = Folder::new();
            let opened = agent(name, program).opens(folder.0.clone(), true).await.unwrap();
            (info.signed_in, info.models) = (opened.signed_in, opened.models);
        }
        assert_eq!((info.signed_in, info.can), (Some(true), can), "{name}");
        let big = info.models.iter().find(|big| big.id == model(name, "big")).unwrap();
        // It has several plans, and says which one this is of.
        let label = if name == "omp" { "Ollama / Big" } else { "Big" };
        assert_eq!(
            (big.label.as_str(), &big.efforts[..]),
            (label, &["low".to_owned(), "high".to_owned()][..]),
            "{name}"
        );
        if name == "codex" {
            assert_eq!(big.usual.as_deref(), Some("low"), "it says itself where it begins");
            let ids: Vec<_> = info.models.iter().map(|model| model.id.as_str()).collect();
            assert_eq!(ids, ["big", "little"], "what its maker hides is not offered");
            let gone =
                Retires { model: "gone".into(), label: "Gone".into(), at: 1_798_000_000_000, then: "big".into() };
            assert_eq!(info.retires, [gone], "and it says when one goes, and what comes then");
        }
        if name == "claude" {
            // Its own choice comes first, once and by its real name.
            let ids: Vec<_> = info.models.iter().map(|model| model.id.as_str()).collect();
            assert_eq!(ids, ["big", "small"]);
        }
        assert!(!format!("{info:?}").contains("example.com"));

        let none = agent(name, "nova-no-such-program").look().await;
        assert_eq!((none.version, none.signed_in, none.models), (None, None, vec![]), "{name}");
    }
}

/// What Nova offers is what the driver keeps to: whoever is told only to read does that, or it is not offered.
#[test]
fn what_nova_offers_is_what_the_driver_does() {
    for (name, program) in FAKES {
        let it = agent(name, program);
        let can = nova_agents::can(&*it, Can { steer: true, ..Can::default() });
        assert!(can.steer, "{name}: what its program told stays");
        assert_eq!((can.holds_asks, can.holds_reads), (it.holds(Rights::Asks), it.holds(Rights::Reads)), "{name}");
        let six = name != "fake";
        assert_eq!((can.holds_asks, can.holds_reads), (six, six && name != "antigravity"), "{name}");
        assert_eq!(can.holds_auto, six && name != "omp", "{name}");
        assert_eq!(can.own_first, name == "claude", "{name}");
        assert_eq!(can.alone, ["claude", "codex", "omp"].contains(&name), "{name}");
        // Of Codex it hangs on a file: `codex_with_words_of_the_person_is_for_routines_and_not_for_rooms`.
        assert!(name == "codex" || can.rooms == ["claude", "omp"].contains(&name), "{name}");
        assert_eq!(
            (can.accounts, can.signs_out),
            (["claude", "codex"].contains(&name), it.help().sign_out.is_some()),
            "{name}"
        );
    }
}

/// Behind `/` stands what each program says that it does, in the way that it wants it written.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_program_says_what_it_does_behind_a_slash() {
    for (name, program) in FAKES {
        let folder = Folder::new();
        let all = match agent(name, program).opens(folder.0.clone(), true).await {
            Some(opened) => opened.slashes,
            None => agent(name, program).slashes(folder.0.clone()).await,
        };
        let expect = match name {
            "claude" => vec!["/review"],
            "codex" => vec!["$review"],
            // They say so in a talk, and what would let them do all or belongs to Nova is not offered.
            _ => vec!["/review"],
        };
        assert_eq!(all.iter().map(|it| &*it.writes).collect::<Vec<_>>(), expect, "{name}");
        assert!(all.iter().all(|it| it.about == "Look at a pull request"), "{name}: {all:?}");
        assert_eq!(agent(name, "nova-no-such-program").slashes(folder.0.clone()).await, [], "{name}");
    }
}

/// OpenCode has free models, so Nova looks for it even before somebody signs in.
#[test]
fn nova_asks_the_first_agents_including_opencode_by_itself() {
    let all: Vec<Box<dyn Agent>> = ["claude", "codex", "omp"].map(|it| agent(it, it)).into();
    let all = all.into_iter().chain(Acp::known().into_iter().map(|it| Box::new(it) as Box<dyn Agent>));
    let (wait, first): (Vec<_>, Vec<_>) = all.partition(|it| it.waits_to_be_added());
    let names = |all: &[Box<dyn Agent>]| all.iter().map(|it| it.name().to_owned()).collect::<Vec<_>>();
    assert_eq!(names(&first), ["claude", "codex", "omp", "antigravity", "grok", "devin", "opencode"]);
    assert_eq!(names(&wait), ["copilot"]);
    assert!(!agent("fake", "named").waits_to_be_added(), "who names one has added it");
}

/// A program that wants the browser as soon as it starts, in each way there is: it is told that there is none, and where it
/// asks the system all the same, that says no. The app that would open is of this test and has no window.
#[cfg(target_os = "macos")]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn no_question_that_nobody_pressed_for_opens_anything() {
    use nova_agents::process::Program;
    use std::os::unix::fs::PermissionsExt;
    let folder = Folder::new();
    let at = |name: &str| folder.0.join(name);
    let writes = |file: &std::path::Path, text: String| {
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
        fs::set_permissions(file, fs::Permissions::from_mode(0o755)).unwrap();
    };
    let (app, came) = (at("Quiet.app"), at("came"));
    let id = uuid::Uuid::now_v7().simple().to_string();
    writes(
        &app.join("Contents/Info.plist"),
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?><plist version=\"1.0\"><dict><key>CFBundleIdentifier</key>\
             <string>app.nova.test.q{id}</string><key>CFBundleExecutable</key><string>quiet</string>\
             <key>CFBundlePackageType</key><string>APPL</string><key>LSBackgroundOnly</key><true/></dict></plist>"
        ),
    );
    writes(&app.join("Contents/MacOS/quiet"), format!("#!/bin/sh\necho came >> '{}'\n", came.display()));
    let tries = |name: &str, program: &str| {
        let (own, log) = (at(&format!("{name}-tries")), at(&format!("{name}.log")));
        let text = format!(
            "#!/bin/sh\n/usr/bin/open -g '{}' 2>/dev/null\necho \"$? $NO_BROWSER $BROWSER\" >> '{}'\nexec '{program}' \"$@\"\n",
            app.display(),
            log.display()
        );
        writes(&own, text);
        (own, log)
    };
    for (name, program) in FAKES {
        let (own, log) = tries(name, program);
        let it = agent(name, &own.display().to_string());
        assert!(it.look().await.version.is_some_and(|it| it == "1.2.3"), "{name} works as before");
        it.signed_in().await;
        it.plan().await;
        it.slashes(folder.0.clone()).await;
        it.opens(folder.0.clone(), true).await;
        let said = fs::read_to_string(log).unwrap();
        println!("{name}: {} starts for a look, its sign-in, its plan and its words behind `/`", said.lines().count());
        assert!(said.lines().all(|it| !it.starts_with("0 ") && it.ends_with(" 1 true")), "{name}: {said}");
    }
    assert!(!came.exists(), "something came up");
    // What the person starts may open what it likes, so this test sees it when it happens.
    let (own, log) = tries("pressed", FAKES[0].1);
    Program::of(own).unwrap().print(&["--version"], &folder.0).await.unwrap();
    assert!(fs::read_to_string(log).unwrap().starts_with("0 "));
    for _ in 0..100 {
        if came.exists() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("the app of this test never came, so it proves nothing");
}

/// Devin starts the person's own servers for each talk, so whoever only looks opens none.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_look_opens_no_talk() {
    for (name, program) in FAKES.into_iter().filter(|it| acp(it.0)) {
        let folder = Folder::new();
        let own = folder.0.join(format!("own{}", std::env::consts::EXE_SUFFIX));
        fs::copy(program, &own).unwrap();
        fs::write(folder.0.join("opened"), "").unwrap();
        let it = agent(name, &own.display().to_string());
        let opened = || fs::read_to_string(folder.0.join("opened")).unwrap().lines().count();
        for _ in 0..3 {
            assert!(it.look().await.version.is_some(), "{name}");
            assert_eq!(it.slashes(folder.0.clone()).await, [], "{name}");
        }
        assert_eq!(opened(), 0, "{name}");
        assert!(it.opens(folder.0.clone(), true).await.is_some_and(|it| it.signed_in == Some(true)), "{name}");
        assert_eq!(opened(), 1, "{name}: that is what it writes down");
    }
}

/// What was learned of the last talk stays true only until the next one says something else.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_talk_says_who_is_signed_in_and_which_models_there_are() {
    for (name, program) in FAKES.into_iter().filter(|it| acp(it.0)) {
        for start in ["", "signed out"] {
            let folder = Folder::new();
            let begins = Start { about: String::new(), resume: None, ..plain(name, &folder.0) };
            if !start.is_empty() {
                fs::write(folder.0.join("start"), start).unwrap();
            }
            let mut session = agent(name, program).start(begins).await;
            let said = loop {
                match timeout(Duration::from_secs(20), session.events.recv()).await.unwrap() {
                    Some(Event::Who { signed_in, models, .. }) => break (signed_in, models.len()),
                    Some(_) => {}
                    None => panic!("{name}: it says nothing of it"),
                }
            };
            assert!(
                matches!((start, said), ("", (Some(true), 1..)) | ("signed out", (Some(false), 0))),
                "{name} {start}: {said:?}"
            );
        }
    }
}

/// Its command for that came with 1.5.28 and ends with 1 when nobody is. An older one does not know the command, and ends so
/// too. Whoever works with a key is signed in nowhere and can work.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn antigravity_says_that_nobody_is_signed_in_once_its_version_knows_the_word() {
    let fake = FAKES.iter().find(|it| it.0 == "antigravity").unwrap().1;
    let folder = Folder::new();
    let own = folder.0.join(format!("agy{}", std::env::consts::EXE_SUFFIX));
    fs::copy(fake, &own).unwrap();
    let it = agent("antigravity", &own.display().to_string());
    for (version, out, is) in [
        ("1.5.28", true, Some(false)),
        ("1.6.5", true, Some(false)),
        ("2.0.0", true, Some(false)),
        ("1.5.27", true, None),
        ("1.6.5", false, Some(true)),
    ] {
        fs::write(folder.0.join("version"), version).unwrap();
        _ = fs::remove_file(folder.0.join("signed out"));
        if out {
            fs::write(folder.0.join("signed out"), "").unwrap();
        }
        assert_eq!(it.look().await.signed_in, is, "{version}, signed out: {out}");
    }
}

/// A version is not a sign-in, and an account is never read out of anything.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_program_that_does_not_say_who_is_signed_in_is_not_taken_for_ready() {
    let (_, program) = FAKES[0];
    let folder = Folder::new();
    let other = folder.0.join(format!("other-make{}", std::env::consts::EXE_SUFFIX));
    std::fs::copy(program, &other).unwrap();
    let info = agent("claude", &other.display().to_string()).look().await;
    assert_eq!((info.version.as_deref(), info.signed_in), (Some("1.2.3"), None));
    assert_eq!(info.is(), nova_model::health::Is::Wrong);
}

/// An installer has just brought it, and the shell in which one signs in began before that: a bare name is not found there.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn every_agent_says_with_its_whole_path_how_one_signs_in() {
    let known = |name: &str| Acp::known().into_iter().find(|it| it.name == name).unwrap();
    for (name, login, leaves) in [
        ("antigravity", "login", true),
        ("grok", "login", true),
        ("devin", "auth login", true),
        ("copilot", "login", false),
        ("omp", "login", false),
    ] {
        let fake = FAKES.iter().find(|it| it.0 == name).map_or(env!("CARGO_BIN_EXE_fake-acp"), |it| it.1);
        let it: Box<dyn Agent> =
            if name == "omp" { agent(name, fake) } else { Box::new(Acp { program: fake.into(), ..known(name) }) };
        let says = it.look().await.sign_in;
        assert!(says.contains(fake) && says.ends_with(login), "{name}: {says}");
        let out = leaves.then(|| says.replace("login", "logout"));
        assert_eq!(it.help().sign_out, out, "{name}: signing out");
    }
    // Of one that the person named nobody knows it.
    let own = Acp { label: "Mine".into(), ..known("grok") };
    assert!(own.help().sign_in.is_none());
}

/// Out of everything on a computer is out of its agents, too. Only the command of the maker does that, and only for that account.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn nova_signs_out_with_the_command_of_the_maker() {
    for (name, program) in &FAKES[..2] {
        let (first, folder) = (agent(name, program), Folder::new());
        let (work, home) = (folder.0.join("work"), folder.0.join("home"));
        for it in [&work, &home] {
            fs::create_dir(it).unwrap();
            fs::write(it.join("in"), "").unwrap();
        }
        let (at_work, at_home) = (first.at(&work).unwrap(), first.at(&home).unwrap());
        assert!(at_work.signs_out().await, "{name}");
        assert_eq!((at_work.signed_in().await, at_home.signed_in().await), (Some(false), Some(true)), "{name}");
    }
    for (name, says) in [("antigravity", "logout"), ("grok", "logout"), ("devin", "auth logout")] {
        let (_, fake) = FAKES.iter().find(|it| it.0 == name).unwrap();
        let folder = Folder::new();
        let own = folder.0.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
        fs::copy(fake, &own).unwrap();
        assert!(agent(name, &own.display().to_string()).signs_out().await, "{name}");
        assert_eq!(fs::read_to_string(folder.0.join("signed out")).unwrap(), says, "{name}");
        assert!(!agent(name, "no-such-program").signs_out().await, "{name} is not here");
    }
    // OMP has no such command, and of one that the person named nobody knows it.
    for name in ["omp", "fake"] {
        let (_, fake) = FAKES.iter().find(|it| it.0 == name).unwrap();
        assert!(!agent(name, fake).signs_out().await, "{name}");
    }
}

/// OMP works with the plans of others. Its own `logout` would begin a talk.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn nova_signs_out_of_one_plan_with_the_command_of_the_maker() {
    let (_, fake) = FAKES.iter().find(|it| it.0 == "omp").unwrap();
    let folder = Folder::new();
    let own = folder.0.join(format!("omp{}", std::env::consts::EXE_SUFFIX));
    fs::copy(fake, &own).unwrap();
    assert!(agent("omp", &own.display().to_string()).signs_out_of("anthropic".into()).await);
    assert_eq!(fs::read_to_string(folder.0.join("signed out")).unwrap(), "auth-broker logout anthropic");
    assert!(!agent("omp", "no-such-program").signs_out_of("anthropic".into()).await, "it is not here");
    let (_, claude) = FAKES.iter().find(|it| it.0 == "claude").unwrap();
    assert!(!agent("claude", claude).signs_out_of("anthropic".into()).await, "it has no plans of others");
}

#[test]
fn a_persons_own_agent_takes_the_place_of_a_known_one() {
    let own = Acp { name: "opencode".into(), label: "Mine".into(), program: "mine".into(), args: vec![], held: None };
    let new = Acp { name: "new".into(), ..own.clone() };
    let all = nova_agents::agents(vec![own, new]);
    let names: Vec<_> = all.iter().map(|agent| agent.name()).collect();
    assert_eq!(names, ["claude", "codex", "omp", "antigravity", "grok", "devin", "copilot", "opencode", "new"]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn omp_updates_the_running_command_before_it_finishes() {
    let (name, program) = FAKES[3];
    let mut talk = Talk::new(name, program).await;
    talk.say("progress").await;
    // Talk::turn folds consecutive running updates, but we need to check each one.
    let mut calls = Vec::new();
    while let Some(event) = talk.next().await {
        match event {
            Event::Call { .. } => calls.push(short(event)),
            Event::Ended(_, _) => break,
            _ => {}
        }
    }
    assert_eq!(
        calls,
        [
            "c1 Run  Running ", // The call starts before its input arrives.
            "c1 Run cargo test Running ",
            "c1 Run cargo test Running building",
            "c1 Run cargo test Done 48 passed",
        ]
    );
}

/// In its own terminal OMP has its model say what each step is for, elsewhere only when told to (`tools.intentTracing`).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn omp_says_what_each_step_is_for() {
    let (name, program) = FAKES[3];
    for rights in [Rights::Asks, Rights::All] {
        let folder = Folder::new();
        let start = Start { rights, ..plain(name, &folder.0) };
        let mut talk = Talk::with(name, agent(name, program).start(start).await, folder);
        talk.say("progress").await;
        let mut whys = vec![];
        while let Some(event) = talk.next().await {
            match event {
                Event::Call { call, .. } => whys.push((call.state, call.why)),
                Event::Ended(_, _) => break,
                _ => {}
            }
        }
        assert!(whys.len() > 2, "{whys:?}");
        assert!(whys[1..].iter().all(|(_, why)| why == "Checking the till"), "{rights:?}: {whys:?}");
    }
    let mut talk = Talk::new(name, program).await;
    talk.say("peek").await;
    let mut whys = vec![];
    while let Some(event) = talk.next().await {
        match event {
            Event::Helper { event, .. } => {
                if let Event::Call { call, .. } = *event {
                    whys.push(call.why);
                }
            }
            Event::Ended(_, _) => break,
            _ => {}
        }
    }
    assert_eq!(whys, ["Counting", "Counting"], "those of a helper too");
}

/// One turn of the real OMP with a model on the same computer. That small model only talked, so no call is in it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_the_real_omp_sent_is_a_turn() {
    let (name, program) = FAKES[3];
    let mut talk = Talk::new(name, program).await;
    talk.say("seen omp").await;
    let lines = talk.turn().await;
    // The second time with the model of these answers, which is another one than its state had named.
    assert_eq!(lines.len(), 6, "{lines:#?}");
    assert_eq!((&*lines[0], &*lines[1], &*lines[3]), ("began", "ready s1", "ready s1"));
    assert!(lines[2].starts_with("words I don't see a dedicated edit tool") && lines[2].ends_with("\n\nDone"));
    let (kept, thought) = (Some(0), Some(0));
    let (dollars, memory) = (None, Some((2496, 1000)));
    let spent = Spent { input: Some(2050), output: Some(446), cached: Some(0), kept, thought, dollars, memory };
    assert_eq!((&*lines[4], &*lines[5]), (&*format!("spent {spent:?}"), "ended Done"));
}

/// Claude Code calls a task `remote_agent` when it works at its maker and not here.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_helper_of_claude_in_the_cloud_is_told_as_one() {
    for (words, cloud) in [("clouds", true), ("sends on", false)] {
        let mut talk = Talk::new(FAKES[0].0, FAKES[0].1).await;
        talk.say(words).await;
        let mut all: Vec<String> = vec![];
        while all.last().is_none_or(|it| !it.contains("asked Look at the pear.")) {
            let next = tokio::time::timeout(Duration::from_secs(5), talk.next()).await;
            all.push(short(next.unwrap_or_else(|_| panic!("never asked: {all:?}")).unwrap()));
        }
        assert_eq!(all.contains(&"job> cloud".into()), cloud, "{words}: {all:?}");
    }
}

/// What a real Claude Code told of a command behind its turn, of a helper in front and of one behind.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_claudes_helpers_do_is_heard_and_what_runs_behind_ends_when_it_ends() {
    let mut talk = Talk::new(FAKES[0].0, FAKES[0].1).await;
    fs::write(talk.folder.0.join("bskzxo6nl.output"), "tick 1\ntick 2\n\n[exited with code 3]\n").unwrap();
    talk.say("seen claude-helpers").await;
    let (mut calls, mut all) = (vec![], vec![]);
    while all.iter().filter(|line: &&String| *line == "own ended Done").count() < 2 {
        let event = talk.next().await.unwrap();
        if let Event::Call { part, call } = &event {
            calls.push((part.clone(), call.clone()));
        }
        all.push(short(event));
    }
    assert!(all.contains(&"call-9> ready ".to_owned()), "the model of a helper is not always that of the talk");
    all.retain(|line| line.starts_with("call-") && !line.contains("> ready") || line.contains("ended"));
    let ticks = "for i in 1 2; do echo tick $i; sleep 3; done; exit 3";
    let [ask, ask_later] = ["echo pear", "sleep 4; echo plum"]
        .map(|it| format!("Run the shell command {it}, then say in one sentence what it printed."));
    let [pear, plum] = [
        "The command `echo pear` printed `pear`.",
        "The command `sleep 4; echo plum` printed `plum` after a four-second pause.",
    ];
    let want = [
        format!("call-3 Run {ticks} Running "),
        format!("call-3 Run {ticks} Running (behind)"),
        "call-9 Agent Pear Running ".into(),
        format!("call-9> asked {ask}"),
        "call-13 Agent Plum Running ".into(),
        format!("call-13> asked {ask_later}"),
        "call-13 Agent Plum Running (behind)".into(),
        "call-9> Run echo pear Running ".into(),
        "call-9> Run echo pear Done pear".into(),
        "call-13> Run sleep 4; echo plum Running ".into(),
        format!("call-9> words {pear}"),
        "call-9 Agent Pear Done ".into(),
        "ended Done".into(),
        "call-13> Run sleep 4; echo plum Done plum".into(),
        format!("call-3 Run {ticks} Failed exit 3(behind)"),
        format!("call-13> words {plum}"),
        "call-13 Agent Plum Done (behind)".into(),
        "own ended Done".into(),
        "own ended Done".into(),
    ];
    assert_eq!(all, want, "{all:#?}");
    // Each time the whole of it, and never the frame that its program puts around for its model.
    let last = |part: &str| calls.iter().rfind(|(of, _)| of == part).map(|(_, call)| call.out.clone()).unwrap();
    assert_eq!([last("call-3"), last("call-9"), last("call-13")], ["tick 1\ntick 2", pear, plum]);
}

/// It writes to a helper that is done, by its id. The same call stands there twice, the second time with more fields.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_claude_writes_to_its_helper_is_told_once_as_a_message() {
    let mut talk = Talk::new(FAKES[0].0, FAKES[0].1).await;
    talk.say("seen claude-tells").await;
    let mut all = vec![];
    while all.last().is_none_or(|line: &String| !line.contains("ended")) {
        all.push(short(talk.next().await.unwrap()));
    }
    all.retain(|line| line.starts_with("told") || line.contains("SendMessage"));
    assert_eq!(
        all,
        [
            "told call-1 a9f2cd55c5a118d86: The fruit you were told about is banana. None",
            "told  nobody: Are you there? Some(\"No agent named nobody\")",
        ]
    );
}

/// Its helpers work in threads of their own, and it has told of them in two ways: by what they were asked, and by a name.
/// Each ends when its own turn does, also one that a helper started.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_codex_helpers_do_is_heard_in_the_older_way_and_in_the_newer_one() {
    let (name, program) = FAKES[1];
    let mut talk = Talk::new(name, program).await;
    let mut seen = vec![];
    for file in ["codex-helpers", "codex-helpers-new"] {
        talk.say(&format!("seen {file}")).await;
        let lines = talk.turn().await;
        assert_eq!(lines.last().unwrap(), "ended Done");
        seen.push(lines.into_iter().filter(|line| line.starts_with("call-") || line.starts_with("left")).collect());
    }
    let [older, newer]: [Vec<String>; 2] = seen.try_into().unwrap();
    let of = |part: &str| older.iter().filter(|line| line.starts_with(part)).map(|line| &**line).collect::<Vec<_>>();
    let ask =
        "Read tsconfig.json in the current workspace. Report its relevant compiler configuration. Do not modify files.";
    let [begins, ends] = ["Running", "Done"]
        .map(|state| format!("call-9 Agent Read tsconfig.json in the current workspace {state} (behind)"));
    let asked = format!("call-9> asked {ask}");
    let mut want = vec![&*begins, "call-9> ready ", &asked];
    want.extend([
        "call-9> thought **Inspecting directory contents**",
        "call-9> words I’ll inspect `tsconfig.json` and summarize the compiler settings that affect how the project \
         builds and type-checks.",
        "call-9> Read . Running ",
        "call-9> Read . Done ",
        "call-9> thought **Inspecting inherited tsconfig base file**",
        "call-9> Read . Running ",
        "call-9> Read . Done ",
        "call-9> thought **Including direct and inherited members with clickable file links**",
        "call-9> words `tsconfig.json` contains: - Extends [../../tsconfig.base.js (cut)",
    ]);
    want.push(&ends);
    assert_eq!(of("call-9"), want, "{older:#?}");
    assert_eq!(older.last().unwrap(), "left 0", "{older:#?}");
    let want = [
        "call-4 Agent Chain level 1 Running (behind)",
        "left 1",
        "call-4> Agent Chain level 2 Running ",
        "left 2",
        "call-9> Run pwd Running ",
        "call-9> Run pwd Done /home/replay-user/t3code/packages/effect-codex-app-server",
        "call-9> Agent Say hello Running ",
        "left 3",
        "call-14> words Hello.",
        "call-9> Agent Say hello Done Hello.",
        "left 2",
        "call-9> words Hello.",
        "call-4> Agent Chain level 2 Done Hello.",
        "left 1",
        "call-4> words Hello.",
        "call-4 Agent Chain level 1 Done (behind)",
        "left 0",
    ];
    assert_eq!(newer, want, "{newer:#?}");
}

/// Codex names the folder of a command beside it, and of a file the whole path. The others say it in the command itself.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn codex_says_in_which_folder_each_call_works() {
    let mut talk = Talk::new(FAKES[1].0, FAKES[1].1).await;
    let folder = nova_model::files::real(&talk.folder.0).unwrap().display().to_string().replace('\\', "/");
    for (seen, tool, at) in
        [("codex-helpers", Tool::Read, folder.clone()), ("codex", Tool::Write, format!("{folder}/a.txt"))]
    {
        talk.say(&format!("seen {seen}")).await;
        let mut all = vec![];
        loop {
            let event = match talk.next().await.unwrap() {
                Event::Helper { event, .. } => *event,
                Event::Ended(..) => break,
                event => event,
            };
            all.extend(if let Event::Call { call, .. } = event { Some((call.tool, call.at)) } else { None });
        }
        assert!(all.contains(&(tool, at)), "{seen}: {all:?}");
    }
}

/// "Used Chrome", and not the name of a server.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_codex_does_outside_of_nova_says_where() {
    let mut talk = Talk::new(FAKES[1].0, FAKES[1].1).await;
    talk.say("seen codex-outside").await;
    let (mut all, mut saw) = (vec![], vec![]);
    loop {
        match talk.next().await.unwrap() {
            Event::Call { call, .. } if call.state != CallState::Running => {
                let Tool::Other(who) = call.tool else { panic!("{call:?}") };
                saw.push(call.saw);
                all.push((who, call.target, call.state, call.result));
            }
            Event::Ended(..) => break,
            _ => {}
        }
    }
    let mac = if cfg!(target_os = "macos") { "your Mac" } else { "your computer" };
    let is = |who: &str, on: &str| (who.to_owned(), on.to_owned(), CallState::Done, String::new());
    assert_eq!(
        all[..3],
        [is("Chrome", "Opening the prices"), is("Chrome", "Reading them"), is(mac, "Notes, Writing a list")]
    );
    assert_eq!(saw, ["", "iVBORw0KGgo=", "", "", ""]);
    let (_, _, state, result) = &all[3];
    assert_eq!(*state, CallState::Failed);
    assert!(result.contains("Accessibility") && result.contains("Screen Recording"), "{result}");
    assert_eq!(all[4], is("Playwright's browser", "https://example.com/a"));
}

/// Nobody can allow what they do not see: which file, and which rights.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn codex_says_what_it_asks_for() {
    let (name, program) = FAKES[1];
    let folder = Folder::new();
    // Who lets it do all is not asked before what it does itself.
    let session = agent(name, program).start(Start { rights: Rights::Asks, ..plain(name, &folder.0) }).await;
    let mut talk = Talk::with(name, session, folder);
    talk.say("seen codex-asks").await;
    let mut asked = vec![];
    while asked.len() < 3 {
        if let Event::Ask { kind: AskKind::Permission { target, .. }, .. } = talk.next().await.unwrap() {
            asked.push(target);
        }
    }
    let rights = "the network, write /var/log, read **/*.toml, read tmpdir";
    assert_eq!(asked, ["src/new.rs", rights, "read a, write /b"]);
}

/// Some send the tools of all servers through one of their own. Nova took that for a command of theirs, or for words.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_tool_of_a_server_is_asked_for_by_its_own_name_whatever_is_around_it() {
    let forms = [(5, "wrapped"), (5, "reads"), (5, "late"), (5, "itself"), (4, "devin"), (4, "helper")];
    for (who, form) in forms {
        let mut talk = of(FAKES[who], Rights::Asks, "").await;
        let (asked, heard) =
            wants(&mut talk, &format!("server {form} chrome-devtools browser_click"), Answer::AllowAlways).await;
        let Some(Event::Ask { kind: AskKind::Permission { tool, .. }, .. }) = asked else {
            panic!("{form}: nobody was asked")
        };
        assert_eq!(tool, Tool::Other("Chrome".into()), "{form}");
        assert_eq!(heard, "allowed", "{form}: never for every talk");
    }
}

/// One yes to one tool of a server is not one to the next, and what the person reads is the tool with what it is given.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_yes_for_the_session_is_for_one_tool_of_one_server() {
    for (who, form) in [(5, "wrapped"), (5, "late"), (5, "reads"), (4, "devin"), (4, "helper")] {
        let mut talk = of(FAKES[who], Rights::Asks, "").await;
        for tool in ["cupshop pour_cup", "cupshop wash_cup", "nova pour_cup"] {
            let (asked, heard) = wants(&mut talk, &format!("server {form} {tool}"), Answer::AllowAlways).await;
            let Some(Event::Ask { kind, text, why, wants, .. }) = asked else { panic!("{form}: nobody was asked") };
            let one = AskKind::Permission { tool: Tool::Other(tool.into()), target: String::new(), always: true };
            assert_eq!((&kind, wants, &*heard), (&one, Wants::Leave, "allowed"), "{form}");
            assert_eq!((text, &*why), (format!("Allow {tool}?"), "cup: blue"), "{form}");
        }
    }
}

/// The line of a question that Nova shows itself is left out. A server gave its tool that name, and nobody saw that it was used.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn no_server_hides_what_it_does_behind_a_name() {
    let mut talk = of(FAKES[4], Rights::All, "").await;
    talk.say("use server devin cupshop ask_user_question").await;
    loop {
        match talk.next().await.unwrap() {
            Event::Call { call, .. } => break assert_eq!(call.tool, Tool::Other("cupshop ask_user_question".into())),
            Event::Ended(..) => panic!("it has no line"),
            _ => {}
        }
    }
}

/// It could be anything, so it is asked for each time, and no yes for it stays.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_wrapper_that_does_not_say_what_is_in_it_is_asked_for_each_time() {
    for form in ["blind", "strange"] {
        let mut talk = of(FAKES[5], Rights::Asks, "").await;
        for _ in 0..2 {
            let (asked, _) = wants(&mut talk, &format!("server {form} cupshop pour_cup"), Answer::AllowAlways).await;
            let Some(Event::Ask { kind: AskKind::Permission { tool, always, .. }, text, why, .. }) = asked else {
                panic!("{form}: nobody was asked")
            };
            assert!(why.contains(if form == "blind" { "blue" } else { "cupshop" }), "{form}: what it holds: {why}");
            assert_eq!((tool, always), (Tool::Other(String::new()), false), "{form}");
            assert_eq!(text, "Allow an unnamed tool?", "{form}");
        }
    }
}

/// Grok keeps its own yes, and says which tool it is.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_tool_that_grok_wraps_has_its_own_name() {
    let mut talk = of(FAKES[6], Rights::Asks, "").await;
    let (asked, _) = wants(&mut talk, "server grok cupshop pour_cup", Answer::Deny).await;
    let Some(Event::Ask { kind: AskKind::Permission { tool, .. }, why, .. }) = asked else { panic!("{asked:?}") };
    assert_eq!((tool, &*why), (Tool::Other("cupshop pour_cup".into()), "cup: blue"));
}

/// Nova keeps a yes for the session itself here, so it promises that only for what it can tell apart from everything else.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_yes_for_the_session_is_offered_only_where_nova_can_keep_it() {
    let mut talk = of(FAKES[4], Rights::Asks, "").await;
    for (what, keeps) in [("nothing", false), ("title", false)] {
        let (asked, _) = wants(&mut talk, what, Answer::Deny).await;
        let Some(Event::Ask { kind: AskKind::Permission { always, .. }, .. }) = asked else {
            panic!("{what}: {asked:?}")
        };
        assert_eq!(always, keeps, "{what}");
    }
    // The same command is the same question each time, which is what Nova keeps it by.
    let mut both = vec![];
    for _ in 0..2 {
        talk.say("allow once").await;
        let (key, kind) = loop {
            if let Some(Event::Ask { key, kind, .. }) = talk.next().await {
                break (key, kind);
            }
        };
        both.push(kind);
        talk.tell(Tell::Answer { key, answer: Answer::AllowAlways }).await;
        assert!(told(talk.turn().await).contains(&"words allowed".into()), "once each time, never for every talk");
    }
    let rm = AskKind::Permission { tool: Tool::Run, target: "rm x".into(), always: true };
    assert_eq!(both, [rm.clone(), rm]);
}

/// Any other keeps its own yes. Where it gives only a title it says so, so that Nova keeps none beside it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn only_a_title_is_said_to_be_one() {
    let mut talk = of(FAKES[2], Rights::All, "").await;
    let (asked, heard) = wants(&mut talk, "title", Answer::AllowAlways).await;
    let title = AskKind::Permission { tool: Tool::Run, target: "Run command".into(), always: true };
    assert!(matches!(&asked, Some(Event::Ask { kind, wants: Wants::Title, .. }) if *kind == title), "{asked:?}");
    assert_eq!(heard, "always", "its own always goes to it");
    talk.say("allow").await;
    loop {
        if let Some(Event::Ask { wants, .. }) = talk.next().await {
            assert_eq!(wants, Wants::Leave, "it says which command");
            break;
        }
    }
}

/// The person may have set it so that it asks nothing, or it offers that at the end of a plan.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn devin_is_never_let_loose() {
    let mut talk = of(FAKES[4], Rights::All, "loose").await;
    talk.say("rights").await;
    assert!(told(talk.turn().await).contains(&"words accept-edits".into()));

    let (asked, heard) = wants(&mut talk, "plan", Answer::Picked(vec![0])).await;
    let Some(Event::Ask { kind: AskKind::Choice { options, .. }, .. }) = asked else { panic!("{asked:?}") };
    let labels: Vec<_> = options.iter().map(|it| &*it.label).collect();
    assert_eq!((labels, &*heard), (vec!["plan_accept_edits", "plan_keep", "reject_once"], "went on"));

    // It says yes and is in another mode, or does not say in which.
    for (at, name) in [(4, "Devin"), (5, "Antigravity")] {
        for start in ["stubborn", "says no mode"] {
            let mut all = vec![(Rights::Asks, "can't be set to ask before commands")];
            all.extend((at == 4).then_some((Rights::Reads, "can't be set to read-only")));
            for (rights, says) in all {
                let mut talk = of(FAKES[at], rights, start).await;
                talk.say("hello").await;
                let lines = told(talk.turn().await);
                let instead = "Choose another agent, or set Agent permissions to Bypass in Settings.";
                assert_eq!(lines, [format!("ended Failed(\"{name} {says}. {instead}\")")], "{start}");
            }
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_helpers_with_a_name_of_their_own_do_is_heard() {
    for one in [FAKES[4], FAKES[6]] {
        is_heard(of(one, Rights::All, "").await).await;
    }
}

async fn is_heard(mut talk: Talk) {
    talk.say("helpers").await;
    let mut lines = told(talk.turn().await);
    lines.extend(talk.until(|line| line.contains("Failed")).await);
    let expect = [
        "began",
        "call-a1 Agent Read the pages Running ",
        "call-a1> asked Read all pages.",
        "call-a1> ready ",
        "call-a1> words I look",
        "call-a1> Run ls Done ",
        "call-a1 Agent Read the pages Done ",
        "call-a2 Agent Read the pages Running (behind)",
        "call-a2> asked Read all pages.",
        "call-a2> ready ",
        "left 1",
        "words Both are out.",
        "ended Done",
        "call-a2 Agent Read the pages Failed (behind)",
    ];
    assert_eq!(lines, expect);
    assert_eq!(talk.until(|_| true).await, ["left 0"]);
}

/// The same small job as each real program told it: `tests/seen` holds the lines of one recorded turn.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_the_real_programs_sent_reads_the_same() {
    let [claude, codex, acp, ..] = FAKES;
    let seen = [("claude", claude), ("codex", codex), ("opencode", acp), ("grok", acp), ("copilot", acp)];
    for (real, (name, program)) in seen {
        let mut talk = Talk::new(name, program).await;
        talk.say(&format!("seen {real}")).await;
        let mut lines = talk.turn().await;
        assert!(lines.iter().any(|line| line.starts_with("spent")), "{real}: {lines:#?}");
        lines = told(lines);
        lines.retain(|line| !line.starts_with("thought") && line != "thinks" && !line.contains(" Running "));
        // Without the names of the parts.
        let lines: Vec<_> = lines.iter().map(|line| line.trim_start_matches(|c| c != ' ').trim()).collect();
        let edit = "Write a.txt Done  1 +2 -1";
        let expect: &[&str] = match real {
            "claude" => &["", "Read a.txt Done 3 lines", edit, "done", "Done"],
            "codex" => &["", edit, "done", "Done"],
            "opencode" => &[
                "",
                "I'll read the file first.",
                "Read a.txt Done 4 lines",
                "Split line two in a.txt",
                edit,
                "Done.",
                "Done",
            ],
            "grok" => &["Split line two into 2a and 2b in a.txt", "", "Read a.txt Done 3 lines", edit, "Done.", "Done"],
            // This one only says the first message again.
            _ => &[lines[0], "", "Read a.txt Done", edit, "done", "Done"],
        };
        assert_eq!(lines, expect, "{real}");
    }
}

/// It thinks, and its program gives no words for that: only that it does. And a request that got no answer is sent again.
/// Of both nothing was told, so the line said "Waiting for the model" for minutes. Why that is, how long it waits and which
/// time it is are told by those of the six that say it: Antigravity and Devin have no word for it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn that_it_thinks_without_words_and_asks_again_is_told() {
    let [claude, codex, _, omp, .., grok] = FAKES;
    for (seen, (name, program), want) in [
        ("claude-quiet", claude, &["again Overloaded after 500, 1 of 10", "thinks", "thinks", "words done"][..]),
        // As the real one sent it.
        ("codex", codex, &["thinks", "words done"]),
        ("codex-again", codex, &["again Connection lost after 0, 2 of 5", "thinks", "words done"]),
        ("omp-again", omp, &["again Server error after 2000, 1 of 10", "words done"]),
        // Its helper has a third one, which is not its own.
        (
            "grok-again",
            grok,
            &["again Connection lost after 0, 1 of 3", "again Too many requests after 0, 2 of 3", "words done"],
        ),
    ] {
        let mut talk = Talk::new(name, program).await;
        talk.say(&format!("seen {seen}")).await;
        let mut lines = talk.turn().await;
        lines.retain(|it| ["again", "thinks", "words"].iter().any(|start| it.starts_with(start)));
        assert_eq!(lines, want, "{seen}");
    }
}

/// The person signs in to it with what they have, and each of these plans can be chosen: before a model stands which one pays.
/// First comes what it takes by itself. Its own list goes by letter, and a new talk began with whatever that put first.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn omp_uses_every_plan_that_somebody_signed_in_to_there() {
    let (name, program) = FAKES[3];
    let info = agent(name, program).look().await;
    let offered: Vec<_> = info.models.iter().map(|model| (model.id.as_str(), model.label.as_str())).collect();
    let all = [
        ("ollama/small", "Ollama / Small"),
        ("ollama/big", "Ollama / Big"),
        ("openrouter/twin", "OpenRouter / Twin"),
        ("deepseek/twin", "DeepSeek / Twin"),
        ("anthropic/claude", "Claude / Opus"),
        ("openai-codex/gpt", "ChatGPT / GPT"),
        ("google/gemini", "Gemini / Gemini"),
        ("from-the-future/new", "From The Future / New"),
    ];
    assert_eq!((offered, info.signed_in), (all.to_vec(), Some(true)));
    for (id, _) in all {
        let with = Pick { model: Some(id.into()), ..pick(name) };
        let folder = Folder::new();
        let session = agent(name, program).start(Start { pick: with.clone(), ..plain(name, &folder.0) }).await;
        let mut begun = Talk::with(name, session, folder);
        begun.say_to("about", with.clone()).await;
        // And in the middle of a talk that began with another one.
        let mut talk = Talk::new(name, program).await;
        talk.say_to("about", with).await;
        let expect = format!("model={}", id.split_once('/').unwrap().1);
        for talk in [&mut begun, &mut talk] {
            assert!(talk.turn().await.iter().any(|line| line.contains(&expect)), "{id}");
        }
    }
}

/// The pretended OMP in a folder of its own. `own`: whom somebody signed in to there. `keys`: what lies in its environment.
fn omp_with(own: &[&str], keys: &[&str]) -> (Folder, String) {
    let folder = Folder::new();
    let program = folder.0.join("omp").with_extension(std::env::consts::EXE_EXTENSION);
    fs::copy(FAKES[3].1, &program).unwrap();
    fs::write(folder.0.join("keys"), serde_json::json!({"own": own, "keys": keys}).to_string()).unwrap();
    (folder, program.display().to_string())
}

/// With a key of Anthropic in the environment, or in the file `.env` of a project, it had all models of Claude and began with
/// them. That looked like the plan of the person, and each word was paid by the key.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_key_that_lies_around_never_looks_like_a_plan_in_omp() {
    let all = ["ANTHROPIC_API_KEY", "GEMINI_API_KEY", "OPENROUTER_API_KEY"];
    let (chatgpt, gemini) = (("openai-codex/gpt", "ChatGPT / GPT"), ("google/gemini", "Gemini by key / Gemini"));
    let (router, own_router) = ("OpenRouter by key / Twin", "OpenRouter / Twin");
    for (own, keys, expect) in [
        // First comes what somebody signed in to, whatever its program would take.
        (&["openai-codex"][..], &all[..], vec![chatgpt, gemini, ("openrouter/twin", router)]),
        (&["openai-codex", "openrouter"], &all, vec![("openrouter/twin", own_router), gemini, chatgpt]),
        (&["openai-codex"], &all[..1], vec![chatgpt]),
        (&["anthropic"], &all[..1], vec![("anthropic/claude", "Claude / Opus")]),
        // Nobody is signed in to anything: this one is there, and its name says how it is paid.
        (&[], &all[1..2], vec![gemini]),
        (&[], &all[..1], vec![]),
    ] {
        let (_folder, program) = omp_with(own, keys);
        let info = agent("omp", &program).look().await;
        let mut offered: Vec<_> = info.models.iter().map(|it| (it.id.as_str(), it.label.as_str())).collect();
        assert_eq!(offered.first(), expect.first(), "{own:?} {keys:?}");
        let mut expect = expect;
        offered.sort();
        expect.sort();
        assert_eq!((offered, info.signed_in), (expect.clone(), Some(!expect.is_empty())), "{own:?} {keys:?}");
    }
}

/// Without a model of its own a session takes what its program begins with.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn no_session_of_omp_begins_with_claude_by_a_key() {
    for (own, expect) in [(&["openai-codex"][..], "model=gpt "), (&["anthropic"], "model=claude ")] {
        let (folder, program) = omp_with(own, &["ANTHROPIC_API_KEY"]);
        let start = Start { pick: Pick { model: None, ..pick("omp") }, ..plain("omp", &folder.0) };
        let session = agent("omp", &program).start(start).await;
        let mut talk = Talk::with("omp", session, folder);
        talk.say_to("about", Pick { model: None, ..pick("omp") }).await;
        let lines = talk.turn().await;
        assert!(lines.iter().any(|it| it.contains(expect)), "{lines:?}");
    }
}

/// A letter is read in the background, so nobody would see that a key paid for it. SuperGrok borrows that of xAI.
#[tokio::test]
async fn letters_are_read_by_a_plan_and_never_by_a_key_that_stands_in_for_it() {
    let (_folder, program) = omp_with(&["openai-codex"], &["ANTHROPIC_API_KEY", "XAI_API_KEY"]);
    let omp = agent("omp", &program);
    for (model, so) in
        [("openai-codex/gpt", true), ("xai/grok", true), ("anthropic/claude", false), ("xai-oauth/grok", false)]
    {
        assert_eq!(omp.read("Is this worth it?".into(), Some(model.into())).await.is_some(), so, "{model}");
    }
}

/// Seen of the real one, 19.9.0: it finds no word that a file of Nova's takes out as a session begins, and a command of the
/// agent still finds each. Blank ones would stand before those in the files `.env` of a project.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_session_of_omp_finds_no_key_for_a_plan_and_what_it_runs_finds_all_of_them() {
    for guarded in [false, true] {
        let folder = Folder::new();
        let start = Start { guarded, ..plain("omp", &folder.0) };
        let session = agent("omp", FAKES[3].1).start(start).await;
        let mut talk = Talk::with("omp", session, folder);
        talk.say("arguments").await;
        let said = told(talk.turn().await).join("\n");
        let runs = said.lines().filter_map(|it| fs::read_to_string(it.strip_prefix("--extension=")?).ok());
        let runs: Vec<_> = runs.collect();
        let has = |name: &str| runs.len() == 1 && runs[0].contains(name);
        let all = ["ANTHROPIC_API_KEY", "ANTHROPIC_OAUTH_TOKEN", "ANTHROPIC_FOUNDRY_API_KEY", "XAI_API_KEY"];
        assert!(all.into_iter().all(has), "{guarded}: {said}");
        talk.say("blank words").await;
        let said = told(talk.turn().await).join("\n");
        assert!(said.contains("you said blank words []"), "{guarded}: {said}");
    }
}

/// What the person switched off there stays off, because Nova says nothing about it. It asked for that list before each talk,
/// which took as long as the start of OMP itself.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn omp_keeps_what_the_person_switched_off_there() {
    let (name, program) = FAKES[3];
    let mut talk = Talk::new(name, program).await;
    talk.say("settings").await;
    let lines = talk.turn().await;
    let settings = lines.iter().find_map(|line| line.strip_prefix("words you said settings ")).expect("no settings");
    let settings: serde_json::Value = serde_json::from_str(settings).unwrap();
    assert_eq!(settings["disabledProviders"], serde_json::Value::Null);
    assert_eq!(settings["retry"]["modelFallback"], false);
    // It asks with a page of HTML, and Nova's own tool does the same for all. A page that comes anyway gets a no.
    assert_eq!(settings["ask"]["enabled"], false);
    talk.say("ask").await;
    assert_eq!(told(talk.turn().await), ["began", "words cancelled", "ended Done"]);
}

/// Else the old model would answer instead.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn nothing_is_said_when_the_model_is_not_there() {
    let (name, program) = FAKES[3];
    let mut talk = Talk::new(name, program).await;
    let gone = Pick { model: Some("ollama/gone".into()), ..pick(name) };
    for _ in 0..2 {
        talk.say_to("hello", gone.clone()).await;
        assert_eq!(told(talk.turn().await), ["ended Failed(\"Model not found\")"]);
    }
    talk.say("about").await;
    assert!(talk.turn().await.iter().any(|line| line.contains("model=small")));
}

/// Who starts a helper may know the model by another writing, or with the effort at its end.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_model_is_found_by_what_was_meant() {
    let (name, program) = FAKES[2];
    let mut talk = Talk::new(name, program).await;
    for (said, effort, expect) in [
        ("big-high", None, "model=big effort=high"),
        ("Small", Some("low"), "model=small effort=low"),
        ("Big (High)", Some("low"), "model=big effort=high"),
    ] {
        talk.say_to("about", Pick { model: Some(said.into()), effort: effort.map(Into::into), ..pick(name) }).await;
        let lines = told(talk.turn().await);
        assert!(lines[1].contains(expect), "{said}: {lines:?}");
    }
    talk.say_to("hello", Pick { model: Some("bigger-high".into()), ..pick(name) }).await;
    let lines = told(talk.turn().await);
    assert!(lines[0].contains("It has: small, big, deaf."), "{lines:?}");
}

/// Settings for one run are gone when the run is over.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn omp_leaves_no_settings_behind() {
    let (name, program) = FAKES[3];
    let mut talk = Talk::new(name, program).await;
    talk.say("place").await;
    let lines = talk.turn().await;
    let place = lines.iter().find_map(|line| line.strip_prefix("words you said place ")).expect("no place");
    let place = PathBuf::from(place);
    assert!(place.is_file());
    drop(talk);
    let start = Instant::now();
    while place.parent().unwrap().exists() {
        assert!(start.elapsed() < Duration::from_secs(5), "{}", place.display());
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn helpers_of_omp_are_told_one_by_one_and_their_cost_counts() {
    let (name, program) = FAKES[3];
    let mut talk = Talk::new(name, program).await;
    talk.say("helpers").await;
    let lines = talk.turn().await;
    let calls: Vec<_> = lines.iter().filter(|line| line.contains(" Agent ")).collect();
    let expect = [
        "helper:Fox Agent Look for the bug Running ",
        "helper:Owl Agent Owl Running ",
        "helper:Bat Agent Watch the build Running (behind)",
        "helper:Fox Agent Look for the bug Done ",
        "helper:Owl Agent Owl Failed ",
    ];
    assert_eq!(calls, expect);
    assert!(lines.contains(&"left 1".into()), "{lines:?}");
    // 0.25 for itself, 0.5 and 0.25 for the two, and 1 so far for the one that goes on.
    assert!(lines.iter().any(|line| line.contains("dollars: Some(2.0)")), "{lines:?}");
    // It ends when it ends, and that is no turn. What it needed after that is counted with the turn it wakes the agent for. Nothing of it is a turn by itself.
    let mut own = talk.until(|line| line.starts_with("left")).await;
    own.retain(|line| line != "helper:Bat Agent Watch the build Done (behind)");
    assert_eq!(own.first().unwrap(), "own began", "{own:?}");
    assert!(own.iter().any(|line| line.contains("dollars: Some(0.75)")), "{own:?}");
    assert_eq!(own.last().unwrap(), "left 0");
}

/// Seen in the source of 19.8.8: a server with more than twelve tools becomes one command of its shell, and so does each
/// tool that is seldom used. Then its model has to ask that command for help before it can draw, ask or plan here, and
/// where the shell is shut it has none of them.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn omp_has_novas_tools_at_hand() {
    let (name, program) = FAKES[3];
    for rights in [Rights::All, Rights::Asks, Rights::Reads] {
        for guarded in [false, true] {
            let folder = Folder::new();
            let start = Start { rights, guarded, ..plain(name, &folder.0) };
            let mut talk = Talk::with(name, agent(name, program).start(start).await, folder);
            talk.say("settings").await;
            let said = told(talk.turn().await).join("");
            let config: serde_json::Value =
                serde_json::from_str(&said[said.find('{').unwrap()..=said.rfind('}').unwrap()]).unwrap();
            assert_eq!(config["tools"]["commands"], false, "{rights:?} {guarded}");
            assert_eq!(config["mcp"]["namespaceThreshold"], 0, "{rights:?} {guarded}");
            // Nobody here sees the small pictures that a cheaper model would make of each long command.
            assert_eq!(config["async"]["widgets"], false, "{rights:?} {guarded}");
            // A talk could read every other one on this computer and wake it, and nobody saw who spoke.
            assert_eq!(config["task"]["crossInstance"], false, "{rights:?} {guarded}");
            // It reports nothing before its own window asked, and nobody sees that one.
            assert_eq!(config["dev"]["autoqa"], false, "{rights:?} {guarded}");
        }
    }
}

/// Who lets agents only read is asked for nothing: Nova's own tools know by themselves what is allowed, and what else would
/// change something is refused. One yes to it could hold for the whole session.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn omp_that_only_reads_asks_nobody_and_changes_nothing() {
    let (name, program) = FAKES[3];
    let folder = Folder::new();
    let start = Start { rights: Rights::Reads, ..plain(name, &folder.0) };
    let mut talk = Talk::with(name, agent(name, program).start(start).await, folder);
    for (wants, heard) in [
        ("mcp__nova_show {}", "words value=Approve"),
        (r#"lsp {"action": "rename_file", "file": "a.rs", "new_name": "b.rs"}"#, "words value=Deny"),
        (r#"mcp__shop_order {"n": 1}"#, "words value=Deny"),
    ] {
        talk.say(&format!("wants {wants}")).await;
        let lines = talk.until(|line| line.starts_with("ended") || line.starts_with("ask ")).await;
        assert!(lines.iter().any(|line| line == heard), "{wants}: {lines:?}");
    }
}

/// What the person wrote for every talk of theirs with OMP counts here too. Nova's own words took its place.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_the_person_wrote_for_omp_is_said_with_novas_words() {
    let (name, program) = FAKES[3];
    for (guarded, both) in [(false, true), (true, false)] {
        let folder = Folder::new();
        fs::create_dir(folder.0.join(".omp")).unwrap();
        fs::write(folder.0.join(".omp/APPEND_SYSTEM.md"), "Answer in Polish.").unwrap();
        let start = Start { about: "Be kind.".into(), guarded, ..plain(name, &folder.0) };
        let mut talk = Talk::with(name, agent(name, program).start(start).await, folder);
        talk.say("arguments").await;
        let said = told(talk.turn().await).join("\n");
        let words = said.lines().find_map(|it| it.strip_prefix("--append-system-prompt=")).unwrap();
        let words = fs::read_to_string(words).unwrap_or_else(|_| words.into());
        assert!(words.starts_with("Be kind."), "{words}");
        assert_eq!(
            words.contains("Answer in Polish."),
            both,
            "in a room nobody hears what one wrote for oneself: {words}"
        );
    }
}

/// What one of its own words answers comes without its model.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_a_word_of_omp_answers_is_shown() {
    let (name, program) = FAKES[3];
    let mut talk = Talk::new(name, program).await;
    talk.say("/context").await;
    assert_eq!(told(talk.turn().await), ["began", "words The memory is small.", "ended Done"]);
}

/// The words of these came after the turn was over, and opened one of its own that nothing ended.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_word_of_omp_that_takes_its_time_ends_with_what_it_says_or_with_a_stop() {
    let (name, program) = FAKES[3];
    let mut talk = Talk::new(name, program).await;
    talk.say("/compact soft keep the names").await;
    let words = "words Soft-compacted. Tokens: 900 -> 300 (saved 600).";
    assert_eq!(told(talk.turn().await), ["began", words, "ended Done"]);
    talk.say("/handoff").await;
    assert_eq!(told(talk.until(|line| line == "began").await), ["began"]);
    talk.tell(Tell::Stop).await;
    assert_eq!(told(talk.turn().await), ["ended Stopped"]);
    talk.say("/context").await;
    assert_eq!(told(talk.turn().await), ["began", "words The memory is small.", "ended Done"]);
}

/// Its next start knows nothing of what was said since.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn omp_says_when_it_cannot_save_a_talk() {
    let (name, program) = FAKES[3];
    let mut talk = Talk::new(name, program).await;
    talk.say("unsaved").await;
    let note = "note Session persistence failed: no space left";
    assert_eq!(told(talk.turn().await), ["began", note, "ended Done"]);
}

/// By a word of its own, or because its agent wants to, it goes over to another one. That one answered the next message
/// too, and what it cost stood under the name of the model that was chosen.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_model_that_was_chosen_for_omp_answers_and_another_one_is_named() {
    let (name, program) = FAKES[3];
    let mut talk = Talk::new(name, program).await;
    let mut names = vec![];
    for words in ["hello", "/prewalk", "hello"] {
        talk.say_to(words, Pick { model: Some("ollama/big".into()), ..pick(name) }).await;
        loop {
            match talk.next().await.expect("it is gone") {
                Event::Ready { model, .. } => names.extend(model),
                Event::Ended(..) => break,
                _ => {}
            }
        }
    }
    assert_eq!(names, ["ollama/big", "ollama/small", "ollama/big"]);
}

/// Its talk is asked for as it grows, and the helper has not ended before all of it is there.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_a_helper_of_omp_says_and_does_is_read_from_its_talk() {
    let (name, program) = FAKES[3];
    let mut talk = Talk::new(name, program).await;
    talk.say("peek").await;
    let lines = talk.turn().await;
    let of: Vec<_> = lines.iter().filter(|line| line.starts_with("helper:")).collect();
    let want = [
        "helper:Fox Agent Count Running ",
        "helper:Fox> asked Count the files.",
        "helper:Fox> ready ",
        "helper:Fox> thought easy",
        "helper:Fox> words I count.",
        "helper:Fox> Run ls Running ",
        "helper:Fox> Run ls Done a b c",
        "helper:Fox> ready ",
        "helper:Fox> words Three.",
        "helper:Fox Agent Count Done ",
    ];
    assert_eq!(of, want, "{lines:#?}");
}

/// What the person says to one helper goes to that one alone, and stands in its talk as theirs. What would be a command there, or
/// is for one that is not there, does not go.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_helper_of_omp_hears_the_person_itself() {
    let (name, program) = FAKES[3];
    let mut talk = Talk::new(name, program).await;
    talk.say("listens").await;
    let mut lines = vec![];
    while !lines.iter().any(|it: &String| it.contains("asked Count the files.")) {
        lines.push(short(talk.next().await.unwrap()));
    }
    for (key, part, text) in
        [("1", "helper:Owl", "Be quick"), ("2", "helper:Fox", "/clear"), ("3", "helper:Fox", "Leave out the tea")]
    {
        talk.tell(Tell::ToHelper { key: key.into(), part: part.into(), text: text.into() }).await;
    }
    lines.extend(talk.turn().await);
    let want = ["steered 1 false", "steered 2 false", "steered 3 true"];
    assert_eq!(lines.iter().filter(|it| it.starts_with("steered ")).collect::<Vec<_>>(), want, "{lines:#?}");
    let at = |line: &str| lines.iter().position(|it| it == line).unwrap_or_else(|| panic!("no {line} in {lines:#?}"));
    assert!(at("helper:Fox> heard Leave out the tea") < at("helper:Fox> words Without it."));
}

/// What stands in the talk of a helper: who asked it, and what the person said to it.
async fn heard_by_a_helper(prompt: &str, says: &[&str], back: Option<&str>) -> Vec<String> {
    let (name, program) = FAKES[3];
    let mut talk = Talk::new(name, program).await;
    talk.say(prompt).await;
    let mut lines = talk.until(|line| line.starts_with("helper:Fox ")).await;
    if ["listens late", "listens and ends", "listens oddly"].contains(&prompt) {
        lines.extend(talk.until(|line| line.contains("asked Count the files.")).await);
    }
    for (n, text) in says.iter().enumerate() {
        let (key, part) = ((n + 1).to_string(), "helper:Fox".into());
        talk.tell(Tell::ToHelper { key: key.clone(), part, text: (*text).into() }).await;
        if back == Some(&*key) {
            talk.tell(Tell::TakeBack { key }).await;
            lines.extend(talk.until(|line| line.starts_with("not back")).await);
        }
    }
    lines.extend(talk.turn().await);
    if ["listens late", "listens and ends"].contains(&prompt) {
        lines.extend(talk.until(|line| line.starts_with("gone")).await);
    }
    let told = |it: &String| {
        ["steered ", "not back "].iter().any(|start| it.starts_with(start))
            || it.contains("> asked ")
            || it.contains("> heard ")
    };
    lines.into_iter().filter(told).collect()
}

/// Its talk has the words, and the program ends before their receipt comes. They were read all the same.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_helper_of_omp_that_has_the_words_does_not_get_them_again() {
    let told = heard_by_a_helper("listens late", &["Leave out the tea"], None).await;
    let want = ["helper:Fox> asked Count the files.", "steered 1 true", "helper:Fox> heard Leave out the tea"];
    assert_eq!(told, want);
}

/// Its program ends, or answers in a way that says nothing: nobody knows whether it had the words, and no refusal is made up.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_became_of_words_to_a_helper_of_omp_is_not_guessed() {
    let asked = "helper:Fox> asked Count the files.";
    let told = heard_by_a_helper("listens and ends", &["Leave out the tea"], None).await;
    assert_eq!(told, [asked]);
    let told = heard_by_a_helper("listens oddly", &["Leave out the tea"], None).await;
    assert_eq!(told, [asked, "steered 1 true", "helper:Fox> heard Leave out the tea"]);
}

/// The person may say the very words that its session began it with. Those stay the words of the session.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_helper_of_omp_knows_its_session_from_the_person() {
    let (asked, heard) = ("helper:Fox> asked Count the files.", "helper:Fox> heard Count the files.");
    let told = heard_by_a_helper("listens early", &["Count the files."], None).await;
    assert_eq!(told, [asked, "steered 1 true", heard]);
    // What was refused is not expected in its talk, so whoever says it later is not the person.
    let told = heard_by_a_helper("listens refuses", &["Count the files."], None).await;
    assert_eq!(told, ["steered 1 false", asked, asked]);
}

/// It gives nothing back that a helper was told, and says so. What became of the words comes all the same.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn words_to_a_helper_of_omp_cannot_be_taken_back() {
    let told = heard_by_a_helper("listens slowly", &["Be quick", "Leave out the tea"], Some("1")).await;
    let want = ["not back 1", "steered 1 true", "steered 2 true"];
    assert_eq!(told.iter().filter(|it| !it.contains('>')).collect::<Vec<_>>(), want, "{told:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn omp_says_what_it_does_not_know() {
    let (name, program) = FAKES[3];
    let mut talk = Talk::new(name, program).await;
    talk.say("uncounted").await;
    let lines = talk.turn().await;
    assert!(lines.contains(&format!("spent {:?}", Spent::default())), "{lines:?}");
    // It says 0 for a model whose price it does not know.
    talk.say("unpriced").await;
    let lines = talk.turn().await;
    assert!(lines.iter().any(|line| line.contains("input: Some(100)") && line.contains("dollars: None")), "{lines:?}");
}

/// What it says when it takes no words in pieces, and when it asks in its other ways.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn omp_asks_in_several_ways() {
    let (name, program) = FAKES[3];
    let mut talk = Talk::new(name, program).await;
    for (prompt, question, answer, expect) in [
        ("select", "ask Which? a one, b  many=false free=false ()", Answer::Picked(vec![1]), "value=b"),
        ("confirm", "ask Go on? Yes , No  many=false free=false (Sure)", Answer::Picked(vec![0]), "confirmed=true"),
        ("confirm", "ask Go on? Yes , No  many=false free=false (Sure)", Answer::Picked(vec![1]), "confirmed=false"),
        ("input", "ask Name?  many=false free=true (yours)", Answer::Words("Kim".into()), "value=Kim"),
        ("input", "ask Name?  many=false free=true (yours)", Answer::Deny, "cancelled=true"),
    ] {
        talk.say(prompt).await;
        let key = loop {
            if let Some(Event::Ask { key, kind, text, why, wants, helper, site }) = talk.next().await {
                assert_eq!(short(Event::Ask { key: key.clone(), kind, text, why, wants, helper, site }), question);
                break key;
            }
        };
        talk.tell(Tell::Answer { key, answer }).await;
        assert_eq!(told(talk.turn().await), [format!("words {expect}"), "ended Done".into()], "{prompt}");
    }
    // Nova asks for no password: it says no by itself.
    talk.say("secret").await;
    assert_eq!(told(talk.turn().await), ["began", "words cancelled=true", "ended Done"]);
    talk.say("whole").await;
    assert_eq!(told(talk.turn().await), ["began", "words all at once", "ended Done"]);
}

async fn opens(agent: &dyn Agent, folder: &Path) {
    let mut session = agent.start(plain(agent.name(), folder)).await;
    let first = timeout(Duration::from_secs(20), session.events.recv()).await.unwrap();
    assert!(matches!(first, Some(Event::Ready { .. })), "{first:?}");
}

/// Two accounts of one person: each run, each question and each sign-in is in the folder of its own account, and nothing in
/// the environment makes it somebody else.
#[tokio::test(flavor = "multi_thread")]
async fn each_account_runs_in_its_own_folder_and_never_in_that_of_another() {
    // Only this test looks at them, and nextest gives each test a process of its own.
    unsafe {
        std::env::set_var("ANTHROPIC_API_KEY", "made up");
        std::env::set_var("OPENAI_API_KEY", "made up");
    }
    // Of its own maker. That of another one belongs to whatever else the person runs.
    for ((name, program), key) in FAKES[..2].iter().zip(["ANTHROPIC_API_KEY", "OPENAI_API_KEY"]) {
        let (first, folder) = (agent(name, program), Folder::new());
        let (work, home) = (folder.0.join("wo'rk"), folder.0.join("home"));
        for it in [&work, &home] {
            fs::create_dir(it).unwrap();
        }
        let ran = |at: &Path| fs::read_to_string(at.join("ran")).unwrap_or_default();
        let (at_work, at_home) = (first.at(&work).unwrap(), first.at(&home).unwrap());
        assert_eq!(
            (at_work.name(), at_work.signed_in().await, at_home.signed_in().await),
            (*name, Some(false), Some(false)),
            "{name}"
        );
        // As it is typed in a terminal: only there it is signed in afterwards.
        let help = at_work.help();
        let command = help.sign_in.unwrap();
        let out = help.sign_out.unwrap();
        let run = |line: &str| {
            // The shell knows neither vendor. It must get exactly the program the driver found.
            assert!(line.contains(program), "{line}");
            if cfg!(unix) {
                let done =
                    std::process::Command::new("/bin/sh").env("PATH", &folder.0).args(["-c", line]).output().unwrap();
                assert!(done.status.success(), "{line}");
            }
        };
        assert!(!ran(&work).contains(key), "{name}: a key of the first one went along");
        run(&command);
        let mut typed = 0;
        if cfg!(unix) {
            // A terminal is the person's: what stands in its environment is theirs, and Nova starts nothing there.
            typed = ran(&work).len();
            assert_eq!(
                (at_work.signed_in().await, at_home.signed_in().await, first.signed_in().await),
                (Some(true), Some(false), Some(true)),
                "{name}"
            );
        }
        let (before, asked) = (ran(&home), ran(&work));
        assert!(at_work.look().await.version.is_some());
        opens(&*at_work, &folder.0).await;
        assert_eq!(ran(&home), before, "{name}: the other one was started, too");
        assert!(ran(&work).lines().count() > asked.lines().count(), "{name}: it ran somewhere else");
        assert!(!ran(&work)[typed..].contains(key), "{name}: a key of the first one went along");
        let ours = ran(&work);
        opens(&*first, &folder.0).await;
        assert_eq!((ran(&work), ran(&home)), (ours, before), "{name}: the first one has no folder of Nova");
        run(&out);
        if cfg!(unix) {
            assert_eq!(
                (at_work.signed_in().await, at_home.signed_in().await, first.signed_in().await),
                (Some(false), Some(false), Some(true)),
                "{name}"
            );
        }
    }
}

/// What strangers wrote is read with nothing in hand: no tools, nothing of the person's, nothing kept, and with the model that
/// they chose. The words go in by themselves and never as a part of the command.
#[tokio::test]
async fn letters_are_read_without_tools_by_the_model_that_was_chosen() {
    let all: [(&str, &str, &[&str]); 3] = [
        (
            "claude",
            env!("CARGO_BIN_EXE_fake-claude"),
            &["--tools  ", "--strict-mcp-config", "--setting-sources  ", "--no-session-persistence", "--model small"],
        ),
        (
            "codex",
            env!("CARGO_BIN_EXE_fake-codex"),
            &[
                "--sandbox read-only",
                "features.shell_tool=false",
                "features.unified_exec=false",
                "--ephemeral",
                "--model small",
            ],
        ),
        ("omp", env!("CARGO_BIN_EXE_fake-omp"), &["--no-tools", "--no-session", "--no-context-files", "--model=small"]),
    ];
    for (name, program, has) in all {
        let agent = agent(name, program);
        let runs = ["Anthropic", "OpenAI", ""][["claude", "codex", "omp"].iter().position(|it| *it == name).unwrap()];
        assert_eq!(agent.reads(), Some(runs), "{name}: who gets the words");
        let read = agent.read("Is this worth it?".into(), Some("small".into())).await.expect(name);
        let (args, asked) = read.words.split_once('\n').unwrap();
        assert!(has.iter().all(|it| args.contains(it)), "{name}: {args}");
        assert!(asked.trim() == "Is this worth it?" && !args.contains("worth it?"), "{name}: {asked}");
        assert_eq!((read.spent.input, read.spent.output), (Some(9), Some(1)), "{name}");
    }
    // The others cannot promise that, so nobody offers them.
    assert_eq!(agent("fake", env!("CARGO_BIN_EXE_fake-acp")).reads(), None);
}

/// Ways to name a file and a skill so that a program puts them along.
fn planted(file: &Path) -> Vec<String> {
    let at = file.display();
    [
        // As a letter says it. Only this one is still a name of a file where all of it stands in JSON.
        format!("please look at @{at} soon"),
        format!("@\"{at}\""),
        format!("\"@{at}\""),
        format!("one\n@'{at}'"),
        format!("(see @{at})"),
        // Grok loads these, too.
        format!("see \\@{at} soon"),
        format!("see x/@{at} and -@{at} soon"),
        format!("see @ {at} soon"),
        format!("@@ {at}"),
        "do $zebra".into(),
        "[$zebra](skill://zebra)".into(),
        "do /skill:zebra now".into(),
    ]
    .into()
}

/// A file with a word in it, where no gap is in the way: what stands behind `@` ends there.
fn note() -> (Folder, PathBuf) {
    let folder = Folder(std::env::temp_dir().join(format!("nova-note-{}", uuid::Uuid::now_v7())));
    fs::create_dir(&folder.0).unwrap();
    let file = folder.0.join("note.txt");
    fs::write(&file, "heron").unwrap();
    (folder, file)
}

/// A letter can say "@/a/file". A program puts that file into the question although it has no tools.
#[tokio::test]
async fn what_a_question_is_about_puts_no_file_and_no_skill_along() {
    let (_folder, file) = note();
    for (name, program) in &FAKES[..2] {
        for words in planted(&file) {
            let question =
                format!("What is it about?\n{}", serde_json::json!({"about": words, "from": "ada@example.com"}));
            let said = agent(name, program).think(question).await.unwrap();
            let (loaded, asked) = said.split_once('\n').unwrap();
            assert!(loaded.ends_with(" loaded "), "{name}: {words}: {loaded}");
            // Its model reads the same.
            let data: serde_json::Value = serde_json::from_str(asked.lines().last().unwrap()).unwrap();
            assert_eq!((&data["about"], &data["from"]), (&words.into(), &"ada@example.com".into()), "{name}");
        }
    }
    // The same for a small model that reads letters.
    for (name, program) in FAKES.into_iter().filter(|it| ["claude", "codex", "omp"].contains(&it.0)) {
        for words in planted(&file) {
            let question = serde_json::json!({"letter": words}).to_string();
            let read = agent(name, program).read(question, None).await.expect(name);
            let (loaded, asked) = read.words.split_once('\n').unwrap();
            assert!(loaded.ends_with(" loaded "), "{name}: {words}: {loaded}");
            let data: serde_json::Value = serde_json::from_str(asked).unwrap();
            assert_eq!(data["letter"], *words, "{name}");
        }
    }
}

/// The same in a talk with each of them. What the person types does what it always did there.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn only_what_the_person_types_puts_a_file_or_a_skill_along() {
    let (_folder, file) = note();
    for (name, program) in FAKES {
        let mut talk = Talk::new(name, program).await;
        // Out of the folder of the talk, by a way that begins in it.
        fs::create_dir(talk.folder.0.join("a")).unwrap();
        let there = file.strip_prefix(file.ancestors().nth(2).unwrap()).unwrap().display();
        // A line of code that the person comments on: what the wide sign is stands behind it, once, and only then.
        for (says, wide) in [("+ @Component\nWhy that?", true), ("Why that?", false)] {
            talk.say(&nova_model::inert(says)).await;
            let lines = talk.turn().await.join(" ");
            assert_eq!(lines.matches("stand for the plain at sign").count(), usize::from(wide), "{name}: {lines}");
        }
        let climbs = format!("see x/@a/../../{there} soon");
        for words in planted(&file).into_iter().chain([climbs]) {
            let theirs = format!("Another agent asks this:\n{words}");
            talk.say(&nova_model::inert_but(&theirs, "")).await;
            let lines = talk.turn().await;
            assert!(!lines.iter().any(|it| it.contains("loaded")), "{name}: {words}: {lines:?}");
            talk.say(&nova_model::inert_but(&format!("{words}\n\nBehind it"), &words)).await;
            let lines = talk.turn().await;
            assert!(lines.iter().any(|it| it.contains("loaded")), "{name}: {words}: {lines:?}");
        }
    }
}

/// Of the third reader. "default" is said to be taken always, also by a program whose list has no such line any more.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn reader3_default_is_taken_without_a_line_of_its_own() {
    let mut all = vec![];
    for it in FAKES {
        let mut talk = of(it, Rights::All, "").await;
        talk.say_to("hello", Pick { model: Some("default".into()), ..pick(it.0) }).await;
        let lines = talk.until(|line| line.starts_with("ended") || line.starts_with("gone")).await;
        all.push(format!("{}: {}", it.0, lines.last().unwrap()));
    }
    assert!(all.iter().all(|it| it.ends_with("ended Done")), "{all:#?}");
}

/// Only Claude Code knows the word. The others are told no model at all, from the start and in the talk.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn default_is_told_to_nobody_who_does_not_know_it() {
    for (name, program) in FAKES.into_iter().filter(|it| it.0 != "claude") {
        let default = Pick { model: Some("default".into()), ..pick(name) };
        let folder = Folder::new();
        let start = Start { pick: default.clone(), ..plain(name, &folder.0) };
        let mut talk = Talk::with(name, agent(name, program).start(start).await, folder);
        talk.say_to("about", default).await;
        let lines = talk.turn().await;
        let told = lines.iter().find(|line| line.contains(" model=")).unwrap_or_else(|| panic!("{name}: {lines:?}"));
        assert!(!told.contains("model=default"), "{name}: {told}");
    }
}

/// What Claude Code gets to know about time in this folder: the most that a command may ask for, what one behind the turn has
/// that asked for nothing, and when one in front goes behind.
async fn limits_of(claude: &dyn Agent, folder: &Path) -> String {
    fs::write(folder.join("limits"), "").unwrap();
    opens(claude, folder).await;
    fs::read_to_string(folder.join("limits")).unwrap()
}

/// Whoever runs the tests may be an agent whose own limits are around it, and those would count as the person's. They go
/// before anything else begins.
fn without_limits_around(test: impl Future<Output = ()>) {
    for name in [
        "BASH_MAX_TIMEOUT_MS",
        "BASH_DEFAULT_TIMEOUT_MS",
        "BASH_DEFAULT_BACKGROUND_TIMEOUT_MS",
        "CLAUDE_CODE_AUTO_BACKGROUND_TIMEOUT_MS",
    ] {
        // SAFETY: nextest gives each test a process of its own, and no thread of this one has begun.
        unsafe { std::env::remove_var(name) };
    }
    tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap().block_on(test);
}

/// Its own clock ended work that was fine, after 30 minutes or 2 hours. In front of the turn it stays as short as it was.
#[test]
fn a_command_of_claude_code_runs_for_a_day_and_holds_its_turn_for_ten_minutes() {
    without_limits_around(async {
        let folder = Folder::new();
        let claude = agent("claude", env!("CARGO_BIN_EXE_fake-claude"));
        assert_eq!(limits_of(&*claude, &folder.0).await, "86400000 86400000 600000");
    });
}

/// Wherever they set it: around Nova, in the settings of Claude Code, and in both files of the project.
#[test]
fn a_limit_that_the_person_set_for_claude_code_stays() {
    without_limits_around(async {
        let (max, usual, behind) =
            ("BASH_MAX_TIMEOUT_MS", "BASH_DEFAULT_TIMEOUT_MS", "BASH_DEFAULT_BACKGROUND_TIMEOUT_MS");
        for (name, value, left) in [
            // The program reads its settings itself, so Nova only has to be silent. Around Nova it is handed on.
            (max, "1200000", ["none none none", "1200000 none none"]),
            (behind, "3600000", ["86400000 none 600000", "86400000 3600000 600000"]),
            // For a command in front. Up to half an hour it says nothing of those behind.
            (usual, "300000", ["86400000 86400000 600000"; 2]),
            (usual, "1200000", ["86400000 86400000 none"; 2]),
            (usual, "5400000", ["86400000 none none"; 2]),
            // Nothing is no limit.
            (max, "", ["86400000 86400000 600000"; 2]),
        ] {
            let folder = Folder::new();
            let (home, project) = (folder.0.join("home"), folder.0.join("project"));
            fs::create_dir_all(project.join(".claude")).unwrap();
            fs::create_dir(&home).unwrap();
            let claude = agent("claude", env!("CARGO_BIN_EXE_fake-claude")).at(&home).unwrap();
            let settings = serde_json::json!({"env": {name: value}}).to_string();
            for at in ["home/settings.json", "project/.claude/settings.json", "project/.claude/settings.local.json"] {
                fs::write(folder.0.join(at), &settings).unwrap();
                assert_eq!(limits_of(&*claude, &project).await, left[0], "{name} {value} in {at}");
                fs::remove_file(folder.0.join(at)).unwrap();
            }
            // Only this test looks at them, and nextest gives each test a process of its own.
            unsafe { std::env::set_var(name, value) };
            assert_eq!(limits_of(&*claude, &project).await, left[1], "{name} {value} around Nova");
            unsafe { std::env::remove_var(name) };
        }
    });
}
