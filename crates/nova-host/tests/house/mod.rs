//! A real engine with somebody else at the door. The door is a pretend one: what the road says about a key is one id.
#![allow(dead_code, clippy::unwrap_used)]

use nova_host::{Limits, Options, PretendKeys, Within};
use nova_link::{Accepted, Door, Ear, Later, Line, Local, Out, Road, Stream};
pub const LONG_ENOUGH: Duration = Duration::from_secs(20);

use nova_model::{
    rooms::{DoRoom, May, Room, See},
    *,
};
use std::{
    io,
    path::Path,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{sync::mpsc, time::timeout};

pub struct Other(mpsc::Receiver<Accepted>);

impl Door for Other {
    fn next(&mut self) -> Later<'_, io::Result<Box<dyn Stream>>> {
        Box::pin(std::future::pending())
    }
    fn admit(&mut self) -> Later<'_, io::Result<Accepted>> {
        Box::pin(async { self.0.recv().await.ok_or(io::ErrorKind::NotConnected.into()) })
    }
}

/// A window that remembers all it heard.
pub struct Seat {
    pub ear: Ear,
    pub line: Line,
    pub heard: Vec<Down>,
}

impl Seat {
    pub fn at(stream: Box<dyn Stream>) -> Self {
        Self::at_as(stream, "seat")
    }

    pub fn at_as(stream: Box<dyn Stream>, name: &str) -> Self {
        let (ear, line, send) = nova_link::open(stream);
        tokio::spawn(send);
        let seat = Self { ear, line, heard: vec![] };
        seat.up(&Up::Hello { protocol: PROTOCOL, window: name.into() });
        seat.up(&Up::Watch { since: None });
        seat
    }

    pub fn up(&self, up: &impl serde::Serialize) {
        self.line.send(Out::words(up).unwrap());
    }

    pub async fn hear(&mut self) -> io::Result<Down> {
        let down: Down = timeout(LONG_ENOUGH, self.ear.next()).await.expect("nothing came")?;
        self.heard.push(down.clone());
        Ok(down)
    }

    pub async fn act(&mut self, act: Act) -> Outcome {
        let id = ActId::new();
        self.up(&Up::Do(Do { id, act }));
        loop {
            if let Down::Done { id: done, outcome } = self.hear().await.unwrap()
                && done == id
            {
                return outcome;
            }
        }
    }

    pub async fn does(&mut self, act: Act) {
        let outcome = self.act(act).await;
        assert_eq!(outcome, Outcome::Ok);
    }

    pub async fn says(&mut self, thing: ThingId, text: &str) -> Outcome {
        self.act(say(thing, text, How::Next)).await
    }

    pub fn open(&self, thing: ThingId) {
        self.up(&Up::Open { thing, since: None, last: 100 });
    }

    /// The talk as this window has it now.
    pub fn items(&self) -> Vec<Item> {
        let mut all = std::collections::BTreeMap::new();
        for down in &self.heard {
            match down {
                Down::Items { items, anew, .. } => {
                    if *anew {
                        all.clear();
                    }
                    all.extend(items.iter().map(|i| (i.n, i.clone())));
                }
                Down::Grow { item, text: more, .. } => {
                    if let Some(Body::Words { text, .. }) =
                        all.values_mut().find(|i| i.id == *item).map(|i| &mut i.body)
                    {
                        text.push_str(more);
                    }
                }
                _ => {}
            }
        }
        all.into_values().collect()
    }

    /// Who said what, in the order of the talk. An agent's words are from nobody.
    pub fn talk(&self) -> Vec<(Option<Who>, String)> {
        let line = |i: Item| match i.body {
            Body::Said(said) => Some((Some(said.by), said.text)),
            Body::Words { text, .. } => Some((None, text)),
            _ => None,
        };
        self.items().into_iter().filter_map(line).collect()
    }

    pub fn room(&self) -> Option<Room> {
        let row = |down: &Down| match down {
            Down::Rows { rows, .. } => {
                rows.iter().rev().find_map(|r| if let Row::Room(room) = r { Some(room.clone()) } else { None })
            }
            _ => None,
        };
        self.heard.iter().rev().find_map(row)
    }

    pub async fn until(&mut self, what: &str, ready: impl Fn(&Self) -> bool) {
        while !ready(self) {
            if let Err(e) = self.hear().await {
                panic!("{what}: {e}, after {:?}", self.talk());
            }
        }
    }

    pub async fn until_said(&mut self, words: &str) {
        self.until(words, |s| s.talk().iter().any(|(_, text)| text == words)).await;
    }

    /// The turn whose words were just seen is over. Whoever is invited before that does not get the end of it.
    pub async fn until_over(&mut self) {
        self.until("the end of the turn", |s| s.items().last().is_some_and(|i| matches!(i.body, Body::Ended(_)))).await;
    }

    /// Everything it was ever sent, as it went over the road.
    pub fn all(&self) -> String {
        self.heard.iter().map(|d| serde_json::to_string(d).unwrap()).collect::<Vec<_>>().join("\n")
    }
}

pub fn say(thing: ThingId, text: &str, how: How) -> Act {
    Act::Say { thing, item: ItemId::new(), text: text.into(), files: vec![], pick: None, how, chosen: vec![] }
}

pub struct House {
    pub folder: tempfile::TempDir,
    pub work: tempfile::TempDir,
    pub door: mpsc::Sender<Accepted>,
    pub host: Within,
    pub thread: ThingId,
    pub space: WorkspaceId,
}

impl Drop for House {
    fn drop(&mut self) {
        self.host.end();
    }
}

pub fn start(folder: &Path) -> (mpsc::Sender<Accepted>, Within) {
    let options = Options {
        folder: folder.into(),
        name: "The computer".into(),
        agents: nova_host::pretend_agents(folder),
        limits: Limits { hold: Duration::from_millis(400), ..Limits::default() },
        tools: Some((env!("CARGO_BIN_EXE_nova-host").into(), vec!["mcp".into(), folder.display().to_string()])),
        outside: vec![],
        keys: Some(Arc::new(PretendKeys { folder: folder.into(), all: Mutex::default() })),
    };
    let (door, take) = mpsc::channel(4);
    (door, Within::new(options, Some(Box::new(Other(take)))))
}

pub async fn here(folder: &Path) -> Seat {
    let road = Local::of(folder).unwrap();
    timeout(LONG_ENOUGH, async {
        loop {
            if let Ok(stream) = road.dial().await {
                // After abort, the old listener can accept a connection before its task drops.
                let mut seat = Seat::at(stream);
                match seat.hear().await {
                    Ok(Down::Welcome { .. }) => return seat,
                    Err(e) if matches!(e.kind(), io::ErrorKind::UnexpectedEof | io::ErrorKind::ConnectionReset) => {}
                    other => panic!("expected the engine greeting, got {other:?}"),
                }
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap()
}

impl House {
    /// The owner sits in a thread with an agent in it.
    pub async fn new() -> (Self, Seat) {
        Self::with(&[]).await
    }

    /// The same, with these agents beside the pretend one.
    pub async fn with(more: &[&str]) -> (Self, Seat) {
        let (folder, work) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let more: Vec<_> = more.iter().map(|name| serde_json::json!({ "name": name, "label": name })).collect();
        std::fs::write(folder.path().join("agents.json"), serde_json::json!(more).to_string()).unwrap();
        let (door, host) = start(folder.path());
        let mut owner = here(folder.path()).await;
        let (space, thread) = (WorkspaceId::new(), ThingId::new());
        let path = Some(work.path().display().to_string());
        owner.does(Act::MakeWorkspace { id: space, name: "Secret project".into(), folder: path }).await;
        let pick = Some(Pick { agent: "pretend".into(), model: None, effort: None });
        owner.does(Act::Make { id: thread, workspace: space, kind: Kind::Thread { pick }, name: None }).await;
        owner.open(thread);
        (Self { folder, work, door, host, thread, space }, owner)
    }

    pub async fn invite(&self, owner: &mut Seat, may: May, see: See) -> PersonId {
        let guest = PersonId::new();
        owner.does(Act::Room(DoRoom::Invite { workspace: false, thing: self.thread, guest, may, see })).await;
        guest
    }

    /// `room` bytes may be on their way at once.
    pub async fn enters_by(&self, guest: PersonId, room: usize) -> Seat {
        let (near, far) = tokio::io::duplex(room);
        let door =
            Accepted { stream: Box::new(far), thread: Some(ThingId(guest.0)), who: None, active: Box::new(|| true) };
        assert!(self.door.send(door).await.is_ok());
        let seat = Seat::at(Box::new(near));
        seat.open(self.thread);
        seat
    }

    pub async fn guest(&self, owner: &mut Seat, may: May, see: See, name: &str) -> (PersonId, Seat) {
        let id = self.invite(owner, may, see).await;
        let mut seat = self.enters_by(id, 1 << 20).await;
        seat.does(Act::Room(DoRoom::Name { thing: self.thread, name: name.into() })).await;
        (id, seat)
    }

    pub fn log(&self) -> String {
        std::fs::read_to_string(self.folder.path().join("pretend.log")).unwrap_or_default()
    }
}

#[tokio::test]
async fn a_dying_listener_is_not_a_restarted_engine() {
    let folder = tempfile::tempdir().unwrap();
    let mut old = Local::of(folder.path()).unwrap().listen().unwrap();
    let restart = async {
        let stale = old.next().await.unwrap();
        drop(old);
        let (mut ear, _line, send) = nova_link::open(stale);
        let hello: Up = ear.next().await.unwrap();
        assert!(matches!(hello, Up::Hello { .. }));
        drop(ear);
        drop(send);
        start(folder.path())
    };
    let (mut owner, (_door, _host)) = tokio::join!(here(folder.path()), restart);
    owner.until("the new engine", |s| s.heard.iter().any(|d| matches!(d, Down::Welcome { .. }))).await;
}
