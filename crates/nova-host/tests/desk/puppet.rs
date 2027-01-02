//! A host in this process, with agents that the test moves by hand.

use super::LONG_ENOUGH;
use nova_agents::{Agent, Event, Help, Later, Session, Start, Tell};
use nova_host::{Limits, Options, Within};
use nova_model::*;
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering::SeqCst},
    },
    time::Duration,
};
use tokio::{
    sync::mpsc,
    time::{sleep, timeout},
};

/// One program that was started. The test is the program.
pub struct Program {
    pub about: String,
    /// What it proves itself with when it uses Nova's own tools.
    pub proof: String,
    /// What the host says about it to the program of those tools.
    pub who: Vec<String>,
    pub resume: Option<String>,
    pub told: mpsc::Receiver<Tell>,
    pub events: mpsc::Sender<Event>,
}

impl Program {
    pub async fn tell(&self, event: Event) {
        let _ = self.events.send(event).await;
    }

    /// What it would call the talk is asked beside all else, and it gives no names.
    pub async fn hear(&mut self) -> Tell {
        loop {
            let told =
                timeout(LONG_ENOUGH, self.told.recv()).await.expect("it was told nothing").expect("it was let go");
            if !matches!(told, Tell::Name(_)) {
                return told;
            }
        }
    }

    /// It was ended.
    pub async fn gone(&mut self) {
        loop {
            match timeout(LONG_ENOUGH, self.told.recv()).await.expect("it still runs") {
                None => return,
                Some(Tell::Name(_)) => {}
                told => panic!("it was told {told:?}"),
            }
        }
    }

    pub fn is_gone(&self) -> bool {
        self.told.is_closed()
    }

    pub async fn words(&self, part: &str, more: &str) {
        self.tell(Event::Words { part: part.into(), more: more.into() }).await;
    }

    /// Takes the next message and begins. Gives its key.
    pub async fn begin(&mut self) -> String {
        let told = self.hear().await;
        let Tell::Say { key, .. } = told else { panic!("not a message: {told:?}") };
        self.tell(Event::Began(Some(key.clone()))).await;
        key
    }

    /// It ends, and its engine knows: what is said from now on is for a new one.
    pub async fn leaves(self) {
        self.tell(Event::Gone(Why::Done)).await;
        self.events.closed().await;
    }

    pub async fn end(&self, key: String, why: Why) {
        self.tell(Event::Ended(Some(key), why)).await;
    }

    /// Takes the next message, answers it with these words and ends the turn.
    pub async fn answer(&mut self, words: &str) {
        let key = self.begin().await;
        self.words(&key, words).await;
        self.end(key, Why::Done).await;
    }
}

pub struct Puppet {
    name: &'static str,
    /// It cannot start.
    pub broken: AtomicBool,
    /// It cannot open an old talk, and begins a new one gladly.
    pub lost: AtomicBool,
    /// The result of the next and following looks, when the test changes it between prompts.
    pub info: Mutex<Option<AgentInfo>>,
    /// How long it takes to say what it can do.
    look: Duration,
    pub looking: tokio::sync::Notify,
    pub answer: tokio::sync::Mutex<()>,
    /// How long it takes to start, in ms; how many start now, and how many did at most.
    pub slow: AtomicU64,
    pub starts: AtomicU64,
    pub most: AtomicU64,
    /// One that is started and gets no message is in its history all the same.
    pub leaves_a_trace: AtomicBool,
    /// It says what it left running.
    says_left: bool,
    /// What it was asked beside every talk, and what it says to that. Nothing: it cannot be asked.
    pub thinks: Mutex<Vec<String>>,
    pub says: Mutex<Option<String>>,
    /// What is used of its plan, which it says only when it is asked. So often it was, and while the test holds `plan_waits` its
    /// answer, which is made up by then, is on its way.
    pub plan: Mutex<Option<health::Used>>,
    pub plan_asked: AtomicU64,
    pub plan_waits: tokio::sync::Mutex<()>,
    pub who: Mutex<Option<health::Who>>,
    /// What it says when it is there that the copy of a session is called. Nothing: it knows that later, as some do.
    pub copies: Mutex<Option<String>>,
    /// So often it was asked who that is. While the test holds the lock that is in here then, that answer is on its way. Another
    /// lock in its place lets those come that are asked later.
    pub who_asked: AtomicU64,
    pub who_waits: Mutex<Arc<tokio::sync::Mutex<()>>>,
    /// The command that signs somebody in to it, as Nova types it. Nothing: it has none.
    pub sign_in: Mutex<Option<String>>,
    /// Nobody is signed in to it, as its program says when it is looked at.
    pub out: AtomicBool,
    /// Whose logs say what was used in it. Nothing: nobody writes that down.
    pub logs: Mutex<Option<Arc<dyn Agent>>>,
    started: mpsc::UnboundedSender<Program>,
}

pub struct Programs(mpsc::UnboundedReceiver<Program>);

impl Programs {
    pub async fn next(&mut self) -> Program {
        timeout(LONG_ENOUGH, self.0.recv()).await.expect("no program was started").unwrap()
    }

    /// One that was started and not looked at yet.
    pub fn came(&mut self) -> Option<Program> {
        self.0.try_recv().ok()
    }

    /// No other one was started.
    pub fn none(&mut self) -> bool {
        self.0.try_recv().is_err()
    }
}

impl Puppet {
    pub fn new(name: &'static str, look: Duration) -> (Arc<Self>, Programs) {
        Self::with(name, look, true)
    }

    pub fn with(name: &'static str, look: Duration, says_left: bool) -> (Arc<Self>, Programs) {
        let (started, programs) = mpsc::unbounded_channel();
        let (broken, lost, slow, starts, most, leaves_a_trace) = Default::default();
        let (thinks, says, plan, plan_asked, plan_waits, who, out, copies) = Default::default();
        let (who_asked, who_waits, sign_in) = Default::default();
        let new = Self {
            name,
            broken,
            lost,
            info: Mutex::default(),
            look,
            looking: Default::default(),
            answer: Default::default(),
            slow,
            starts,
            most,
            leaves_a_trace,
            says_left,
            thinks,
            says,
            plan,
            plan_asked,
            plan_waits,
            who,
            copies,
            who_asked,
            who_waits,
            sign_in,
            out,
            logs: Mutex::default(),
            started,
        };
        (Arc::new(new), Programs(programs))
    }
}

impl Agent for Puppet {
    fn name(&self) -> &str {
        self.name
    }

    fn hears_anew(&self) -> bool {
        // One with this name was told all of it once, as some programs are.
        self.name != "goes on"
    }

    fn logs(&self, home: &Path) -> Option<nova_agents::Logs> {
        self.logs.lock().unwrap().as_ref()?.logs(home)
    }

    fn forks(&self) -> bool {
        // One with this name can only be told what was said.
        self.name != "tells"
    }

    fn keeps_start(&self) -> bool {
        self.name == "keeps"
    }

    fn says_what_it_left(&self) -> bool {
        self.says_left
    }

    fn says_its_commands(&self) -> bool {
        self.says_left && self.name != "helpers only"
    }

    fn keeps_to_the_folder(&self) -> bool {
        true
    }

    fn holds(&self, _: Rights) -> bool {
        true
    }

    fn waits_unseen(&self) -> bool {
        !self.leaves_a_trace.load(SeqCst)
    }

    fn opens_without_sign_in(&self) -> bool {
        self.name == "opencode"
    }

    fn efforts_one_at_a_time(&self) -> bool {
        self.name == "opencode"
    }

    fn look(&self) -> Later<'_, AgentInfo> {
        Box::pin(async {
            self.looking.notify_one();
            let _answer = self.answer.lock().await;
            sleep(self.look).await;
            let can = Can {
                steer: true,
                // Not every program can. The one with this name shows how it is then.
                take_back: self.name != "keeps",
                // One helper of its own hears the person itself.
                tells_helper: self.name == "tells",
                resume: true,
                ask: true,
                plan: true,
                pictures: false,
                ..Can::default()
            };
            if let Some(info) = self.info.lock().unwrap().clone() {
                return AgentInfo { can, ..info };
            }
            let (name, label) = (self.name.into(), self.name.into());
            AgentInfo {
                name,
                label,
                version: None,
                signed_in: Some(!self.out.load(SeqCst)),
                models: vec![],
                can,
                says_who: false,
                sign_in: String::new(),
                ..AgentInfo::default()
            }
        })
    }

    fn plan(&self) -> Later<'_, Option<health::Used>> {
        Box::pin(async {
            let said = self.plan.lock().unwrap().clone();
            self.plan_asked.fetch_add(1, SeqCst);
            drop(self.plan_waits.lock().await);
            said
        })
    }

    fn who(&self, _: nova_agents::Key) -> Later<'_, Option<health::Who>> {
        Box::pin(async {
            let (who, waits) = (*self.who.lock().unwrap(), self.who_waits.lock().unwrap().clone());
            self.who_asked.fetch_add(1, SeqCst);
            drop(waits.lock().await);
            who
        })
    }

    fn help(&self) -> Help {
        Help { sign_in: self.sign_in.lock().unwrap().clone(), ..Help::default() }
    }

    fn plan_after(&self) -> bool {
        self.plan.lock().unwrap().is_some()
    }

    fn think(&self, question: String) -> Later<'_, Option<String>> {
        self.thinks.lock().unwrap().push(question);
        Box::pin(async {
            self.most.fetch_max(self.starts.fetch_add(1, SeqCst) + 1, SeqCst);
            sleep(Duration::from_millis(self.slow.load(SeqCst))).await;
            self.starts.fetch_sub(1, SeqCst);
            self.says.lock().unwrap().clone()
        })
    }

    fn start(&self, start: Start) -> Later<'_, Session> {
        Box::pin(async move {
            self.most.fetch_max(self.starts.fetch_add(1, SeqCst) + 1, SeqCst);
            sleep(Duration::from_millis(self.slow.load(SeqCst))).await;
            self.starts.fetch_sub(1, SeqCst);
            let (tell, told) = mpsc::channel(8);
            let (events, heard) = mpsc::channel(64);
            if self.broken.load(SeqCst) {
                let _ = events.send(Event::Gone(Why::Failed("Not signed in.".into()))).await;
            } else if self.lost.load(SeqCst) && start.resume.is_some() {
                let why = format!("{} no longer has this session.", self.name);
                let _ = events.send(Event::Gone(Why::Failed(why))).await;
            } else {
                let copies = start.resume.clone().filter(|it| nova_agents::original(it).is_some());
                let copies = copies.map(|it| self.copies.lock().unwrap().clone().unwrap_or(it));
                let talk = copies.unwrap_or_else(|| format!("{}-talk", self.name));
                let _ = events.send(Event::Ready { resume: Some(talk), model: None }).await;
                let who = start.tools.as_ref().map(|it| it.args.iter().skip(1).cloned().collect()).unwrap_or_default();
                let proof =
                    start.tools.and_then(|it| it.env.into_iter().next()).map(|(_, proof)| proof).unwrap_or_default();
                let _ =
                    self.started.send(Program { about: start.about, proof, who, resume: start.resume, told, events });
            }
            Session { tell, events: heard, straight: Default::default() }
        })
    }
}

/// To drop it ends it at once, in the middle of whatever it does.
pub struct Here(Within);

impl Here {
    pub fn start(folder: &Path, agents: &[&Arc<Puppet>]) -> Self {
        let ms = Duration::from_millis;
        Self::with(
            folder,
            agents,
            Limits {
                start: ms(3_000),
                stop: ms(500),
                quiet: ms(60_000),
                idle: ms(60_000),
                hold: ms(60_000),
                page: ms(60_000),
                // A test moves the clock as a computer that slept: that is found out within this.
                tick: ms(1_000),
                ..Limits::default()
            },
        )
    }

    pub fn with(folder: &Path, agents: &[&Arc<Puppet>], limits: Limits) -> Self {
        Self::by(folder, agents, limits, None)
    }

    /// Its agents may use Nova's own tools.
    pub fn tools(folder: &Path, agents: &[&Arc<Puppet>]) -> Self {
        Self::by(folder, agents, Limits::default(), Some(("nova".into(), vec!["mcp".into()])))
    }

    pub fn by(folder: &Path, agents: &[&Arc<Puppet>], limits: Limits, tools: Option<(PathBuf, Vec<String>)>) -> Self {
        let agents = agents.iter().map(|a| (*a).clone() as Arc<dyn Agent>).collect();
        let options =
            Options { folder: folder.into(), name: "Here".into(), agents, limits, tools, outside: vec![], keys: None };
        Self(Within::new(options, None))
    }

    /// Why it did not start.
    pub async fn why(self) -> Option<String> {
        self.0.over().await.map(|it| it.unwrap_err())
    }
}

pub fn pick_of(agent: &str) -> Pick {
    Pick { agent: agent.into(), model: None, effort: None }
}
