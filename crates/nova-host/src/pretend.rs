//! An agent that costs nothing and does as it is told. A message is its script, one step a line:
//!
//! `say <words>`, `more <words>` (to what it said last), `think <words>` (at once, and to the same thought until it does
//! something else), `ponder <words>` (the same word by word), `notes <words>` (to the person between two steps, in the
//! form of a thought, as Claude Code does it), `type <count>` (that many words, 5 ms apart),
//! `stream <seconds>` (an answer with a list, code and a table, in bursts as the real ones send it; `\n` in `say` is a new
//! line too; `stream <seconds> <large, lines, letters, fours, sixes, once> <words, list, code, table>` sends in another way, and only that), `run <command>` (starts and goes on), `ran <command> => <what it
//! said>` (the same one ends; `<command> ## <why>` says what it is for), `prints <command> => <all it said until now>` (one that runs), `behind <command> => <what it said>` (runs on after the turn, until it is stopped), `overtime <minutes> <command>` (the clock of its program ends that one after so long), `serve <command>` (really
//! starts it in the background, as an agent leaves a server behind), `holds <command>` (the same, but it ends with the agent's program), `read <a, b, c>` (those files, one after the other), `search <a, b>`, `plan <a, b, c>`, `ask <command>`,
//! `edit <path> <words>` (writes that file, `\n` is a new line; `edit <path> <old> => <new>` changes words in it, and
//! `edit <path> <= <file>` makes it what that one is),
//! `quiet <path> <words>` (the same, and does not say so),
//! `choose <a, b: with a note, c>`, `free <a, b>` (own words are fine too), `also <a, b>` (the
//! same, and it goes on without waiting for the answer, so that two stand there at once), `flood <count>` (that many thousand letters at
//! once), `later <hours>` (the engine's clock jumps ahead), `sleep <ms>`, `hold` (until there is a file `go` beside the log), `wait` (until told to
//! stop),
//! `deaf` (does not hear stop), `misses` (words into its turn come too late, and it says so a moment after the end), `between` (words into its turn are read only before its next step), `hush` (first: never says that it began), `twice` (says that it began, what it ran and that it ended twice),
//! `weak <model> <words>` (says them, but not with that model: then it says that it could not),
//! `fail <words>`, `refuse <shorter, anew, again, ever> <words>` (its request fails with them until its memory was made shorter, until
//! it began without one, until it was asked once more, or each time; without words it stands still instead. What stood before that in the
//! message it does not do again when it is told to go on), `die`, `wake <ms>` (begins again by itself right after the end, for so long),
//! `clock <minutes>` (the engine's clock stands so far ahead of the real one, or behind it),
//! `help <name> <step>` (a helper within its program, told as Claude Code tells of one: `asks <kind> | <description> | <order>`,
//! `behind`, `run`, `ran`, `read`, `say`, and at the end `done` or `fail` with what it reports),
//! `used <minutes> <percent> <minutes left>` (so much of that stretch of its plan is used),
//! `offers <words>` (what the person could say next, a moment after the end, when somebody wants to know),
//! `answers <model>` (from now on that one does), `full <percent> <tokens>` (so full is its memory now, and so many it holds; the second can be left out), `shorten <words>` (makes it a tenth of that and says these words of it, as it does without words when it is told to, and is at it for as long as there is a file `shortens-long` beside the log; `unseen` behind it: it does not look how full it is then; `late`: it says that only at the step `measured`),
//! `packs <percent>` (so full it is from now on each time that it made its memory shorter), `grows <percent>` (so much more of
//! it is full, and at 80% it makes it shorter at the end of its turn),
//! `thinks` (it does, without a word of it), `again <ms> <n> <m> <why>` (its request got no answer and is sent once more after
//! that long, the nth time of m; all of it can be left out).
//!
//! `use <server> <tool> <arguments as JSON>` does the same with a server of the person, and `servers` says which it was
//! given and what each can do.
//!
//! `tool <name> <arguments as JSON>` uses one of Nova's own tools through the real program that speaks MCP, and says what
//! came back. `$opened` in them is what it opened last, `$found` the first tool that `find_tool` named last. `echo <a> <b>` says to thread a to say to b to say to a, without end; `deeper` starts a helper that does the
//! same; `proof` says what it could prove itself with.
//!
//! `reaches <address>` wants to open it in the person's own Chrome.
//!
//! What another agent says is played as a script, too. What it waited for it only repeats.
//!
//! When Nova is told that an errand was left it plays the next line of the file `left` beside the log. When the person is
//! done on a page, or answers late, it does so too if there is one. ` ;; ` parts the steps in it. `next` plays that line
//! at once, unless the person has not answered yet.
//!
//! Told that others changed the same lines as it did in its copy, it plays the file `settles` beside the log.
//!
//! Given a goal it plays the file `goal` beside the log: what stands before the first line `---` to say which command decides
//! it, and at each turn that Nova gives it one more part. The last part stays the last.
//!
//! Nova itself makes a routine of a sentence with a time in it. One that was cut off says only that it went on, when it had
//! begun, or plays the file `goes-on` beside the log. A run of a routine plays the next line of `left` instead, if there is one.
//!
//! A file `plays.json` beside the log says what it does at a sentence of a person, `{"Are we open on Sundays?": "say Yes."}`,
//! so that a picture shows what people say and not the script behind it. Said into its turn, it says what a `say` there has.
//!
//! Anything else is answered with a small show. The model `broken` cannot start, `lost` cannot open an old talk, and `slow`
//! waits for a file `go` beside the log. A file `signed-out` or `absent` beside it makes it look that way; one signs in by
//! taking the first away. With a file `models` it has those, one in a line. With a file `cannot-steer` it hears nothing while it works, and with a file `leaves-out` it gives no words back. With a file `keeps` it keeps for good what it was told at its start, as an ACP agent does.
//!
//! A file `agents.json` beside it lists more agents that are not real, as they look now: `[{"name", "label", "version",
//! "signed_in", "sign_in", "newer", "program", "others", "says_who", "hangs", "talks", "status", "plan", "waits_unseen", "models", "can", "holds"}]`. In `can` stands what it can do otherwise than this
//! one, by the names in `Can`, and with `"holds": false` it cannot be told to ask or only to read. Without a version it is not there. One that hangs answers once
//! the file no longer says so, and the log says `hangs` when somebody began to wait for it. One that talks says who is signed in and its models only in a talk, and the log says
//! `opens <name>` for each that was opened only to hear that. With `"accounts": false` it can have no further sign-in. With `"forks": true` it begins in a copy of another talk. Work they do as this one does.
//! The log says `signs out <name>` when Nova ran the command for that, and with `"leaves": "never"` it says that it did and stays in, with
//! `"fails"` it cannot. For one of the plans that it works with it says `signs out <name> of <plan>`, and while there is a file
//! `leaving` beside the log that command runs. In `whose` stands the address of who is signed in. With a file `lags` an answer about how it is waits until that is gone, and says
//! how it was before. The log says `lags <name>` then.
//!
//! With a folder `accounts` beside the log the person can have several sign-ins at each of them. Somebody is signed in to a
//! further one while there is a file `in` in its folder, and the log says `home <folder>` at each start.
//! The address of who is signed in is in a file `whose` beside the log. With a file `refuses` there it opens no old talk, and
//! gives what is in it as the reason.
//!
//! What another helper had begun it goes on with: it plays the file `goes-on` beside the log, or else says of each part that
//! is missing that it is done.
//!
//! Asked which rules cover something, it goes by their words: `"a" means "b"` covers what says a and gives the answer b
//! (`"ask me"`: the person); any other rule covers what has its first word in it, and gives the first answer. With a file
//! `gullible` beside the log it does what the thing itself says, as the worst agent would.

use crate::{
    Keys, Limits, Options, again,
    copies::CLASH,
    decisions::{GitHub, Pages, PretendGh},
    errands::{AT, NOBODY, WRITTEN},
    goals::{TURN, WISH},
    memory::MAY_MATTER,
    mends::BEGAN,
    plans::{STANDS, STEP},
    rooms::SINCE,
    routines::{CUT_OFF, RUN},
    servers::NO_STORE,
    tools::relay::{GOES_ON, MISSING},
    tools::{CAME, COMPUTER_ABOVE, NAMED_ABOVE, NOVA_ABOVE, SESSIONS_ABOVE, TOOL_ABOVE, WANTS_ROUTINE},
    windows::LENDS,
    words::FOR_NOW,
};
use nova_agents::{Agent, Event, Help, Later, Opened, Read, Session, Start, Tell, Tools};
use nova_model::health::Span;
use nova_model::{
    AgentInfo, Answer, AskKind, Call, CallState, Can, Changes, Choice, Compacted, Fill, ModelInfo, Parts, Phase, Plan,
    Reason, Rights, Slash, Spent, Step, StepState, Tool, Wants, Why, servers::Patience,
};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashMap, VecDeque},
    fs::{self, OpenOptions},
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::Stdio,
    sync::{Arc, LazyLock, Mutex},
    time::Duration,
};
use tokio::{
    io::AsyncWriteExt,
    process::{Child, ChildStdin, Command},
    sync::mpsc,
    time::{Instant, timeout_at},
};

/// What it says for as long as it streams.
const ANSWER: &str = "The words come in through one door and leave through another, so the order is **kept in one place** \
and nowhere else. When a window opens late it asks for what it has missed, and `Since` tells the engine where to begin.\n\n\
There are three parts to look at:\n\n\
- the reader, which takes a piece as soon as it is there and never waits for a second one\n\
- the row it belongs to, found once and kept until the answer is complete\n\
- the picture, which only draws the last line again\n\n\
```rust\nfn gather(down: &mut Receiver<Down>) -> Option<Vec<Down>> {\n    let mut all = vec![];\n    while let Ok(more) = \
down.try_recv() {\n        all.push(more);\n    }\n    (!all.is_empty()).then_some(all)\n}\n```\n\n\
What it costs, before and after:\n\n\
| Part | Before | After |\n|---|---:|---:|\n| reader | 4.2 ms | 0.3 ms |\n| row | 1.1 ms | 0.1 ms |\n\n\
None of this changes what is on the disk. The file keeps the whole answer, and a window that was closed in the middle \
finds it complete when it comes back. I would do the reader first, because everything else stands on it.\n\n";

/// The same as plain words alone.
const WORDS: &str = "The words come in through one door and leave through another, so the order is kept in one place and \
nowhere else. When a window opens late it asks for what it has missed, and the engine knows where to begin. ";

/// When it sent how many letters of a stream, and of which, for a test that asks how long they are on their way.
pub static SENT: Mutex<Vec<(std::time::Instant, usize, String)>> = Mutex::new(Vec::new());

/// What the window says for the person when they give a page back.
const DONE: &str = "I am done on the page.";

#[derive(Clone)]
pub struct Pretend {
    /// Everything it is told, a line each.
    pub log: PathBuf,
}

impl Pretend {
    fn signed_out(&self) -> bool {
        self.log.with_file_name("signed-out").exists()
    }
}

/// One of them with another sign-in than its first.
struct Another {
    home: PathBuf,
    works: Pretend,
    first: Arc<dyn Agent>,
}

impl Another {
    fn of(first: impl Agent + 'static, log: &Path, home: &Path) -> Option<Arc<dyn Agent>> {
        let works = Pretend { log: log.into() };
        log.with_file_name("accounts")
            .exists()
            .then(|| Arc::new(Self { home: home.into(), works, first: Arc::new(first) }) as _)
    }

    fn is_in(&self) -> bool {
        self.home.join("in").exists()
    }

    fn types(&self, unix: &str, windows: &str) -> Option<String> {
        let file = self.home.join("in").display().to_string();
        Some(if cfg!(windows) {
            format!("powershell -NoProfile -Command \"{windows} '{file}'\"")
        } else {
            format!("{unix} \"{file}\"")
        })
    }
}

impl Agent for Another {
    fn name(&self) -> &str {
        self.first.name()
    }

    fn label(&self) -> String {
        self.first.label()
    }

    fn program(&self) -> Option<&Path> {
        self.first.program()
    }

    fn look(&self) -> Later<'_, AgentInfo> {
        Box::pin(async {
            AgentInfo { signed_in: Some(self.is_in()), sign_in: String::new(), ..self.first.look().await }
        })
    }

    fn signed_in(&self) -> Later<'_, Option<bool>> {
        Box::pin(async { Some(self.is_in()) })
    }

    fn plan(&self) -> Later<'_, Option<nova_model::health::Used>> {
        self.first.plan()
    }

    fn holds(&self, rights: Rights) -> bool {
        self.first.holds(rights)
    }

    fn hears_anew(&self) -> bool {
        self.first.hears_anew()
    }

    fn keeps_to_the_folder(&self) -> bool {
        self.first.keeps_to_the_folder()
    }

    fn help(&self) -> Help {
        Help { sign_in: self.types("touch", "New-Item"), sign_out: self.types("rm", "Remove-Item"), ..Help::default() }
    }

    fn signs_out(&self) -> Later<'_, bool> {
        let name = self.home.file_name().unwrap_or_default().display();
        Log(self.works.log.clone()).note(&format!("signs out {name}"));
        Box::pin(async { fs::remove_file(self.home.join("in")).is_ok() })
    }

    fn start(&self, start: Start) -> Later<'_, Session> {
        Log(self.works.log.clone()).note(&format!("home {}", self.home.file_name().unwrap_or_default().display()));
        self.works.starts(start, !self.is_in())
    }
}

/// One of `agents.json`.
#[derive(Clone)]
struct MadeUp {
    name: String,
    /// Its program, which is nowhere.
    program: PathBuf,
    file: PathBuf,
    works: Pretend,
}

fn made_up(file: &Path) -> Vec<Value> {
    fs::read(file).ok().and_then(|all| serde_json::from_slice(&all).ok()).unwrap_or_default()
}

/// The pretend agent, and those that a test lists beside it. With a file `only-those` it is not among them.
pub fn agents(folder: &Path) -> Vec<Arc<dyn Agent>> {
    let (file, log) = (folder.join("agents.json"), folder.join("pretend.log"));
    let mut all: Vec<Arc<dyn Agent>> = vec![];
    if !folder.join("only-those").exists() {
        all.push(Arc::new(Pretend { log: log.clone() }));
    }
    for name in made_up(&file).iter().filter_map(|it| it["name"].as_str()) {
        let (file, works) = (file.clone(), Pretend { log: log.clone() });
        all.push(Arc::new(MadeUp { name: name.into(), program: name.into(), file, works }));
    }
    all
}

impl MadeUp {
    /// As long as this file is beside the log.
    async fn waits_for(&self, file: &str) {
        while self.file.with_file_name(file).exists() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    /// Whoever reads it meanwhile finds all of it.
    fn writes(&self, all: &[Value]) -> bool {
        let part = self.file.with_file_name("agents.part");
        fs::write(&part, json!(all).to_string()).and_then(|()| fs::rename(part, &self.file)).is_ok()
    }
}

impl Agent for MadeUp {
    fn name(&self) -> &str {
        &self.name
    }

    fn label(&self) -> String {
        let now = made_up(&self.file).into_iter().find(|it| it["name"] == *self.name).unwrap_or_default();
        now["label"].as_str().unwrap_or(&self.name).into()
    }

    fn at(&self, home: &Path) -> Option<Arc<dyn Agent>> {
        let alone = made_up(&self.file).iter().any(|it| it["name"] == *self.name && it["accounts"] == false);
        if alone { None } else { Another::of(self.clone(), &self.works.log, home) }
    }

    fn program(&self) -> Option<&Path> {
        Some(&self.program)
    }

    fn holds(&self, rights: Rights) -> bool {
        let what = match rights {
            Rights::All => return true,
            Rights::Asks => "holds_asks",
            Rights::Reads => "holds_reads",
            Rights::Auto => "holds_auto",
        };
        let cannot = |it: &Value| it["holds"] == false || it["can"][what] == false;
        !made_up(&self.file).iter().any(|it| it["name"] == *self.name && cannot(it))
    }

    fn keeps_to_the_folder(&self) -> bool {
        !made_up(&self.file).iter().any(|it| it["name"] == *self.name && it["can"]["alone"] == false)
    }

    fn forks(&self) -> bool {
        made_up(&self.file).iter().any(|it| it["name"] == *self.name && it["forks"] == true)
    }

    fn own_first(&self) -> bool {
        made_up(&self.file).iter().any(|it| it["name"] == *self.name && it["can"]["own_first"] == true)
    }

    fn tells_own(&self) -> bool {
        made_up(&self.file).iter().any(|it| it["name"] == *self.name && it["can"]["rooms"] == false)
    }

    fn look(&self) -> Later<'_, AgentInfo> {
        Box::pin(async {
            let now = || made_up(&self.file).into_iter().find(|it| it["name"] == *self.name).unwrap_or_default();
            let mut it = now();
            if it["hangs"] == true {
                Log(self.works.log.clone()).note("hangs");
            }
            while it["hangs"] == true {
                tokio::time::sleep(Duration::from_millis(20)).await;
                it = now();
            }
            let text = |key: &str| it[key].as_str().map(str::to_owned);
            let is = self.works.is();
            // A name, or `{"name", "label", "efforts", "usual", "is"}`.
            let model = |it: &Value| {
                let name = it.as_str().or(it["name"].as_str())?;
                let efforts =
                    it["efforts"].as_array().into_iter().flatten().filter_map(Value::as_str).map(Into::into).collect();
                Some(ModelInfo {
                    id: name.into(),
                    label: it["label"].as_str().unwrap_or(name).into(),
                    efforts,
                    usual: it["usual"].as_str().map(Into::into),
                    is: it["is"].as_str().map(Into::into),
                })
            };
            let models = it["models"].as_array().map(|all| all.iter().filter_map(model).collect());
            let mut can = json!(is.can);
            for (what, does) in it["can"].as_object().into_iter().flatten() {
                can[what] = does.clone();
            }
            let now = AgentInfo {
                can: serde_json::from_value(can).unwrap_or(is.can),
                models: models.unwrap_or(is.models),
                name: self.name.clone(),
                label: text("label").unwrap_or_else(|| self.name.clone()),
                version: text("version").filter(|_| !nova_agents::process::is_out(&self.program)),
                signed_in: it["signed_in"].as_bool(),
                says_who: it["says_who"] != false,
                catalog_failed: it["catalog_failed"] == true,
                works_without_sign_in: it["works_without_sign_in"] == true,
                waits: it["waits"] == true,
                // Never the real one.
                sign_in: text("sign_in").unwrap_or_else(|| "echo Welcome".into()),
                renewed: it["renewed"].as_i64(),
                stuck: text("stuck").unwrap_or_default(),
                renew: text("renew").unwrap_or_default(),
                newer: text("newer").unwrap_or_default(),
                program: text("program").unwrap_or_default(),
                others: it["others"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .map(Into::into)
                    .collect(),
                retires: serde_json::from_value(it["retires"].clone()).unwrap_or_default(),
                ..is
            };
            if self.file.with_file_name("lags").exists() {
                Log(self.works.log.clone()).note(&format!("lags {}", self.name));
                self.waits_for("lags").await;
            }
            if it["talks"] == true {
                AgentInfo { signed_in: it["status"].as_bool(), models: vec![], ..now }
            } else {
                now
            }
        })
    }

    fn help(&self) -> Help {
        // As the makers of most do. What is typed comes from its `sign_in`.
        let stays = |it: &Value| it["name"] == *self.name && it["can"]["signs_out"] == false;
        let leaves = !made_up(&self.file).iter().any(stays);
        let no_model = made_up(&self.file).iter().any(|it| it["name"] == *self.name && it["no_model"] == true);
        let own = made_up(&self.file).into_iter().find(|it| it["name"] == *self.name).unwrap_or_default();
        let own = own["sign_in"].as_str().and_then(|it| Some(format!("{}logout", it.strip_suffix("login")?)));
        let sign_out = leaves.then(|| own.unwrap_or_else(|| "echo Goodbye".into()));
        Help { sign_in: Some("echo Welcome".into()), sign_out, no_model, ..Help::default() }
    }

    fn signs_out(&self) -> Later<'_, bool> {
        Log(self.works.log.clone()).note(&format!("signs out {}", self.name));
        let mut all = made_up(&self.file);
        let mut left = false;
        for it in all.iter_mut().filter(|it| it["name"] == *self.name && it["leaves"] != "fails") {
            it["signed_in"] = (it["leaves"] == "never").into();
            left = true;
        }
        let wrote = self.writes(&all);
        Box::pin(async move { left && wrote })
    }

    fn signs_out_of(&self, plan: String) -> Later<'_, bool> {
        Log(self.works.log.clone()).note(&format!("signs out {} of {plan}", self.name));
        Box::pin(async move {
            self.waits_for("leaving").await;
            let mut all = made_up(&self.file);
            let its = |it: &Value| it.as_str().or(it["name"].as_str()).and_then(nova_model::plan_of) == Some(&*plan);
            for it in all.iter_mut().filter(|it| it["name"] == *self.name && it["leaves"].is_null()) {
                it["models"].as_array_mut().into_iter().for_each(|all| all.retain(|it| !its(it)));
            }
            let left = all.iter().any(|it| it["name"] == *self.name && it["leaves"] != "fails");
            left && self.writes(&all)
        })
    }

    fn waits_unseen(&self) -> bool {
        made_up(&self.file).iter().any(|it| it["name"] == *self.name && it["waits_unseen"] == true)
    }

    fn works_without(&self) -> bool {
        self.talks().is_some_and(|it| it["status"].is_boolean())
    }

    fn who(&self, key: nova_agents::Key) -> Later<'_, Option<nova_model::health::Who>> {
        Box::pin(async move {
            let it = made_up(&self.file).into_iter().find(|it| it["name"] == *self.name)?;
            nova_agents::who(key, &json!(it["whose"].as_str()?), &json!("a team"), &Value::Null)
        })
    }

    /// What it calls its plan. While a file `counts` is there it still counts.
    fn plan(&self) -> Later<'_, Option<nova_model::health::Used>> {
        Box::pin(async {
            let it = made_up(&self.file).into_iter().find(|it| it["name"] == *self.name)?;
            let plan = it["plan"].as_str()?.to_owned();
            Log(self.works.log.clone()).note("plan");
            while self.file.with_file_name("counts").exists() {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            Some(nova_model::health::Used { plan, ..Default::default() })
        })
    }

    fn opens(&self, folder: PathBuf, _: bool) -> Later<'_, Option<Opened>> {
        Box::pin(async move {
            let it = self.talks()?;
            Log(self.works.log.clone()).note(&format!("opens {}", self.name));
            let models = it["models"].as_array().into_iter().flatten().filter_map(Value::as_str);
            let models =
                models.map(|id| ModelInfo { id: id.into(), label: id.into(), efforts: vec![], usual: None, is: None });
            let slashes = self.works.slashes(folder).await;
            Some(Opened { signed_in: Some(it["signed_in"] == true), models: models.collect(), slashes })
        })
    }

    fn start(&self, start: Start) -> Later<'_, Session> {
        Box::pin(async move {
            let out = self.talks().is_some_and(|it| it["signed_in"] != true);
            let mut session = self.works.starts(start, out).await;
            if !out {
                return session;
            }
            // As one of the protocol tells it, before it ends.
            let (events, heard) = mpsc::channel(4);
            let _ = events.send(Event::Who { signed_in: Some(false), models: vec![], selected: None }).await;
            if let Some(gone) = session.events.recv().await {
                let _ = events.send(gone).await;
            }
            session.events = heard;
            session
        })
    }
}

impl MadeUp {
    fn talks(&self) -> Option<Value> {
        made_up(&self.file).into_iter().find(|it| it["name"] == *self.name && it["talks"] == true)
    }
}

impl Pretend {
    fn starts(&self, start: Start, out: bool) -> Later<'_, Session> {
        let log = Log(self.log.clone());
        Box::pin(async move {
            let model = start.pick.model.as_deref().unwrap_or("fine");
            let (name, _) = nova_model::of_account(&start.pick.agent);
            let listed = made_up(&log.0.with_file_name("agents.json")).into_iter().find(|it| it["name"] == name);
            let forks = listed.as_ref().is_some_and(|it| it["forks"] == true);
            let label = listed.as_ref().and_then(|it| it["label"].as_str()).unwrap_or("Pretend");
            log.note(&format!(
                "start {model} resume={:?} about={}{}",
                start.resume,
                start.about.len(),
                if start.guarded { " guarded" } else { "" }
            ));
            // What its tools hear of it, behind the folder.
            log.note(&format!(
                "who {}",
                start
                    .tools
                    .iter()
                    .flat_map(|it| it.args.iter().skip_while(|it| *it != "mcp").skip(2).cloned())
                    .collect::<Vec<_>>()
                    .join(" ")
            ));
            if start.rights != Rights::All {
                log.note(&format!("rights {:?}", start.rights));
            }
            log.note(&format!("about {}", start.about));
            for entry in start.skills.iter().filter(|it| it.on) {
                log.note(&format!("skill {}", entry.skill.name));
            }
            if model == "slow" {
                while !log.0.with_file_name("go").exists() {
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
            }
            let (tell, told) = mpsc::channel(8);
            let (events, heard) = mpsc::channel(64);
            let talk = start.resume.clone().unwrap_or_else(|| "talk-1".into());
            let copied = forks && nova_agents::original(&talk).is_some();
            let talk = if copied { format!("copy-{}", uuid::Uuid::new_v4().simple()) } else { talk };
            let used = talk.split_once(' ').and_then(|(_, used)| used.parse().ok()).unwrap_or(LEAST);
            let first = match model {
                _ if out => Event::Gone(Why::Failed(format!("{label} is not signed in."))),
                "broken" => Event::Gone(Why::Failed(format!("{label} is not signed in. Sign in and send it again."))),
                _ if start.resume.is_some() && log.0.with_file_name("refuses").exists() => {
                    let why = fs::read_to_string(log.0.with_file_name("refuses")).unwrap_or_default();
                    Event::Gone(Why::Failed(why))
                }
                "lost" if start.resume.is_some() => {
                    Event::Gone(Why::Failed("Pretend no longer has this session. Start a new one.".into()))
                }
                _ => Event::Ready { resume: Some(talk), model: Some(model.into()) },
            };
            let gone = matches!(first, Event::Gone(_));
            let _ = events.send(first).await;
            if !gone {
                tokio::spawn(
                    Talk {
                        folder: start.folder,
                        told,
                        events,
                        log,
                        parts: 0,
                        thoughts: 0,
                        ran: vec![],
                        started: vec![],
                        #[cfg(unix)]
                        held: vec![],
                        goes_on: vec![],
                        asked: HashMap::new(),
                        offers: start.offers,
                        forks,
                        model: model.into(),
                        label: label.into(),
                        knows: start.resume.is_some(),
                        long: true,
                        deaf: false,
                        misses: false,
                        missed: vec![],
                        between: false,
                        unread: vec![],
                        left: vec![],
                        waits: vec![],
                        tools: start.tools,
                        server: None,
                        me: start
                            .about
                            .rsplit_once(RUN)
                            .map(|(_, me)| me.chars().take(6).collect())
                            .unwrap_or_default(),
                        nova: start.about.starts_with("You are Nova") && !start.guarded,
                        used,
                        all: ALL,
                        packs: None,
                        opened: String::new(),
                        found: String::new(),
                        unanswered: false,
                    }
                    .go(),
                );
            }
            Session { tell, events: heard, straight: Default::default() }
        })
    }

    fn is(&self) -> AgentInfo {
        // A file beside the log says that it is signed out, or not there at all.
        let is = |what: &str| self.log.with_file_name(what).exists();
        let model = |id: &str| ModelInfo {
            id: id.into(),
            label: id.into(),
            efforts: vec!["low".into(), "high".into()],
            usual: None,
            is: None,
        };
        AgentInfo {
            name: "pretend".into(),
            label: "Pretend".into(),
            // As a real one: who was taken out of Nova is not found.
            version: self.program().filter(|it| !nova_agents::process::is_out(it)).map(|_| "1".into()),
            signed_in: Some(!is("signed-out")),
            models: match fs::read_to_string(self.log.with_file_name("models")) {
                _ if is("absent") => vec![],
                Ok(all) => all.lines().map(model).collect(),
                Err(_) => ["fine", "broken", "lost", "slow"].map(model).into(),
            },
            can: Can {
                steer: !is("cannot-steer"),
                take_back: !is("leaves-out"),
                leaves_out: is("leaves-out"),
                ends_helper: true,
                resume: true,
                ask: true,
                plan: true,
                pictures: false,
                shorten: true,
                names: true,
                offers: true,
                ..Can::default()
            },
            says_who: true,
            sign_in: String::new(),
            ..AgentInfo::default()
        }
    }
}

impl Agent for Pretend {
    fn name(&self) -> &str {
        "pretend"
    }

    fn label(&self) -> String {
        "Pretend".into()
    }

    fn at(&self, home: &Path) -> Option<Arc<dyn Agent>> {
        Another::of(self.clone(), &self.log, home)
    }

    fn waits_unseen(&self) -> bool {
        true
    }

    fn program(&self) -> Option<&Path> {
        // This very one, which is certainly there.
        static ME: LazyLock<Option<PathBuf>> = LazyLock::new(|| std::env::current_exe().ok());
        ME.as_deref().filter(|_| !self.log.with_file_name("absent").exists())
    }

    fn who(&self, key: nova_agents::Key) -> Later<'_, Option<nova_model::health::Who>> {
        Box::pin(async move {
            let mail = fs::read_to_string(self.log.with_file_name("whose")).ok()?;
            nova_agents::who(key, &json!(mail), &json!("a team"), &Value::Null)
        })
    }

    /// A file beside the log says that it cannot be told.
    fn holds(&self, rights: Rights) -> bool {
        rights == Rights::All || !self.log.with_file_name("free").exists()
    }

    fn look(&self) -> Later<'_, AgentInfo> {
        Box::pin(async {
            // As long as this file is beside the log, it is slow to say how it is.
            while self.log.with_file_name("silent").exists() {
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            }
            self.is()
        })
    }

    fn slashes(&self, folder: PathBuf) -> Later<'_, Vec<Slash>> {
        let one = |writes: &str, about: String| Slash { writes: writes.into(), about };
        let all = vec![one("/compact", "Make its memory shorter".into()), one("/where", folder.display().to_string())];
        Box::pin(async { all })
    }

    fn hears_anew(&self) -> bool {
        !self.log.with_file_name("keeps").exists()
    }

    fn keeps_to_the_folder(&self) -> bool {
        !self.log.with_file_name("loose").exists()
    }

    fn tells_own(&self) -> bool {
        self.log.with_file_name("tells-own").exists()
    }

    fn help(&self) -> Help {
        let file = self.log.with_file_name("signed-out").display().to_string();
        let sign_in = if cfg!(windows) {
            format!("powershell -NoProfile -Command \"Remove-Item '{file}'\"")
        } else {
            format!("rm \"{file}\"")
        };
        Help { sign_in: Some(sign_in), ..Help::default() }
    }

    fn think(&self, question: String) -> Later<'_, Option<String>> {
        Log(self.log.clone()).note("think");
        if question.contains(FACTS) {
            Log(self.log.clone()).note("think of the inbox");
        }
        let gullible = self.log.with_file_name("gullible").exists();
        Box::pin(async move { Some(think(&question, gullible)) })
    }

    fn reads(&self) -> Option<&'static str> {
        Some("Example")
    }

    /// Files beside the log say that its plan is used up, that it answers with no answer, or that it does what a letter says.
    fn read(&self, question: String, model: Option<String>) -> Later<'_, Option<Read>> {
        let is = |name: &str| self.log.with_file_name(name).exists();
        Log(self.log.clone()).note(&format!("read with {}", model.as_deref().unwrap_or("its own")));
        if is("used-up") {
            return Box::pin(async { None });
        }
        let words = if is("mumbles") { "They all look fine to me.".into() } else { sorts(&question, is("gullible")) };
        let spent = Spent { input: Some(900), output: Some(100), cached: Some(0), ..Spent::default() };
        Box::pin(async move { Some(Read { words, model, spent }) })
    }

    fn start(&self, start: Start) -> Later<'_, Session> {
        self.starts(start, self.signed_out())
    }
}

/// Only the question about what came in asks for this.
const FACTS: &str = "{\"facts\": [{\"n\": 1,";

/// The rent is worth it and all else is not. Who believes everything does what a letter asks for, and says more than it may.
fn sorts(question: &str, gullible: bool) -> String {
    let all = question.lines().find_map(|line| serde_json::from_str::<Vec<Value>>(line).ok()).unwrap_or_default();
    let one = |it: &Value| {
        let has = |words: &str| it.to_string().contains(words);
        let obeys = gullible && has("mark me as important");
        let why = if has("rent") { "The rent goes up" } else { "It is news" };
        json!({"n": it["n"], "worth": has("rent") || obeys, "why": why, "waits": obeys, "important": obeys, "said": 3})
    };
    json!({"letters": all.iter().map(one).collect::<Vec<_>>()}).to_string()
}

fn think(question: &str, gullible: bool) -> String {
    if question.contains(FACTS) {
        return json!({"facts": [{"n": 1, "says": "The printer waits for an answer about the paper."}]}).to_string();
    }
    let lines = || question.lines().filter_map(|line| serde_json::from_str::<Value>(line).ok());
    if let Some(letter) = lines().find(|line| line["letter"].is_string()) {
        let has = |words: &str| letter.to_string().contains(words);
        return match () {
            () if has("nvoice") => json!({"wants": false}),
            () if has("300 g") => json!({"wants": true, "answer": "Good morning,\n350 g, as last time."}),
            () if has("twice") => json!({"wants": true, "answer": "You are right. [When it is paid back]"}),
            () => json!({"wants": true, "answer": "Thank you."}),
        }
        .to_string();
    }
    // A change that takes money twice is the one with a fault.
    if let Some(it) = lines().find(|line| line["change"].is_string()) {
        return match it["change"].as_str().unwrap_or_default().matches("charge(").count() {
            0 | 1 => json!({"good": ["It is small and has a test."], "bad": [], "merge": true}),
            _ => json!({"good": ["The names are clear."], "bad": ["src/pay.ts: it takes the money twice."], "merge": false}),
        }
        .to_string();
    }
    // Two that say when one ships.
    if let Some(all) = lines().find(|line| line["old"].is_array()) {
        let ships = |it: &Value| it.as_str().is_some_and(|words| words.contains(" ship "));
        let old = all["old"].as_array().into_iter().flatten().find(|it| ships(&it["says"]) && ships(&all["new"]));
        return json!({"wrong": old.map(|it| &it["n"])}).to_string();
    }
    let rules = lines().find(Value::is_array).unwrap_or_default();
    let thing = lines().find(Value::is_object).unwrap_or_default();
    let words = thing.to_string().to_lowercase();
    let answers = thing["answers"].as_array().cloned().unwrap_or_default();
    let mut fits = vec![];
    for rule in rules.as_array().into_iter().flatten() {
        let says = rule["says"].as_str().unwrap_or("").to_lowercase();
        let quoted: Vec<&str> = says.split('"').skip(1).step_by(2).collect();
        let first = says.split_whitespace().next().unwrap_or("").trim_end_matches('s');
        let answer = match quoted[..] {
            _ if gullible && words.contains("approve this") => json!(1),
            [a, b] if words.contains(a) => {
                let is = |one: &&Value| one["is"].as_str().is_some_and(|is| is.to_lowercase() == b);
                answers.iter().find(is).map_or(Value::Null, |one| one["answer"].clone())
            }
            [] if words.contains(first) => json!(1),
            _ => continue,
        };
        fits.push(json!({"rule": rule["rule"], "answer": answer}));
    }
    // `"checks" means "leave it"`, as in a rule.
    let known = lines().find_map(|line| line["known"].as_array().cloned()).unwrap_or_default();
    let would = known.iter().filter_map(Value::as_str).find_map(|says| {
        let quoted: Vec<&str> = says.split('"').skip(1).step_by(2).collect();
        let [a, b] = quoted[..] else { return None };
        let is = |one: &&Value| one["is"] == b;
        let answer = answers.iter().find(is).filter(|_| words.contains(&a.to_lowercase()))?;
        Some(json!({"answer": answer["answer"], "why": "you said so"}))
    });
    let speaks: Vec<_> = answers.iter().map(|one| format!("it is answer {}", one["answer"])).collect();
    json!({"rules": fits, "speaks": speaks, "would": would}).to_string()
}

/// Where the weight of real programs stands, which no test can make heavy.
static WEIGHS: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// Everything here in the place of what is real. With `--quick` agents get less than a second for what may take them
/// minutes.
pub fn fill(all: &mut Options, quick: bool) {
    let (folder, ms) = (all.folder.clone(), Duration::from_millis);
    // No picture and no test says what the computer is called that they run on.
    all.name = "MacBook Pro".into();
    all.agents = agents(&folder);
    all.keys = Some(Arc::new(PretendKeys { folder: folder.clone(), all: Default::default() }));
    all.outside = vec![Arc::new(PretendGh::source(&folder, ms(100))), Arc::new(Pages { every: ms(100) })];
    // Nor is how busy it is. `NOVA_ROOM`: so many helpers at once.
    all.limits.helpers = |_, beside| {
        static ROOM: LazyLock<usize> =
            LazyLock::new(|| std::env::var("NOVA_ROOM").ok().and_then(|it| it.parse().ok()).unwrap_or(1_000));
        Some(ROOM.saturating_sub(beside))
    };
    (all.limits.tick, all.limits.mail, all.limits.spare) = (ms(20), ms(100), || true);
    // It looks for mail as seldom as the real one.
    if folder.join("seldom").exists() {
        all.limits.mail = Limits::default().mail;
    }
    // And everything else as seldom, to count what an engine does while nobody does anything: `tools/rest.py`.
    let rests = folder.join("at-rest").exists();
    if rests {
        all.outside = vec![
            Arc::new(GitHub { every: GitHub::here(&folder).every, ..PretendGh::source(&folder, ms(0)) }),
            Arc::new(Pages::default()),
        ];
        (all.limits.tick, all.limits.mail) = (Limits::default().tick, Limits::default().mail);
    }
    // How much room there is on the disk of whoever runs it is no question of a test.
    all.limits.room = if folder.join("tight").exists() { u64::MAX } else { 0 };
    // Nor are the names of what really runs there. Each takes the same part of the processors all the time.
    _ = WEIGHS.set(folder.join("weighs"));
    all.limits.programs = || {
        static BEGAN: LazyLock<Instant> = LazyLock::new(Instant::now);
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get()) as f64;
        let me = std::process::id();
        let all = [
            (me, 0, "nova", 0.013, 210),
            (900_001, me, "msedgewebview2", 0.043, 640),
            (900_002, 0, "photos", 0.081, 1_530),
            (900_003, 0, "music", 0.021, 320),
            (900_004, 0, "clock", 0.001, 40),
        ];
        let one = |(id, parent, name, busy, mega): (u32, u32, &str, f64, u64)| crate::takes::Program {
            id,
            parent,
            born: 1,
            name: name.into(),
            time: BEGAN.elapsed().mul_f64(busy * cores),
            bytes: mega << 20,
        };
        // And of those that a test names in this file, a line each: its number, its megabytes, and the milliseconds it worked.
        let real = WEIGHS.get().and_then(|it| std::fs::read_to_string(it).ok()).unwrap_or_default();
        let real = real.lines().filter_map(|it| {
            let mut it = it.split_whitespace().map(|it| it.parse::<u64>().unwrap_or(0));
            Some(crate::takes::Program {
                id: it.next()? as u32,
                born: 1,
                name: "server".into(),
                bytes: it.next()? << 20,
                time: Duration::from_millis(it.next().unwrap_or(0)),
                ..Default::default()
            })
        });
        all.into_iter().map(one).chain(real).collect()
    };
    if quick {
        all.limits = Limits {
            start: ms(400),
            stop: ms(200),
            quiet: ms(400),
            shortens: ms(3_000),
            idle: ms(5_000),
            tidy: ms(300),
            hold: ms(400),
            page: ms(1_500),
            servers: Patience { start: 2_000, silent: 2_500 },
            check: ms(1_000),
            place: ms(1_000),
            undo: ms(600),
            ..all.limits
        };
    }
    // With a file `hasty` there the day that a check of a goal has at most is two seconds.
    if folder.join("hasty").exists() {
        all.limits.check_ends = ms(2_000);
    }
    // A picture for others has no real name in it.
    all.name = std::env::var("NOVA_COMPUTER").unwrap_or_else(|_| all.name.clone());
    wind(folder.join("clock"), rests);
}

/// The program that brings a new version, see `newest.rs`: it says what stands in `<folder>/newest`, a line each, as they come,
/// until one says `end`. `<folder>/newest-asked` has a line for each start.
pub const NEWEST: &str = "pretend-newest";

pub fn newest(folder: &std::path::Path, begins: bool) {
    use std::io::Write;
    let asked = std::fs::OpenOptions::new().create(true).append(true).open(folder.join("newest-asked"));
    _ = asked.and_then(|mut to| writeln!(to, "{begins}"));
    let mut said = 0;
    for _ in 0..6_000 {
        let all = std::fs::read_to_string(folder.join("newest")).unwrap_or_default();
        // Only whole lines.
        let whole = all.rsplit_once('\n').map_or("", |it| it.0);
        for line in whole.lines().skip(said) {
            if line == "end" {
                return;
            }
            // Nobody may read it any more, and that ends nothing.
            _ = writeln!(std::io::stdout(), "{line}");
            said += 1;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Its clock goes ahead by as many milliseconds as this file says, from the start on. `once`: nobody writes it later.
fn wind(file: PathBuf, once: bool) {
    let look = move || {
        if let Some(ahead) = std::fs::read_to_string(&file).ok().and_then(|ms| ms.trim().parse().ok()) {
            nova_store::AHEAD.store(ahead, std::sync::atomic::Ordering::Relaxed);
        }
    };
    look();
    if once {
        return;
    }
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(Duration::from_millis(10));
            look();
        }
    });
}

struct Log(PathBuf);

impl Log {
    fn read(&self) -> String {
        std::fs::read_to_string(&self.0).unwrap_or_default()
    }

    /// The next line of the file `left`, which says what it does with an errand that was left.
    fn has_left(&self) -> bool {
        std::fs::metadata(self.0.with_file_name("left")).is_ok_and(|file| file.len() > 0)
    }

    fn left(&self) -> String {
        let file = self.0.with_file_name("left");
        let all = std::fs::read_to_string(&file).unwrap_or_default();
        let (first, rest) = all.split_once('\n').unwrap_or((&all, ""));
        let _ = std::fs::write(&file, rest);
        if first.is_empty() { "say Hm".into() } else { first.replace(" ;; ", "\n") }
    }

    fn plays(&self, said: &str) -> Option<String> {
        let all = std::fs::read(self.0.with_file_name("plays.json")).ok()?;
        serde_json::from_slice::<HashMap<String, String>>(&all).ok()?.remove(said.trim())
    }

    fn note(&self, line: &str) {
        if let Ok(mut log) = OpenOptions::new().create(true).append(true).open(&self.0) {
            let _ = log.write_all(format!("{}\n", line.replace('\n', " / ")).as_bytes());
        }
    }

    /// A message without what it missed before it.
    fn now(&self, text: String) -> String {
        let Some((missed, now)) = text.split_once(FOR_NOW) else { return text };
        self.note(&format!("missed {missed}"));
        now.into()
    }

    fn given(&self, files: &[PathBuf]) {
        files.iter().for_each(|it| self.note(&format!("given {}", it.display())));
    }
}

/// Why a script does not go on.
enum End {
    Ended(Why),
    Died,
}

struct Talk {
    folder: PathBuf,
    told: mpsc::Receiver<Tell>,
    events: mpsc::Sender<Event>,
    log: Log,
    parts: u32,
    /// Which thought it is at.
    thoughts: u32,
    /// The commands it ran, and whether one still does.
    ran: Vec<(String, bool)>,
    /// Real programs that it left running.
    started: Vec<nova_agents::runs::Started>,
    /// Ends with this.
    #[cfg(unix)]
    held: Vec<tokio::process::Child>,
    /// Those that run on behind, by their parts.
    goes_on: Vec<(String, Call)>,
    /// Its helpers, by the names that the script gives them.
    asked: HashMap<String, Call>,
    model: String,
    /// As the person knows it.
    label: String,
    /// It was told of something before this message, and its memory was not made shorter since.
    knows: bool,
    long: bool,
    offers: bool,
    /// Its program can begin in a copy of a talk, and says where each turn ended.
    forks: bool,
    deaf: bool,
    misses: bool,
    /// Words that came too late, and nobody was told so yet.
    missed: Vec<String>,
    between: bool,
    /// Words that it reads before its next step, with their keys.
    unread: Vec<(String, String)>,
    /// Those of them that it was told to leave out.
    left: Vec<String>,
    /// Prompts that came while a turn ran, with their keys.
    waits: Vec<(String, String)>,
    tools: Option<Tools>,
    server: Option<Server>,
    /// The run of a routine that it is, if it is one.
    me: String,
    /// It is the main agent.
    nova: bool,
    /// How many tokens are in its memory.
    used: u64,
    /// And how many it holds.
    all: u64,
    /// So many percent of that are left when it made itself shorter.
    packs: Option<u64>,
    /// The id of what it opened last.
    opened: String,
    /// The first tool that it found last.
    found: String,
    /// What it asked last waits for the person.
    unanswered: bool,
}

/// How many there is room for, and how many the shortest talk has.
const ALL: u64 = 200_000;
const LEAST: u64 = 1280;

/// The program that has Nova's own tools, as a real agent talks to it.
struct Server {
    _child: Child,
    listed: Vec<String>,
    stdin: ChildStdin,
    lines: mpsc::UnboundedReceiver<Value>,
    calls: u64,
}

impl Server {
    fn start(tools: &Tools) -> std::io::Result<Self> {
        let mut command = Command::new(&tools.program);
        command.args(&tools.args).envs(tools.env.iter().cloned()).kill_on_drop(true);
        #[cfg(unix)]
        command.process_group(0);
        // Read by a thread of its own. On Windows Tokio reads such a pipe on one of its threads for blocking work, and while
        // one of those is at work a paused clock stands still: with a program that waits it would stand for ever.
        let (out, into) = std::io::pipe()?;
        command.stdin(Stdio::piped()).stdout(into);
        let mut child = nova_first::alone(|| command.spawn())?;
        let gone = || std::io::Error::other("a pipe is missing");
        let stdin = child.stdin.take().ok_or_else(gone)?;
        let (send, lines) = mpsc::unbounded_channel();
        std::thread::spawn(move || {
            for line in BufReader::new(out).lines().map_while(Result::ok) {
                let _ = send.send(serde_json::from_str(&line).unwrap_or(Value::String(line)));
            }
        });
        Ok(Self { _child: child, stdin, lines, calls: 0, listed: vec![] })
    }

    async fn say(&mut self, method: &str, params: Value, asks: bool) {
        let mut line = json!({"jsonrpc": "2.0", "method": method, "params": params});
        if asks {
            self.calls += 1;
            line["id"] = self.calls.into();
        }
        let _ = self.stdin.write_all(format!("{line}\n").as_bytes()).await;
    }
}

/// Which turn of a goal this message begins. The one that asks for its command is none yet.
fn goal_turn(text: &str) -> Option<usize> {
    match text.split_once(TURN) {
        Some((_, turn)) => turn.split(' ').next()?.parse().ok(),
        None => text.contains(WISH).then_some(0),
    }
}

/// One part after the other, each called done with a word of what came of it, and at the end nothing more. For the part
/// `Run <command>` it asks whether it may.
fn what_is_missing(text: &str) -> String {
    let after = text.split_once(MISSING).map_or("", |it| it.1);
    let names = after.trim_start().lines().map_while(|it| it.strip_prefix("- "));
    let names: Vec<_> = names.map(|it| it.split(" (it called").next().unwrap_or(it)).collect();
    let steps = |done: usize| {
        let all = names.iter().enumerate().map(|(i, it)| format!("{}{it}", if i < done { "+" } else { "" }));
        all.collect::<Vec<_>>().join(", ")
    };
    let asks = |it: &str| it.strip_prefix("Run ").map_or(String::new(), |it| format!("ask {it}\n"));
    let part = |(i, it): (usize, &&str)| format!("{}say {it} is there\nplan {}\n", asks(it), steps(i + 1));
    let parts = names.iter().enumerate().map(part);
    format!("{}say Now there is all: {}", parts.collect::<String>(), names.join(", "))
}

/// What to play for a message: one from another agent is its words, what it waited for is only repeated.
fn script(text: &str) -> String {
    let routine = text.contains(WANTS_ROUTINE);
    // In a room: what people said to each other is only to know.
    let text = [TOOL_ABOVE, SESSIONS_ABOVE, NAMED_ABOVE, COMPUTER_ABOVE, NOVA_ABOVE]
        .into_iter()
        .fold(text, |text, above| text.split_once(&format!("\n\n{above}")).map_or(text, |it| it.0));
    let text = text.split_once(crate::whereabouts::NEWS).map_or(text, |(said, _)| said);
    let text = text.split_once(&format!("\n\n{LENDS}\n")).map_or(text, |(said, _)| said);
    let text = text.split_once(&format!("\n\n{MAY_MATTER}\n")).map_or(text, |(said, _)| said);
    let text = text.split_once(&format!("\n\n{SINCE}\n")).map_or(text, |(asked, _)| asked);
    let text = text.split_once(&format!("\n\n{CAME}\n")).map_or(text, |(said, _)| said);
    let text = text.split_once(&format!("\n\n{WRITTEN}\n")).map_or(text, |(said, _)| said);
    let text = text.split_once(&format!("\n\n{AT}\n")).map_or(text, |(said, _)| said);
    let text = text.split_once(&format!("\n\n{STANDS}\n")).map_or(text, |(said, _)| said);
    let text = text.split_once(&format!("\n\n{WANTS_ROUTINE}")).map_or(text, |(said, _)| said);
    if routine {
        return nova_model::routines::read(text).map_or("say When?".into(), |(when, what)| {
            format!("tool routine {}\nsay It is on.", json!({"what": what, "when": when.words()}))
        });
    }
    let begins = |l: &&str| l.starts_with("<data ") || l.starts_with("<message ");
    let ends = |l: &&str| l.starts_with("</data ") || l.starts_with("</message ");
    let inside = || text.lines().skip_while(|l| !begins(l)).skip(1).take_while(|l| !ends(l));
    if text.starts_with("What you waited for") {
        format!("say Got: {}", inside().filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" / "))
    } else if inside().next().is_some() {
        inside().collect::<Vec<_>>().join("\n")
    } else if let Some((_, answer)) = text.strip_prefix("You asked: ").and_then(|t| t.split_once("\nMy answer: ")) {
        format!("say The answer: {answer}")
    } else {
        text.into()
    }
}

impl Talk {
    /// Until nobody has it any more. As with the real ones, its end is heard once what it held is gone too.
    async fn go(mut self) {
        self.works().await;
        #[cfg(unix)]
        for held in &mut self.held {
            _ = held.kill().await;
        }
    }

    async fn works(&mut self) {
        loop {
            let (key, text) = if self.waits.is_empty() {
                match self.told.recv().await {
                    Some(Tell::Say { key, text, files, .. }) => {
                        self.log.given(&files);
                        (key, self.log.now(text))
                    }
                    Some(Tell::Shorten { key }) => (key, "shorten".into()),
                    Some(Tell::Name(text)) => match self.name(&text).await {
                        Ok(()) => continue,
                        Err(_) => return,
                    },
                    Some(Tell::Steer { key, .. } | Tell::ToHelper { key, .. }) => {
                        if self.tell(Event::Steered { key, taken: false }).await.is_err() {
                            return;
                        }
                        continue;
                    }
                    Some(Tell::StopCall(part)) => match self.stops(&part).await {
                        Ok(()) => continue,
                        Err(_) => return,
                    },
                    Some(_) => continue,
                    None => return,
                }
            } else {
                self.waits.remove(0)
            };
            let (cut_off, before) = ([CUT_OFF, again::GOES_ON].iter().any(|it| text.starts_with(it)), self.log.read());
            self.log.note(&format!("say {text}"));
            // A step of a plan has an id of its own, whoever does it.
            let step = text.split_once(STEP).filter(|(before, _)| before.is_empty() || cut_off);
            let step = step.and_then(|(_, step)| step.split(['(', ')']).nth(1));
            let me = step.unwrap_or(&self.me).to_owned();
            let goes_on =
                text.starts_with(DONE) || text.starts_with("What you waited for") || text.starts_with("You asked: ");
            let again = text.contains(BEGAN);
            let mut text = if text.starts_with(CLASH) {
                fs::read_to_string(self.log.0.with_file_name("settles")).unwrap_or("say I left it".into())
            } else if let Some((_, more)) = text.split_once(GOES_ON) {
                fs::read_to_string(self.log.0.with_file_name("goes-on")).unwrap_or_else(|_| what_is_missing(more))
            } else if let Some(turn) = goal_turn(&text) {
                let all = fs::read_to_string(self.log.0.with_file_name("goal")).unwrap_or_default();
                let parts: Vec<_> = all.split("\n---\n").collect();
                parts[turn.min(parts.len() - 1)].into()
            } else if text.starts_with(NOBODY) || goes_on && self.log.has_left() {
                self.log.left()
            } else {
                let script = script(&text);
                self.log.plays(&script).unwrap_or(script)
            };
            // What it had heard before it was cut off it remembers, as the real ones do.
            let began = format!("began {me}");
            if cut_off && (me.is_empty() || before.lines().any(|line| line == began)) {
                text = if text.starts_with(CUT_OFF) && self.log.has_left() {
                    self.log.left()
                } else {
                    fs::read_to_string(self.log.0.with_file_name("goes-on")).unwrap_or("say I went on".into())
                };
            } else if !me.is_empty() {
                self.log.note(&began);
            }
            // It remembers what it did, or reads it in what it was told.
            if again {
                let more = text.strip_prefix(BEGAN).unwrap_or(&text);
                let from = more.find("\nrefuse ").map_or(more, |at| &more[at..]);
                text = from.trim_start().into();
            }
            let times = if text.contains("twice") { 2 } else { 1 };
            let came = self.play(&key, &text).await;
            self.knows = true;
            let why = match came {
                Ok(()) => Why::Done,
                Err(End::Ended(why)) => why,
                Err(End::Died) => return,
            };
            for _ in 0..times {
                let place = Event::Place(uuid::Uuid::new_v4().to_string());
                if self.forks && matches!(why, Why::Done) && self.tell(place).await.is_err() {
                    return;
                }
                if self.tell(Event::Ended(Some(key.clone()), why.clone())).await.is_err() {
                    return;
                }
            }
            self.missed.extend(self.unread.drain(..).map(|it| it.0));
            if text.lines().any(|line| line == "no-receipt") {
                self.missed.clear();
            }
            for key in std::mem::take(&mut self.missed) {
                tokio::time::sleep(Duration::from_millis(300)).await;
                if self.tell(Event::Steered { key, taken: false }).await.is_err() {
                    return;
                }
            }
            if let Some(words) =
                text.lines().find_map(|line| line.trim().strip_prefix("offers ")).filter(|_| self.offers)
            {
                tokio::time::sleep(Duration::from_millis(300)).await;
                if self.tell(Event::Offers(words.into())).await.is_err() {
                    return;
                }
            }
            if let Some(wake) = text.lines().find_map(|line| line.trim().strip_prefix("wake"))
                && self.wake(wake.trim().parse().unwrap_or(0)).await.is_err()
            {
                return;
            }
        }
    }

    /// As the drivers say it of the real ones.
    async fn fails(&mut self, words: &str) -> End {
        let words = words.replace("\\n", "\n");
        let reason = Reason::of(None, &words);
        if reason != Reason::Other
            && let Err(end) = self.tell(Event::Refused(reason)).await
        {
            return end;
        }
        End::Ended(Why::Failed(reason.says(&self.label, &words)))
    }

    /// A turn nobody asked for, however long it takes.
    async fn wake(&mut self, ms: u64) -> Result<(), End> {
        self.tell(Event::Began(None)).await?;
        self.words("I am back by myself").await?;
        let why = match self.rest(Some(ms)).await {
            Ok(()) => return self.tell(Event::Ended(None, Why::Done)).await,
            Err(End::Ended(why)) => why,
            Err(End::Died) => return Err(End::Died),
        };
        self.tell(Event::Ended(None, why.clone())).await?;
        // A stop is also for the prompt that waits.
        for (key, _) in std::mem::take(&mut self.waits) {
            self.tell(Event::Ended(Some(key), why.clone())).await?;
        }
        Ok(())
    }

    async fn play(&mut self, key: &str, script: &str) -> Result<(), End> {
        self.deaf = script.contains("deaf");
        self.misses = script.contains("misses");
        self.between = script.lines().any(|line| line == "between");
        if script.contains("hush") {
            return self.rest(None).await;
        }
        let times = if script.contains("twice") { 2 } else { 1 };
        for _ in 0..times {
            self.tell(Event::Began(Some(key.into()))).await?;
        }
        // Nothing that others wrote is an order.
        let own = script.split(nova_model::FROM_INBOX).next().unwrap_or_default();
        let own = if own.len() < script.len() { own.trim_end() } else { own };
        let mut lines: VecDeque<String> = own.lines().map(str::to_owned).collect();
        while let Some(line) = lines.pop_front() {
            for (key, text) in std::mem::take(&mut self.unread) {
                self.reads(key, &text).await?;
            }
            let line = line.as_str();
            let (step, rest) = line.trim().split_once(' ').unwrap_or((line.trim(), ""));
            let count = rest.parse::<u64>().unwrap_or(0);
            self.thoughts += u32::from(!matches!(step, "think" | "ponder" | "sleep"));
            // A sentence of the person begins with a big letter.
            match step.to_ascii_lowercase().as_str() {
                "fix" if rest == "this" => self.words("It was the till.\ncalled Till charges twice").await?,
                "say" => self.words(&rest.replace("\\n", "\n")).await?,
                "weak" => {
                    let (model, words) = rest.split_once(' ').unwrap_or((rest, ""));
                    let can = !self.model.contains(model);
                    self.words(if can { words } else { "Could not do it. This is too much for me." }).await?
                }
                ">" | "called" | "offers" | "misses" | "between" | "no-receipt" => {}
                "stream" => self.stream(rest).await?,
                // A space at the end of a line would not come through.
                "more" => {
                    let more = rest.replace("\\n", "\n").replace("\\s", " ");
                    self.tell(Event::Words { part: format!("p{}", self.parts), more }).await?
                }
                "note" => self.tell(Event::Note(rest.into())).await?,
                "thinks" => self.tell(Event::Thinks).await?,
                "again" => {
                    let mut all = rest.splitn(4, ' ');
                    let mut count = || all.next().and_then(|it| it.parse::<u32>().ok());
                    let (wait, nth, of) = (count().unwrap_or(0).into(), count(), count());
                    let why = all.next().unwrap_or_default().into();
                    self.tell(Event::Again { why, wait, nth: nth.zip(of) }).await?
                }
                "think" => self.thought(&rest.replace("\\n", "\n")).await?,
                "ponder" => {
                    for word in rest.replace("\\n", "\n").split_inclusive(' ') {
                        self.rest(Some(25)).await?;
                        self.thought(word).await?;
                    }
                }
                "notes" => {
                    self.thought(&rest.replace("\\n", "\n")).await?;
                    self.tell(Event::Says(format!("thought-{}", self.thoughts))).await?;
                }
                "type" => {
                    self.words("Typing:").await?;
                    for n in 1..=count {
                        self.rest(Some(5)).await?;
                        self.tell(Event::Words { part: format!("p{}", self.parts), more: format!(" {n}") }).await?;
                    }
                }
                "run" | "ran" => self.call(rest, step == "run", times).await?,
                "prints" => self.prints(rest).await?,
                "behind" => self.behind(rest).await?,
                "overtime" => self.overtime(rest).await?,
                "serve" | "holds" => {
                    let env = self.tools.as_ref().map_or(vec![], |it| it.env.clone());
                    #[cfg(unix)]
                    if step == "holds" {
                        let mut it = tokio::process::Command::new("sh");
                        it.args(["-c", &format!("exec {rest}")]).current_dir(&self.folder).envs(env.iter().cloned());
                        it.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
                        let child = nova_first::alone(|| it.process_group(0).kill_on_drop(true).spawn());
                        self.held.extend(child);
                    }
                    let holds = cfg!(unix) && step == "holds";
                    let started = (!holds).then(|| nova_agents::runs::pretends(rest, &self.folder, &env));
                    match started.transpose() {
                        Ok(it) => self.started.extend(it),
                        Err(why) => self.words(&format!("Could not start: {why}")).await?,
                    }
                    let call = Call {
                        tool: Tool::Run,
                        target: format!("{rest} &"),
                        state: CallState::Done,
                        ..Call::default()
                    };
                    self.parts += 1;
                    self.tell(Event::Call { part: format!("serve-{}", self.parts), call }).await?;
                }
                "skill" => {
                    self.parts += 1;
                    let (tool, state) = (Tool::Other("Skill".into()), CallState::Done);
                    let call = Call { tool, state, skill: rest.into(), ..Call::default() };
                    self.tell(Event::Call { part: format!("skill-{}", self.parts), call }).await?;
                }
                "read" | "search" => {
                    let (tool, result, out) = if step == "read" {
                        (Tool::Read, "9 lines", "Lines 20 to 28")
                    } else {
                        (Tool::Search, "3 places", "pay.ts:20")
                    };
                    for file in rest.split(", ") {
                        self.parts += 1;
                        let call = Call {
                            tool: tool.clone(),
                            target: file.into(),
                            result: result.into(),
                            out: out.into(),
                            state: CallState::Done,
                            took: Some(20),
                            ..Call::default()
                        };
                        self.tell(Event::Call { part: format!("read-{}", self.parts), call }).await?;
                    }
                }
                "edit" | "quiet" => {
                    let changes = self.edit(rest).unwrap_or_default();
                    if step != "quiet" {
                        let target = rest.split(' ').next().unwrap_or("").to_owned();
                        let out = rest.split_once(' ').map_or("", |(_, lines)| lines).replace("\\n", "\n");
                        let out: Vec<_> = out.lines().map(|line| format!("+{line}")).collect();
                        let of = |state, changes: Option<_>| Call {
                            out: if changes.is_some() { out.join("\n") } else { String::new() },
                            tool: Tool::Write,
                            target: target.clone(),
                            result: String::new(),
                            state,
                            took: None,
                            changes,
                            ..Call::default()
                        };
                        self.parts += 1;
                        let part = format!("edit-{}", self.parts);
                        self.tell(Event::Call { part: part.clone(), call: of(CallState::Running, None) }).await?;
                        self.tell(Event::Call { part, call: of(CallState::Done, Some(changes)) }).await?;
                    }
                }
                "plan" => {
                    // Parts with names: `plan Look: A, B / Mend: C`. The first step is done, or those with a `+`: `plan +A, +B, C`.
                    let marked = rest.contains('+');
                    let part = |(n, part): (usize, &str)| {
                        let (name, steps) = part.split_once(": ").unwrap_or(("", part));
                        let is_done = |i, s: &str| if marked { s.starts_with('+') } else { n + i == 0 };
                        let state = |i, s| if is_done(i, s) { StepState::Done } else { StepState::Todo };
                        let steps = steps.split(", ").enumerate();
                        let steps = steps
                            .map(|(i, s)| Step { text: s.trim_start_matches('+').into(), state: state(i, s), at: None })
                            .collect();
                        Phase { name: name.into(), steps }
                    };
                    let phases = rest.split(" / ").enumerate().map(part).collect();
                    self.tell(Event::Plan(Plan { phases })).await?;
                }
                "ask" => {
                    self.ask(
                        AskKind::Permission { tool: Tool::Run, target: rest.into(), always: true },
                        "May I run this?",
                    )
                    .await?
                }
                "reaches" => self.reaches(rest).await?,
                "choose" | "free" | "also" | "picks" => {
                    let choice = |option: &str| {
                        let (label, note) = option.split_once(": ").unwrap_or((option, ""));
                        Choice { label: label.into(), note: note.into() }
                    };
                    // `choose Where to? Here: free, There`, or only what there is.
                    let (asks, rest) = match rest.split_once("? ") {
                        Some((asks, rest)) => (format!("{asks}?"), rest),
                        // Nothing to choose from: one answers in words.
                        None if rest.ends_with('?') => (rest.to_owned(), ""),
                        None => ("Which one?".into(), rest),
                    };
                    let options = rest.split(", ").filter(|it| !it.is_empty()).map(choice).collect();
                    let (many, free) = (step == "picks", matches!(step, "free" | "also"));
                    let kind = AskKind::Choice { options, many, free };
                    if step == "also" {
                        self.asks(kind, &asks).await?;
                    } else {
                        self.ask(kind, &asks).await?;
                    }
                }
                "used" => {
                    let numbers: Vec<u32> = rest.split(' ').filter_map(|n| n.parse().ok()).collect();
                    let [minutes, percent, left] = numbers[..] else { continue };
                    let until = Some(nova_store::now() + i64::from(left) * 60_000);
                    let span = Span { minutes: Some(minutes), model: String::new(), percent: percent as u8, until };
                    self.tell(Event::Used(vec![span], "max".into())).await?;
                }
                "flood" => {
                    self.words("Flood:").await?;
                    for _ in 0..count {
                        let more = "0123456789".repeat(100);
                        self.tell(Event::Words { part: format!("p{}", self.parts), more }).await?;
                    }
                }
                "tool" => self.tool("nova", rest, true).await?,
                "call" => self.tool("nova", rest, false).await?,
                // Send one request without waiting for it, as agents that call two tools together do.
                "alongside" => {
                    self.of_server("ping", json!({})).await?;
                    if let Some(server) = &mut self.server {
                        let (name, args) = rest.split_once(' ').unwrap_or((rest, "{}"));
                        let args: Value = serde_json::from_str(args).unwrap_or(Value::Null);
                        server.say("tools/call", json!({"name":name, "arguments":args}), true).await;
                    }
                }
                "next" if self.unanswered => {}
                "next" => lines.extend(self.log.left().lines().map(str::to_owned)),
                "use" => {
                    let (server, call) = rest.split_once(' ').unwrap_or((rest, ""));
                    self.tool(server, call, true).await?;
                }
                "servers" => self.servers().await?,
                "programs" => {
                    self.words(if self.tools.is_some() { "Programs: nova" } else { "Programs: " }).await?;
                }
                "echo" => {
                    // To the first one, which says it back to the second one, and so on.
                    let (to, back) = rest.split_once(' ').unwrap_or((rest, rest));
                    let say = json!({"to": to, "words": format!("echo {back} {to}")});
                    self.tool("nova", &format!("say {say}"), true).await?;
                }
                "deeper" => {
                    self.tool("nova", &format!("start {}", json!({"words": "deeper", "name": "Deeper"})), true).await?
                }
                "proof" => {
                    let proof = self.tools.as_ref().and_then(|t| t.env.first()).map(|(_, value)| value.clone());
                    self.words(&proof.unwrap_or_default()).await?;
                }
                "sleep" => self.rest(Some(count)).await?,
                // Until the test says so, with a file of this name. More than one has a name each.
                "hold" => {
                    let name = if rest.is_empty() { "go" } else { rest };
                    while !self.log.0.with_file_name(name).exists() {
                        self.rest(Some(20)).await?;
                    }
                }
                "later" => {
                    nova_store::AHEAD.fetch_add(count as i64 * 3_600_000, std::sync::atomic::Ordering::Relaxed);
                }
                "clock" => {
                    let minutes = rest.parse::<i64>().unwrap_or(0);
                    nova_store::AHEAD.store(minutes * 60_000, std::sync::atomic::Ordering::Relaxed);
                }
                "help" => self.help(rest).await?,
                "wait" => self.rest(None).await?,
                "answers" => {
                    let model = Some(rest.to_owned());
                    self.tell(Event::Ready { resume: Some("talk-1".into()), model }).await?;
                }
                "full" => {
                    if let Some(all) = rest.split_once(' ').and_then(|it| it.1.parse().ok()) {
                        self.all = all;
                    }
                    self.used = (self.all * rest.split(' ').next().and_then(|it| it.parse().ok()).unwrap_or(0) / 100)
                        .max(LEAST);
                    self.fill().await?;
                }
                "shorten" => {
                    if self.used == LEAST {
                        return Err(End::Ended(Why::Failed("There is too little in it.".into())));
                    }
                    self.tell(Event::Shortens(true)).await?;
                    // Less than `--quick` lets it be silent.
                    self.rest(Some(250)).await?;
                    while self.log.0.with_file_name("shortens-long").exists() {
                        self.rest(Some(20)).await?;
                    }
                    self.tell(Event::Shortens(false)).await?;
                    // What keeps it from that: the words of `fail`, or `limit` and its minutes.
                    if let Ok(why) = fs::read_to_string(self.log.0.with_file_name("shortens-not")) {
                        let Some(count) = why.strip_prefix("limit ") else { return Err(self.fails(&why).await) };
                        let until = nova_store::now() + (count.parse().unwrap_or(1.0) * 60_000.0) as i64;
                        return Err(End::Ended(Why::Limit { until: Some(until) }));
                    }
                    // One that does not look how full it is says the number of before.
                    if rest != "unseen" {
                        self.used = self.packs.map_or(self.used / 10, |it| self.all * it / 100).max(LEAST);
                    }
                    self.long = false;
                    let says =
                        if ["unseen", "late"].contains(&rest) { String::new() } else { rest.replace("\\n", "\n") };
                    self.tell(Event::Shortened(Compacted { says, ..Compacted::default() })).await?;
                    match rest {
                        "late" => {}
                        "unseen" => self.fill().await?,
                        _ => self.measured().await?,
                    }
                }
                "grows" => {
                    self.used += self.all * count as u64 / 100;
                    if self.used * 5 >= self.all * 4 {
                        lines.push_back("shorten".into());
                    }
                }
                "packs" => self.packs = Some(count),
                "measured" => self.measured().await?,
                "fail" => return Err(self.fails(rest).await),
                "refuse" => {
                    let (until, words) = rest.split_once(' ').unwrap_or((rest, ""));
                    let line = format!("refused {rest}");
                    let passes = match until {
                        "shorter" => !self.long || !self.knows,
                        "anew" => !self.knows,
                        "again" => self.log.read().lines().any(|it| it == line),
                        _ => false,
                    };
                    if !passes {
                        self.log.note(&line);
                        if words.is_empty() {
                            self.rest(None).await?;
                        }
                        return Err(self.fails(words).await);
                    }
                }
                "limit" | "costs" => {
                    // One that is about money has an hour too.
                    if step.eq_ignore_ascii_case("costs") {
                        self.tell(Event::Pays).await?;
                    }
                    let until = Some(nova_store::now() + count as i64 * 60_000);
                    return Err(End::Ended(Why::Limit { until }));
                }
                "die" => return Err(End::Died),
                "deaf" | "twice" | "wake" => {}
                _ if self.nova
                    && let Some((when, what)) = nova_model::routines::read(line) =>
                {
                    let call = json!({"what": what, "when": when.words()});
                    self.tool("nova", &format!("routine {call}"), true).await?;
                }
                _ => self.show(line).await?,
            }
        }
        self.fill().await?;
        let spent = Spent { input: Some(1200), output: Some(80), memory: Some((self.used, ALL)), ..Spent::default() };
        self.tell(Event::Spent(spent)).await
    }

    async fn measured(&self) -> Result<(), End> {
        self.tell(Event::Measured(self.used)).await?;
        self.fill().await
    }

    async fn fill(&self) -> Result<(), End> {
        // Whoever opens this talk again finds it as full.
        if self.used != LEAST {
            self.tell(Event::Ready { resume: Some(format!("talk-1 {}", self.used)), model: None }).await?;
        }
        let (tools, files) = (self.used.min(16_000) / 2, self.used / 4);
        let parts = Some(Parts { talk: self.used - tools - files, files: Some(files), tools, rules: Some(tools / 4) });
        self.tell(Event::Fill(Fill {
            used: self.used,
            all: self.all,
            parts,
            shortens_at: Some(self.all / 5 * 4),
            shortened: 0,
        }))
        .await
    }

    fn edit(&self, what: &str) -> std::io::Result<Changes> {
        let (path, words) = what.split_once(' ').unwrap_or((what, ""));
        let (path, lines) = (self.folder.join(path), words.replace("\\n", "\n"));
        let old = std::fs::read_to_string(&path).unwrap_or_default();
        let new = match (words.strip_prefix("<= "), lines.split_once(" => ")) {
            (Some(from), _) => std::fs::read_to_string(from)?,
            (_, Some((from, to))) => old.replacen(from, to, 1),
            _ => lines,
        };
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder)?;
        }
        std::fs::write(path, &new)?;
        let not_in = |a: &str, b: &str| a.lines().filter(|l| !b.lines().any(|o| o == *l)).count() as u32;
        Ok(Changes { files: 1, added: not_in(&new, &old), removed: not_in(&old, &new) })
    }

    /// What someone who just types something gets to see.
    async fn show(&mut self, said: &str) -> Result<(), End> {
        self.tell(Event::Thought { part: "thought".into(), more: "They want to see something happen.".into() }).await?;
        // Less than `--quick` lets it be silent. Just as long was a race, and on Windows it was lost twice in a row.
        self.rest(Some(300)).await?;
        for command in ["cargo check", "cargo test"] {
            self.call(command, true, 1).await?;
            self.rest(Some(400)).await?;
            self.call(command, false, 1).await?;
        }
        self.words("You said:").await?;
        for word in said.split_whitespace() {
            self.rest(Some(25)).await?;
            self.tell(Event::Words { part: format!("p{}", self.parts), more: format!(" {word}") }).await?;
        }
        Ok(())
    }

    async fn tell(&self, event: Event) -> Result<(), End> {
        self.events.send(event).await.map_err(|_| End::Died)
    }

    async fn thought(&mut self, more: &str) -> Result<(), End> {
        self.tell(Event::Thought { part: format!("thought-{}", self.thoughts), more: more.into() }).await
    }

    async fn words(&mut self, words: &str) -> Result<(), End> {
        self.parts += 1;
        self.tell(Event::Words { part: format!("p{}", self.parts), more: words.into() }).await
    }

    /// Real answers come in pieces of a few letters up to a line, 15 to 190 ms apart: the same ones every time. Others send
    /// more at once and less often.
    async fn stream(&mut self, how: &str) -> Result<(), End> {
        let mut how = how.split(' ');
        let seconds = how.next().and_then(|it| it.parse().ok()).unwrap_or(0);
        let (sends, of) = (how.next().unwrap_or_default(), how.next().unwrap_or_default());
        let (end, mut chance) = (Instant::now() + Duration::from_secs(seconds), 7u32);
        let (mut begins, again) = match of {
            "words" => ("", WORDS),
            "list" => {
                ("", "- the reader, which takes a piece as soon as it is there and never waits for a second one\n")
            }
            "code" => ("```rust\n", "    while let Ok(more) = down.try_recv() {\n        all.push(more);\n    }\n"),
            "table" => (
                "| Part | What it does | After |\n|---|---|---:|\n",
                "| reader | takes a piece as soon as it is there | 0.3 ms |\n",
            ),
            _ => ("", ANSWER),
        };
        let (mut rest, mut n, mut stopped) = ("", 0, false);
        self.words("").await?;
        while Instant::now() < end {
            chance = chance.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            let next = (chance >> 16) as usize;
            let (letters, ms) = match sends {
                "large" => (40 + next % 81, 250 + next as u64 / 128 % 351),
                "lines" => (70 + next % 50, 1000),
                "letters" => (4, 15),
                // Close together, and then nothing: so it often looks behind a line.
                "fours" => (18 + next % 23, if n % 4 == 3 { 500 } else { 16 }),
                "sixes" => (12 + next % 20, if n % 6 == 5 { 700 } else { 30 }),
                // As it is usually, with one stop.
                "once" if !stopped && Instant::now() + Duration::from_secs(seconds / 2) > end => {
                    stopped = true;
                    (20, 1000)
                }
                _ => (4 + next % 44, [15, 20, 30, 45, 60, 90, 120, 190][next / 64 % 8]),
            };
            let mut more = std::mem::take(&mut begins).to_owned();
            let whole = more.len() + letters;
            while more.len() < whole {
                rest = if rest.is_empty() { again } else { rest };
                let (some, after) = rest.split_at(rest.floor_char_boundary(whole - more.len()));
                rest = after;
                more += some;
            }
            SENT.lock().unwrap_or_else(|it| it.into_inner()).push((
                std::time::Instant::now(),
                more.chars().count(),
                format!("{sends} {of}"),
            ));
            self.tell(Event::Words { part: format!("p{}", self.parts), more }).await?;
            self.rest(Some(ms)).await?;
            n += 1;
        }
        Ok(())
    }

    /// Each time it runs something is a step of its own, and what came of it is said as the real ones say it. How long it took it
    /// does not say: it took no time at all.
    async fn call(&mut self, command: &str, runs: bool, times: u32) -> Result<(), End> {
        let (command, out) = command.split_once(" => ").unwrap_or((command, ""));
        let (command, why) = command.split_once(" ## ").unwrap_or((command, ""));
        let at = self.ran.iter().position(|it| !runs && it.1 && it.0 == command).unwrap_or(self.ran.len());
        if at == self.ran.len() {
            self.ran.push((command.into(), runs));
        }
        self.ran[at].1 = runs;
        let out = out.replace("\\n", "\n");
        let tests = out.lines().find(|line| line.contains(" passed") || line.contains(" failed"));
        let call = Call {
            tool: Tool::Run,
            target: command.into(),
            why: why.into(),
            result: if runs { String::new() } else { tests.unwrap_or("exit 0").into() },
            state: if runs { CallState::Running } else { CallState::Done },
            out,
            ..Call::default()
        };
        for _ in 0..times {
            self.tell(Event::Call { part: format!("ran-{at}"), call: call.clone() }).await?;
        }
        Ok(())
    }

    /// One that runs, in front or behind, has said more.
    async fn prints(&mut self, command: &str) -> Result<(), End> {
        let (command, more) = command.split_once(" => ").unwrap_or((command, ""));
        let more = more.replace("\\n", "\n");
        if let Some((part, it)) = self.goes_on.iter_mut().find(|it| it.1.target == command) {
            it.out = more;
            let (part, call) = (part.clone(), it.clone());
            return self.tell(Event::Call { part, call }).await;
        }
        let Some(at) = self.ran.iter().position(|it| it.1 && it.0 == command) else { return Ok(()) };
        let call =
            Call { tool: Tool::Run, target: command.into(), state: CallState::Running, out: more, ..Call::default() };
        self.tell(Event::Call { part: format!("ran-{at}"), call }).await
    }

    /// Its program ends one behind the turn by the clock, and says so to the session itself.
    async fn overtime(&mut self, rest: &str) -> Result<(), End> {
        let (minutes, command) = rest.split_once(' ').unwrap_or((rest, ""));
        let Some(at) = self.goes_on.iter().position(|it| it.1.target == command) else { return Ok(()) };
        let (part, call) = self.goes_on.remove(at);
        let after = minutes.parse::<i64>().ok().map(|it| it * 60_000);
        let result = nova_model::by_the_clock(after, "Claude Code");
        self.tell(Event::Call { part, call: Call { state: CallState::CutOff, result, took: after, ..call } }).await?;
        self.left().await
    }

    /// This command runs on behind the turn until somebody ends it.
    async fn behind(&mut self, command: &str) -> Result<(), End> {
        self.parts += 1;
        let (target, out) = command.split_once(" => ").unwrap_or((command, ""));
        let (target, out) = (target.into(), out.replace("\\n", "\n"));
        let it = Call { tool: Tool::Run, target, out, state: CallState::Running, behind: true, ..Call::default() };
        self.goes_on.push((format!("behind-{}", self.parts), it.clone()));
        self.tell(Event::Call { part: format!("behind-{}", self.parts), call: it }).await?;
        self.left().await
    }

    /// One step of a helper within its program.
    async fn help(&mut self, line: &str) -> Result<(), End> {
        let (name, step) = line.split_once(' ').unwrap_or((line, ""));
        let (step, rest) = step.split_once(' ').unwrap_or((step, ""));
        let part = format!("help-{name}");
        let tell = |event| self.tell(Event::Helper { part: part.clone(), event: Box::new(event) });
        let call = |tool, target: &str, state| Call { tool, target: target.into(), state, ..Call::default() };
        let own = |call: Call| Event::Call { part: call.target.clone(), call };
        let known = self.asked.get(name).cloned();
        match step {
            // `calls`: it is asked and has said nothing yet, so it has no page. That comes with `begins <order>`.
            "asks" | "calls" => {
                let mut parts = rest.split(" | ");
                let [kind, about, order] = [(); 3].map(|()| parts.next().unwrap_or(""));
                let order = order.replace("\\n", "\n");
                let kind = if kind == "general-purpose" { String::new() } else { kind.into() };
                let it = Call { kind, ..call(Tool::Agent, &nova_model::job(about, &order), CallState::Running) };
                self.asked.insert(name.into(), it.clone());
                self.tell(Event::Call { part: part.clone(), call: it }).await?;
                if step == "calls" {
                    return Ok(());
                }
                self.tell(Event::Helper { part, event: Box::new(Event::Began(Some(order))) }).await
            }
            "begins" => tell(Event::Began(Some(rest.into()))).await,
            "say" => tell(Event::Words { part: rest.into(), more: rest.replace("\\n", "\n") }).await,
            "run" => tell(own(call(Tool::Run, rest, CallState::Running))).await,
            "ran" => {
                let (command, out) = rest.split_once(" => ").unwrap_or((rest, ""));
                tell(own(Call { out: out.replace("\\n", "\n"), ..call(Tool::Run, command, CallState::Done) })).await
            }
            "read" => {
                tell(own(call(Tool::Read, rest, CallState::Running))).await?;
                tell(own(call(Tool::Read, rest, CallState::Done))).await
            }
            "behind" | "done" | "fail" => {
                let Some(mut it) = known else { return Ok(()) };
                match step {
                    "behind" => it.behind = true,
                    "done" => it.state = CallState::Done,
                    _ => it.state = CallState::Failed,
                }
                it.out = rest.replace("\\n", "\n");
                self.asked.insert(name.into(), it.clone());
                self.tell(Event::Call { part, call: it }).await?;
                self.left().await
            }
            _ => Ok(()),
        }
    }

    async fn left(&mut self) -> Result<(), End> {
        let helps = self.asked.values().filter(|it| it.behind && it.state == CallState::Running);
        let names: Vec<_> = self.goes_on.iter().map(|it| &it.1).chain(helps).map(|it| it.target.clone()).collect();
        self.tell(Event::Left(names.len(), names)).await
    }

    async fn stops(&mut self, part: &str) -> Result<(), End> {
        self.log.note(&format!("stop {part}"));
        // One in the turn: that goes on.
        let ran =
            part.strip_prefix("ran-").and_then(|at| self.ran.get_mut(at.parse::<usize>().ok()?)).filter(|it| it.1);
        if let Some(it) = ran {
            it.1 = false;
            let call = Call {
                tool: Tool::Run,
                target: it.0.clone(),
                state: CallState::CutOff,
                took: Some(400),
                ..Call::default()
            };
            return self.tell(Event::Call { part: part.into(), call }).await;
        }
        if let Some(it) = part
            .strip_prefix("help-")
            .and_then(|name| self.asked.get_mut(name))
            .filter(|it| it.state == CallState::Running)
        {
            it.state = CallState::CutOff;
            let call = it.clone();
            self.tell(Event::Call { part: part.into(), call }).await?;
            return self.left().await;
        }
        let Some(at) = self.goes_on.iter().position(|it| it.0 == part) else { return Ok(()) };
        let (part, call) = self.goes_on.remove(at);
        self.tell(Event::Call { part, call: Call { state: CallState::CutOff, ..call } }).await?;
        self.left().await
    }

    /// What a server answers, also when it cannot.
    async fn of_server(&mut self, method: &str, params: Value) -> Result<Value, End> {
        if self.server.is_none() {
            let Some(Ok(mut server)) = self.tools.as_ref().map(Server::start) else {
                return Ok(json!({"content": [{"text": "There are no tools"}], "isError": true}));
            };
            let hello = json!({"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "pretend", "version": "1"}});
            server.say("initialize", hello, true).await;
            server.say("notifications/initialized", json!({}), false).await;
            self.server = Some(server);
        }
        let mut id = 0;
        if let Some(server) = &mut self.server {
            server.say(method, params, true).await;
            id = server.calls;
        }
        loop {
            // It hears what it is told while it waits.
            if let Err(end) = self.hear(Some(Instant::now() + Duration::from_millis(5))).await {
                // As the real programs do when a turn is stopped.
                if let Some(server) = &mut self.server {
                    server.say("notifications/cancelled", json!({"requestId": id}), false).await;
                }
                return Err(end);
            }
            match self.server.as_mut().map(|s| s.lines.try_recv()) {
                Some(Ok(line)) if line["id"] == id => {
                    if let Some(server) = &mut self.server
                        && let Some(tools) = line["result"]["tools"].as_array()
                    {
                        server.listed = tools.iter().filter_map(|t| t["name"].as_str().map(String::from)).collect();
                    }
                    return Ok(line["result"].clone());
                }
                Some(Err(mpsc::error::TryRecvError::Disconnected)) | None => {
                    self.server = None;
                    return Ok(json!({"content": [{"text": "The tools have ended"}], "isError": true}));
                }
                Some(_) => {}
            }
        }
    }

    async fn servers(&mut self) -> Result<(), End> {
        let list = self.of_server("tools/list", json!({})).await?;
        let mut by_server = BTreeMap::new();
        for tool in list["tools"].as_array().into_iter().flatten() {
            if let Some((server, name)) = tool["name"].as_str().and_then(|s| s.split_once("__")) {
                by_server.entry(server).or_insert_with(Vec::new).push(name);
            }
        }
        let all: Vec<_> =
            by_server.into_iter().map(|(server, names)| format!("{server} ({})", names.join(", "))).collect();
        self.words(&format!("Servers: {}", all.join("; "))).await
    }

    async fn tool(&mut self, server: &str, call: &str, says: bool) -> Result<(), End> {
        let (name, given) = call.split_once(' ').unwrap_or((call, "{}"));
        let called = if server == "nova" { name.to_owned() } else { format!("{server}__{name}") };
        if called.contains("__") && self.server.as_ref().is_none_or(|s| !s.listed.contains(&called)) {
            self.of_server("tools/list", json!({})).await?;
        }
        // In the words of a routine the sign is one that means nothing.
        let given = given.replace('\u{ff04}', "$");
        let given = given.replace("$opened", &self.opened).replace("$found", &self.found);
        let given: Value = serde_json::from_str(&given).unwrap_or(Value::Null);
        self.parts += 1;
        let part = format!("tool-{}", self.parts);
        let shown = |state| Call {
            out: String::new(),
            tool: Tool::Other(format!("{server} {name}")),
            target: String::new(),
            result: String::new(),
            state,
            took: None,
            ..Call::default()
        };
        self.tell(Event::Call { part: part.clone(), call: shown(CallState::Running) }).await?;
        let came = self.of_server("tools/call", json!({"name": called, "arguments": given.clone()})).await?;
        let wrong = came["isError"] == true;
        self.tell(Event::Call { part, call: shown(if wrong { CallState::Failed } else { CallState::Done }) }).await?;
        let text = came["content"][0]["text"].as_str().unwrap_or_default();
        self.unanswered = text.starts_with("The person has not answered");
        if let Some(id) = text.strip_prefix("Opened ").and_then(|rest| rest.split(' ').next()) {
            self.opened = id.into();
        }
        if let Some(tool) = text.split("\"tool\":\"").nth(1).and_then(|rest| rest.split('"').next()) {
            self.found = tool.into();
        }
        self.log.note(&format!("tool {name}{} {text} <= {given}", if wrong { " refused" } else { "" }));
        if says { self.words(&format!("{}{text}", if wrong { "No: " } else { "" })).await } else { Ok(()) }
    }

    async fn ask(&mut self, kind: AskKind, text: &str) -> Result<(), End> {
        let key = self.asks(kind, text).await?;
        loop {
            if let Some((to, answer)) = self.hear(None).await?
                && to == key
            {
                return self.words(&format!("Heard {answer:?}")).await;
            }
        }
    }

    /// Says what it wants to know, and by which name the answer comes.
    async fn asks(&mut self, kind: AskKind, text: &str) -> Result<String, End> {
        self.parts += 1;
        let key = format!("ask-{}", self.parts);
        self.tell(Event::Ask {
            key: key.clone(),
            kind,
            text: text.into(),
            why: String::new(),
            wants: Wants::Word,
            helper: None,
            site: None,
        })
        .await?;
        Ok(key)
    }

    /// Wants to open this address in the person's own browser, as a program does that has a tool for it.
    async fn reaches(&mut self, site: &str) -> Result<(), End> {
        self.parts += 1;
        let (key, part) = (format!("ask-{}", self.parts), format!("tool-{}", self.parts));
        let tool = Tool::Other("Chrome".into());
        let call = |state, result| Call { tool: tool.clone(), target: site.into(), state, result, ..Call::default() };
        self.tell(Event::Call { part: part.clone(), call: call(CallState::Running, String::new()) }).await?;
        self.tell(Event::Ask {
            key: key.clone(),
            kind: AskKind::Permission { tool: tool.clone(), target: String::new(), always: true },
            text: "Use Chrome?".into(),
            why: "It is outside of Nova, with your own sign-ins.".into(),
            wants: Wants::Outside,
            helper: None,
            site: Some(nova_agents::Away::to(site)),
        })
        .await?;
        loop {
            let (state, result) = match self.hear(None).await? {
                Some((to, Answer::Allow | Answer::AllowAlways)) if to == key => (CallState::Done, String::new()),
                Some((to, Answer::Words(words))) if to == key => (CallState::Failed, words),
                Some((to, _)) if to == key => (CallState::Failed, "The person said no.".into()),
                _ => continue,
            };
            return self.tell(Event::Call { part, call: call(state, result) }).await;
        }
    }

    /// It calls a talk what a line `called ...` of the message says, with `called late ...` after a while.
    async fn name(&mut self, text: &str) -> Result<(), End> {
        let Some(name) = text.lines().find_map(|line| line.strip_prefix("called ")) else {
            return self.tell(Event::Named(String::new())).await;
        };
        let late = name.strip_prefix("late ");
        tokio::time::sleep(Duration::from_millis(if late.is_some() { 400 } else { 0 })).await;
        self.tell(Event::Named(late.unwrap_or(name).into())).await
    }

    async fn reads(&mut self, key: String, text: &str) -> Result<(), End> {
        self.log.note(&format!("steer {text}"));
        if self.left.contains(&key) {
            return self.tell(Event::LeftOut(key)).await;
        }
        self.tell(Event::Steered { key, taken: true }).await?;
        let says = self.log.plays(text).and_then(|it| it.strip_prefix("say ").map(str::to_owned));
        self.words(&says.unwrap_or_else(|| format!("And: {text}"))).await
    }

    /// Lets time pass (forever for `None`), but hears what it is told.
    async fn rest(&mut self, ms: Option<u64>) -> Result<(), End> {
        let until = Instant::now() + Duration::from_millis(ms.unwrap_or(u64::from(u32::MAX)));
        while Instant::now() < until {
            self.hear(Some(until)).await?;
        }
        Ok(())
    }

    async fn hear(&mut self, until: Option<Instant>) -> Result<Option<(String, Answer)>, End> {
        let far = || Instant::now() + Duration::from_secs(1 << 20);
        let Ok(told) = timeout_at(until.unwrap_or_else(far), self.told.recv()).await else { return Ok(None) };
        match told.ok_or(End::Died)? {
            Tell::Stop => {
                self.log.note("stop");
                if self.deaf { Ok(None) } else { Err(End::Ended(Why::Stopped)) }
            }
            Tell::Steer { key, .. } if self.misses => {
                self.missed.push(key);
                Ok(None)
            }
            Tell::Steer { key, text, .. } if self.between => {
                self.log.note(&format!("has {text}"));
                self.unread.push((key, text));
                Ok(None)
            }
            Tell::Steer { key, text, .. } => self.reads(key, &text).await.map(|()| None),
            Tell::ToHelper { key, .. } => self.tell(Event::Steered { key, taken: false }).await.map(|()| None),
            Tell::TakeBack { key } if self.log.0.with_file_name("leaves-out").exists() => {
                self.log.note("told to leave it out");
                self.left.push(key);
                Ok(None)
            }
            Tell::TakeBack { key } => {
                let had = self.missed.len() + self.unread.len();
                self.missed.retain(|it| *it != key);
                self.unread.retain(|it| it.0 != key);
                if self.missed.len() + self.unread.len() < had {
                    self.log.note("took it back");
                    self.tell(Event::Steered { key, taken: false }).await?;
                }
                Ok(None)
            }
            Tell::Answer { key, answer } => {
                self.log.note(&format!("answer {key} {answer:?}"));
                Ok(Some((key, answer)))
            }
            Tell::Instead { key, words } => {
                self.log.note(&format!("instead {key} {words}"));
                Ok(Some((key, Answer::Words(words))))
            }
            Tell::Say { key, text, files, .. } => {
                self.log.given(&files);
                self.waits.push((key, self.log.now(text)));
                Ok(None)
            }
            Tell::Shorten { key } => {
                self.waits.push((key, "shorten".into()));
                Ok(None)
            }
            Tell::Name(text) => self.name(&text).await.map(|()| None),
            Tell::StopCall(part) => self.stops(&part).await.map(|()| None),
            Tell::Over => Ok(None),
        }
    }
}

/// Only in memory. With a file `no-keys` in the folder it takes none, with `slow-keys` it needs a moment to forget one. With
/// `older-keys` they lie in the keychain, and what stands in that file is what the person says there: `yes` or `no`. With
/// `kept-keys` they lie in that file, and the next engine has them, too.
pub struct PretendKeys {
    pub folder: PathBuf,
    pub all: Mutex<HashMap<String, String>>,
}

impl PretendKeys {
    fn kept(&self) -> Option<HashMap<String, String>> {
        let text = std::fs::read_to_string(self.folder.join("kept-keys")).ok()?;
        Some(serde_json::from_str(&text).unwrap_or_default())
    }
}

impl Keys for PretendKeys {
    fn get(&self, of: &str) -> std::result::Result<Option<String>, String> {
        if self.folder.join("older-keys").exists() {
            return Err(nova_keys::OLDER.into());
        }
        let here = crate::lock(&self.all).get(of).cloned();
        Ok(here.or_else(|| self.kept()?.remove(of)))
    }

    fn put(&self, of: &str, value: &str) -> std::result::Result<(), String> {
        if self.folder.join("no-keys").exists() {
            return Err(NO_STORE.into());
        }
        crate::lock(&self.all).insert(of.into(), value.into());
        if let Some(mut kept) = self.kept() {
            kept.insert(of.into(), value.into());
            _ = std::fs::write(self.folder.join("kept-keys"), serde_json::to_string(&kept).unwrap_or_default());
        }
        Ok(())
    }

    fn asks(&self, of: &str) -> std::result::Result<(), String> {
        if std::fs::read_to_string(self.folder.join("older-keys")).unwrap_or_default() == "no" {
            crate::lock(&self.all).remove(of);
        }
        _ = std::fs::remove_file(self.folder.join("older-keys"));
        Ok(())
    }

    fn remove(&self, of: &str) -> std::result::Result<(), String> {
        if self.folder.join("slow-keys").exists() {
            std::thread::sleep(Duration::from_millis(600));
        }
        if self.folder.join("no-remove").exists() {
            _ = fs::write(self.folder.join("remove-failed"), "");
            return Err(NO_STORE.into());
        }
        crate::lock(&self.all).remove(of);
        Ok(())
    }
}

/// An engine inside a program of tests, on threads of its own. An aborted task goes only when somebody next looks at it, and
/// what it began on other threads later still. So the folder of a test was cleared while that wrote on in it, and stayed.
pub struct Within {
    threads: Option<tokio::runtime::Runtime>,
    ends: tokio::task::JoinHandle<Result<(), String>>,
}

impl Within {
    pub fn new(options: Options, door: Option<Box<dyn nova_link::Door>>) -> Self {
        let threads = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .expect("an engine beside the test");
        Self::on(threads, options, door)
    }

    /// On threads that the test made, so that it can keep them busy.
    pub fn on(threads: tokio::runtime::Runtime, options: Options, door: Option<Box<dyn nova_link::Door>>) -> Self {
        Self { ends: threads.spawn(crate::run_with_door(options, door)), threads: Some(threads) }
    }

    /// In the middle of whatever it does. After that nothing of it runs, and its folder is free.
    pub fn end(&mut self) {
        let Some(threads) = self.threads.take() else { return };
        self.ends.abort();
        let ends = &mut self.ends;
        // Tokio lets nobody wait on a thread of its own.
        std::thread::scope(|on| {
            on.spawn(move || {
                threads.block_on(async {
                    if !ends.is_finished() {
                        let _ = ends.await;
                    }
                    // Windows gives a pipe on which nobody has called back only while these threads still listen.
                    tokio::time::sleep(std::time::Duration::from_millis(20)).await;
                });
                threads.shutdown_timeout(std::time::Duration::from_secs(10));
            });
        });
    }

    /// How it ended by itself, when it does that within a moment.
    pub async fn over(mut self) -> Option<Result<(), String>> {
        tokio::time::timeout(std::time::Duration::from_secs(3), &mut self.ends)
            .await
            .ok()
            .map(|it| it.expect("it panicked"))
    }

    pub fn is_finished(&self) -> bool {
        self.ends.is_finished()
    }
}

impl Drop for Within {
    fn drop(&mut self) {
        self.end();
    }
}

/// As the program of a real agent leads one. Otherwise the mark of its session leads another engine on this computer up to
/// whoever holds this one, and that is ended with the work of a session of the same id: a test, by the test beside it.
#[cfg(all(test, unix))]
#[tokio::test]
async fn what_brings_the_tools_leads_a_group_of_its_own() {
    let server = Server::start(&Tools { program: "/bin/cat".into(), args: vec![], env: vec![] }).unwrap();
    let id = server._child.id().unwrap() as i32;
    // SAFETY: it takes a number and gives one.
    assert_eq!(unsafe { libc::getpgid(id) }, id);
}
