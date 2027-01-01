use crate::{
    Result,
    catalog::Verb,
    guest, issue,
    net::{Day, Net},
    play::clear,
    setup,
    support::Memory,
    window::{Saved, Window},
};
use nova_desk::{Desk, Need, Out, Reach, View};
use nova_host::{Limits, Options, Pretend};
use nova_link::{Local, Road, connect};
use nova_model::{Act, ActId, Body, Do, Down, Gone, ItemId, Outcome, Row, ThingId, Up, WorkspaceId};
use nova_road::{Device, Identity, RelayMode};
use std::{
    collections::BTreeMap,
    fs::File,
    future::poll_fn,
    path::{Path, PathBuf},
    sync::Arc,
    task::Poll,
    time::Duration,
};
use tempfile::TempDir;
use tokio::{
    sync::mpsc,
    task::JoinHandle,
    time::{Instant, sleep_until, timeout},
};

pub const NAMES: [&str; 3] = ["first", "second", "third"];
pub const PHONE: usize = 3;
pub const GUEST: usize = 4;
const START: i64 = 1_750_000_000_000;

/// What a player calls the line to a computer. A page in a browser has one, `web`; the phone holds the others beside it.
pub fn road(who: usize, home: usize) -> &'static str {
    if who >= GUEST || who == PHONE && home == 0 { "web" } else { NAMES[home] }
}

/// The computer at the other end of it.
pub fn home(who: usize, on: &str) -> Option<usize> {
    (0..NAMES.len()).find(|&home| road(who, home) == on)
}

async fn device(net: &Net, n: usize, store: Arc<Memory>) -> Result<Device> {
    let who = Identity::open(store).map_err(setup)?;
    let builder = net.builder(n as u8, who.id());
    let device = who.bind(builder, RelayMode::Disabled).await.map_err(setup)?;
    if !device.sockets().is_empty() {
        return Err(issue("setup", "simulated device bound an IP socket"));
    }
    Ok(device)
}

// Pair once for this invocation. Every replay starts new devices from just those in-memory grants.
pub struct Paired(Vec<Arc<Memory>>);

impl Paired {
    pub async fn new(company: bool) -> Result<Self> {
        let net = Net::new(0, clear());
        let mut devices = vec![];
        let mut stores = vec![];
        let computers = if company { 3 } else { 2 };
        for n in 0..if company { 5 } else { 2 } {
            let store = Memory::new();
            devices.push(device(&net, n, store.clone()).await?);
            stores.push(store);
        }
        let doors: Vec<_> = devices.iter().map(Device::door).collect();
        for (home, host) in devices.iter().take(computers).enumerate() {
            for (who, visitor) in devices.iter().enumerate() {
                if home == who || (who >= PHONE && home != 0) {
                    continue;
                }
                let offer = if who == GUEST {
                    host.invite_thread(ThingId(guest::VISITOR.0)).await
                } else {
                    host.invite().await
                }
                .map_err(setup)?;
                visitor.pair(offer.link(), offer.digits()).await.map_err(setup)?;
            }
        }
        drop(doors);
        for device in devices {
            device.close().await;
        }
        Ok(Self(stores))
    }
}

pub struct Host {
    pub dir: TempDir,
    pub keys: Arc<nova_host::PretendKeys>,
    device: Device,
    tools: Option<PathBuf>,
    engine: JoinHandle<std::result::Result<(), String>>,
}

impl Host {
    async fn new(net: &Net, n: usize, store: Arc<Memory>, with_tools: bool) -> Result<Self> {
        let device = device(net, n, store).await?;
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target");
        std::fs::create_dir_all(&base).map_err(setup)?;
        let dir = tempfile::Builder::new()
            .prefix("play-")
            .tempdir_in(nova_model::files::real(base).map_err(setup)?)
            .map_err(setup)?;
        // The temp folder is inside the checkout. Stop Git from discovering a parent repository.
        std::fs::write(dir.path().join(".git"), "no parent project\n").map_err(setup)?;
        let tools = with_tools.then(std::env::current_exe).transpose().map_err(setup)?;
        let keys = Arc::new(nova_host::PretendKeys { folder: dir.path().into(), all: Default::default() });
        let engine = Self::start(&dir, &device, n, tools.as_deref(), keys.clone());
        Ok(Self { dir, device, tools, keys, engine })
    }

    fn start(
        dir: &TempDir,
        device: &Device,
        n: usize,
        tools: Option<&Path>,
        keys: Arc<nova_host::PretendKeys>,
    ) -> JoinHandle<std::result::Result<(), String>> {
        let options = Options {
            folder: dir.path().into(),
            name: NAMES[n].into(),
            agents: vec![Arc::new(Pretend { log: dir.path().join("turns") })],
            limits: Limits::default(),
            tools: tools.map(|program| (program.into(), vec!["pretend-mcp".into(), dir.path().display().to_string()])),
            outside: vec![],
            keys: Some(keys),
        };
        let door = if tools.is_some() { device.managed(dir.path()) } else { Box::new(device.door()) };
        tokio::spawn(nova_host::run_with_door(options, Some(door)))
    }

    pub async fn restart(&mut self, n: usize) -> Result<()> {
        self.engine.abort();
        if !(&mut self.engine).await.is_err_and(|e| e.is_cancelled()) {
            return Err(issue("ended", "the engine was gone before the kill"));
        }
        tokio::task::yield_now().await;
        // A thread of the old one can hold its folder a moment longer, and that is real time: the new one would wait with
        // the clock that only pretends, which is over at once.
        let (lock, began) = (File::open(self.dir.path().join("host.lock")).map_err(setup)?, std::time::Instant::now());
        while lock.try_lock().is_err() {
            if began.elapsed() > Duration::from_secs(20) {
                return Err(issue("setup", "the killed engine never let go of its folder"));
            }
            std::thread::sleep(Duration::from_millis(1));
            tokio::task::yield_now().await;
        }
        drop(lock);
        self.engine = Self::start(&self.dir, &self.device, n, self.tools.as_deref(), self.keys.clone());
        Ok(())
    }

    pub async fn cold(&self, thread: ThingId) -> Result<Window> {
        let mut w = Window::new(Local::of(self.dir.path()).map_err(setup)?, Saved::new(), 800);
        w.until(|w| w.listed && w.here()).await.map_err(|_| issue("wait", "new reader has no list"))?;
        w.open(thread).await.map_err(|_| issue("wait", "new reader has no talk"))?;
        Ok(w)
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        self.engine.abort();
    }
}

struct Line {
    send: mpsc::UnboundedSender<Up>,
    hear: mpsc::Receiver<Down>,
}

impl Line {
    fn new(road: impl Road) -> Self {
        let (send, hear) = connect(road, "play");
        Self { send, hear }
    }
}

pub struct Player {
    pub desk: Desk,
    pub saved: Saved,
    lines: Vec<Line>,
    pub sent: BTreeMap<ActId, (usize, Act)>,
    pub presses: Vec<(usize, Verb)>,
    pub done: BTreeMap<ActId, Outcome>,
    pub inbox: crate::tab::Inbox,
    pub retired: std::collections::BTreeSet<ActId>,
    pub arrivals: crate::arrival::Arrivals,
    pub at_close: std::collections::BTreeSet<ActId>,
    pub cut_off: std::collections::BTreeSet<ActId>,
    notes: Vec<String>,
    pub who: usize,
    first: usize,
    incarnation: u64,
    room: Option<(ThingId, nova_model::PersonId)>,
    pub copies: crate::reading::Copies,
    stuck: Option<ThingId>,
    pub writes: Vec<String>,
}

impl Player {
    fn lines(who: usize, hosts: &[Host]) -> Result<Vec<Line>> {
        let mut lines = vec![];
        for (home, host) in hosts.iter().enumerate() {
            let line = if who == home {
                Line::new(Local::of(host.dir.path()).map_err(setup)?)
            } else {
                Line::new(hosts[who].device.road(host.device.id()).map_err(setup)?)
            };
            lines.push(line);
        }
        Ok(lines)
    }

    fn open(who: usize, lines: Vec<Line>, first: usize, incarnation: u64) -> Self {
        let desk = Self::desk(who, &lines, Saved::new(), incarnation, first);
        Self {
            who,
            first,
            incarnation,
            desk,
            lines,
            presses: vec![],
            saved: Saved::new(),
            sent: BTreeMap::new(),
            done: BTreeMap::new(),
            inbox: Default::default(),
            retired: Default::default(),
            arrivals: Default::default(),
            at_close: Default::default(),
            cut_off: Default::default(),
            notes: vec![],
            room: None,
            copies: Default::default(),
            stuck: None,
            writes: vec![],
        }
    }

    fn desk(who: usize, lines: &[Line], saved: Saved, incarnation: u64, first: usize) -> Desk {
        let luck = (u128::from(incarnation) << 64 | (who as u128 + 1)).to_le_bytes();
        let mut desk = Desk::open(saved, START, luck);
        desk.focus(false);
        desk.called(if who == PHONE {
            "Phone"
        } else if who >= GUEST {
            "Guest"
        } else {
            NAMES[who]
        });
        for index in (0..lines.len()).map(|n| (first + n) % lines.len()) {
            desk.link(road(who, index));
        }
        desk
    }

    pub fn send(&mut self, home: usize, mut up: Up, fault: &str) -> Result<()> {
        let line = &self.lines[home];
        let send = |up| line.send.send(up).map_err(|_| issue("ended", "window link ended"));
        let verb = Verb::up(&up);
        if let Up::Do(it) = &mut up {
            if let Some(old) = self.sent.insert(it.id, (home, it.act.clone())) {
                if old != (home, it.act.clone()) {
                    return Err(issue("press", "an act id was reused for a different change"));
                }
            } else {
                if let Act::Draft(d) = &it.act
                    && let Some(last) = d.last
                {
                    let same = matches!(self.sent.get(&last), Some((h, Act::Draft(old)))
                        if *h == home && old.draft == d.draft && old.thing == d.thing);
                    if !same || self.done.get(&last) != Some(&Outcome::Ok) || !self.retired.insert(last) {
                        return Err(issue("lost", "a save would forget an unconfirmed or unrelated receipt"));
                    }
                }
                self.presses.push((home, verb));
            }
            if let Act::Know(it) = &mut it.act
                && fault == "older"
            {
                (it.changed, it.text) = (it.changed - 1, "Earlier".into());
            }
            if let Act::Say { text, .. } = &mut it.act {
                if fault == "lost" {
                    text.truncate(text.rfind(' ').unwrap_or_default());
                }
                if fault == "doubled" {
                    let mut extra = it.act.clone();
                    if let Act::Say { item, .. } = &mut extra {
                        *item = ItemId::new();
                    }
                    send(Up::Do(Do { id: ActId::new(), act: extra }))?;
                }
            }
        }
        send(up)
    }

    pub fn flush(&mut self, fault: &str) -> Result<()> {
        for out in self.desk.take() {
            match out {
                // Forgotten on one computer, and nobody tells the others.
                Out::Say { up: Up::Do(Do { act: Act::Know(it), .. }), .. } if fault == "tombstone" && it.gone() => {}
                // It gets to the second computer, and no further.
                Out::Say { road, up: Up::Do(Do { act: Act::Know(_), .. }) }
                    if fault == "untold" && road != NAMES[1] => {}
                Out::Say { road, up } => {
                    let home = home(self.who, &road).ok_or_else(|| issue("route", "unknown host"))?;
                    self.send(home, up, fault)?;
                }
                Out::Keep { name, bytes, .. } => {
                    if let Some(bytes) = bytes {
                        self.saved.insert(name, bytes);
                    } else {
                        self.saved.remove(&name);
                    }
                }
                Out::Show(nova_desk::Show::Note(note) | nova_desk::Show::Missed { words: note, .. })
                    if fault != "mute" =>
                {
                    self.notes.push(note)
                }
                Out::Show(_) => {}
            }
        }
        Ok(())
    }

    // Keep this mistake on the screen through later refreshes too. A single
    // bad frame can disappear before the second diagnostic sample.
    pub fn stick(&mut self, home: usize, t: &nova_model::Thing) -> Result<()> {
        self.stuck = Some(t.id);
        self.receive(home, Down::Rows { rev: t.rev, rows: vec![Row::Thing(t.clone())], anew: false }, "")
    }

    /// The host did not take a press, and it is said once. To an answer whose question is open again it is said where that
    /// stands: in the Inbox, or on the card that comes. At the foot only when neither shows it.
    fn says_no(&self, notes: &[String], words: &str, answers: bool, mute: bool) -> bool {
        let desk = &self.desk;
        let again = |need: &&Need| desk.card(**need, None).is_some_and(|it| it.came == nova_desk::words::CHOOSE_AGAIN);
        let Some(Need::Asks(thing)) = desk.needs().iter().find(again).filter(|_| answers) else {
            return !words.is_empty() && notes == [words];
        };
        let front = desk.front();
        let card = desk.calls() && front != View::Thing(*thing) && !matches!(front, View::New(_));
        if front == View::Control || card {
            notes.is_empty() && !mute
        } else {
            notes == [nova_desk::words::CHOOSE_AGAIN]
        }
    }

    fn receive(&mut self, home: usize, mut down: Down, fault: &str) -> Result<()> {
        if fault == "gaps" && matches!(self.who, 1 | PHONE) && matches!(down, Down::Items { .. } | Down::Grow { .. }) {
            return Ok(());
        }
        self.arrivals.hear(&down, &self.sent);
        if let (Some(id), Down::Rows { rows, .. }) = (self.stuck, &mut down) {
            for row in rows {
                if let Row::Thing(t) = row
                    && t.id == id
                {
                    t.line = "Still at work".into();
                }
            }
        }
        if let Some((room, person)) = self.room {
            guest::visible(room, person, &down)?;
        }
        if fault == "misread"
            && let Down::Got { got: Ok(nova_model::Got::Shared(words)), .. } = &mut down
        {
            words.push('!');
        }
        if self.copies.hear(&self.desk, &down)? {
            if let Some(up) = self.copies.again(&self.desk) {
                self.send(home, up, "")?;
            }
            return Ok(());
        }
        if fault == "wait"
            && let Down::Done { id, .. } = &down
            && matches!(self.sent.get(id), Some((_, Act::MakeWorkspace { .. })))
        {
            return Ok(());
        }
        let mut returned = None;
        if self.who == 2 {
            if let Down::Rows { rows, .. } = &mut down {
                for row in rows {
                    match row {
                        Row::Thing(t) if t.name.starts_with("Writer ") => {
                            if self.writes.last() != Some(&t.name) {
                                self.writes.push(t.name.clone());
                            }
                            if fault == "writers" && self.writes.len() > 1 {
                                t.name.clone_from(&self.writes[0]);
                            }
                        }
                        Row::Memory(m) if fault == "stale" => m.text = "Earlier".into(),
                        Row::Errand(e) if fault == "errand" => e.state = nova_model::Stands::AtIt,
                        Row::Gone(Gone::Thing(t)) if fault == "returned" => {
                            returned = self.desk.thing(*t).cloned();
                        }
                        _ => {}
                    }
                }
            }
            if fault == "hole"
                && let Down::Items { items, .. } = &mut down
            {
                items.retain(|i| !matches!(i.body, Body::Said(_)));
            }
        }
        let mut notice = None;
        if let Down::Done { id, outcome } = &down {
            match outcome {
                Outcome::No(no) if self.cut_off.contains(id) && no.code == nova_model::NoCode::Late => {
                    let answers = matches!(self.sent.get(id), Some((_, Act::Answer { .. })));
                    notice = Some((no.words.clone(), answers));
                }
                Outcome::No(no) => return Err(issue("refused", format!("{:?} {}", no.code, no.words))),
                Outcome::Ok if self.cut_off.contains(id) => {
                    return Err(issue("answer", "a press on an ended turn went through"));
                }
                Outcome::Ok => {}
            }
            if self.done.insert(*id, outcome.clone()).is_some() {
                return Err(issue("doubled", "two receipts for one press"));
            }
        }
        self.desk.hear(road(self.who, home), down);
        if let Some(t) = returned {
            self.desk.hear(road(self.who, home), Down::Rows { rev: t.rev, rows: vec![Row::Thing(t)], anew: false });
        }
        let before = self.notes.len();
        self.flush(fault)?;
        if let Some(up) = self.copies.again(&self.desk) {
            self.send(home, up, "")?;
        }
        if let Some((words, answers)) = notice
            && !self.says_no(&self.notes[before..], &words, answers, fault == "mute")
        {
            return Err(issue("silent", "the window did not show the host's refusal exactly once"));
        }
        Ok(())
    }

    pub fn here(&self) -> bool {
        let all = self.desk.computers();
        all.len() == self.lines.len() && all.iter().all(|c| c.reach == Reach::Here)
    }
}

#[derive(Clone, Copy)]
pub struct Work {
    pub project: WorkspaceId,
    pub other: WorkspaceId,
    pub thread: ThingId,
    pub page: ThingId,
}

pub struct World {
    pub hosts: Vec<Host>,
    pub players: Vec<Player>,
    pub net: Net,
    pub work: Vec<Work>,
    pub fault: String,
    pub guest_seen: Arc<guest::Seen>,
    visitors: Vec<Device>,
    pub asleep: Option<usize>,
    ticked: Instant,
}

impl World {
    pub async fn new(paired: &Paired, seed: u64) -> Result<Self> {
        Self::with_day(paired, seed, clear()).await
    }

    pub async fn with_day(paired: &Paired, seed: u64, day: Day) -> Result<Self> {
        Self::open(paired, seed, day, false).await
    }

    pub async fn open(paired: &Paired, seed: u64, day: Day, tools: bool) -> Result<Self> {
        let net = Net::new(seed, day);
        let mut hosts = vec![];
        let mut players = vec![];
        let mut visitors = vec![];
        for (n, store) in paired.0.iter().enumerate() {
            if n < PHONE {
                hosts.push(Host::new(&net, n, store.clone(), n == 0 && tools).await?);
            } else {
                visitors.push(device(&net, n, store.clone()).await?);
            }
        }
        for who in 0..hosts.len() {
            players.push(Player::open(who, Player::lines(who, &hosts)?, 0, 0));
        }
        let mut world = Self {
            hosts,
            players,
            net,
            work: vec![],
            fault: String::new(),
            visitors,
            asleep: None,
            ticked: Instant::now(),
            guest_seen: Arc::default(),
        };
        world.ready().await?;
        Ok(world)
    }

    pub fn road(&self, who: usize, home: usize) -> Result<nova_road::Road> {
        self.hosts[who].device.road(self.hosts[home].device.id()).map_err(setup)
    }

    pub async fn join_room(&mut self, room: ThingId, fault: &str) -> Result<()> {
        let home = self.hosts[0].device.id();
        let phone = self.visitors[0].road(home).map_err(setup)?;
        self.players.push(Player::open(PHONE, vec![Line::new(phone)], 0, 0));
        let road = self.visitors[1].road(home).map_err(setup)?;
        let watched = guest::Watched { road, seen: self.guest_seen.clone(), plant: fault == "guest" };
        let mut guest = Player::open(GUEST, vec![Line::new(watched)], 0, 0);
        guest.room = Some((room, guest::VISITOR));
        self.players.push(guest);
        self.ready().await
    }

    // Leaving must not invalidate an unrelated press by the continuing guest.
    // Each Leave has a separate grant on the same simulated road and host.
    pub async fn guest_phone(&mut self, room: ThingId, person: nova_model::PersonId) -> Result<usize> {
        let who = self.players.len();
        let phone = device(&self.net, who, Memory::new()).await?;
        let road = timeout(Duration::from_secs(20), async {
            let offer = self.hosts[0].device.invite_thread(ThingId(person.0)).await.map_err(setup)?;
            phone.pair(offer.link(), offer.digits()).await.map_err(setup)
        })
        .await
        .map_err(|_| issue("setup", "waiting for the guest phone to pair"))??;
        self.visitors.push(phone);
        let watched = guest::Watched { road, seen: self.guest_seen.clone(), plant: false };
        let mut visitor = Player::open(who, vec![Line::new(watched)], 0, 0);
        visitor.room = Some((room, person));
        self.players.push(visitor);
        self.prepare(5_000, "waiting for the guest phone to enter its own room", |w| {
            let guest = &w.players[who];
            guest.here() && guest.desk.room(room).is_some_and(|r| r.me == Some(person))
        })
        .await?;
        Ok(who)
    }

    /// The native app connects to its own engine before it hears about peers.
    pub async fn fresh_window(&mut self, who: usize, first: usize) -> Result<()> {
        let next = self.players[who].incarnation + 1;
        self.players[who] = Player::open(who, Player::lines(who, &self.hosts)?, first, next);
        self.ready().await
    }

    pub async fn restart_window(&mut self, who: usize) -> Result<()> {
        // No leave or final save. Only what the window already put aside survives.
        let player = &mut self.players[who];
        for (id, (_, act)) in &player.sent {
            if matches!(act, Act::Draft(_) | Act::Know(_) | Act::Remember { .. }) && !player.done.contains_key(id) {
                player.at_close.insert(*id);
            }
        }
        player.lines.clear();
        // A client normally spends up to five seconds emptying its queue on close.
        // Keep the road cut past that point so only the reopened desk can deliver the remote acts.
        self.pass(6_000).await?;
        let lines = if who == PHONE {
            vec![Line::new(self.visitors[0].road(self.hosts[0].device.id()).map_err(setup)?)]
        } else {
            Player::lines(who, &self.hosts)?
        };
        let player = &mut self.players[who];
        player.lines = lines;
        // Each real window gets fresh luck. Replaying a seed must not reuse a previous window's act ids.
        player.incarnation += 1;
        player.inbox = Default::default();
        player.desk = Player::desk(who, &player.lines, player.saved.clone(), player.incarnation, player.first);
        player.flush(&self.fault)
    }

    async fn ready(&mut self) -> Result<()> {
        self.prepare(30_000, "the initial lists did not arrive", |world| world.players.iter().all(Player::here)).await
    }

    /// Wait on a fixture before the day starts. Recovery ends at a fixed instant in Weather::settle.
    pub async fn prepare(&mut self, ms: u64, missing: &str, ready: impl Fn(&Self) -> bool) -> Result<()> {
        timeout(Duration::from_millis(ms), async {
            while !ready(self) {
                self.next().await?;
            }
            Ok(())
        })
        .await
        .map_err(|_| issue("setup", missing))?
    }

    async fn next(&mut self) -> Result<()> {
        let (who, home, down) = poll_fn(|cx| {
            for (who, player) in self.players.iter_mut().enumerate() {
                if self.asleep == Some(who) {
                    continue;
                }
                for (home, line) in player.lines.iter_mut().enumerate() {
                    if let Poll::Ready(down) = line.hear.poll_recv(cx) {
                        return Poll::Ready((who, home, down));
                    }
                }
            }
            Poll::Pending
        })
        .await;
        let down = down.ok_or_else(|| issue("ended", "the host link ended"))?;
        // DoDraft.last lets the *next* save retire this receipt. Observe it first.
        if let Down::Done { id, outcome } = &down
            && matches!(self.players[who].sent.get(id), Some((_, Act::Draft(_))))
        {
            crate::check::saved_reply(&self.hosts[home], *id, outcome)?;
        }
        self.players[who].receive(home, down, &self.fault)
    }

    // Advance each window by the same elapsed time, keeping any clock offset.
    // A quiet link must not strand an edit whose one-second timer just expired.
    fn tick(&mut self, until: Instant) -> Result<Instant> {
        let elapsed = Instant::now().saturating_duration_since(self.ticked).as_millis() as u64;
        self.ticked += Duration::from_millis(elapsed);
        let mut wake = until;
        for p in &mut self.players {
            if p.lines.is_empty() || (p.who == 1 && self.fault == "frozen") {
                continue;
            }
            let now = p.desk.now() + elapsed as i64;
            p.desk.time(now);
            if self.asleep == Some(p.who) {
                continue;
            }
            if p.desk.drafts_due().is_some_and(|at| at <= now) {
                p.flush(&self.fault)?;
            }
            if let Some(due) = p.desk.drafts_due() {
                wake = wake.min(self.ticked + Duration::from_millis((due - now).max(1) as u64));
            }
        }
        Ok(wake)
    }

    pub fn restore(&mut self) {
        self.net.restore();
        let at = Instant::now();
        for reader in &mut self.players {
            reader.arrivals.start(at);
        }
    }

    pub async fn pass(&mut self, ms: u64) -> Result<()> {
        let until = Instant::now() + Duration::from_millis(ms);
        loop {
            let wake = self.tick(until)?;
            if Instant::now() >= until {
                break;
            }
            tokio::select! {
                biased;
                () = sleep_until(wake) => {},
                result = self.next() => result?,
            }
        }
        if self.hosts.iter().any(|h| h.engine.is_finished()) {
            return Err(issue("ended", "an engine ended by itself"));
        }
        Ok(())
    }

    pub async fn close(mut self) {
        self.players.clear();
        for device in &self.visitors {
            device.close().await;
        }
        for host in &mut self.hosts {
            host.engine.abort();
            let _ = (&mut host.engine).await;
            host.device.close().await;
        }
    }
}
