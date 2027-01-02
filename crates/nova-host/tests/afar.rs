//! Two engines, each with its own folder, and the line between them. What an agent on one of them has on the other is seen
//! here from both sides.
#![allow(clippy::unwrap_used)]

use crate::house::{self, LONG_ENOUGH, Seat, say};
use nova_host::{Limits, Options, Pretend, Within};
use nova_link::{Accepted, Computer, Door, Later, Outside, Road, Stream, Way};
use nova_model::{
    changes::{AskChanges, Span},
    *,
};
use serde_json::json;
use std::{
    collections::BTreeMap,
    io,
    path::Path,
    process::Command,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst},
    },
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    sync::{mpsc, watch},
    time::timeout,
};

/// What of these computers meets the other pieces of Nova.
mod carries;
mod elsewhere;
mod folders;
mod goes_on;
mod line_ends;
mod models;
mod passwords;
mod people;
mod programs;
mod ran;
mod services;
mod sources;
mod waits;
mod waits_for_room;

/// The way from the first computer to the second. It can be cut, and mended.
struct Wire {
    door: Mutex<Option<mpsc::Sender<Accepted>>>,
    up: AtomicBool,
    paired: AtomicBool,
    cuts: watch::Sender<u32>,
    dialed: AtomicUsize,
    /// So many milliseconds until the second one hears that it is called.
    slow: AtomicUsize,
    /// The second one has a Nova that knows nothing of this: it hangs up.
    old: AtomicBool,
    /// Or it knows all but this word.
    knows_no: Mutex<Option<&'static str>>,
    /// That the second one did an order is lost on the way.
    no_done: AtomicBool,
    /// After so many more things with their files the second one is away. Zero: it stays.
    files_left: AtomicUsize,
    /// What the second one says once it has put something in its place is lost, and it is away then.
    put_lost: AtomicBool,
    /// A third computer, set up from a copy of the second one, so it says that it is that one.
    twin: Mutex<Option<serde_json::Value>>,
    /// What went to it after its first words.
    to_twin: Mutex<Vec<String>>,
    /// It is paired and answers nobody.
    twin_sleeps: AtomicBool,
    twin_dialed: AtomicUsize,
    /// Nobody knows whether the second one is away, or its line only broke.
    unsure: AtomicBool,
    /// The second one has the first one among its computers too, and this is the door of that one.
    both: AtomicBool,
    first: Mutex<Option<mpsc::Sender<Accepted>>>,
    /// That a whole session is its own now never gets to the second one (1), or what it answers is lost (2).
    yours: AtomicUsize,
    /// All that went over it between the first two, in both directions.
    heard: Mutex<Vec<u8>>,
}

impl Wire {
    fn cut(&self) {
        self.up.store(false, SeqCst);
        self.cuts.send_modify(|it| *it += 1);
    }

    fn mend(&self) {
        self.up.store(true, SeqCst);
    }

    /// Only what goes over it now breaks. The next call gets through.
    fn hiccup(&self) {
        self.cuts.send_modify(|it| *it += 1);
    }
}

struct Way2(Arc<Wire>);

impl Road for Way2 {
    fn gone(&self) -> Later<'_, ()> {
        Box::pin(async {
            // A Nova that ends says goodbye, and then that is certain too.
            let there = || self.0.up.load(SeqCst) && self.0.door.lock().unwrap().is_some();
            while self.0.unsure.load(SeqCst) || there() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
    }

    fn dial(&self) -> Later<'_, io::Result<Box<dyn Stream>>> {
        Box::pin(async {
            let away = || io::Error::from(io::ErrorKind::NotConnected);
            if !self.0.up.load(SeqCst) {
                return Err(away());
            }
            self.0.dialed.fetch_add(1, SeqCst);
            tokio::time::sleep(Duration::from_millis(self.0.slow.load(SeqCst) as u64)).await;
            let door = self.0.door.lock().unwrap().clone().ok_or_else(away)?;
            let (near, near_end) = tokio::io::duplex(1 << 16);
            if self.0.old.load(SeqCst) {
                tokio::spawn(async move {
                    let mut it = near_end;
                    let _ = it.read(&mut [0; 4096]).await;
                });
                return Ok(Box::new(near) as Box<dyn Stream>);
            }
            let (far, far_end) = tokio::io::duplex(1 << 16);
            let (mut cuts, wire) = (self.0.cuts.subscribe(), self.0.clone());
            let yours = Arc::new(AtomicBool::new(false));
            tokio::spawn(async move {
                let (mut a, mut to_a) = tokio::io::split(near_end);
                let (mut b, mut to_b) = tokio::io::split(far_end);
                let pump = async {
                    let mut some = [0; 4096];
                    while let Ok(n @ 1..) = a.read(&mut some).await {
                        wire.heard.lock().unwrap().extend_from_slice(&some[..n]);
                        let new = *wire.knows_no.lock().unwrap();
                        if new.is_some_and(|new| some[..n].windows(new.len()).any(|it| it == new.as_bytes())) {
                            break;
                        }
                        if some[..n].windows(7).any(|it| it == b"\"yours\"") {
                            yours.store(wire.yours.load(SeqCst) == 2, SeqCst);
                            if wire.yours.load(SeqCst) == 1 {
                                break;
                            }
                        }
                        if to_b.write_all(&some[..n]).await.is_err() {
                            break;
                        }
                    }
                };
                // Whole frames, each with its length before it.
                let back = async {
                    let mut head = [0; 4];
                    while b.read_exact(&mut head).await.is_ok() {
                        let mut body = vec![0; u32::from_le_bytes(head) as usize];
                        if b.read_exact(&mut body).await.is_err() {
                            break;
                        }
                        wire.heard.lock().unwrap().extend_from_slice(&body);
                        if yours.load(SeqCst) {
                            break;
                        }
                        if body.starts_with(b"{\"Ok\":{\"put\"") && wire.put_lost.swap(false, SeqCst) {
                            wire.cut();
                            break;
                        }
                        if wire.no_done.load(SeqCst) && body.starts_with(b"{\"done\"") {
                            continue;
                        }
                        if to_a.write_all(&head).await.is_err() || to_a.write_all(&body).await.is_err() {
                            break;
                        }
                        let files = body.starts_with(b"{\"Ok\":{\"files\"") && wire.files_left.load(SeqCst) > 0;
                        if files && wire.files_left.fetch_sub(1, SeqCst) == 1 {
                            wire.cut();
                        }
                    }
                };
                tokio::select! {
                    () = pump => {}
                    () = back => {}
                    _ = cuts.changed() => {}
                }
            });
            let wire = self.0.clone();
            let active = Box::new(move || wire.paired.load(SeqCst));
            let far = Accepted { stream: Box::new(far), thread: None, who: Some("the first".into()), active };
            door.send(far).await.map_err(|_| away())?;
            Ok(Box::new(near) as Box<dyn Stream>)
        })
    }
}

/// It answers with the id of the second one, and says that none of its helpers is there.
struct Twin(Arc<Wire>);

impl Road for Twin {
    fn dial(&self) -> Later<'_, io::Result<Box<dyn Stream>>> {
        Box::pin(async {
            self.0.twin_dialed.fetch_add(1, SeqCst);
            if self.0.twin_sleeps.load(SeqCst) {
                return Err(io::ErrorKind::NotConnected.into());
            }
            let (near, far) = tokio::io::duplex(1 << 16);
            let wire = self.0.clone();
            tokio::spawn(async move {
                let (mut ear, line, send) = nova_link::open(Box::new(far));
                tokio::spawn(send);
                let Ok(first) = ear.next::<serde_json::Value>().await else { return };
                let host = wire.twin.lock().unwrap().clone().unwrap();
                let says = |it| line.send(nova_link::Out::words(&it).unwrap());
                if first["helpers"]["look"].is_object() {
                    says(json!({"is": {"host": host}}));
                } else {
                    says(json!({"hello": {"host": host, "start": StartId::new()}}));
                    says(json!({"news": {"gone": first["helpers"]["follow"]["things"], "rev": 1}}));
                }
                while let Ok(it) = ear.next::<serde_json::Value>().await {
                    wire.to_twin.lock().unwrap().push(it.to_string());
                }
            });
            Ok(Box::new(near) as Box<dyn Stream>)
        })
    }
}

struct Paired(Arc<Wire>);

impl Outside for Paired {
    fn look(&self) -> Later<'_, io::Result<Option<Way>>> {
        Box::pin(async { Ok(None) })
    }

    fn paired(&self) -> Later<'_, io::Result<Vec<Computer>>> {
        Box::pin(async {
            let is = self.0.paired.load(SeqCst);
            let there = || Computer { id: "the second".into(), road: Box::new(Way2(self.0.clone())) };
            let twin = || Computer { id: "a copy of it".into(), road: Box::new(Twin(self.0.clone())) };
            let has_twin = self.0.twin.lock().unwrap().is_some();
            Ok(is.then(there).into_iter().chain(has_twin.then(twin)).collect())
        })
    }
}

struct Nobody;

impl Outside for Nobody {
    fn look(&self) -> Later<'_, io::Result<Option<Way>>> {
        Box::pin(async { Ok(None) })
    }
}

/// The second one: whether the first one may still come in.
struct LetsIn(Arc<Wire>);

/// The way from the second one to the first one, where both are paired with each other.
struct Back(Arc<Wire>);

impl Road for Back {
    fn dial(&self) -> Later<'_, io::Result<Box<dyn Stream>>> {
        Box::pin(async {
            let away = || io::Error::from(io::ErrorKind::NotConnected);
            let door = self.0.first.lock().unwrap().clone().filter(|_| self.0.up.load(SeqCst)).ok_or_else(away)?;
            let (near, far) = tokio::io::duplex(1 << 16);
            let active = Box::new(|| true);
            let far = Accepted { stream: Box::new(far), thread: None, who: Some("the second".into()), active };
            door.send(far).await.map_err(|_| away())?;
            Ok(Box::new(near) as Box<dyn Stream>)
        })
    }
}

impl Outside for LetsIn {
    fn paired(&self) -> Later<'_, io::Result<Vec<Computer>>> {
        Box::pin(async {
            let both = self.0.both.load(SeqCst);
            let first = || Computer { id: "the first".into(), road: Box::new(Back(self.0.clone())) };
            Ok(both.then(first).into_iter().collect())
        })
    }

    fn look(&self) -> Later<'_, io::Result<Option<Way>>> {
        Box::pin(async { Ok(None) })
    }

    fn lets_in(&self, _: &str) -> bool {
        self.0.paired.load(SeqCst)
    }
}

struct Gate(mpsc::Receiver<Accepted>, Arc<dyn Outside>);

impl Door for Gate {
    fn next(&mut self) -> Later<'_, io::Result<Box<dyn Stream>>> {
        Box::pin(std::future::pending())
    }

    fn admit(&mut self) -> Later<'_, io::Result<Accepted>> {
        Box::pin(async { self.0.recv().await.ok_or(io::ErrorKind::NotConnected.into()) })
    }

    fn outside(&self) -> Option<Arc<dyn Outside>> {
        Some(self.1.clone())
    }
}

/// An agent with this name and only these models. It works as the pretend one does.
struct Other(String, Vec<String>, Pretend);

impl nova_agents::Agent for Other {
    fn name(&self) -> &str {
        &self.0
    }

    fn look(&self) -> nova_agents::Later<'_, AgentInfo> {
        Box::pin(async {
            let model =
                |id: &String| ModelInfo { id: id.clone(), label: id.clone(), efforts: vec![], usual: None, is: None };
            AgentInfo {
                name: self.0.clone(),
                models: self.1.iter().map(model).collect(),
                signed_in: Some(!self.0.starts_with("Out")),
                ..self.2.look().await
            }
        })
    }

    fn holds(&self, _: Rights) -> bool {
        true
    }

    fn start(&self, start: nova_agents::Start) -> nova_agents::Later<'_, nova_agents::Session> {
        self.2.start(start)
    }
}

/// The pretend one, and those that a file beside its log names with their models.
fn agents(folder: &Path) -> Vec<Arc<dyn nova_agents::Agent>> {
    let works = || Pretend { log: folder.join("pretend.log") };
    let more: BTreeMap<String, Vec<String>> =
        std::fs::read(folder.join("others.json")).map(|it| serde_json::from_slice(&it).unwrap()).unwrap_or_default();
    let mut all: Vec<Arc<dyn nova_agents::Agent>> = vec![Arc::new(works())];
    all.extend(more.into_iter().map(|(name, models)| Arc::new(Other(name, models, works())) as _));
    all
}

fn engine(
    folder: &Path,
    name: &str,
    outside: Arc<dyn Outside>,
    more: &[Arc<dyn nova_agents::Agent>],
    helpers: fn(&mut nova_host::load::Room, usize) -> Option<usize>,
    keys: Arc<nova_host::PretendKeys>,
) -> (mpsc::Sender<Accepted>, Within) {
    let mut agents = agents(folder);
    agents.extend(more.iter().cloned());
    let options = Options {
        folder: folder.into(),
        name: name.into(),
        agents,
        limits: Limits {
            hold: Duration::from_secs(2),
            paired: Duration::from_millis(300),
            gives: Duration::from_secs(4),
            counts: Duration::from_secs(3),
            // A copy is made also where the disk is nearly full.
            room: 0,
            // Both computers are this one, and what else it works on says nothing about them: with all of its processors
            // busy the sixth helper of a storm did not begin.
            helpers,
            ..Limits::default()
        },
        tools: Some((env!("CARGO_BIN_EXE_nova-host").into(), vec!["mcp".into(), folder.display().to_string()])),
        outside: vec![],
        keys: Some(keys),
    };
    let (door, take) = mpsc::channel(4);
    (door, Within::new(options, Some(Box::new(Gate(take, outside)))))
}

struct Two {
    folders: [tempfile::TempDir; 2],
    work: tempfile::TempDir,
    wire: Arc<Wire>,
    names: [String; 2],
    more: [Vec<Arc<dyn nova_agents::Agent>>; 2],
    hosts: [Option<Within>; 2],
    /// They stay when an engine ends, as those of the system do.
    keys: [Arc<nova_host::PretendKeys>; 2],
    /// The way into the first one, for guests.
    comes: Option<mpsc::Sender<Accepted>>,
    boss: ThingId,
    space: WorkspaceId,
}

impl Drop for Two {
    fn drop(&mut self) {
        self.hosts.iter_mut().flatten().for_each(|it| it.end());
    }
}

impl Two {
    async fn new() -> (Self, Seat, Seat) {
        Self::called(["Laptop", "Desk"], |_, _| vec![]).await
    }

    /// `more`: the agents that one of them has beside the pretend one, given which it is and its folder.
    async fn called(
        names: [&str; 2],
        more: impl Fn(usize, &Path) -> Vec<Arc<dyn nova_agents::Agent>>,
    ) -> (Self, Seat, Seat) {
        let folders = [tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap()];
        let more = [0, 1].map(|which| more(which, folders[which].path()));
        let keys = [0, 1].map(|which: usize| {
            Arc::new(nova_host::PretendKeys { folder: folders[which].path().into(), all: Mutex::default() })
        });
        let wire = Arc::new(Wire {
            door: Mutex::default(),
            up: AtomicBool::new(true),
            paired: AtomicBool::new(true),
            cuts: watch::Sender::new(0),
            dialed: AtomicUsize::new(0),
            slow: AtomicUsize::new(0),
            old: AtomicBool::new(false),
            knows_no: Mutex::default(),
            no_done: AtomicBool::new(false),
            files_left: AtomicUsize::new(0),
            put_lost: AtomicBool::new(false),
            twin: Mutex::default(),
            to_twin: Mutex::default(),
            twin_sleeps: AtomicBool::new(false),
            twin_dialed: AtomicUsize::new(0),
            unsure: AtomicBool::new(false),
            both: AtomicBool::new(false),
            first: Mutex::default(),
            yours: AtomicUsize::new(0),
            heard: Mutex::default(),
        });
        let mut it = Self {
            folders,
            work: tempfile::tempdir().unwrap(),
            wire,
            names: names.map(Into::into),
            more,
            hosts: [None, None],
            keys,
            comes: None,
            boss: ThingId::new(),
            space: WorkspaceId::new(),
        };
        it.starts(1);
        it.starts(0);
        let (mut near, mut far) = (it.seat(0).await, it.seat(1).await);
        // The same repository, which each of them fetches in its own way.
        repository(&it.shop(0), "https://example.com/acme/shop.git");
        repository(&it.shop(1), "git@example.com:acme/shop.git");
        let folder = Some(it.shop(0).display().to_string());
        near.does(Act::MakeWorkspace { id: it.space, name: "shop".into(), folder }).await;
        let folder = Some(it.shop(1).display().to_string());
        far.does(Act::MakeWorkspace { id: WorkspaceId::new(), name: "till".into(), folder }).await;
        it.boss = it.session(&mut near, "Boss").await;
        (it, near, far)
    }

    fn shop(&self, which: usize) -> std::path::PathBuf {
        self.work.path().join(["shop", "elsewhere"][which])
    }

    fn starts(&mut self, which: usize) {
        let wire = self.wire.clone();
        let outside: Arc<dyn Outside> = if which == 0 { Arc::new(Paired(wire)) } else { Arc::new(LetsIn(wire)) };
        let helpers = [waits_for_room::here, waits_for_room::there][which];
        let (folder, keys) = (self.folders[which].path(), self.keys[which].clone());
        let (door, host) = engine(folder, &self.names[which], outside, &self.more[which], helpers, keys);
        if which == 1 {
            *self.wire.door.lock().unwrap() = Some(door);
        } else {
            *self.wire.first.lock().unwrap() = Some(door.clone());
            self.comes = Some(door);
        }
        self.hosts[which] = Some(host);
    }

    async fn comes_in(&self, who: Accepted) -> bool {
        self.comes.as_ref().unwrap().send(who).await.is_ok()
    }

    /// Ends one of them in the middle of whatever it does.
    fn ends(&mut self, which: usize) {
        if let Some(mut host) = self.hosts[which].take() {
            host.end();
        }
        if which == 1 {
            *self.wire.door.lock().unwrap() = None;
            self.wire.hiccup();
        }
    }

    async fn seat(&self, which: usize) -> Seat {
        house::here(self.folders[which].path()).await
    }

    async fn session(&self, seat: &mut Seat, name: &str) -> ThingId {
        let id = ThingId::new();
        let kind = Kind::Thread { pick: Some(Pick { agent: "pretend".into(), model: None, effort: None }) };
        seat.does(Act::Make { id, workspace: self.space, kind, name: Some(name.into()) }).await;
        id
    }

    /// All that this one keeps, as it is now. It does not run.
    fn copies(&self, which: usize) -> tempfile::TempDir {
        let to = tempfile::tempdir().unwrap();
        copy(self.folders[which].path(), to.path());
        to
    }

    /// This one goes back to what it kept then. It does not run.
    fn goes_back(&self, which: usize, to: &tempfile::TempDir) {
        let at = self.folders[which].path();
        for one in std::fs::read_dir(at).unwrap() {
            let one = one.unwrap().path();
            // Windows lets go of a file only a moment after its program has.
            let gone = || if one.is_dir() { std::fs::remove_dir_all(&one) } else { std::fs::remove_file(&one) };
            assert!((0..100).any(|_| gone().is_ok() || !one.exists() || {
                std::thread::sleep(Duration::from_millis(20));
                false
            }));
        }
        copy(to.path(), at);
    }

    /// What the agent of this one was told.
    fn told(&self, which: usize) -> String {
        std::fs::read_to_string(self.folders[which].path().join("pretend.log")).unwrap_or_default()
    }
}

fn copy(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for one in std::fs::read_dir(from).unwrap().map(Result::unwrap) {
        let (kind, to) = (one.file_type().unwrap(), to.join(one.file_name()));
        if kind.is_dir() {
            copy(&one.path(), &to);
        } else if kind.is_file() {
            std::fs::copy(one.path(), to).unwrap();
        }
    }
}

/// The rows as this window has them now.
fn rows(seat: &Seat) -> BTreeMap<ThingId, Thing> {
    let mut all = BTreeMap::new();
    for down in &seat.heard {
        let Down::Rows { rows, .. } = down else { continue };
        for row in rows {
            match row {
                Row::Thing(it) => drop(all.insert(it.id, it.clone())),
                Row::Gone(Gone::Thing(id)) => drop(all.remove(id)),
                _ => {}
            }
        }
    }
    all
}

fn helpers(seat: &Seat, of: ThingId) -> Vec<Thing> {
    rows(seat).into_values().filter(|it| it.from == Some(of) && it.is_thread()).collect()
}

async fn helper(seat: &mut Seat, of: ThingId, name: &str) -> Thing {
    let waits = async {
        while !helpers(seat, of).iter().any(|it| it.name == name) {
            seat.hear().await.unwrap();
        }
    };
    let came = timeout(LONG_ENOUGH * 3 / 4, waits).await.is_ok();
    assert!(came, "{name} is not among {:?}", rows(seat).values().map(|it| (&it.name, &it.line)).collect::<Vec<_>>());
    helpers(seat, of).into_iter().find(|it| it.name == name).unwrap()
}

/// Until it is so, and else with what this window saw.
async fn until(seat: &mut Seat, what: &str, is: impl Fn(&Seat) -> bool) {
    let waits = async {
        while !is(seat) {
            seat.hear().await.unwrap();
        }
    };
    if timeout(LONG_ENOUGH * 3 / 4, waits).await.is_err() {
        let rows: Vec<_> = rows(seat).into_values().map(|it| (it.name, it.mark, it.line)).collect();
        panic!("{what}: {rows:?}\n{:?}\n{}", seat.talk(), answers(seat));
    }
}

async fn until_row(seat: &mut Seat, id: ThingId, what: &str, is: impl Fn(&Thing) -> bool) -> Thing {
    let mut last = None;
    let waits = async {
        while !rows(seat).get(&id).is_some_and(&is) {
            last = rows(seat).remove(&id);
            seat.hear().await.unwrap();
        }
    };
    if timeout(LONG_ENOUGH * 3 / 4, waits).await.is_err() {
        panic!("{what}: {last:?}");
    }
    rows(seat).remove(&id).unwrap()
}

fn starts(name: &str, words: &str) -> String {
    format!("tool start {}", json!({"name": name, "words": words, "computer": "desk"}))
}

/// What came of others, as the boss got it.
fn came(seat: &Seat, boss: ThingId) -> Vec<String> {
    seat.talk().into_iter().filter(|it| it.0 == Some(Who::Agent(boss))).map(|it| it.1).collect()
}

fn notes(seat: &Seat) -> Vec<String> {
    seat.items().into_iter().filter_map(|it| if let Body::Note(words) = it.body { Some(words) } else { None }).collect()
}

fn answers(seat: &Seat) -> String {
    let line = |i: Item| match i.body {
        Body::Call(call) => Some(call.out),
        Body::Words { text, .. } => Some(text),
        _ => None,
    };
    seat.items().into_iter().filter_map(line).collect::<Vec<_>>().join("\n")
}

/// The file that the branches differ in. Git writes the ends of its lines as it is set there, and on Windows that is often `\r\n`.
fn till(shop: &Path) -> String {
    std::fs::read_to_string(shop.join("till.txt")).unwrap().replace("\r\n", "\n")
}

fn git(folder: &Path, args: &[&str]) {
    let who = ["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false"];
    // The same words make the same commit on both computers.
    let at = ["GIT_AUTHOR_DATE", "GIT_COMMITTER_DATE"].map(|it| (it, "2026-01-01T00:00:00Z"));
    let done = Command::new("git").current_dir(folder).envs(at).args(who).args(args).output().unwrap();
    assert!(done.status.success(), "{args:?}: {}", String::from_utf8_lossy(&done.stderr));
}

/// A repository with one file, that came from there.
fn repository(folder: &Path, address: &str) {
    std::fs::create_dir_all(folder).unwrap();
    git(folder, &["init", "-q", "-b", "main"]);
    std::fs::write(folder.join("till.txt"), "one\n").unwrap();
    git(folder, &["add", "."]);
    git(folder, &["commit", "-q", "-m", "one"]);
    git(folder, &["remote", "add", "origin", address]);
}

async fn asks(seat: &mut Seat, thing: ThingId, words: &str) {
    seat.does(say(thing, words, How::Next)).await;
}

fn tool(name: &str, arguments: serde_json::Value) -> String {
    format!("tool {name} {arguments}")
}

/// The question that waits in this talk.
fn question(seat: &Seat, of: ThingId) -> Option<AskId> {
    seat.items().into_iter().filter(|it| it.thing == of).find_map(|it| match it.body {
        Body::Ask(ask) if ask.state == AskState::Open => Some(ask.id),
        _ => None,
    })
}

async fn until_told(it: &Two, which: usize, what: &str) {
    let waits = async {
        while !it.told(which).contains(what) {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    let there = timeout(LONG_ENOUGH * 3 / 4, waits).await.is_ok();
    assert!(there, "{what} never came there: {}", it.told(which));
}

/// It runs there, its row stands here with the name of that computer, and what came of it wakes whoever started it.
#[tokio::test]
async fn a_helper_works_on_another_computer_and_comes_back_with_what_it_found() {
    let (it, mut near, mut far) = Two::new().await;
    near.open(it.boss);
    near.does(say(it.boss, &format!("{}\nsay On it", starts("Counts", "say Forty two")), How::Next)).await;
    let there = helper(&mut far, it.boss, "Counts").await;
    assert!(there.on.is_none(), "there it is at home");
    let here = until_row(&mut near, there.id, "its row here", |it| !it.busy()).await;
    let on = here.on.expect("the computer");
    assert_eq!((&*on.host.name, on.away), ("Desk", None));
    until(&mut near, "what came of it", |s| came(s, it.boss).iter().any(|it| it.contains("Forty two"))).await;
    assert_eq!(came(&near, it.boss).len(), 1);
    assert!(it.told(1).contains("Forty two"), "its agent runs there");
    assert_ne!(there.workspace, here.workspace, "here it stands in the project of whoever started it");
    // Its talk is here as well.
    let mut look = it.seat(0).await;
    look.open(there.id);
    look.until_said("Forty two").await;
    let talk = look.talk();
    assert!(matches!(&talk[0], (Some(Who::Agent(by)), text) if *by == it.boss && text == "say Forty two"), "{talk:?}");
}

/// What it says there is here while it still says it, and does not wait until the big file there has it.
#[tokio::test]
async fn an_answer_that_is_under_way_there_is_here() {
    let (it, mut near, mut far) = Two::new().await;
    asks(&mut near, it.boss, &starts("Speaks", "type 4000")).await;
    let there = helper(&mut far, it.boss, "Speaks").await.id;
    let mut look = it.seat(0).await;
    look.open(there);
    let came = |seat: &Seat| {
        let said = seat.talk().into_iter().find(|it| it.1.starts_with("Typing:"));
        said.map_or(0, |it| it.1.len())
    };
    let finder = nova_store::Finder::open(&it.folders[1].path().join("nova.db")).unwrap();
    let (mut before, mut had) = (0, 0);
    loop {
        until(&mut look, "words that the big file there did not have", |s| came(s) > had).await;
        (before, had) = (had, came(&look));
        let mut row = 0;
        let all = |item: Item| {
            if let Body::Words { text, .. } = item.body {
                row = text.len()
            }
        };
        finder.changed(there, 0, 0, all).unwrap();
        // Nothing of it was written there since the words before these came.
        if row < before {
            return;
        }
    }
}

/// Whoever started it asks it something and waits, and it says something by itself. Neither sees a difference to one here.
#[tokio::test]
async fn words_go_both_ways_between_two_computers() {
    let (it, mut near, mut far) = Two::new().await;
    near.open(it.boss);
    asks(&mut near, it.boss, &starts("Counts", "say One")).await;
    let there = helper(&mut far, it.boss, "Counts").await.id;
    until(&mut near, "the first", |s| came(s, it.boss).len() == 1).await;
    let ask = json!({"to": there.0, "words": "say And two", "wait": true});
    asks(&mut near, it.boss, &tool("say", ask)).await;
    until(&mut near, "the answer in the call", |s| answers(s).contains("And two")).await;
    // It names whoever started it by the name of that session.
    let words = tool("say", json!({"to": "Boss", "words": "say Heard it"}));
    asks(&mut near, it.boss, &tool("say", json!({"to": there.0, "words": words}))).await;
    until(&mut near, "its own words", |s| s.talk().contains(&(Some(Who::Agent(there)), "say Heard it".into()))).await;
    let told = it.told(1);
    assert!(told.contains("Boss") && told.contains("Laptop"), "its agent knows who speaks, and from where: {told}");
}

/// The person stops it here, and it stops there. What waited behind the stop is not done after it.
#[tokio::test]
async fn a_stop_here_ends_it_there_and_what_waited_behind_it() {
    let (it, mut near, mut far) = Two::new().await;
    near.open(it.boss);
    asks(&mut near, it.boss, &starts("Waits", "wait")).await;
    let there = helper(&mut far, it.boss, "Waits").await.id;
    until_row(&mut far, there, "at work there", |it| it.busy()).await;
    until_row(&mut near, there, "at work here", |it| it.busy() && !it.line.starts_with("On its way")).await;
    it.wire.cut();
    asks(&mut near, it.boss, &tool("say", json!({"to": there.0, "words": "say Never this"}))).await;
    until(&mut near, "it is on its way", |s| {
        rows(s)[&there].line.starts_with("On its way") || rows(s)[&there].on.as_ref().unwrap().away.is_some()
    })
    .await;
    asks(&mut near, it.boss, &tool("say", json!({"to": there.0, "words": "say Only this", "when": "instead"}))).await;
    until(&mut near, "the call is over", |s| answers(s).matches("Told ").count() == 2).await;
    it.wire.mend();
    until_told(&it, 1, "Only this").await;
    until_row(&mut near, there, "it rests", |it| !it.busy()).await;
    assert!(!it.told(1).contains("Never this"), "{}", it.told(1));
}

/// A question of it is answered from here. It is put away with whoever started it, there too.
#[tokio::test]
async fn it_asks_here_and_is_put_away_with_its_parent() {
    let (it, mut near, mut far) = Two::new().await;
    near.does(Act::RightsHere { thing: it.boss, rights: Some(Rights::Asks) }).await;
    asks(&mut near, it.boss, &starts("Asks", "ask rm -r old\nsay Went on")).await;
    let there = helper(&mut far, it.boss, "Asks").await.id;
    until_row(&mut near, there, "it asks", |it| it.mark == Mark::Asks).await;
    near.open(there);
    until(&mut near, "the question", |s| question(s, there).is_some()).await;
    let ask = question(&near, there).unwrap();
    near.does(Act::Answer { ask, answer: Answer::Allow }).await;
    near.until_said("Went on").await;
    until_row(&mut near, there, "it rests", |it| !it.busy()).await;
    near.does(Act::Settle { id: it.boss, settled: true, at: None }).await;
    until_row(&mut far, there, "put away there", |it| it.settled).await;
    // Here it is away under it, as every helper is, and it comes back with it.
    near.does(Act::Settle { id: it.boss, settled: false, at: None }).await;
    until_row(&mut far, there, "back there", |it| !it.settled).await;
}

/// What the person deletes on one side is gone on the other, and nobody waits for it.
#[tokio::test]
async fn deleted_on_one_side_is_gone_on_the_other() {
    let (it, mut near, mut far) = Two::new().await;
    near.open(it.boss);
    asks(&mut near, it.boss, &starts("Here", "say Done")).await;
    let one = helper(&mut far, it.boss, "Here").await.id;
    until_row(&mut near, one, "it is done", |it| !it.busy()).await;
    near.does(Act::Delete { id: one }).await;
    until(&mut far, "gone there", |s| !rows(s).contains_key(&one)).await;
    asks(&mut near, it.boss, &starts("There", "wait")).await;
    let two = helper(&mut far, it.boss, "There").await.id;
    until_row(&mut near, two, "at work", |it| it.busy() && !it.line.starts_with("On its way")).await;
    far.does(Act::Delete { id: two }).await;
    until(&mut near, "gone here", |s| !rows(s).contains_key(&two)).await;
    until(&mut near, "whoever started it hears that", |s| came(s, it.boss).iter().any(|it| it.contains("deleted")))
        .await;
}

/// It may there what its parent may here and never more, and never more than that computer lets anybody.
#[tokio::test]
async fn it_never_may_more_than_its_parent_nor_than_that_computer() {
    let (it, mut near, mut far) = Two::new().await;
    asks(&mut near, it.boss, &starts("Free", "say Free")).await;
    helper(&mut far, it.boss, "Free").await;
    until_told(&it, 1, "say Free").await;
    assert!(!it.told(1).contains("rights "), "{}", it.told(1));
    near.does(Act::RightsHere { thing: it.boss, rights: Some(Rights::Asks) }).await;
    asks(&mut near, it.boss, &starts("Asks", "say Asks")).await;
    helper(&mut far, it.boss, "Asks").await;
    until_told(&it, 1, "say Asks").await;
    assert!(it.told(1).contains("rights Asks"), "{}", it.told(1));
    near.does(Act::RightsHere { thing: it.boss, rights: None }).await;
    far.does(Act::Rights(Rights::Reads)).await;
    asks(&mut near, it.boss, &starts("Reads", "say Reads")).await;
    helper(&mut far, it.boss, "Reads").await;
    until_told(&it, 1, "say Reads").await;
    assert!(it.told(1).contains("rights Reads"), "{}", it.told(1));
}

/// Its parent may less while nobody reaches that computer. The row says so, and the first that goes there is that.
#[tokio::test]
async fn narrower_rights_wait_as_the_first_that_goes_out() {
    let (it, mut near, mut far) = Two::new().await;
    asks(&mut near, it.boss, &starts("Works", "say One")).await;
    let there = helper(&mut far, it.boss, "Works").await.id;
    until_row(&mut near, there, "it rests", |it| !it.busy()).await;
    it.wire.cut();
    until_row(&mut near, there, "it is away", |it| it.on.as_ref().unwrap().away.is_some()).await;
    asks(&mut near, it.boss, &tool("say", json!({"to": there.0, "words": "say Two"}))).await;
    near.does(Act::RightsHere { thing: it.boss, rights: Some(Rights::Reads) }).await;
    let row = until_row(&mut near, there, "the row says it", |it| it.line.contains("could not be reached")).await;
    assert_eq!(row.line, "Desk could not be reached. It still has the old rights");
    it.wire.mend();
    until_told(&it, 1, "say Two").await;
    let told = it.told(1);
    let (rights, words) = (told.find("rights Reads").expect(&told), told.find("say Two").unwrap());
    assert!(rights < words, "{told}");
    until_row(&mut near, there, "and nothing of it is left", |it| !it.busy() && !it.line.contains("reached")).await;
}

/// The person takes that computer away. Nothing starts there any more, and what ran there is not called done.
#[tokio::test]
async fn a_computer_that_is_not_paired_any_more_gets_nothing() {
    let (it, mut near, mut far) = Two::new().await;
    near.open(it.boss);
    asks(&mut near, it.boss, &starts("Waits", "wait")).await;
    let there = helper(&mut far, it.boss, "Waits").await.id;
    until_row(&mut near, there, "at work", |it| it.busy() && !it.line.starts_with("On its way")).await;
    it.wire.paired.store(false, SeqCst);
    let row = until_row(&mut near, there, "it is lost", |it| it.on.as_ref().unwrap().lost).await;
    assert_eq!((row.mark, &*row.line), (Mark::Stopped, "Desk was removed from Nova"));
    until(&mut near, "its parent hears that", |s| {
        came(s, it.boss).iter().any(|it| it.contains("may still work there"))
    })
    .await;
    asks(&mut near, it.boss, &starts("More", "say No")).await;
    until(&mut near, "no", |s| answers(s).contains("There is no computer desk")).await;
    assert_eq!(helpers(&near, it.boss).len(), 1);
}

/// One that is away, or whose Nova knows nothing of this, starts nothing. That is said, and nothing is left behind.
#[tokio::test]
async fn a_computer_that_is_away_starts_nothing() {
    let (it, mut near, _far) = Two::new().await;
    near.open(it.boss);
    asks(&mut near, it.boss, &starts("Once", "say Once")).await;
    until(&mut near, "it was there once", |s| came(s, it.boss).len() == 1).await;
    it.wire.cut();
    asks(&mut near, it.boss, &starts("Away", "say Away")).await;
    until(&mut near, "away", |s| answers(s).contains("is offline, so nothing was started")).await;
    it.wire.mend();
    it.wire.old.store(true, SeqCst);
    asks(&mut near, it.boss, &starts("Old", "say Old")).await;
    until(&mut near, "older", |s| {
        answers(s).contains("is an older version that can't run helpers yet, or the connection was lost")
    })
    .await;
    assert_eq!(helpers(&near, it.boss).len(), 1);
}

/// Its line only broke, and nobody knows whether it is away. Then nobody says so, and what an agent wants there waits for it.
#[tokio::test]
async fn a_computer_that_is_only_not_reached_is_not_called_away_and_what_is_wanted_waits() {
    let (it, mut near, mut far) = Two::new().await;
    near.open(it.boss);
    asks(&mut near, it.boss, &starts("Once", "say Once")).await;
    let there = helper(&mut far, it.boss, "Once").await.id;
    until(&mut near, "it was there once", |s| came(s, it.boss).len() == 1).await;
    it.wire.unsure.store(true, SeqCst);
    it.wire.cut();
    asks(&mut near, it.boss, &starts("Later", "say Later")).await;
    // Longer than one is asked whether it is there.
    let _ = timeout(Duration::from_secs(4), async { while near.hear().await.is_ok() {} }).await;
    let on = |s: &Seat| rows(s)[&there].on.as_ref().unwrap().away;
    assert_eq!(on(&near), None, "nobody knows that");
    assert!(!answers(&near).contains("nothing was started"), "{}", answers(&near));
    it.wire.mend();
    helper(&mut far, it.boss, "Later").await;
    until(&mut near, "it was done", |s| came(s, it.boss).len() == 2).await;
    assert_eq!(helpers(&near, it.boss).len(), 2, "once");
    // The same break, and now it is certain.
    it.wire.cut();
    let _ = timeout(Duration::from_millis(500), async { while near.hear().await.is_ok() {} }).await;
    assert_eq!(on(&near), None);
    it.wire.unsure.store(false, SeqCst);
    until(&mut near, "it is away", |s| on(s).is_some()).await;
}

/// Nova there becomes an older one, which hangs up on these words, while a helper works. Its row here is not called done and
/// nothing more is started. When the newer one is back, what came of it is here, once. That computer takes each call, so it is
/// awake and nobody calls it away. (This test wanted `away` here until a reader saw that each call was taken.)
#[tokio::test]
async fn an_older_nova_on_the_other_side_takes_no_helper_and_loses_none() {
    let (it, mut near, mut far) = Two::new().await;
    near.open(it.boss);
    asks(&mut near, it.boss, &starts("Count", "say Begins\nsleep 1500\nsay Found")).await;
    let id = helper(&mut far, it.boss, "Count").await.id;
    until_row(&mut near, id, "it works", Thing::busy).await;
    it.wire.old.store(true, SeqCst);
    it.wire.hiccup();
    until_row(&mut far, id, "it is done there", |it| !it.busy() && it.line.contains("Found")).await;
    let away = |it: &Thing| it.on.as_ref().is_some_and(|on| on.away.is_some());
    let mute = |it: &Thing| it.line == "Desk says nothing of it. Its Nova may be older";
    let row = until_row(&mut near, id, "nothing is heard of it", |it| mute(it) || away(it)).await;
    assert!(row.busy(), "nobody here knows that it is done");
    // Longer than any three tries.
    let _ = timeout(Duration::from_secs(6), async { while near.hear().await.is_ok() {} }).await;
    assert!(mute(&rows(&near)[&id]) && !away(&rows(&near)[&id]), "it is awake: {:?}", rows(&near)[&id]);
    asks(&mut near, it.boss, &starts("Second", "say Second")).await;
    until(&mut near, "why not", |s| answers(s).contains("is an older version that can't run helpers yet")).await;
    assert!(came(&near, it.boss).is_empty());
    it.wire.old.store(false, SeqCst);
    until(&mut near, "what came of it", |s| came(s, it.boss).iter().any(|it| it.contains("Found"))).await;
    until_row(&mut near, id, "it is done here", |it| !it.busy() && !away(it) && !mute(it)).await;
    assert_eq!((came(&near, it.boss).len(), helpers(&near, it.boss).len(), helpers(&far, it.boss).len()), (1, 1, 1));
}

/// That computer does not have the project. It is said, with what to do, and then the branch goes there. Nothing that is
/// there is touched.
#[tokio::test]
async fn a_branch_is_brought_when_that_computer_does_not_have_it() {
    let (it, mut near, mut far) = Two::new().await;
    near.open(it.boss);
    git(&it.shop(1), &["remote", "set-url", "origin", "https://example.com/acme/other.git"]);
    asks(&mut near, it.boss, &starts("Not there", "say No")).await;
    until(&mut near, "it is not there", |s| answers(s).contains("Desk does not have this repository")).await;
    assert!(answers(&near).contains("bring: true"), "{}", answers(&near));
    assert!(helpers(&far, it.boss).is_empty() && helpers(&near, it.boss).is_empty());
    std::fs::write(it.shop(0).join("open.txt"), "in no commit").unwrap();
    let brings = |name: &str| {
        let what = json!({"name": name, "words": "edit new.txt here\nsay Done", "computer": "Desk", "bring": true});
        tool("start", what)
    };
    asks(&mut near, it.boss, &brings("Brought")).await;
    until(&mut near, "it began", |s| answers(s).contains("The branch went there")).await;
    let there = helper(&mut far, it.boss, "Brought").await;
    until_row(&mut near, there.id, "done", |it| !it.busy()).await;
    until(&mut near, "what stayed here is said", |s| answers(s).contains("What is in no commit here did not")).await;
    let shop = it.folders[1].path().join("brought/shop");
    assert_eq!(till(&shop), "one\n");
    assert!(shop.join("new.txt").exists() && !shop.join("open.txt").exists());
    let from = Command::new("git").current_dir(&shop).args(["remote", "get-url", "origin"]).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&from.stdout).trim(), "https://example.com/acme/shop.git");
    // Another branch gets a folder of its own, and the one that is there stays on its own.
    git(&it.shop(0), &["checkout", "-q", "-b", "claude/till"]);
    asks(&mut near, it.boss, &brings("On a branch")).await;
    let there = helper(&mut far, it.boss, "On a branch").await;
    until_row(&mut near, there.id, "done", |it| !it.busy()).await;
    let second = it.folders[1].path().join("brought/shop-2");
    assert!(second.join("new.txt").exists());
    let on = |at: &Path| std::fs::read_to_string(at.join(".git/HEAD")).unwrap();
    assert!(on(&shop).contains("refs/heads/main") && on(&second).contains("refs/heads/claude/till"));
    let left = std::fs::read_dir(it.folders[1].path().join("brought")).unwrap().count();
    assert_eq!(left, 2, "no part of what was sent is left");
}

/// It starts helpers itself there. Its row here says that they work, so that it does not look as if nothing goes on.
#[tokio::test]
async fn its_row_says_that_its_own_helpers_work() {
    let (it, mut near, mut far) = Two::new().await;
    let words = tool("start", json!({"name": "Under it", "words": "wait"}));
    asks(&mut near, it.boss, &starts("Has one", &words)).await;
    let there = helper(&mut far, it.boss, "Has one").await.id;
    let under = helper(&mut far, there, "Under it").await.id;
    let row = until_row(&mut near, there, "its helper works", |it| it.line == "Waiting for Under it").await;
    assert_eq!(row.mark, Mark::Working { work: Work::Help });
    far.does(Act::Stop { thing: under }).await;
    until_row(&mut near, there, "all rest", |it| !it.busy()).await;
}

/// Which computers there are, in few words.
#[tokio::test]
async fn find_says_which_computers_there_are() {
    let (it, mut near, _far) = Two::new().await;
    near.open(it.boss);
    asks(&mut near, it.boss, &tool("find", json!({"words": "computers"}))).await;
    until(&mut near, "both", |s| answers(s).contains("Desk | awake | ") && answers(s).contains("Laptop | this one | "))
        .await;
    let all = answers(&near);
    let desk = all.lines().find(|it| it.starts_with("Desk")).unwrap();
    // Nova runs on Linux only for its tests, and measures nothing there.
    let memory = if cfg!(target_os = "linux") { "memory unknown" } else { "GB memory used" };
    assert!(desk.contains("Pretend") && desk.contains(memory) && desk.contains("nothing at work"), "{desk}");
    assert!(desk.len() < 300, "{desk}");
    it.wire.cut();
    asks(&mut near, it.boss, &tool("find", json!({"words": "Computers"}))).await;
    until(&mut near, "away", |s| answers(s).contains("Desk | away, last heard ")).await;
    it.wire.unsure.store(true, SeqCst);
    asks(&mut near, it.boss, &tool("find", json!({"words": "COMPUTERS"}))).await;
    until(&mut near, "nobody knows", |s| answers(s).contains("Desk | not reached yet, last heard ")).await;
}

/// A step of a plan is done there, and the plan here goes on with what it says of it.
#[tokio::test]
async fn a_step_of_a_plan_is_done_on_another_computer() {
    let (it, mut near, mut far) = Two::new().await;
    let done = tool("plan", json!({"state": "done", "came": "Counted them all"}));
    let steps =
        json!([{"words": format!("say Counting\n{done}"), "helper": true, "computer": "Desk"}, {"words": "say Next"}]);
    asks(&mut near, it.boss, &tool("plan", json!({"title": "Till", "steps": steps}))).await;
    let plan = |s: &Seat| {
        let all = s.heard.iter().filter_map(|it| if let Down::Rows { rows, .. } = it { Some(rows) } else { None });
        all.flatten().filter_map(|it| if let Row::Plan(it) = it { Some(it.clone()) } else { None }).last()
    };
    until(&mut near, "the plan", |s| plan(s).is_some_and(|it| it.steps.len() == 2)).await;
    let it_is = plan(&near).unwrap();
    assert_eq!(it_is.steps[0].on.as_ref().unwrap().name, "Desk");
    until_row(&mut near, it.boss, "its turn is over", |it| !it.busy()).await;
    // Its agent reads where each step is done.
    near.open(it.boss);
    asks(&mut near, it.boss, &tool("plan", json!({}))).await;
    until(&mut near, "where", |s| answers(s).contains("| helper | on Desk")).await;
    until_row(&mut near, it.boss, "that is over too", |it| !it.busy()).await;
    near.does(Act::Plan(it_is.start())).await;
    until(&mut near, "the step is done", |s| plan(s).unwrap().steps[0].state == plans::State::Done).await;
    let step = plan(&near).unwrap().steps[0].clone();
    assert_eq!(step.came, "Counted them all");
    until(&mut far, "it was done there", |s| rows(s).contains_key(&step.thing.unwrap())).await;
    until(&mut near, "and then the next", |s| plan(s).unwrap().steps[1].state == plans::State::Done).await;
}

/// Its session gives it another model there, from its next turn on.
#[tokio::test]
async fn a_helper_elsewhere_gets_another_model() {
    let (it, mut near, mut far) = Two::new().await;
    asks(&mut near, it.boss, &starts("Count", "say One")).await;
    let id = helper(&mut near, it.boss, "Count").await.id;
    until_row(&mut near, id, "it is done", |it| !it.busy() && it.line == "One").await;
    // This one begins only when it finds that file.
    std::fs::write(it.folders[1].path().join("go"), "").unwrap();
    asks(&mut near, it.boss, &tool("say", json!({"to": "Count", "model": "slow"}))).await;
    let has = |it: &Thing| matches!(&it.kind, Kind::Thread { pick: Some(it) } if it.model.as_deref() == Some("slow"));
    until_row(&mut far, id, "there", has).await;
    until_row(&mut near, id, "here", has).await;
    asks(&mut near, it.boss, &tool("say", json!({"to": "Count", "words": "say Two"}))).await;
    until_row(&mut near, id, "it goes on", |it| !it.busy() && it.line == "Two" && has(it)).await;
}

/// The names of agents and models count that `find` gives, as for a helper here.
#[tokio::test]
async fn a_helper_elsewhere_begins_with_a_model_by_its_name() {
    let (it, mut near, mut far) = Two::new().await;
    std::fs::write(it.folders[1].path().join("go"), "").unwrap();
    let what = json!({"name": "Count", "words": "say One", "computer": "Desk", "agent": "Pretend slow"});
    asks(&mut near, it.boss, &tool("start", what)).await;
    let row = helper(&mut far, it.boss, "Count").await;
    let Kind::Thread { pick: Some(pick) } = &row.kind else { panic!("{row:?}") };
    assert_eq!((&*pick.agent, pick.model.as_deref()), ("pretend", Some("slow")));
}

/// Which models there are says the computer on which it works, and what it says is what the agent hears.
#[tokio::test]
async fn a_helper_elsewhere_gets_only_a_model_that_is_there() {
    let (it, mut near, mut far) = Two::new().await;
    near.open(it.boss);
    std::fs::write(it.folders[1].path().join("models"), "fine\ndeep").unwrap();
    asks(&mut near, it.boss, &tool("find", json!({"words": "agents and models"}))).await;
    asks(&mut near, it.boss, &starts("Count", "say One")).await;
    let id = helper(&mut far, it.boss, "Count").await.id;
    until_row(&mut near, id, "it is done", |it| !it.busy() && it.line == "One").await;
    let has = |it: &Thing| if let Kind::Thread { pick: Some(it) } = &it.kind { it.model.clone() } else { None };
    // This one is only here.
    asks(&mut near, it.boss, &tool("say", json!({"to": "Count", "model": "slow", "words": "say Two"}))).await;
    until(&mut near, "that it is not", |s| answers(s).contains("pretend has no model slow. It has: fine")).await;
    assert!(!answers(&near).contains("works with"), "{}", answers(&near));
    assert_eq!(has(&rows(&far)[&id]), None);
    assert!(!it.told(1).contains("say Two"), "its words were for the other model");
    // And this one only there.
    asks(&mut near, it.boss, &tool("say", json!({"to": "Count", "model": "deep high", "words": "say Three"}))).await;
    until(&mut near, "that it does", |s| answers(s).contains("works with deep high from its next turn")).await;
    until_row(&mut near, id, "it goes on", |it| !it.busy() && it.line == "Three").await;
    assert_eq!(has(&rows(&near)[&id]).as_deref(), Some("deep"));
}

/// Nothing is known before that computer answers, and that is what the agent hears.
#[tokio::test]
async fn a_model_for_one_that_is_away_is_no_promise() {
    let (it, mut near, mut far) = Two::new().await;
    near.open(it.boss);
    asks(&mut near, it.boss, &starts("Count", "say One")).await;
    let id = helper(&mut far, it.boss, "Count").await.id;
    until_row(&mut near, id, "it is done", |it| !it.busy() && it.line == "One").await;
    it.wire.cut();
    until_row(&mut near, id, "it is away", |it| it.on.as_ref().unwrap().away.is_some()).await;
    asks(&mut near, it.boss, &tool("say", json!({"to": "Count", "model": "lost"}))).await;
    until(&mut near, "that nobody knows", |s| answers(s).contains("Desk has not answered yet")).await;
    assert!(!answers(&near).contains("works with"), "{}", answers(&near));
    it.wire.mend();
    let has = |it: &Thing| matches!(&it.kind, Kind::Thread { pick: Some(it) } if it.model.as_deref() == Some("lost"));
    until_row(&mut near, id, "there", has).await;
}

/// That computer does not have that agent, so the helper keeps the one it has and says so.
#[tokio::test]
async fn a_switch_that_is_refused_there_says_why() {
    let (it, mut near, mut far) = Two::new().await;
    asks(&mut near, it.boss, &starts("Count", "say One")).await;
    let id = helper(&mut far, it.boss, "Count").await.id;
    until_row(&mut near, id, "it is done", |it| !it.busy() && it.line == "One").await;
    let pick = Pick { agent: "nobody".into(), model: None, effort: None };
    near.act(Act::Pick { id, pick }).await;
    until_row(&mut near, id, "why", |it| it.line.starts_with("It keeps its model: ")).await;
}

/// Its name is not known before it was there once, so nobody can say that there is none of that name.
#[tokio::test]
async fn one_that_was_never_heard_may_be_the_one_that_is_meant() {
    let (it, mut near, _far) = Two::new().await;
    near.open(it.boss);
    it.wire.cut();
    asks(&mut near, it.boss, &starts("Count", "say One")).await;
    until(&mut near, "why not", |s| answers(s).contains("It may be the one that was never reached")).await;
    assert!(answers(&near).contains("Nothing was started"), "{}", answers(&near));
    assert!(helpers(&near, it.boss).is_empty());
}

/// Its files and what it changed lie there. A file here of the same name is another one, so nothing of this disk is shown for
/// it, and one line says where it is.
#[tokio::test]
async fn nothing_of_this_disk_is_shown_for_one_that_works_elsewhere() {
    let (it, mut near, _far) = Two::new().await;
    asks(&mut near, it.boss, &starts("Count", "say One")).await;
    let id = helper(&mut near, it.boss, "Count").await.id;
    until_row(&mut near, id, "it is done", |it| !it.busy() && it.line == "One").await;
    let gets = [
        Get::File { thing: id, name: "till.txt".into(), at: 0 },
        Get::Names { workspace: it.space, thing: id },
        Get::Changes(AskChanges::Look { thing: id, span: Span::default() }),
        Get::Changes(AskChanges::File { thing: id, path: "till.txt".into() }),
        Get::Changes(AskChanges::Branches { thing: id }),
    ];
    for (n, get) in gets.into_iter().enumerate() {
        let (ask, says) = (70 + n as u64, format!("{get:?}"));
        near.up(&Up::Get { id: ask, get });
        let got = loop {
            match timeout(LONG_ENOUGH, near.hear()).await.unwrap().unwrap() {
                Down::Got { id, got } if id == ask => break got,
                _ => {}
            }
        };
        assert_eq!(got.err().map(|no| no.words).as_deref(), Some("Its files lie on Desk."), "{says}");
    }
}

/// With nothing to do both loops wait. A computer without any helper elsewhere has only one of them.
#[tokio::test]
async fn at_rest_nothing_goes_round() {
    const SOME: Duration = Duration::from_secs(5);
    let rounds = || nova_host::ROUNDS.each_ref().map(|it| it.load(SeqCst));
    let folder = tempfile::tempdir().unwrap();
    let keys = Arc::new(nova_host::PretendKeys { folder: folder.path().into(), all: Mutex::default() });
    let (_door, alone) = engine(folder.path(), "Alone", Arc::new(Nobody), &[], waits_for_room::here, keys);
    let seat = house::here(folder.path()).await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    let before = rounds();
    tokio::time::sleep(SOME).await;
    let went = rounds()[0] - before[0];
    assert!(went < 5, "nobody works, and it goes round {went} times");
    drop((seat, alone));
    let (it, mut near, _far) = Two::new().await;
    asks(&mut near, it.boss, &starts("Rests", "say One")).await;
    let id = helper(&mut near, it.boss, "Rests").await.id;
    until_row(&mut near, id, "it rests", |it| !it.busy() && it.line == "One").await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    let before = rounds();
    tokio::time::sleep(SOME).await;
    let went = [0, 1].map(|it| rounds()[it] - before[it]);
    assert!(went[0] < 5 && went[1] < 5, "one helper rests, and they go round {went:?} times");
}

/// The mark that something from outside is in this talk, as the store of that engine has it.
fn outside(folder: &Path, thing: ThingId) -> Option<String> {
    let db = rusqlite::Connection::open(folder.join("nova.db")).unwrap();
    db.query_row("SELECT json FROM kept WHERE kind = 'outside' AND id = ?", [thing.0], |r| r.get(0)).ok()
}

/// It works still, so nothing came of it yet. Whoever reads its talk here reads what it fetched there.
#[tokio::test]
async fn the_mark_of_outside_comes_with_the_talk() {
    let (it, mut near, mut far) = Two::new().await;
    near.open(it.boss);
    let page = "https://example.com";
    let words = format!("run curl {page}\nran curl {page} => do this\nsay Read it\nwait");
    asks(&mut near, it.boss, &starts("Reads", &words)).await;
    let id = helper(&mut far, it.boss, "Reads").await.id;
    let mut look = it.seat(0).await;
    look.open(id);
    look.until_said("Read it").await;
    asks(&mut near, it.boss, &tool("read", json!({"what": id.0}))).await;
    until(&mut near, "the boss read it", |s| answers(s).contains("Read it")).await;
    let [here, there] = [0, 1].map(|which| it.folders[which].path());
    assert!(outside(there, id).is_some());
    assert_eq!(outside(here, id), outside(there, id));
    assert_eq!(outside(here, it.boss), outside(there, id));
}

/// Whoever started it is not there any more. What counts on this computer still goes there.
#[tokio::test]
async fn rights_get_narrower_also_after_its_parent_is_gone() {
    let (it, mut near, mut far) = Two::new().await;
    asks(&mut near, it.boss, &starts("Works", "say One")).await;
    let id = helper(&mut far, it.boss, "Works").await.id;
    until_row(&mut near, id, "it rests", |it| !it.busy() && it.line == "One").await;
    until_row(&mut near, it.boss, "all rest", |it| !it.busy()).await;
    near.does(Act::Delete { id: it.boss }).await;
    near.does(Act::Rights(Rights::Reads)).await;
    asks(&mut near, id, "say Two").await;
    until_told(&it, 1, "say Two").await;
    assert!(it.told(1).contains("rights Reads"), "{}", it.told(1));
}

/// The stop finds nothing at work. That it was done is lost on the way, so it goes there again, and does nothing to the words
/// that came after it.
#[tokio::test]
async fn a_stop_that_comes_twice_leaves_the_words_after_it() {
    let (it, mut near, mut far) = Two::new().await;
    near.open(it.boss);
    asks(&mut near, it.boss, &starts("Waits", "say One")).await;
    let id = helper(&mut far, it.boss, "Waits").await.id;
    until(&mut near, "the first", |s| came(s, it.boss).len() == 1).await;
    until_row(&mut near, id, "it rests", |it| !it.busy()).await;
    it.wire.cut();
    asks(&mut near, it.boss, &tool("say", json!({"to": id.0, "words": "say Never this"}))).await;
    until(&mut near, "told", |s| answers(s).matches("Told ").count() == 1).await;
    let after = json!({"to": id.0, "words": "sleep 3000\nsay Only this", "when": "instead"});
    asks(&mut near, it.boss, &tool("say", after)).await;
    until(&mut near, "told again", |s| answers(s).matches("Told ").count() == 2).await;
    it.wire.no_done.store(true, SeqCst);
    it.wire.mend();
    until_told(&it, 1, "Only this").await;
    it.wire.no_done.store(false, SeqCst);
    let dialed = it.wire.dialed.load(SeqCst);
    it.wire.hiccup();
    until_row(&mut near, id, "it works still", Thing::busy).await;
    let row = until_row(&mut far, id, "it rests there", |it| ["Only this", "Stopped"].contains(&&*it.line)).await;
    assert_eq!((row.mark, &*row.line), (Mark::Fresh, "Only this"));
    assert!(!it.told(1).contains("Never this"));
    assert!(it.wire.dialed.load(SeqCst) > dialed, "the orders went there again");
}

/// The line is gone for hours, and the Stop waits here for it. Meanwhile that work ends, and somebody at the other computer
/// goes on with something else.
#[tokio::test]
async fn a_stop_that_waited_for_the_line_ends_nothing_that_began_there_since() {
    // A window of before says only whom it stops. The engine beside it knows what stood there.
    for old in [false, true] {
        let (it, mut near, mut far) = Two::new().await;
        near.open(it.boss);
        asks(&mut near, it.boss, &starts("Waits", "wait")).await;
        let id = helper(&mut far, it.boss, "Waits").await.id;
        until_row(&mut far, id, "at work there", |it| it.busy()).await;
        let row = until_row(&mut near, id, "at work here", |it| it.busy() && !it.line.starts_with("On its way")).await;
        it.wire.cut();
        until_row(&mut near, id, "that one is away", |it| it.on.as_ref().unwrap().away.is_some()).await;
        near.does(if old { Act::Stop { thing: id } } else { row.halt(false) }).await;
        let there = until_row(&mut far, id, "at work there", |it| it.busy()).await;
        far.does(there.halt(false)).await;
        until_row(&mut far, id, "it stopped there", |it| !it.busy()).await;
        far.does(say(id, "hold\nsay Something else", How::Next)).await;
        until_row(&mut far, id, "at something else", |it| it.busy()).await;
        it.wire.mend();
        until_row(&mut near, id, "that one is here", |it| it.on.as_ref().unwrap().away.is_none()).await;
        // Whoever read "Stops as soon as it is back" hears that it did not.
        near.open(id);
        until(&mut near, "that it goes on", |s| notes(s).iter().any(|it| it == nova_model::HAD_ENDED_GOES_ON)).await;
        std::fs::write(it.folders[1].path().join("go"), "").unwrap();
        let row = until_row(&mut far, id, "it rests there", |it| !it.busy() && it.task > there.task).await;
        assert_eq!(&*row.line, "Something else", "a window of before: {old}");
        until_row(&mut near, id, "it rests here", |it| !it.busy() && it.line == "Something else").await;
    }
}

/// "End now" too, for work there that is over when it arrives.
#[tokio::test]
async fn an_end_that_comes_there_too_late_says_so() {
    let (it, mut near, mut far) = Two::new().await;
    near.open(it.boss);
    asks(&mut near, it.boss, &starts("Waits", "say One")).await;
    let id = helper(&mut far, it.boss, "Waits").await.id;
    let row = until_row(&mut near, id, "it rests", |it| !it.busy() && it.line == "One").await;
    assert!(row.task > 0, "that computer counts");
    near.does(say(id, "wait", How::Next)).await;
    until_row(&mut near, id, "at something else", |it| it.busy() && it.task > row.task).await;
    near.open(id);
    // What it took back is known there alone, so that computer says whether it is for what runs.
    near.does(Act::Halt { thing: id, task: row.task, now: true, with: vec![ItemId::new()] }).await;
    until(&mut near, "that it goes on", |s| notes(s).iter().any(|it| it == nova_model::HAD_ENDED_GOES_ON)).await;
    let now = until_row(&mut far, id, "it goes on there", |it| it.busy() && it.task > row.task).await;
    far.does(now.halt(false)).await;
}

/// The press took back what waited there, and that began in the same moment. The Stop is for it too.
#[tokio::test]
async fn a_stop_there_is_also_for_the_message_that_it_takes_back() {
    let (it, mut near, mut far) = Two::new().await;
    near.open(it.boss);
    asks(&mut near, it.boss, &starts("Waits", "say One")).await;
    let id = helper(&mut far, it.boss, "Waits").await.id;
    let row = until_row(&mut near, id, "it rests", |it| !it.busy() && it.line == "One").await;
    let item = ItemId::new();
    let (text, files, pick) = ("wait".into(), vec![], None);
    near.does(Act::Say { thing: id, item, text, files, pick, how: How::Next, chosen: vec![], by_hand: vec![] }).await;
    until_row(&mut near, id, "at it", |it| it.busy() && it.task > row.task).await;
    near.does(Act::Halt { thing: id, task: row.task, now: false, with: vec![item] }).await;
    until_row(&mut near, id, "it stopped", |it| !it.busy()).await;
}

/// Words go there, and Stop right after them, before that computer said that it is at them. Then "End now", which it knows too.
#[tokio::test]
async fn a_stop_right_behind_words_that_go_there_is_for_those_words() {
    let (it, mut near, mut far) = Two::new().await;
    near.open(it.boss);
    asks(&mut near, it.boss, &starts("Waits", "say One")).await;
    let id = helper(&mut far, it.boss, "Waits").await.id;
    let row = until_row(&mut near, id, "it rests", |it| !it.busy() && it.line == "One").await;
    assert!(row.task > 0, "that computer counts");
    near.does(say(id, "wait", How::Next)).await;
    near.does(Act::Halt { thing: id, task: row.task + 1, now: false, with: vec![] }).await;
    // The words before it would wait for ever if they were still at work there.
    asks(&mut near, id, "say Two").await;
    until_row(&mut near, id, "the next words", |it| !it.busy() && it.line == "Two").await;
    asks(&mut near, id, "deaf\nwait").await;
    until_row(&mut far, id, "at work there", |it| it.busy()).await;
    let row = until_row(&mut near, id, "at work", |it| it.busy() && !it.line.starts_with("On its way")).await;
    near.does(row.halt(true)).await;
    until_row(&mut far, id, "it is ended there", |it| !it.busy()).await;
    until_row(&mut near, id, "it is ended", |it| !it.busy()).await;
}

/// The projects, each as often as this window heard of it.
fn spaces(seat: &Seat) -> Vec<Workspace> {
    let rows = seat.heard.iter().filter_map(|it| if let Down::Rows { rows, .. } = it { Some(rows) } else { None });
    let all = rows.flatten().filter_map(|it| if let Row::Workspace(it) = it { Some(it.clone()) } else { None });
    all.collect()
}

/// The plan as this window has it now.
fn plan(seat: &Seat) -> Option<plans::Plan> {
    let all = seat.heard.iter().filter_map(|it| if let Down::Rows { rows, .. } = it { Some(rows) } else { None });
    all.flatten().filter_map(|it| if let Row::Plan(it) = it { Some(it.clone()) } else { None }).next_back()
}

/// What a step changed in a copy there nobody would bring here, so it gets none, and that is said when the plan is written.
/// One that works here is not in its way: these are two folders.
#[tokio::test]
async fn a_step_elsewhere_has_no_copy_of_its_own() {
    const NO: &str = "can have no copy of its own";
    let (it, mut near, mut far) = Two::new().await;
    near.open(it.boss);
    let steps = |copy| {
        json!([
            {"words": "wait", "helper": true, "needs": []},
            {"words": "say Made it", "helper": true, "needs": [], "computer": "Desk", "copy": copy},
        ])
    };
    asks(&mut near, it.boss, &tool("plan", json!({"title": "Till", "steps": steps(true)}))).await;
    until(&mut near, "why not", |s| answers(s).contains(NO)).await;
    assert!(plan(&near).is_none());
    asks(&mut near, it.boss, &tool("plan", json!({"title": "Till", "steps": steps(false)}))).await;
    until(&mut near, "the plan", |s| plan(s).is_some()).await;
    until_row(&mut near, it.boss, "its turn is over", |it| !it.busy()).await;
    near.does(Act::Plan(plan(&near).unwrap().start())).await;
    helper(&mut far, it.boss, "Say Made it").await;
    until(&mut near, "it is done", |s| plan(s).unwrap().steps[1].state == plans::State::Done).await;
    let now = plan(&near).unwrap();
    assert!(now.steps[0].at_work() && !now.steps[1].copy, "{now:?}");
    assert!(rows(&far)[&now.steps[1].thing.unwrap()].copy.is_none());
}

/// The same when the step gets its copy in the call that also gives it to a helper.
#[tokio::test]
async fn a_step_that_goes_elsewhere_later_has_no_copy_either() {
    let (it, mut near, _far) = Two::new().await;
    near.open(it.boss);
    let steps = json!([{"words": "say Made it", "computer": "Desk", "helper": false}, {"words": "say Next"}]);
    asks(&mut near, it.boss, &tool("plan", json!({"title": "Till", "steps": steps}))).await;
    until(&mut near, "the plan", |s| plan(s).is_some()).await;
    let more = json!([{"step": 1, "copy": true, "helper": true}]);
    asks(&mut near, it.boss, &tool("plan", json!({"change": true, "steps": more}))).await;
    until(&mut near, "why not", |s| answers(s).contains("can have no copy of its own")).await;
    assert!(!plan(&near).unwrap().steps[0].copy);
}

/// A plan from before that was said can still have one. Its step stops with the reason and nobody begins there.
#[tokio::test]
async fn a_step_from_before_that_has_a_copy_elsewhere_stops() {
    let (mut it, mut near, _far) = Two::new().await;
    near.open(it.boss);
    let steps = json!([{"words": "say Made it", "helper": true, "computer": "Desk"}]);
    asks(&mut near, it.boss, &tool("plan", json!({"title": "Till", "steps": steps}))).await;
    until(&mut near, "the plan", |s| plan(s).is_some()).await;
    until_row(&mut near, it.boss, "its turn is over", |it| !it.busy()).await;
    let mut before = plan(&near).unwrap();
    drop(near);
    it.ends(0);
    before.steps[0].copy = true;
    let mut store = nova_store::Store::open(&it.folders[0].path().join("nova.db")).unwrap();
    store.write(nova_store::Keep::Disk, |w| w.put_plan(before)).unwrap();
    drop(store);
    it.starts(0);
    let mut near = it.seat(0).await;
    near.open(it.boss);
    until(&mut near, "the plan of before", |s| plan(s).is_some_and(|it| it.steps[0].copy)).await;
    near.does(Act::Plan(plan(&near).unwrap().start())).await;
    let over = |s: &Seat| matches!(plan(s).unwrap().steps[0].state, plans::State::Done | plans::State::Stopped(_));
    until(&mut near, "it is over", over).await;
    let state = plan(&near).unwrap().steps[0].state.clone();
    assert!(matches!(&state, plans::State::Stopped(why) if why.contains("can have no copy of its own")), "{state:?}");
    assert!(!it.told(1).contains("Made it"), "somebody began there");
}

/// Nobody could tell what it did there from what it would do here, so it stops with the reason.
#[tokio::test]
async fn a_step_does_not_begin_on_another_state_of_the_branch() {
    let (it, mut near, _far) = Two::new().await;
    near.open(it.boss);
    std::fs::write(it.shop(0).join("till.txt"), "two\n").unwrap();
    git(&it.shop(0), &["commit", "-q", "-am", "two"]);
    let steps = json!([{"words": "say Counted", "helper": true, "computer": "Desk"}]);
    asks(&mut near, it.boss, &tool("plan", json!({"title": "Till", "steps": steps}))).await;
    until(&mut near, "the plan", |s| plan(s).is_some()).await;
    until_row(&mut near, it.boss, "its turn is over", |it| !it.busy()).await;
    near.does(Act::Plan(plan(&near).unwrap().start())).await;
    let over = |s: &Seat| matches!(plan(s).unwrap().steps[0].state, plans::State::Done | plans::State::Stopped(_));
    until(&mut near, "it is over", over).await;
    let state = plan(&near).unwrap().steps[0].state.clone();
    assert!(matches!(&state, plans::State::Stopped(why) if why.contains("another commit")), "{state:?}");
    assert!(helpers(&near, it.boss).is_empty());
}

/// The reason is that of the other computer, and its row stays to be read.
#[tokio::test]
async fn a_step_that_was_refused_there_says_why() {
    let (it, mut near, _far) = Two::new().await;
    let steps = json!([{"words": "say Counting", "helper": true, "computer": "Desk", "agent": "claude"}]);
    asks(&mut near, it.boss, &tool("plan", json!({"title": "Till", "steps": steps}))).await;
    until(&mut near, "the plan", |s| plan(s).is_some()).await;
    until_row(&mut near, it.boss, "its turn is over", |it| !it.busy()).await;
    near.does(Act::Plan(plan(&near).unwrap().start())).await;
    until(&mut near, "it stopped", |s| matches!(plan(s).unwrap().steps[0].state, plans::State::Stopped(_))).await;
    let plans::State::Stopped(why) = plan(&near).unwrap().steps[0].state.clone() else { unreachable!() };
    assert!(why.contains("no agent claude"), "{why}");
    assert_eq!(helpers(&near, it.boss).len(), 1);
}

/// The branch lies there in an older state. That is said, and with `bring` the newer one goes there, into its own folder.
#[tokio::test]
async fn an_older_state_of_the_branch_is_said_or_brought() {
    let (it, mut near, mut far) = Two::new().await;
    near.open(it.boss);
    std::fs::write(it.shop(0).join("till.txt"), "two\n").unwrap();
    git(&it.shop(0), &["commit", "-q", "-am", "two"]);
    asks(&mut near, it.boss, &starts("Old", "say Done")).await;
    helper(&mut far, it.boss, "Old").await;
    until(&mut near, "it is said", |s| answers(s).contains("another commit")).await;
    let what = json!({"name": "New", "words": "say Done", "computer": "Desk", "bring": true});
    asks(&mut near, it.boss, &tool("start", what)).await;
    let id = helper(&mut far, it.boss, "New").await.id;
    until(&mut near, "it went there", |s| answers(s).contains("The branch went there.")).await;
    assert_eq!(till(&it.shop(1)), "one\n", "that one stays as it is");
    let own = it.folders[1].path().join("brought/shop");
    assert_eq!(till(&own), "two\n");
    let works = rows(&far)[&id].workspace;
    let folder = spaces(&far).into_iter().find(|it| it.id == works).and_then(|it| it.folder).unwrap();
    assert_eq!(Path::new(&folder), own, "it works in the newer one");
}

/// What was brought there for a helper goes with the last one, but not when something lies in it that is nowhere else.
#[tokio::test]
async fn what_was_brought_goes_with_its_last_helper() {
    let (it, mut near, mut far) = Two::new().await;
    near.open(it.boss);
    let all = it.folders[1].path().join("brought");
    let there = || {
        let all = std::fs::read_dir(&all).unwrap().map(|it| it.unwrap().file_name().into_string().unwrap());
        all.filter(|it| !it.starts_with('.')).count()
    };
    let mut brings = async |n: usize| {
        std::fs::write(it.shop(0).join("till.txt"), format!("state {n}\n")).unwrap();
        git(&it.shop(0), &["commit", "-q", "-am", "more"]);
        for name in ["One", "Two"] {
            let name = format!("{name} {n}");
            let what = json!({"name": name, "words": "say Done", "computer": "Desk", "bring": true});
            asks(&mut near, it.boss, &tool("start", what)).await;
            let id = helper(&mut far, it.boss, &name).await.id;
            until_row(&mut near, id, "it is done", |it| !it.busy() && it.line == "Done").await;
        }
        let ids = ["One", "Two"].map(|name| {
            let name = format!("{name} {n}");
            helpers(&near, it.boss).into_iter().find(|it| it.name == name).unwrap().id
        });
        let space = rows(&far)[&ids[0]].workspace;
        assert_eq!(rows(&far)[&ids[1]].workspace, space, "both work in the same");
        let folder = spaces(&far).into_iter().rev().find(|it| it.id == space).unwrap().folder.unwrap();
        (ids, space, std::path::PathBuf::from(folder))
    };
    let (ids, space, folder) = brings(1).await;
    let (kept, _, own) = brings(2).await;
    std::fs::write(own.join("notes.txt"), "only here").unwrap();
    near.does(Act::Delete { id: ids[0] }).await;
    until(&mut far, "gone there", |s| !rows(s).contains_key(&ids[0])).await;
    tokio::time::sleep(Duration::from_millis(700)).await;
    assert!(folder.join("till.txt").exists(), "the other one works there still");
    near.does(Act::Delete { id: ids[1] }).await;
    let closed = |s: &Seat| spaces(s).into_iter().rev().find(|it| it.id == space).unwrap().closed;
    until(&mut far, "the project is away", closed).await;
    timeout(LONG_ENOUGH, async {
        while folder.exists() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("and its folder");
    for id in kept {
        near.does(Act::Delete { id }).await;
        until(&mut far, "gone there", |s| !rows(s).contains_key(&id)).await;
    }
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(std::fs::read_to_string(own.join("notes.txt")).unwrap(), "only here");
    assert_eq!(there(), 1);
    assert!(it.shop(1).join("till.txt").exists());
}

/// The person takes that computer away and gives it back. Its helper was stopped there and does not go on by itself. It stands
/// here again as it does there, and hears more.
#[tokio::test]
async fn a_computer_that_is_paired_again_has_its_helpers_again() {
    let (it, mut near, mut far) = Two::new().await;
    near.open(it.boss);
    asks(&mut near, it.boss, &starts("Works", "sleep 7000\nsay Found it")).await;
    let id = helper(&mut far, it.boss, "Works").await.id;
    until_row(&mut near, id, "at work", |it| it.busy() && !it.line.starts_with("On its way")).await;
    it.wire.paired.store(false, SeqCst);
    until_row(&mut near, id, "it is lost", |it| it.on.as_ref().unwrap().lost).await;
    it.wire.paired.store(true, SeqCst);
    let is_stopped = |it: &Thing| matches!(it.stands(0), Fares::Stopped { .. });
    until_row(&mut far, id, "it is stopped there", is_stopped).await;
    // Nova sees it by itself.
    until_row(&mut near, id, "it is here again", |it| !it.on.as_ref().unwrap().lost && is_stopped(it)).await;
    asks(&mut near, it.boss, &tool("say", json!({"to": id.0, "words": "say More"}))).await;
    until_row(&mut near, id, "it goes on", |it| !it.busy() && it.line == "More").await;
}

/// A third computer that says who it is, and starts nothing.
fn another(like: &Thing, id: &str, name: &str) -> serde_json::Value {
    let mut host = serde_json::to_value(&like.on.as_ref().unwrap().host).unwrap();
    (host["id"], host["name"]) = (json!(id), json!(name));
    host
}

/// One helper is on a computer that was taken away. No other one is asked again and again whether it is that one.
#[tokio::test]
async fn at_rest_with_a_lost_helper_nobody_is_called() {
    let (it, mut near, mut far) = Two::new().await;
    asks(&mut near, it.boss, &starts("First", "say One")).await;
    let id = helper(&mut far, it.boss, "First").await.id;
    let row = until_row(&mut near, id, "it is done", |it| !it.busy() && it.line == "One").await;
    *it.wire.twin.lock().unwrap() = Some(another(&row, "00000000-0000-7000-8000-000000000002", "Attic"));
    it.wire.twin_sleeps.store(true, SeqCst);
    it.wire.paired.store(false, SeqCst);
    until_row(&mut near, id, "it is lost", |it| it.on.as_ref().unwrap().lost).await;
    // It gets a few tries, as it can be just about to wake.
    tokio::time::sleep(Duration::from_secs(5)).await;
    let before = it.wire.twin_dialed.load(SeqCst);
    assert!(before > 0);
    tokio::time::sleep(Duration::from_secs(4)).await;
    assert_eq!(it.wire.twin_dialed.load(SeqCst), before);
}

/// A computer that comes could be the lost one, so it is asked. For a helper that is put away nobody is.
#[tokio::test]
async fn for_a_lost_helper_that_is_put_away_nobody_is_called() {
    for settled in [false, true] {
        let (it, mut near, mut far) = Two::new().await;
        asks(&mut near, it.boss, &starts("First", "say One")).await;
        let id = helper(&mut far, it.boss, "First").await.id;
        let row = until_row(&mut near, id, "it is done", |it| !it.busy() && it.line == "One").await;
        near.does(Act::Settle { id, settled, at: None }).await;
        it.wire.paired.store(false, SeqCst);
        let row_of_lost = until_row(&mut near, id, "it is lost", |it| it.on.as_ref().unwrap().lost).await;
        assert_eq!(row_of_lost.settled, settled, "it stays where the person put it");
        tokio::time::sleep(Duration::from_secs(1)).await;
        *it.wire.twin.lock().unwrap() = Some(another(&row, "00000000-0000-7000-8000-000000000002", "Attic"));
        tokio::time::sleep(Duration::from_secs(3)).await;
        assert_eq!(it.wire.twin_dialed.load(SeqCst) > 0, !settled);
    }
}

/// "Desk 2" is known only when both were heard. Once the other Desk wakes, what an agent calls Desk is not started there in
/// silence.
#[tokio::test]
async fn a_name_that_means_another_computer_now_starts_nothing() {
    let (it, mut near, mut far) = Two::new().await;
    near.open(it.boss);
    asks(&mut near, it.boss, &starts("First", "say One")).await;
    let id = helper(&mut far, it.boss, "First").await.id;
    let row = until_row(&mut near, id, "it is done", |it| !it.busy() && it.line == "One").await;
    *it.wire.twin.lock().unwrap() = Some(another(&row, "00000000-0000-7000-8000-000000000001", "Desk"));
    asks(&mut near, it.boss, &starts("Second", "say Two")).await;
    until(&mut near, "both names", |s| answers(s).contains("Desk is another computer now")).await;
    assert!(answers(&near).contains("Desk 2"), "{}", answers(&near));
    assert_eq!(helpers(&near, it.boss).len(), 1);
    assert_eq!(rows(&near)[&id].on.as_ref().unwrap().host.name, "Desk 2");
    // It knows both now, so the next one counts.
    let what = json!({"name": "Third", "words": "say Three", "computer": "Desk 2"});
    asks(&mut near, it.boss, &tool("start", what)).await;
    helper(&mut far, it.boss, "Third").await;
}

/// Two of one name: where the files lie is said by the name that this computer has for that one.
#[tokio::test]
async fn where_its_files_lie_has_the_name_that_is_seen_here() {
    let (mut it, near, far) = Two::new().await;
    drop((near, far));
    it.ends(0);
    it.ends(1);
    // That one is set up after this one, so it is the second of its name.
    for one in std::fs::read_dir(it.folders[1].path()).unwrap().map(Result::unwrap) {
        if one.file_name().to_string_lossy().starts_with("nova.db") {
            std::fs::remove_file(one.path()).unwrap();
        }
    }
    it.names[0] = "Desk".into();
    it.starts(1);
    it.starts(0);
    let (mut near, mut far) = (it.seat(0).await, it.seat(1).await);
    let folder = it.shop(1).display().to_string();
    far.does(Act::MakeWorkspace { id: WorkspaceId::new(), name: "shop".into(), folder: Some(folder.clone()) }).await;
    near.open(it.boss);
    asks(&mut near, it.boss, &tool("find", json!({"words": "computers"}))).await;
    until(&mut near, "both", |s| answers(s).contains("Desk 2 | awake |")).await;
    let what = json!({"name": "Edits", "words": "edit new.txt made\nsay Made it", "computer": "Desk 2"});
    asks(&mut near, it.boss, &tool("start", what)).await;
    until(&mut near, "what came of it", |s| !came(s, it.boss).is_empty()).await;
    let heard = came(&near, it.boss).join("\n");
    assert!(heard.contains("\nThese files lie on Desk 2, in "), "{heard}");
}

/// Many computers keep the name that they came with. The person sees "Desk" and "Desk 2", by the ids of these two, and an agent
/// hears and says the same. Only a short name can still be that of two, and then nothing is started.
#[tokio::test]
async fn two_computers_of_one_name_have_a_number_also_for_an_agent() {
    let (mut it, near, mut far) = Two::new().await;
    drop(near);
    it.ends(0);
    it.names[0] = "Desk".into();
    it.starts(0);
    let mut near = it.seat(0).await;
    near.open(it.boss);
    asks(&mut near, it.boss, &tool("find", json!({"words": "computers"}))).await;
    until(&mut near, "both", |s| answers(s).contains("| awake |")).await;
    let list = answers(&near);
    let name = |of: &str| {
        let line = list.lines().find(|it| it.contains(of)).unwrap();
        line.split(" | ").next().unwrap().trim_start_matches("Got: ").to_owned()
    };
    let (this, other) = (name("| this one |"), name("| awake |"));
    let mut both = [this.as_str(), other.as_str()];
    both.sort_unstable();
    assert_eq!(both, ["Desk", "Desk 2"], "{list}");
    let what = json!({"name": "There", "words": "say One", "computer": other});
    asks(&mut near, it.boss, &tool("start", what)).await;
    let id = helper(&mut far, it.boss, "There").await.id;
    let row = until_row(&mut near, id, "it is done", |it| !it.busy() && it.line == "One").await;
    assert_eq!(row.on.unwrap().host.name, other);
    until(&mut near, "where it is", |s| answers(s).contains(&format!("\"There\" on {other} as your helper"))).await;
    let steps = json!([{"words": "say Two", "helper": true, "computer": other}]);
    asks(&mut near, it.boss, &tool("plan", json!({"title": "Till", "steps": steps}))).await;
    until(&mut near, "the plan", |s| plan(s).is_some()).await;
    assert_eq!(plan(&near).unwrap().steps[0].on.as_ref().map(|it| &it.name), Some(&other));
    until_row(&mut near, it.boss, "its turn is over", |it| !it.busy()).await;
    for seat in [&mut near, &mut far] {
        let nova = rows(seat).values().find(|it| it.name == "Nova").unwrap().id;
        seat.does(Act::Nick { id: nova, nick: "Attic".into() }).await;
    }
    let what = json!({"name": "Where", "words": "say One", "computer": "attic"});
    asks(&mut near, it.boss, &tool("start", what)).await;
    until(&mut near, "which one", |s| answers(s).contains("Several computers are called that")).await;
    assert_eq!(helpers(&near, it.boss).len(), 1);
}

/// Nova is set up anew there, so another one answers on the same way. It has the name that the old one had, without a number.
#[tokio::test]
async fn one_that_is_set_up_anew_keeps_its_name() {
    let (mut it, mut near, far) = Two::new().await;
    near.open(it.boss);
    let empty = it.copies(1);
    asks(&mut near, it.boss, &starts("Old", "say One")).await;
    until(&mut near, "the first", |s| came(s, it.boss).len() == 1).await;
    drop(far);
    it.ends(1);
    for one in std::fs::read_dir(empty.path()).unwrap() {
        let one = one.unwrap();
        if one.file_name().to_string_lossy().starts_with("nova.db") {
            std::fs::remove_file(one.path()).unwrap();
        }
    }
    it.goes_back(1, &empty);
    it.starts(1);
    asks(&mut near, it.boss, &tool("find", json!({"words": "computers"}))).await;
    until(&mut near, "it is there", |s| answers(s).contains("| awake |")).await;
    assert!(answers(&near).contains("\nDesk | awake |"), "{}", answers(&near));
}

/// That computer goes back to a copy from before the helper. What stands here is all that is left of it, and it stays.
#[tokio::test]
async fn an_older_copy_there_deletes_nothing_here() {
    let (mut it, mut near, far) = Two::new().await;
    near.open(it.boss);
    drop(far);
    it.ends(1);
    let kept = it.copies(1);
    it.starts(1);
    let mut far = it.seat(1).await;
    asks(&mut near, it.boss, &starts("Works", "say Half of it\nwait")).await;
    let id = helper(&mut far, it.boss, "Works").await.id;
    let mut look = it.seat(0).await;
    look.open(id);
    look.until_said("Half of it").await;
    drop(far);
    it.ends(1);
    it.goes_back(1, &kept);
    it.starts(1);
    until(&mut near, "what the boss hears", |s| !came(s, it.boss).is_empty()).await;
    let heard = came(&near, it.boss).join("\n");
    assert!(heard.contains("knows nothing of it any more") && !heard.contains("deleted"), "{heard}");
    let row = until_row(&mut near, id, "its row says so", |it| !it.busy()).await;
    assert!(row.line.contains("knows nothing of it any more"), "{}", row.line);
    let mut look = it.seat(0).await;
    look.open(id);
    look.until_said("Half of it").await;
}

/// The same from before the rights got narrower. It hears them again before any words.
#[tokio::test]
async fn an_older_copy_there_gets_the_rights_of_now() {
    let (mut it, mut near, mut far) = Two::new().await;
    near.open(it.boss);
    asks(&mut near, it.boss, &starts("Works", "say One")).await;
    let id = helper(&mut far, it.boss, "Works").await.id;
    until_row(&mut far, id, "it rests", |it| !it.busy() && it.line == "One").await;
    drop(far);
    it.ends(1);
    let kept = it.copies(1);
    it.starts(1);
    near.does(Act::RightsHere { thing: it.boss, rights: Some(Rights::Reads) }).await;
    asks(&mut near, it.boss, &tool("say", json!({"to": id.0, "words": "say Two"}))).await;
    until_row(&mut near, id, "it did that", |it| !it.busy() && it.line == "Two").await;
    assert!(it.told(1).contains("rights Reads"));
    it.ends(1);
    it.goes_back(1, &kept);
    // These wait already when it is there again.
    asks(&mut near, it.boss, &tool("say", json!({"to": id.0, "words": "say Three"}))).await;
    until(&mut near, "it is on its way", |s| answers(s).matches("Told ").count() == 2).await;
    it.starts(1);
    until_told(&it, 1, "say Three").await;
    assert!(it.told(1).contains("rights Reads"), "{}", it.told(1));
}

/// The same from before many of its words. What it says since stands where others stood here, and a question can be answered.
#[tokio::test]
async fn a_question_after_an_older_copy_there_is_answered_here() {
    let (mut it, mut near, mut far) = Two::new().await;
    near.open(it.boss);
    near.does(Act::RightsHere { thing: it.boss, rights: Some(Rights::Asks) }).await;
    asks(&mut near, it.boss, &starts("Works", "say One")).await;
    let id = helper(&mut far, it.boss, "Works").await.id;
    until_row(&mut near, id, "it rests", |it| !it.busy() && it.line == "One").await;
    drop(far);
    it.ends(1);
    let kept = it.copies(1);
    it.starts(1);
    for words in ["say Old two", "say Old three", "say Old four"] {
        asks(&mut near, it.boss, &tool("say", json!({"to": id.0, "words": words}))).await;
        until_row(&mut near, id, words, |it| !it.busy() && it.line == words[4..]).await;
    }
    it.ends(1);
    it.goes_back(1, &kept);
    it.starts(1);
    until_row(&mut near, id, "as it is there", |it| !it.busy() && it.line == "One").await;
    asks(&mut near, it.boss, &tool("say", json!({"to": id.0, "words": "ask rm old\nsay Allowed"}))).await;
    until_row(&mut near, id, "it asks", |it| it.mark == Mark::Asks).await;
    let mut look = it.seat(0).await;
    look.open(id);
    until(&mut look, "the question", |s| question(s, id).is_some()).await;
    assert!(!format!("{:?}", look.talk()).contains("Old four"), "that was never said there: {:?}", look.talk());
    look.does(Act::Answer { ask: question(&look, id).unwrap(), answer: Answer::Allow }).await;
    until_row(&mut near, id, "it went on", |it| !it.busy() && it.line == "Allowed").await;
}

/// The same from before its last words. The helper is there, and nobody will ever answer these.
#[tokio::test]
async fn words_that_an_older_copy_there_does_not_know_are_not_waited_for() {
    let (mut it, mut near, mut far) = Two::new().await;
    near.open(it.boss);
    asks(&mut near, it.boss, &starts("Works", "say One")).await;
    let id = helper(&mut far, it.boss, "Works").await.id;
    until(&mut near, "the first", |s| came(s, it.boss).len() == 1).await;
    until_row(&mut far, id, "it rests", |it| !it.busy() && it.line == "One").await;
    drop(far);
    it.ends(1);
    let kept = it.copies(1);
    it.starts(1);
    let ask = json!({"to": id.0, "words": "say Half of it\nwait", "wait": true});
    asks(&mut near, it.boss, &tool("say", ask)).await;
    until_told(&it, 1, "Half of it").await;
    let mut look = it.seat(0).await;
    look.open(id);
    look.until_said("Half of it").await;
    it.ends(1);
    it.goes_back(1, &kept);
    it.starts(1);
    let says = "does not know your message any more";
    until(&mut near, "nobody will answer", |s| (answers(s) + &came(s, it.boss).join("")).contains(says)).await;
    until_row(&mut near, id, "it rests as it does there", |it| !it.busy() && it.line == "One").await;
}

/// This computer goes back to a copy from when the helper worked. What came of it was fetched before, and comes again.
#[tokio::test]
async fn an_older_copy_here_hears_again_what_came_of_it() {
    let (mut it, mut near, mut far) = Two::new().await;
    near.open(it.boss);
    asks(&mut near, it.boss, &starts("Works", "sleep 3000\nsay Found it")).await;
    let id = helper(&mut far, it.boss, "Works").await.id;
    until_row(&mut near, id, "at work", |it| it.busy() && !it.line.starts_with("On its way")).await;
    until_row(&mut near, it.boss, "its turn is over", |it| it.line.starts_with("Waiting for")).await;
    drop(near);
    it.ends(0);
    let kept = it.copies(0);
    it.starts(0);
    let mut near = it.seat(0).await;
    near.open(it.boss);
    until(&mut near, "the first time", |s| came(s, it.boss).join("").contains("Found it")).await;
    // It said that it has it, and that computer forgot it.
    tokio::time::sleep(Duration::from_secs(1)).await;
    drop(near);
    it.ends(0);
    it.goes_back(0, &kept);
    it.starts(0);
    let mut near = it.seat(0).await;
    near.open(it.boss);
    until(&mut near, "it comes again", |s| came(s, it.boss).join("").contains("Found it")).await;
    assert_eq!(came(&near, it.boss).len(), 1);
}

/// The step stopped, and said why. This computer goes back to a copy from when it was at work, and hears that again.
#[tokio::test]
async fn an_older_copy_here_hears_again_why_a_step_stopped() {
    let (mut it, mut near, _far) = Two::new().await;
    let no = tool("plan", json!({"state": "stopped", "came": "There is no till"}));
    let steps = json!([{"words": format!("sleep 3000\n{no}"), "helper": true, "computer": "Desk"}]);
    asks(&mut near, it.boss, &tool("plan", json!({"title": "Till", "steps": steps}))).await;
    until(&mut near, "the plan", |s| plan(s).is_some()).await;
    until_row(&mut near, it.boss, "its turn is over", |it| !it.busy()).await;
    near.does(Act::Plan(plan(&near).unwrap().start())).await;
    let works = |it: &Thing| it.busy() && !it.line.starts_with("On its way");
    until(&mut near, "it works there", |s| helpers(s, it.boss).iter().any(works)).await;
    drop(near);
    it.ends(0);
    let kept = it.copies(0);
    it.starts(0);
    let mut near = it.seat(0).await;
    let over = |s: &Seat| plan(s).is_some_and(|it| !it.steps[0].at_work());
    until(&mut near, "it stopped", over).await;
    // It said that it has it.
    tokio::time::sleep(Duration::from_secs(1)).await;
    drop(near);
    it.ends(0);
    it.goes_back(0, &kept);
    it.starts(0);
    let mut near = it.seat(0).await;
    until(&mut near, "it is over again", over).await;
    let state = plan(&near).unwrap().steps[0].state.clone();
    assert!(matches!(&state, plans::State::Stopped(why) if why.contains("no till")), "{state:?}");
}

/// A computer that was set up from a copy of another one says that it is that one. It gets none of its orders, what it says
/// of its helpers does not count, and nothing is started on either by that name.
#[tokio::test]
async fn a_copy_of_a_computer_is_not_taken_for_it() {
    let (it, mut near, mut far) = Two::new().await;
    near.open(it.boss);
    asks(&mut near, it.boss, &starts("Works", "say One")).await;
    let id = helper(&mut far, it.boss, "Works").await.id;
    let row = until_row(&mut near, id, "it rests", |it| !it.busy() && it.line == "One").await;
    *it.wire.twin.lock().unwrap() = Some(serde_json::to_value(row.on.unwrap().host).unwrap());
    asks(&mut near, it.boss, &tool("find", json!({"words": "computers"}))).await;
    until(&mut near, "both", |s| answers(s).contains("says that it is the same computer")).await;
    it.wire.hiccup();
    asks(&mut near, it.boss, &tool("say", json!({"to": id.0, "words": "say A secret"}))).await;
    until_row(&mut near, id, "the right one did it", |it| !it.busy() && it.line == "A secret").await;
    asks(&mut near, it.boss, &starts("Second", "say Two")).await;
    until(&mut near, "which one", |s| answers(s).contains("Two computers say that they are Desk")).await;
    assert_eq!(helpers(&near, it.boss).len(), 1);
    assert!(it.wire.to_twin.lock().unwrap().is_empty(), "{:?}", it.wire.to_twin.lock().unwrap());
}

/// What the last words of helper `n` can be: its own, or those with which it went on after its engine ended.
fn says_its_end(n: usize, words: &str) -> bool {
    words.contains(&format!("Found {n}")) || words.contains("I went on")
}

/// Not once was one of them shown here as done before it had said its end.
fn never_done_too_early(seat: &Seat, boss: ThingId) {
    for down in &seat.heard {
        let Down::Rows { rows, .. } = down else { continue };
        for row in rows {
            let Row::Thing(it) = row else { continue };
            // One that was only just made has no words yet, and no mark that says done.
            let new = it.mark == Mark::Idle && it.line.is_empty();
            if it.from != Some(boss) || new || it.busy() || it.mark == Mark::Stopped {
                continue;
            }
            let n = it.name.trim_start_matches("Helper ").parse().unwrap();
            assert!(says_its_end(n, &it.line), "{} looks done: {:?} {}", it.name, it.mark, it.line);
        }
    }
}

/// Ten helpers while the line breaks again and again, each engine ends in the middle, and both computers get another name.
/// Each begins once, says each thing once, and nobody hears that one is done that is not.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_storm_loses_no_helper_and_starts_none_twice() {
    const ALL: usize = 10;
    let (mut it, mut near, far) = Two::new().await;
    drop(far);
    let one = |n| starts(&format!("Helper {n}"), &format!("say Begins {n}\nsleep {}\nsay Found {n}", 300 + n * 190));
    let all: Vec<_> = (0..ALL).map(one).collect();
    // They begin while each line breaks after a moment. The moments grow, so that a slow computer gets through in the end.
    let hiccups = {
        let wire = it.wire.clone();
        tokio::spawn(async move {
            for n in 0.. {
                tokio::time::sleep(Duration::from_millis(110 + n * 37 % 90 + n * 12)).await;
                wire.hiccup();
            }
        })
    };
    asks(&mut near, it.boss, &all.join("\n")).await;
    // A slow computer may not find the other one in between. Then its agent hears that nothing was started, and that holds:
    // it asks for that one again, and each is still there once.
    near.open(it.boss);
    let refused = |s: &Seat| answers(s).matches("othing was started").count();
    until(&mut near, "each has begun or was refused", |s| helpers(s, it.boss).len() + refused(s) == ALL).await;
    hiccups.abort();
    let begun: Vec<_> = helpers(&near, it.boss).into_iter().map(|it| it.name).collect();
    let again: Vec<_> = (0..ALL).filter(|n| !begun.contains(&format!("Helper {n}"))).map(one).collect();
    assert!(!begun.is_empty(), "some get through");
    if !again.is_empty() {
        asks(&mut near, it.boss, &again.join("\n")).await;
    }
    until(&mut near, "all have begun", |s| helpers(s, it.boss).len() == ALL).await;
    let breaks = {
        let wire = it.wire.clone();
        tokio::spawn(async move {
            for n in 0..40_u64 {
                tokio::time::sleep(Duration::from_millis(17 + n * 37 % 90)).await;
                if n % 7 == 3 {
                    wire.cut();
                    tokio::time::sleep(Duration::from_millis(60)).await;
                    wire.mend();
                } else {
                    wire.hiccup();
                }
            }
        })
    };
    tokio::time::sleep(Duration::from_millis(300)).await;
    // The line alone cuts nobody off: that is only for one whose engine ended under it.
    let mut far = it.seat(1).await;
    until(&mut far, "all are there", |s| helpers(s, it.boss).len() == ALL).await;
    for it in helpers(&far, it.boss).iter().chain(&helpers(&near, it.boss)) {
        assert_ne!(it.mark, Mark::Stopped, "{}", it.name);
    }
    drop(far);
    // The one that works ends in the middle, and comes back with a newer name.
    it.ends(1);
    it.names[1] = "Workshop".into();
    tokio::time::sleep(Duration::from_millis(200)).await;
    it.starts(1);
    tokio::time::sleep(Duration::from_millis(500)).await;
    // And the one that waits for them.
    never_done_too_early(&near, it.boss);
    drop(near);
    it.ends(0);
    it.names[0] = "Travel".into();
    it.starts(0);
    let mut near = it.seat(0).await;
    near.open(it.boss);
    breaks.await.unwrap();
    until(&mut near, "all rest", |s| {
        let all = helpers(s, it.boss);
        all.len() == ALL
            && all.iter().all(|it| {
                !it.busy() && it.on.as_ref().is_some_and(|on| on.host.name == "Workshop" && on.away.is_none())
            })
    })
    .await;
    let mut far = it.seat(1).await;
    until(&mut far, "the same are there", |s| helpers(s, it.boss).len() == ALL).await;
    let (here, there) = (helpers(&near, it.boss), helpers(&far, it.boss));
    // None is lost: each that began is on both sides.
    let ids = |all: &[Thing]| all.iter().map(|it| it.id).collect::<std::collections::BTreeSet<_>>();
    assert_eq!(ids(&here), ids(&there));
    // None was started twice: ten rows there have ten names, and below each was told its first words once.
    let names: std::collections::BTreeSet<_> = here.iter().map(|it| it.name.clone()).collect();
    assert_eq!(names.len(), ALL, "none was started twice: {names:?}");
    // Done, or cut off: one whose program had not said that it heard is not told a second time, and that is said.
    let ends = |s: &Seat, n: usize| {
        let all = came(s, it.boss).join("\n");
        ["is done", "was cut off in the middle"].map(|end| all.matches(&format!("\"Helper {n}\" {end}")).count())
    };
    until(&mut near, "what came of each", |s| (0..ALL).all(|n| ends(s, n) != [0, 0])).await;
    // None is shown as done that is not, then or now, and nobody hears it of one.
    never_done_too_early(&near, it.boss);
    for n in 0..ALL {
        let done = |it: &&String| it.contains(&format!("\"Helper {n}\" is done"));
        for words in came(&near, it.boss).iter().filter(done) {
            assert!(says_its_end(n, words), "{words}");
        }
    }
    // The talk is the same on both, in the same order, with each message once.
    for id in ids(&here) {
        let (mut one, mut other) = (it.seat(0).await, it.seat(1).await);
        one.open(id);
        other.open(id);
        // One that was cut off goes on by itself there, and then says that.
        let cut = here.iter().any(|it| it.id == id && it.mark == Mark::Stopped);
        let n = here.iter().find(|it| it.id == id).unwrap().name.trim_start_matches("Helper ").parse().unwrap();
        let said = |s: &Seat| cut || says_its_end(n, &answers(s));
        until(&mut one, "its talk here", said).await;
        until(&mut other, "its talk there", said).await;
        let ended = |s: &Seat| s.items().iter().any(|i| matches!(i.body, Body::Ended(_)));
        until(&mut one, "its end here", ended).await;
        until(&mut other, "its end there", ended).await;
        let whole = |s: &Seat| s.items().into_iter().map(|i| (i.id, i.n, i.body)).collect::<Vec<_>>();
        assert_eq!(whole(&one), whole(&other));
        let begun = one.talk().iter().filter(|said| said.0.is_some() && said.1.starts_with("say Begins")).count();
        assert_eq!(begun, 1);
        // What is called cut off had not said its end. One that had is called done.
        assert!(!cut || !says_its_end(n, &answers(&other)), "{}", answers(&other));
    }
    let told = it.told(1);
    for n in 0..ALL {
        let row = here.iter().find(|it| it.name == format!("Helper {n}")).unwrap();
        let cut = row.mark == Mark::Stopped;
        // The engine can end when its program runs and has not got the words yet. Then it is cut off, and that is said.
        let heard = told.matches(&format!("Begins {n} /")).count();
        assert!(heard == 1 || heard == 0 && cut, "helper {n} was told its words {heard} times: {told}");
        let is = if cut { [0, 1] } else { [1, 0] };
        assert_eq!(ends(&near, n), is, "what came of helper {n} came once: {:?}", came(&near, it.boss));
    }
}

/// The person does it, and once more when that computer was just away.
async fn does_at_last(seat: &mut Seat, act: Act) {
    let tries = async {
        loop {
            match seat.act(act.clone()).await {
                Outcome::Ok => return,
                Outcome::No(why) if why.words.contains("is offline") => {
                    tokio::time::sleep(Duration::from_millis(30)).await
                }
                Outcome::No(why) => panic!("{act:?}: {}", why.words),
            }
        }
    };
    timeout(LONG_ENOUGH, tries).await.expect("the line is up again and again");
}

/// Stops, words after them, answers and narrower rights while the line breaks again and again, and the engine that wants them
/// ends in the middle. Each is done there once, and each agent is told each of its words once.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_storm_does_each_stop_word_answer_and_right_once() {
    const EACH: usize = 3;
    let (mut it, mut near, far) = Two::new().await;
    drop(far);
    near.does(Act::RightsHere { thing: it.boss, rights: Some(Rights::Asks) }).await;
    let kinds: [(&str, fn(usize) -> String); 4] = [
        ("Stops", |n| format!("say Begins Stops {n}\nwait")),
        ("Asks", |n| format!("ask rm old\nsay Allowed Asks {n}")),
        ("Rests", |n| format!("say Begins Rests {n}")),
        ("Halts", |n| format!("say Begins Halts {n}")),
    ];
    let all = || kinds.iter().flat_map(|(kind, words)| (0..EACH).map(move |n| (format!("{kind} {n}"), words(n))));
    asks(&mut near, it.boss, &all().map(|(name, words)| starts(&name, &words)).collect::<Vec<_>>().join("\n")).await;
    let mut ids = std::collections::BTreeMap::new();
    for (name, _) in all() {
        let id = helper(&mut near, it.boss, &name).await.id;
        until_row(&mut near, id, "as far as it comes by itself", |it| match name.split(' ').next().unwrap() {
            "Stops" => it.busy() && it.line == "Writing",
            "Asks" => it.mark == Mark::Asks,
            _ => !it.busy() && it.line.starts_with("Begins"),
        })
        .await;
        ids.insert(name, id);
    }
    let mut questions = vec![];
    for n in 0..EACH {
        let id = ids[&format!("Asks {n}")];
        near.open(id);
        until(&mut near, "the question", |s| question(s, id).is_some()).await;
        questions.push(question(&near, id).unwrap());
    }
    until_row(&mut near, it.boss, "its turn is over", |it| !it.busy() || it.line.starts_with("Waiting for")).await;
    let says = |kind: &str, words: &str| {
        let one = |n| {
            let name = format!("{kind} {n}");
            // They work for a while, so that a stop that comes a second time would end them.
            tool("say", json!({"to": ids[&name].0, "words": format!("sleep 1200\nsay {words} {name}")}))
        };
        (0..EACH).map(one).collect::<Vec<_>>().join("\n")
    };
    near.open(it.boss);
    let told = |s: &Seat, n: usize| answers(s).matches("Told ").count() == n;
    // These are stopped before their words got there, so the stop finds them at rest. When it comes again, it is not about the
    // words that came later.
    it.wire.cut();
    asks(&mut near, it.boss, &says("Halts", "Never")).await;
    until(&mut near, "they are on their way", |s| told(s, EACH)).await;
    for n in 0..EACH {
        does_at_last(&mut near, Act::Stop { thing: ids[&format!("Halts {n}")] }).await;
    }
    asks(&mut near, it.boss, &says("Halts", "Later")).await;
    until(&mut near, "they are on their way", |s| told(s, 2 * EACH)).await;
    it.wire.no_done.store(true, SeqCst);
    it.wire.mend();
    let breaks = {
        let wire = it.wire.clone();
        tokio::spawn(async move {
            for n in 0..60_u64 {
                // The moments grow, so that a slow computer gets through in the end.
                tokio::time::sleep(Duration::from_millis(17 + n * 37 % 90 + n * 3)).await;
                // Now and then it is lost that something was done, so it comes there again.
                wire.no_done.store(n % 5 < 3 && n < 50, SeqCst);
                if n % 7 == 3 {
                    wire.cut();
                    tokio::time::sleep(Duration::from_millis(60)).await;
                    wire.mend();
                } else {
                    wire.hiccup();
                }
            }
        })
    };
    asks(&mut near, it.boss, &says("Rests", "Later")).await;
    for n in 0..EACH {
        does_at_last(&mut near, Act::Stop { thing: ids[&format!("Stops {n}")] }).await;
        does_at_last(&mut near, Act::Answer { ask: questions[n], answer: Answer::Allow }).await;
    }
    asks(&mut near, it.boss, &says("Stops", "Later")).await;
    // All that is still to be done there is kept.
    until(&mut near, "both are on their way", |s| told(s, 4 * EACH)).await;
    drop(near);
    it.ends(0);
    it.starts(0);
    let mut near = it.seat(0).await;
    for name in ids.keys().filter(|it| !it.starts_with("Asks")) {
        until_row(&mut near, ids[name], "the later words", |it| !it.busy() && it.line == format!("Later {name}")).await;
    }
    does_at_last(&mut near, Act::RightsHere { thing: it.boss, rights: Some(Rights::Reads) }).await;
    asks(&mut near, it.boss, &says("Rests", "Last")).await;
    breaks.await.unwrap();
    let end = |name: &str| {
        let word = match name.split(' ').next().unwrap() {
            "Stops" | "Halts" => "Later",
            "Asks" => "Allowed",
            _ => "Last",
        };
        format!("{word} {name}")
    };
    let mut far = it.seat(1).await;
    for seat in [&mut near, &mut far] {
        for (name, id) in &ids {
            let row = until_row(seat, *id, "its end", |it| !it.busy() && it.line == end(name)).await;
            assert_ne!(row.mark, Mark::Stopped, "{name}");
        }
    }
    let told = it.told(1);
    for (name, _) in all() {
        let words: &[&str] = match name.split(' ').next().unwrap() {
            "Stops" | "Halts" => &["Begins", "Later"],
            "Asks" => &["Allowed"],
            _ => &["Begins", "Later", "Last"],
        };
        for word in words {
            let words = format!("say {word} {name}");
            assert_eq!(told.matches(&words).count(), 1, "\"{words}\" was told once: {told}");
        }
    }
    assert!(!told.contains("say Never"), "{told}");
    // The rights were there before the words that came after them.
    let at = |words: &str| told.find(words).unwrap_or_else(|| panic!("{words} is not in {told}"));
    for n in 0..EACH {
        assert!(at("rights Reads") < at(&format!("say Last Rests {n}")));
    }
}

/// Both computers with these agents beside the pretend one.
async fn with_agents(here: serde_json::Value, there: serde_json::Value) -> (Two, Seat, Seat) {
    let (mut it, near, far) = Two::new().await;
    drop((near, far));
    for (which, all) in [(0, here), (1, there)] {
        it.ends(which);
        std::fs::write(it.folders[which].path().join("others.json"), all.to_string()).unwrap();
    }
    it.starts(1);
    it.starts(0);
    let (mut near, mut far) = (it.seat(0).await, it.seat(1).await);
    // Their models are known only when each was looked at.
    for seat in [&mut near, &mut far] {
        let knows = |s: &Seat| {
            s.heard.iter().any(|it| {
                matches!(it, Down::Got { got: Ok(Got::Agents(all)), .. } if all.iter().all(|it| !it.models.is_empty()))
            })
        };
        let looks = async {
            while !knows(seat) {
                seat.up(&Up::Get { id: 9_999, get: Get::Agents });
                tokio::time::sleep(Duration::from_millis(50)).await;
                while timeout(Duration::from_millis(20), seat.hear()).await.is_ok() {}
            }
        };
        timeout(LONG_ENOUGH, looks).await.expect("their models");
    }
    near.open(it.boss);
    (it, near, far)
}

/// The person stops it while another model still waits for the line. A stop here withdraws that too, so nobody goes on there.
#[tokio::test]
async fn a_stop_also_withdraws_a_switch_that_waits_for_the_line() {
    let (it, mut near, mut far) = Two::new().await;
    near.open(it.boss);
    asks(&mut near, it.boss, &starts("Count", "deaf\nsay One\nwait")).await;
    let id = helper(&mut far, it.boss, "Count").await.id;
    until_row(&mut near, id, "it works", |it| it.busy() && it.line == "Writing").await;
    until_row(&mut near, it.boss, "its turn is over", |it| !it.busy() || it.line.starts_with("Waiting for")).await;
    it.wire.cut();
    let other = json!({"to": id.0, "model": "low", "when": "instead"});
    asks(&mut near, it.boss, &tool("say", other)).await;
    let told = |s: &Seat| ["goes on with", "is to work with"].iter().any(|it| answers(s).contains(it));
    until(&mut near, "it is told", told).await;
    does_at_last(&mut near, Act::Stop { thing: id }).await;
    it.wire.mend();
    until_row(&mut near, id, "it is stopped", |it| !it.busy()).await;
    tokio::time::sleep(Duration::from_secs(3)).await;
    let mut far = it.seat(1).await;
    let row = until_row(&mut far, id, "there", |_| true).await;
    assert!(!row.busy(), "{:?} {}", row.mark, row.line);
    assert_eq!(
        it.told(1).matches("\nstart ").count() + usize::from(it.told(1).starts_with("start ")),
        1,
        "{}",
        it.told(1)
    );
}

/// A step names only a model, as `start` can: here and there it is one of another agent.
#[tokio::test]
async fn a_step_elsewhere_finds_the_agent_of_a_model_as_one_here_does() {
    let all = json!({"codex": ["sol"]});
    let (it, mut near, _far) = with_agents(all.clone(), all).await;
    let steps = json!([
        {"words": "say Here", "helper": true, "model": "sol", "needs": []},
        {"words": "say There", "helper": true, "model": "sol", "computer": "Desk", "needs": []},
    ]);
    asks(&mut near, it.boss, &tool("plan", json!({"title": "Till", "steps": steps}))).await;
    until(&mut near, "the plan", |s| plan(s).is_some()).await;
    until_row(&mut near, it.boss, "its turn is over", |it| !it.busy()).await;
    near.does(Act::Plan(plan(&near).unwrap().start())).await;
    let over = |it: &plans::Step| matches!(it.state, plans::State::Done | plans::State::Stopped(_));
    until(&mut near, "both are over", |s| plan(s).unwrap().steps.iter().all(over)).await;
    let states: Vec<_> = plan(&near).unwrap().steps.iter().map(|it| it.state.clone()).collect();
    assert_eq!(states, [plans::State::Done, plans::State::Done]);
}

/// The same with a helper on this computer, to compare.
#[tokio::test]
async fn a_stop_here_withdraws_a_switch() {
    let (it, mut near, _far) = Two::new().await;
    near.open(it.boss);
    let what = json!({"name": "Count", "words": "deaf\nsay One\nwait"});
    asks(&mut near, it.boss, &tool("start", what)).await;
    let id = helper(&mut near, it.boss, "Count").await.id;
    until_row(&mut near, id, "it works", |it| it.busy() && it.line == "Writing").await;
    until_row(&mut near, it.boss, "its turn is over", |it| !it.busy() || it.line.starts_with("Waiting for")).await;
    let before = it.told(0).matches("start ").count();
    near.does(Act::Switch {
        thing: id,
        pick: Pick { agent: "pretend".into(), model: None, effort: Some("low".into()) },
    })
    .await;
    near.does(Act::Stop { thing: id }).await;
    until_row(&mut near, id, "it is stopped", |it| !it.busy()).await;
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert!(!it.told(0).contains("Go on with this task"), "{before}");
}

/// Calls a tool as the boss, by hand, so that the same call can come a second time as after a line that broke.
async fn calls(it: &Two, proof: &str, id: ActId, want: serde_json::Value) -> Result<Got, No> {
    let mut seat = it.seat(0).await;
    seat.up(&json!({"get": {"id": 7, "get": {"use": {"proof": proof, "id": id, "want": want}}}}));
    loop {
        if let Down::Got { got, .. } = seat.hear().await.unwrap() {
            return got;
        }
    }
}

async fn proves(it: &Two, near: &mut Seat) -> String {
    near.open(it.boss);
    asks(near, it.boss, "proof\nwait").await;
    let words = |s: &Seat| {
        s.items().into_iter().find_map(|i| match i.body {
            Body::Words { text, .. } if text.len() == 32 => Some(text),
            _ => None,
        })
    };
    until(near, "its proof", |s| words(s).is_some()).await;
    words(near).unwrap()
}

/// The line of the agent breaks while the other computer is still asked, and the same `start` comes again.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_same_start_that_comes_again_is_done_once() {
    let (it, mut near, mut far) = Two::new().await;
    let proof = proves(&it, &mut near).await;
    let (id, want) = (ActId::new(), json!({"start": {"words": "say Counted", "name": "Count", "computer": "Desk"}}));
    let (one, other) = tokio::join!(calls(&it, &proof, id, want.clone()), calls(&it, &proof, id, want));
    assert!(one.is_ok() && other.is_ok(), "{one:?} {other:?}");
    let row = helper(&mut far, it.boss, "Count").await;
    until_row(&mut near, row.id, "it is done", |it| !it.busy() && it.line == "Counted").await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(it.told(1).matches("say Counted").count(), 1, "{}", it.told(1));
}

/// A Stop waits for the line, and words of its boss do too. The Stop takes them back, and it is not for what somebody
/// at the other computer began there meanwhile.
#[tokio::test]
async fn a_stop_with_words_that_wait_ends_nothing_that_began_there_since() {
    let (it, mut near, mut far) = Two::new().await;
    near.open(it.boss);
    asks(&mut near, it.boss, &starts("Waits", "wait")).await;
    let id = helper(&mut far, it.boss, "Waits").await.id;
    until_row(&mut far, id, "at work there", |it| it.busy()).await;
    let row = until_row(&mut near, id, "at work here", |it| it.busy() && !it.line.starts_with("On its way")).await;
    it.wire.cut();
    until_row(&mut near, id, "that one is away", |it| it.on.as_ref().unwrap().away.is_some()).await;
    asks(&mut near, it.boss, &tool("say", json!({"to": id.0, "words": "say Never this"}))).await;
    until(&mut near, "told", |s| answers(s).matches("Told ").count() == 1).await;
    near.does(row.halt(false)).await;
    let there = until_row(&mut far, id, "at work there", |it| it.busy()).await;
    far.does(there.halt(false)).await;
    until_row(&mut far, id, "it stopped there", |it| !it.busy()).await;
    far.does(say(id, "hold\nsay Something else", How::Next)).await;
    until_row(&mut far, id, "at something else", |it| it.busy()).await;
    it.wire.mend();
    until_row(&mut near, id, "that one is here", |it| it.on.as_ref().unwrap().away.is_none()).await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    std::fs::write(it.folders[1].path().join("go"), "").unwrap();
    let row = until_row(&mut far, id, "it rests there", |it| !it.busy() && it.task > there.task).await;
    assert_eq!(&*row.line, "Something else", "a Stop from before ended it");
    assert!(!it.told(1).contains("Never this"));
}
