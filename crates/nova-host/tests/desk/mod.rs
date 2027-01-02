//! The real host program, and a window that keeps what a real one would.
#![allow(dead_code, clippy::unwrap_used)]

/// What the words of a message would put along in a real program: the pretend programs of the drivers have it from there.
#[path = "../../../nova-agents/tests/fake/loads.rs"]
mod loads;
pub mod puppet;

pub use loads::loads;

use nova_link::{Ear, Line, Local, Out, Road, connect};
use nova_model::*;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::{Path, PathBuf},
    process::{Child, Command},
    time::Duration,
};
use tokio::{
    sync::mpsc,
    time::{Instant, timeout},
};

pub const LONG_ENOUGH: Duration = Duration::from_secs(if cfg!(test) { 20 } else { 120 });

/// The real program with its pretend agent, on a folder of its own.
pub struct Engine {
    folder: PathBuf,
    flags: &'static [&'static str],
    host: Child,
}

impl Engine {
    pub fn start(folder: &Path) -> Self {
        Self::with(folder, false)
    }

    /// One that waits for its agent a part of a second, where a real one waits minutes.
    pub fn quick(folder: &Path) -> Self {
        Self::with(folder, true)
    }

    /// With the person's own agents. Only by hand.
    pub fn real(folder: &Path) -> Self {
        Self::by(folder, &[])
    }

    fn with(folder: &Path, quick: bool) -> Self {
        Self::by(folder, if quick { &["--pretend", "--quick"] } else { &["--pretend"] })
    }

    fn by(folder: &Path, flags: &'static [&'static str]) -> Self {
        let mut program = Command::new(place());
        if flags.contains(&"--pretend") {
            // What the person's own shell reads at its start may take seconds.
            program.env("SHELL", "/bin/sh");
        }
        Self::launch(program, folder, flags)
    }

    pub fn launch(mut program: Command, folder: &Path, flags: &'static [&'static str]) -> Self {
        let host = program.arg(folder).args(flags).spawn().unwrap();
        Self { folder: folder.into(), flags, host }
    }

    pub fn pid(&self) -> u32 {
        self.host.id()
    }

    /// Ends it the hard way, in the middle of whatever it does, and starts it again.
    pub fn kill_and_start(&mut self) {
        self.kill();
        *self = Self::by(&self.folder.clone(), self.flags);
    }

    /// It has made room and ends by itself.
    pub fn over(&mut self) -> std::process::ExitStatus {
        self.host.wait().unwrap()
    }

    pub fn start_again(&mut self) {
        *self = Self::by(&self.folder.clone(), self.flags);
    }

    pub fn kill(&mut self) {
        let _ = self.host.kill();
        self.host.wait().unwrap();
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        // With all that it started: Windows deletes no folder in which a program still stands.
        #[cfg(windows)]
        let _ = Command::new("taskkill").args(["/T", "/F", "/PID", &self.pid().to_string()]).output();
        self.kill();
    }
}

/// Behind tools/real.py `claude` leaves out what the person has in it when these lie in the folder where it works.
pub fn quiet(folder: &Path) {
    let words = std::env::var("NOVA_QUIET").expect("this runs behind tools/real.py");
    std::fs::create_dir_all(folder.join(".claude")).unwrap();
    std::fs::write(folder.join(".claude/settings.local.json"), words).unwrap();
}

/// Cargo names the program for tests only. For an example it lies beside its folder.
fn place() -> PathBuf {
    let beside = || Some(std::env::current_exe().ok()?.ancestors().nth(2)?.join("nova-host"));
    option_env!("CARGO_BIN_EXE_nova-host").map(PathBuf::from).or_else(beside).unwrap()
}

pub fn program(folder: &Path) -> Command {
    let mut host = Command::new(place());
    host.arg(folder).arg("--pretend");
    host
}

/// How many messages and answers are not in the index of the search yet.
pub fn wait_for_the_index(folder: &Path) -> i64 {
    let db = rusqlite::Connection::open(folder.join("nova.db")).unwrap();
    db.busy_timeout(Duration::from_secs(5)).unwrap();
    db.query_row("SELECT count(*) FROM words_wait", [], |r| r.get(0)).unwrap()
}

/// What the agent was told so far, a line each.
pub fn told(folder: &Path) -> Vec<String> {
    let log = std::fs::read_to_string(folder.join("pretend.log")).unwrap_or_default();
    log.lines().map(str::to_owned).collect()
}

/// How often the agent was given a message that starts like this.
pub fn times_told(folder: &Path, text: &str) -> usize {
    told(folder).iter().filter(|l| l.starts_with(&format!("say {text}"))).count()
}

/// A connection without the client: it says and reads when a test wants.
pub struct Raw {
    ear: Ear,
    line: Line,
}

impl Raw {
    pub async fn open(folder: &Path) -> Self {
        let end = Instant::now() + LONG_ENOUGH;
        loop {
            match Local::of(folder).unwrap().dial().await {
                Ok(stream) => {
                    let (ear, line, send) = nova_link::open(stream);
                    tokio::spawn(send);
                    let mut raw = Self { ear, line };
                    raw.say(&Up::Hello { protocol: PROTOCOL, window: "raw".into() });
                    // A program that the engine before was just starting still has its door for a moment, and ends the line
                    // before a word. A real window calls again then, too.
                    match timeout(LONG_ENOUGH, raw.ear.next()).await.expect("nothing came") {
                        Ok(first) => {
                            assert!(matches!(first, Down::Welcome { .. }));
                            return raw;
                        }
                        Err(e) => assert!(Instant::now() < end, "{e}"),
                    }
                }
                Err(e) => assert!(Instant::now() < end, "{e}"),
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    pub fn say(&self, up: &impl serde::Serialize) {
        self.line.send(Out::words(up).unwrap());
    }

    pub async fn hear(&mut self) -> Down {
        timeout(LONG_ENOUGH, self.ear.next()).await.expect("nothing came").expect("the line ended")
    }
}

pub struct Window {
    up: mpsc::UnboundedSender<Up>,
    down: mpsc::Receiver<Down>,
    pub things: HashMap<ThingId, Thing>,
    pub gone: HashSet<ThingId>,
    /// What agents may do, as the host said it last.
    pub rights: Option<Rights>,
    /// Rows of a kind that nobody here knows.
    pub odd: Vec<Row>,
    pub decisions: Vec<Decision>,
    pub memories: BTreeMap<MemoryId, Memory>,
    pub rules: BTreeMap<RuleId, Rule>,
    pub routines: BTreeMap<RoutineId, Routine>,
    pub errands: BTreeMap<ErrandId, Errand>,
    pub spaces: BTreeMap<WorkspaceId, Workspace>,
    pub servers: BTreeMap<ServerId, Server>,
    pub plans: BTreeMap<PlanId, plans::Plan>,
    pub drafts: BTreeMap<DraftId, Draft>,
    pub batches: BTreeMap<BatchId, Batch>,
    pub items: HashMap<ThingId, BTreeMap<u64, Item>>,
    /// The main agent, as the host names it.
    pub nova: Option<ThingId>,
    /// The computer that the host is on.
    pub on: Option<HostId>,
    /// Where one is signed in and what one signed out of, as the host said it last.
    pub signed: Signed,
    pub done: Vec<(ActId, Outcome)>,
    /// What agents want of a page here, and which of it nobody waits for any more.
    pub pages: Vec<PageAsk>,
    pub windows: Vec<WindowAsk>,
    /// The windows that are to come in front, with the question that waits for it.
    pub shows: Vec<(uuid::Uuid, LentId)>,
    pub others: Vec<Another>,
    /// What Nova does here.
    pub heres: Vec<tools::DoHere>,
    pub sets: Vec<tools::SetHere>,
    answered: HashSet<AskId>,
    /// Pages whose address an agent opened once more.
    pub again: Vec<ThingId>,
    /// What runs for sessions, as the host said it last.
    pub jobs: Vec<Job>,
    /// What waits for the person of all that came in, as the host said it last.
    pub waits: Vec<brain::Talk>,
    /// How often it said so.
    pub waits_said: usize,
    /// What changed with the programs of agents, the last at the end.
    pub renewals: Vec<Renewal>,
    pub cuts: Vec<uuid::Uuid>,
    /// Who may use a sign-in of the person's.
    pub may: Vec<(ThingId, String, SiteMay)>,
    /// Who has one without a question.
    pub freely: Vec<(ThingId, String)>,
    pub got: Vec<Got>,
    /// Why something that was asked for did not come.
    pub no: Vec<No>,
    /// Threads that could not be opened, and why.
    pub not_open: Vec<(ThingId, No)>,
    pub used: Vec<health::Used>,
    /// How often the host went away.
    pub byes: usize,
    /// So many things came from it.
    pub came: usize,
    pub starts: Vec<StartId>,
    pub grown: usize,
    pub received: Option<usize>,
    /// What came of terminals.
    pub screens: usize,
    /// What came for the talks, one line each, in its order.
    pub told: Vec<String>,
}

/// What one sees of it, without what no two runs have in common.
fn tells(item: &Item) -> String {
    let is = match &item.body {
        Body::Words { text, done } => format!("words {text:?} {done}"),
        Body::Thought { text, took } => format!("thought {text:?} {}", took.is_some()),
        Body::Call(it) => format!("call {:?} {} {:?} {}", it.tool, it.target, it.state, it.result),
        Body::Ask(it) => format!("ask {} {:?}", it.text, it.state),
        Body::Said(it) => format!("said {} {:?}", it.text, it.sent),
        Body::Ended(it) => format!("ended {:?}", it.why),
        _ => "else".into(),
    };
    format!("{} {is}", item.n)
}

impl Window {
    /// Opens a window that watches everything.
    pub fn open(folder: &Path) -> Self {
        Self::by(Local::of(folder).unwrap())
    }

    /// The one over other programs.
    pub fn small(folder: &Path) -> Self {
        Self::called(SMALL, Local::of(folder).unwrap())
    }

    pub fn by(road: impl Road) -> Self {
        Self::called("test", road)
    }

    fn called(name: &str, road: impl Road) -> Self {
        let (up, down) = connect(road, name);
        up.send(Up::Watch { since: None }).unwrap();
        Self {
            up,
            down,
            things: HashMap::new(),
            gone: HashSet::new(),
            rights: None,
            odd: vec![],
            decisions: vec![],
            memories: BTreeMap::new(),
            rules: BTreeMap::new(),
            routines: BTreeMap::new(),
            errands: BTreeMap::new(),
            spaces: BTreeMap::new(),
            servers: BTreeMap::new(),
            plans: BTreeMap::new(),
            drafts: BTreeMap::new(),
            batches: BTreeMap::new(),
            items: HashMap::new(),
            done: vec![],
            pages: vec![],
            windows: vec![],
            shows: vec![],
            others: vec![],
            heres: vec![],
            sets: vec![],
            answered: HashSet::new(),
            again: vec![],
            jobs: vec![],
            waits: vec![],
            waits_said: 0,
            renewals: vec![],
            cuts: vec![],
            may: vec![],
            freely: vec![],
            got: vec![],
            no: vec![],
            not_open: vec![],
            used: vec![],
            byes: 0,
            came: 0,
            starts: vec![],
            nova: None,
            on: None,
            signed: Signed::default(),
            grown: 0,
            received: None,
            screens: 0,
            told: vec![],
        }
    }

    /// This answer on the card as it stands here now.
    pub fn press(&self, id: DecisionId, choice: u32) -> Act {
        self.decisions.iter().find(|it| it.id == id).and_then(|it| it.press(choice)).unwrap()
    }

    pub fn send(&self, up: Up) {
        self.up.send(up).unwrap();
    }

    fn take(&mut self, down: Down) {
        self.came += 1;
        if let Some(bytes) = &mut self.received {
            *bytes += 4 + serde_json::to_vec(&down).unwrap().len();
        }
        match down {
            Down::Welcome { start, nova, host, .. } => {
                self.starts.push(start);
                self.nova = Some(nova);
                self.on = Some(host.id);
            }
            Down::Signed(it) => self.signed = it,
            Down::Rows { rows, anew, .. } => {
                if anew {
                    self.things.clear();
                    self.memories.clear();
                    self.rules.clear();
                    self.routines.clear();
                    self.errands.clear();
                    self.servers.clear();
                    self.plans.clear();
                    self.drafts.clear();
                    self.batches.clear();
                    self.gone.clear();
                }
                for row in rows {
                    match row {
                        Row::Thing(thing) => {
                            let old = self.things.insert(thing.id, thing.clone());
                            if let Some(old) = old.filter(|old| old.rev > thing.rev) {
                                panic!("a row went back in time, from {old:?} to {thing:?}");
                            }
                        }
                        Row::Room(_) => {}
                        Row::Gone(Gone::Thing(thing)) => {
                            self.batches.remove(&BatchId(thing.0));
                            self.things.remove(&thing);
                            self.gone.insert(thing);
                        }
                        Row::Decision(decision) => {
                            self.decisions.retain(|d| d.id != decision.id);
                            self.decisions.push(decision);
                        }
                        Row::Unknown(_) => self.odd.push(row),
                        Row::Memory(memory) if memory.gone() => drop(self.memories.remove(&memory.id)),
                        Row::Memory(memory) => drop(self.memories.insert(memory.id, memory)),
                        Row::Gone(Gone::Memory(id)) => drop(self.memories.remove(&id)),
                        Row::Routine(it) => drop(self.routines.insert(it.id, it)),
                        Row::Errand(it) => drop(self.errands.insert(it.id, it)),
                        Row::Workspace(it) => drop(self.spaces.insert(it.id, it)),
                        Row::Server(it) => drop(self.servers.insert(it.id, it)),
                        Row::Gone(Gone::Server(id)) => drop(self.servers.remove(&id)),
                        Row::Gone(Gone::Errand(id)) => drop(self.errands.remove(&id)),
                        Row::Plan(it) => {
                            let old = self.plans.insert(it.id, it.clone());
                            assert!(old.is_none_or(|old| old.rev <= it.rev), "a plan went back in time");
                        }
                        Row::Gone(Gone::Plan(id)) => drop(self.plans.remove(&id)),
                        Row::Draft(it) => drop(self.drafts.insert(it.id, it)),
                        Row::Gone(Gone::Draft(id)) => drop(self.drafts.remove(&id)),
                        Row::Batch(it) => drop(self.batches.insert(it.id, it)),
                        Row::Gone(Gone::Routine(id)) => drop(self.routines.remove(&id)),
                        Row::Rule(rule) => drop(self.rules.insert(rule.id, rule)),
                        Row::Gone(Gone::Rule(id)) => drop(self.rules.remove(&id)),
                    }
                }
            }
            Down::Items { thing, items, anew, .. } => {
                assert!(items.is_empty() || !self.gone.contains(&thing), "an item for a session that is gone");
                let all = self.items.entry(thing).or_default();
                if anew {
                    all.clear();
                }
                for item in items {
                    self.told.push(tells(&item));
                    let old = all.insert(item.n, item.clone());
                    assert!(old.is_none_or(|o| o.id == item.id), "an item lost its place");
                }
            }
            Down::Grow { thing, item, at, text } => {
                let all = self.items.get_mut(&thing).expect("words for a session that is not open");
                let item = all.values_mut().find(|i| i.id == item).expect("words for an item that never came");
                let (Body::Words { text: old, .. } | Body::Thought { text: old, .. }) = &mut item.body else {
                    panic!("words for something without words")
                };
                assert_eq!(old.len() as u64, at, "words that do not fit");
                self.told.push(format!("{} goes on {text:?}", item.n));
                old.push_str(&text);
                self.grown += 1;
            }
            Down::Done { id, outcome } => self.done.push((id, outcome)),
            Down::Got { got: Ok(got), .. } => self.got.push(got),
            Down::Got { got: Err(no), .. } => self.no.push(no),
            Down::NotOpen { thing, no } => self.not_open.push((thing, no)),
            Down::Bye { .. } => self.byes += 1,
            Down::Terminal { .. } => self.screens += 1,
            Down::Rights(it) => self.rights = Some(it),
            Down::Plans(it) => self.used = it,
            Down::ComesNewest
            | Down::Swaps
            | Down::Clock(_)
            | Down::Devices(_)
            | Down::Door(_)
            | Down::Busy(_)
            | Down::Passwords(_)
            | Down::Does { .. } => {}
            Down::Jobs(it) => self.jobs = it,
            Down::Renewal(it) => self.renewals.push(it),
            Down::Waits(it) => (self.waits, self.waits_said) = (it, self.waits_said + 1),
            Down::Page(ask) => self.pages.push(ask),
            Down::Window(ask) => self.windows.push(ask),
            Down::ShowLent { id, lent } => self.shows.push((id, lent)),
            Down::Another(it) => self.others.push(it),
            Down::Here(it) => self.heres.push(it),
            Down::Again { page } => self.again.push(page),
            Down::SetHere(it) => self.sets.push(it),
            Down::PageCut { id } => self.cuts.push(id),
            Down::Freely(it) => self.freely = it,
            Down::PageMay { by, site, may, everywhere } => {
                self.may.push((by, site, if everywhere { SiteMay::Everywhere } else { may }))
            }
        }
    }

    /// Answers all that a window or the person is asked, as far as one without a screen can: so no tool of an agent waits in
    /// vain, and none goes to look for its answer elsewhere. A test holds it against the list of tools. Gives what was drawn.
    pub fn answers(&mut self) -> Vec<serde_json::Value> {
        let mut drawn = vec![];
        for ask in std::mem::take(&mut self.pages) {
            let file = self.things.get(&ask.page).and_then(|it| it.kind.file());
            let steps = match &ask.want {
                PageWant::Run { program, .. } => serde_json::from_str::<serde_json::Value>(program).ok(),
                PageWant::Look => None,
            };
            let text = match (steps.filter(|it| it["do"].is_array()), &file) {
                (Some(steps), Some(file)) => {
                    let shape = r#"{"stencil": 3, "snapshot": {"format": 1, "shapes": [{"id": "aaaa111122223333"}]}}"#;
                    std::fs::write(file, shape).unwrap();
                    drawn.push(steps);
                    "Done.".to_owned()
                }
                (_, Some(file)) => std::fs::read_to_string(file).unwrap_or_default(),
                _ => "This page is empty.".into(),
            };
            self.send(Up::Paged { id: ask.id, answer: PageAnswer { ok: true, text, ..PageAnswer::default() } });
        }
        let says = |id, text: &str| {
            let answer = PageAnswer { ok: true, text: text.into(), ..PageAnswer::default() };
            self.up.send(Up::Paged { id, answer }).ok();
        };
        std::mem::take(&mut self.windows).iter().for_each(|it| says(it.id, "This window is empty."));
        std::mem::take(&mut self.heres).iter().for_each(|it| says(it.id, "Done."));
        // As a window lists them.
        let all = "may: Agent permissions = Bypass (Ask before commands, Auto, Bypass)\nframe: Theme = Night (Dusk, Night, Black, Ultra black)";
        for it in std::mem::take(&mut self.sets) {
            let (Some("frame"), Some(to)) = (it.key.as_deref(), &it.to) else {
                says(it.id, all);
                continue;
            };
            let set = tools::Set {
                key: "frame".into(),
                was: "night".into(),
                now: "black".into(),
                asks: false,
                name: to.clone(),
            };
            let answer = PageAnswer { ok: true, text: "Done.".into(), set: Some(set), ..PageAnswer::default() };
            self.up.send(Up::Paged { id: it.id, answer }).ok();
        }
        let open = |it: &Item| match &it.body {
            Body::Ask(ask) if ask.state == AskState::Open => Some((ask.id, ask.kind.clone())),
            _ => None,
        };
        let asks: Vec<_> = self.items.values().flat_map(|it| it.values()).filter_map(open).collect();
        for (ask, kind) in asks.into_iter().filter(|it| !self.answered.contains(&it.0)).collect::<Vec<_>>() {
            let answer = match kind {
                AskKind::Permission { .. } => Answer::Deny,
                AskKind::Choice { options, .. } if options.is_empty() => Answer::Words("Yes".into()),
                AskKind::Choice { .. } => Answer::Picked(vec![0]),
            };
            self.answered.insert(ask);
            self.send(Up::Do(Do { id: ActId::new(), act: Act::Answer { ask, answer } }));
        }
        drawn
    }

    /// Closes the window, and waits for what was said to arrive.
    pub async fn close(self) -> Vec<Down> {
        let Self { up, mut down, .. } = self;
        drop(up);
        let mut last = vec![];
        while let Some(down) = down.recv().await {
            last.push(down);
        }
        last
    }

    /// Takes what comes until this is so. It may be about something that no news tells of, say a file: so it looks again.
    pub async fn until(&mut self, what: &str, is: impl Fn(&Self) -> bool) {
        // A busy computer is slow, but it goes on: only when nothing new comes for so long will it never come.
        let (mut quiet, last) = (Instant::now() + LONG_ENOUGH, Instant::now() + 6 * LONG_ENOUGH);
        while !is(self) {
            match timeout(Duration::from_millis(20), self.down.recv()).await {
                Ok(Some(down)) if Instant::now() < last => {
                    self.take(down);
                    quiet = Instant::now() + LONG_ENOUGH;
                }
                Ok(None) => panic!("the link ended before: {what}"),
                Err(_) if Instant::now() < quiet.min(last) => {}
                _ => panic!(
                    "never came: {what}\n{:#?}\n{:#?}\n{:#?}\n{:#?}",
                    self.things, self.items, self.servers, self.decisions
                ),
            }
        }
    }

    /// Takes what comes for a while.
    pub async fn wait(&mut self, ms: u64) {
        let end = Instant::now() + Duration::from_millis(ms);
        while let Ok(Some(down)) = timeout(end.saturating_duration_since(Instant::now()), self.down.recv()).await {
            self.take(down);
        }
    }

    pub async fn act_as(&mut self, id: ActId, act: Act) -> Outcome {
        let before = self.done.len();
        self.send(Up::Do(Do { id, act }));
        self.until("an answer to an act", |w| w.done[before..].iter().any(|(d, _)| *d == id)).await;
        self.done[before..].iter().find(|(d, _)| *d == id).unwrap().1.clone()
    }

    pub async fn act(&mut self, act: Act) -> Outcome {
        self.act_as(ActId::new(), act).await
    }

    pub async fn ok(&mut self, act: Act) {
        assert_eq!(self.act(act.clone()).await, Outcome::Ok, "{act:?}");
    }

    pub async fn no(&mut self, act: Act) -> NoCode {
        match self.act(act.clone()).await {
            Outcome::No(no) => no.code,
            Outcome::Ok => panic!("should be refused: {act:?}"),
        }
    }

    /// A new thread, open in this window.
    pub async fn thread(&mut self) -> ThingId {
        self.thread_with(pick("fine")).await
    }

    pub async fn thread_with(&mut self, pick: Pick) -> ThingId {
        let id = self.make(Kind::Thread { pick: Some(pick) }).await;
        self.look_at(id).await;
        id
    }

    pub async fn workspace(&mut self) -> WorkspaceId {
        let id = WorkspaceId::new();
        self.ok(Act::MakeWorkspace { id, name: "Work".into(), folder: None }).await;
        id
    }

    /// Something new in a workspace of its own.
    pub async fn make(&mut self, kind: Kind) -> ThingId {
        let (workspace, id) = (self.workspace().await, ThingId::new());
        self.ok(Act::Make { id, workspace, kind, name: None }).await;
        id
    }

    /// Opens a thread and waits until it is there.
    pub async fn look_at(&mut self, thing: ThingId) {
        self.send(Up::Open { thing, since: None, last: 100 });
        self.until("an open session", |w| w.items.contains_key(&thing)).await;
    }

    pub async fn say(&mut self, thing: ThingId, text: &str) -> ItemId {
        let (item, act) = say(thing, text);
        self.ok(act).await;
        item
    }

    /// To another agent than the one before.
    /// What waits for the limit of its plan, and the person sends it all the same.
    pub async fn say_by_hand(&mut self, thing: ThingId, text: &str) -> ItemId {
        let item = self.say(thing, text).await;
        self.until("it waits for its plan", |w| w.thing(thing).waits).await;
        self.ok(Act::SendNow { item }).await;
        item
    }

    pub async fn say_to(&mut self, thing: ThingId, text: &str, agent: &str) -> ItemId {
        let (item, mut act) = say(thing, text);
        if let Act::Say { pick, .. } = &mut act {
            *pick = Some(puppet::pick_of(agent));
        }
        self.ok(act).await;
        item
    }

    pub fn thing(&self, thing: ThingId) -> &Thing {
        &self.things[&thing]
    }

    pub fn all(&self, thing: ThingId) -> impl Iterator<Item = &Item> {
        self.items.get(&thing).into_iter().flat_map(|all| all.values())
    }

    pub fn sent(&self, item: ItemId) -> Option<Sent> {
        let item = self.items.values().flat_map(|all| all.values()).find(|i| i.id == item)?;
        Some(self.sent_of(item).expect("not a message"))
    }

    pub fn sent_of(&self, item: &Item) -> Option<Sent> {
        if let Body::Said(said) = &item.body { Some(said.sent) } else { None }
    }

    /// Everything the agent said, a line for each stretch.
    pub fn words(&self, thing: ThingId) -> Vec<&str> {
        self.all(thing)
            .filter_map(|i| if let Body::Words { text, .. } = &i.body { Some(&**text) } else { None })
            .collect()
    }

    /// How each turn ended.
    pub fn ends(&self, thing: ThingId) -> Vec<Why> {
        let why = |i: &Item| if let Body::Ended(ended) = &i.body { Some(ended.why.clone()) } else { None };
        self.all(thing).filter_map(why).collect()
    }

    /// What Nova itself said.
    pub fn notes(&self, thing: ThingId) -> Vec<&str> {
        let says = self.all(thing).filter_map(|i| match &i.body {
            Body::Note(text) => Some(&**text),
            Body::Compacted(_) => Some(nova_model::SHORTENED),
            _ => None,
        });
        says.collect()
    }

    pub fn asks(&self, thing: ThingId) -> Vec<&Ask> {
        self.all(thing).filter_map(|i| if let Body::Ask(ask) = &i.body { Some(ask) } else { None }).collect()
    }

    pub async fn ended(&mut self, thing: ThingId, times: usize) {
        self.until("the end of a turn", |w| w.ends(thing).len() == times && !w.busy(thing)).await;
    }

    pub fn busy(&self, thing: ThingId) -> bool {
        matches!(self.thing(thing).mark, Mark::Working { .. } | Mark::Asks)
    }

    /// Nothing in a thread that is over may look as if it still went on.
    pub fn assert_closed(&self, thing: ThingId) {
        for item in self.all(thing) {
            let open = match &item.body {
                Body::Said(said) => matches!(said.sent, Sent::Waiting | Sent::Starting),
                Body::Words { done, .. } => !done,
                Body::Thought { took, .. } => took.is_none(),
                Body::Call(call) => call.state == CallState::Running,
                Body::Ask(ask) => ask.state == AskState::Open,
                Body::Did(_)
                | Body::Plan(_)
                | Body::Ended(_)
                | Body::Note(_)
                | Body::Compacted(_)
                | Body::Shared(_)
                | Body::Speaks(_)
                | Body::Unknown(_) => false,
                Body::Showed(it) => !it.urls.is_empty(),
            };
            assert!(!open, "still open: {item:?}");
        }
    }
}

pub fn pick(model: &str) -> Pick {
    Pick { agent: "pretend".into(), model: Some(model.into()), effort: None }
}

pub fn say(thing: ThingId, text: &str) -> (ItemId, Act) {
    let item = ItemId::new();
    (
        item,
        Act::Say {
            thing,
            item,
            text: text.into(),
            files: vec![],
            pick: None,
            how: How::Next,
            chosen: vec![],
            by_hand: vec![],
        },
    )
}

pub fn say_now(thing: ThingId, text: &str) -> (ItemId, Act) {
    let item = ItemId::new();
    (
        item,
        Act::Say {
            thing,
            item,
            text: text.into(),
            files: vec![],
            pick: None,
            how: How::Now,
            chosen: vec![],
            by_hand: vec![],
        },
    )
}
