//! Two engines, each with its own folder, and the line between them. What an agent on one of them has on the other is seen
//! here from both sides.
#![allow(clippy::unwrap_used)]

use crate::house::{self, LONG_ENOUGH, Seat, say};
use nova_host::{Limits, Options, Pretend, Within};
use nova_link::{Accepted, Computer, Door, Later, Outside, Road, Stream, Way};
use nova_model::*;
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

/// The way from the first computer to the second. It can be cut, and mended.
struct Wire {
    door: Mutex<Option<mpsc::Sender<Accepted>>>,
    up: AtomicBool,
    paired: AtomicBool,
    cuts: watch::Sender<u32>,
    dialed: AtomicUsize,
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
    fn dial(&self) -> Later<'_, io::Result<Box<dyn Stream>>> {
        Box::pin(async {
            let away = || io::Error::from(io::ErrorKind::NotConnected);
            if !self.0.up.load(SeqCst) {
                return Err(away());
            }
            self.0.dialed.fetch_add(1, SeqCst);
            let door = self.0.door.lock().unwrap().clone().ok_or_else(away)?;
            let (near, near_end) = tokio::io::duplex(1 << 16);
            let (far, far_end) = tokio::io::duplex(1 << 16);
            let mut cuts = self.0.cuts.subscribe();
            tokio::spawn(async move {
                let (mut a, mut to_a) = tokio::io::split(near_end);
                let (mut b, mut to_b) = tokio::io::split(far_end);
                async fn pump(from: &mut (impl AsyncReadExt + Unpin), to: &mut (impl AsyncWriteExt + Unpin)) {
                    let mut some = [0; 4096];
                    while let Ok(n) = from.read(&mut some).await
                        && n > 0
                        && to.write_all(&some[..n]).await.is_ok()
                    {}
                }
                tokio::select! {
                    () = pump(&mut a, &mut to_b) => {}
                    () = pump(&mut b, &mut to_a) => {}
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

struct Paired(Arc<Wire>);

impl Outside for Paired {
    fn look(&self) -> Later<'_, io::Result<Option<Way>>> {
        Box::pin(async { Ok(None) })
    }

    fn paired(&self) -> Later<'_, io::Result<Vec<Computer>>> {
        Box::pin(async {
            let is = self.0.paired.load(SeqCst);
            let there = || Computer { id: "the second".into(), road: Box::new(Way2(self.0.clone())) };
            Ok(is.then(there).into_iter().collect())
        })
    }
}

struct Gate(mpsc::Receiver<Accepted>, Option<Arc<Wire>>);

impl Door for Gate {
    fn next(&mut self) -> Later<'_, io::Result<Box<dyn Stream>>> {
        Box::pin(std::future::pending())
    }

    fn admit(&mut self) -> Later<'_, io::Result<Accepted>> {
        Box::pin(async { self.0.recv().await.ok_or(io::ErrorKind::NotConnected.into()) })
    }

    fn outside(&self) -> Option<Arc<dyn Outside>> {
        self.1.clone().map(|wire| Arc::new(Paired(wire)) as _)
    }
}

fn engine(folder: &Path, name: &str, wire: Option<Arc<Wire>>) -> (mpsc::Sender<Accepted>, Within) {
    let options = Options {
        folder: folder.into(),
        name: name.into(),
        agents: vec![Arc::new(Pretend { log: folder.join("pretend.log") })],
        limits: Limits { hold: Duration::from_secs(2), ..Limits::default() },
        tools: Some((env!("CARGO_BIN_EXE_nova-host").into(), vec!["mcp".into(), folder.display().to_string()])),
        outside: vec![],
        keys: None,
    };
    let (door, take) = mpsc::channel(4);
    (door, Within::new(options, Some(Box::new(Gate(take, wire)))))
}

struct Two {
    folders: [tempfile::TempDir; 2],
    work: tempfile::TempDir,
    wire: Arc<Wire>,
    names: [String; 2],
    hosts: [Option<Within>; 2],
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
        let folders = [tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap()];
        let wire = Arc::new(Wire {
            door: Mutex::default(),
            up: AtomicBool::new(true),
            paired: AtomicBool::new(true),
            cuts: watch::Sender::new(0),
            dialed: AtomicUsize::new(0),
        });
        let mut it = Self {
            folders,
            work: tempfile::tempdir().unwrap(),
            wire,
            names: ["Laptop".into(), "Desk".into()],
            hosts: [None, None],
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
        let wire = (which == 0).then(|| self.wire.clone());
        let (door, host) = engine(self.folders[which].path(), &self.names[which], wire);
        if which == 1 {
            *self.wire.door.lock().unwrap() = Some(door);
        } else {
            // Nobody comes in there, and the door stays open.
            tokio::spawn(async move { door.closed().await });
        }
        self.hosts[which] = Some(host);
    }

    /// Ends one of them in the middle of whatever it does.
    async fn ends(&mut self, which: usize) {
        if let Some(mut host) = self.hosts[which].take() {
            host.end();
            let _ = timeout(LONG_ENOUGH, host.over()).await;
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

    /// What the agent of this one was told.
    fn told(&self, which: usize) -> String {
        std::fs::read_to_string(self.folders[which].path().join("pretend.log")).unwrap_or_default()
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
    seat.until(name, |s| helpers(s, of).iter().any(|it| it.name == name)).await;
    helpers(seat, of).into_iter().find(|it| it.name == name).unwrap()
}

async fn until_row(seat: &mut Seat, id: ThingId, what: &str, is: impl Fn(&Thing) -> bool) -> Thing {
    seat.until(what, |s| rows(s).get(&id).is_some_and(&is)).await;
    rows(seat).remove(&id).unwrap()
}

fn starts(name: &str, words: &str) -> String {
    format!("tool start {}", json!({"name": name, "words": words, "computer": "desk"}))
}

/// What came of others, as the boss got it.
fn came(seat: &Seat, boss: ThingId) -> Vec<String> {
    seat.talk().into_iter().filter(|it| it.0 == Some(Who::Agent(boss))).map(|it| it.1).collect()
}

fn answers(seat: &Seat) -> String {
    let line = |i: Item| match i.body {
        Body::Call(call) => Some(call.out),
        Body::Words { text, .. } => Some(text),
        _ => None,
    };
    seat.items().into_iter().filter_map(line).collect::<Vec<_>>().join("\n")
}

fn git(folder: &Path, args: &[&str]) {
    let who = ["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false"];
    let done = Command::new("git").current_dir(folder).args(who).args(args).output().unwrap();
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
    near.until("what came of it", |s| came(s, it.boss).iter().any(|it| it.contains("Forty two"))).await;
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
