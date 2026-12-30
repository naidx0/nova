//! The window of 0.0.1 on an engine of now, over a line of 400 KB a second that is cut in the middle of the first list.
use old_desk::{Desk, Out, Reach, View};
use old_link::{Later, Local, Road, Stream};
use std::{collections::BTreeMap, io, path::Path, sync::{Arc, atomic::{AtomicU64, Ordering::SeqCst}}, time::Duration};
use tokio::{io::{AsyncReadExt, AsyncWriteExt}, sync::mpsc, time::{sleep, timeout, Instant}};
use nova_store::{Keep, Store};
use nova_model as new;

struct Slow { road: Local, cut: Arc<AtomicU64> }
impl Road for Slow {
    fn dial(&self) -> Later<'_, io::Result<Box<dyn Stream>>> {
        Box::pin(async {
            let (mut from, mut to) = tokio::io::split(self.road.dial().await?);
            let (near, far) = tokio::io::duplex(16 << 10);
            let (mut up, mut down) = tokio::io::split(far);
            let (cut, was) = (self.cut.clone(), self.cut.load(SeqCst));
            tokio::spawn(async move {
                let mut some = vec![0; 8 << 10];
                let downs = async { loop {
                    let Ok(n @ 1..) = from.read(&mut some).await else { return };
                    sleep(Duration::from_millis(20)).await;
                    if cut.load(SeqCst) != was || down.write_all(&some[..n]).await.is_err() { return }
                } };
                tokio::select! { () = downs => {}, _ = tokio::io::copy(&mut up, &mut to) => {} }
            });
            Ok(Box::new(near) as Box<dyn Stream>)
        })
    }
}
type Saved = BTreeMap<String, Vec<u8>>;
struct Window { desk: Desk, saved: Saved, up: mpsc::UnboundedSender<old_model::Up>, down: mpsc::Receiver<old_model::Down>, fence: Option<u64>, listed: bool }
impl Window {
    fn new(road: impl Road, saved: Saved, salt: u128) -> Self {
        let mut desk = Desk::open(saved.clone(), 1_750_000_000_000, salt.to_le_bytes());
        desk.link("road"); desk.focus(false);
        let (up, down) = old_link::connect(road, "old");
        Self { desk, saved, up, down, fence: None, listed: false }
    }
    fn flush(&mut self) {
        for out in self.desk.take() { match out {
            Out::Keep { name, bytes: Some(b), .. } => _ = self.saved.insert(name, b),
            Out::Keep { name, .. } => _ = self.saved.remove(&name),
            Out::Say { up, .. } => {
                if let old_model::Up::Get { id, get: old_model::Get::Older { before: 0, count: 0, .. } } = &up { self.fence = Some(*id) }
                self.up.send(up).unwrap()
            }
            _ => {}
        } }
    }
    async fn runs(&mut self, millis: u64) {
        let until = Instant::now() + Duration::from_millis(millis);
        self.flush();
        while let Ok(Some(down)) = tokio::time::timeout_at(until, self.down.recv()).await {
            match &down {
                old_model::Down::Welcome { .. } | old_model::Down::Bye { .. } => self.listed = false,
                old_model::Down::Got { id, .. } if Some(*id) == self.fence => self.listed = true,
                _ => {}
            }
            self.desk.hear("road", down); self.flush();
        }
    }
    fn names(&self) -> BTreeMap<uuid::Uuid, (String, bool, bool)> {
        self.desk.things().map(|t| (t.id.0, (t.name.clone(), t.pinned, t.settled))).collect()
    }
    fn here(&self) -> bool { self.listed && self.desk.computers().first().is_some_and(|c| c.reach == Reach::Here) }
}
fn fill(folder: &Path, n: usize) -> (new::WorkspaceId, Vec<new::ThingId>) {
    let mut store = Store::open(&folder.join("nova.db")).unwrap();
    let space = new::WorkspaceId::new();
    store.write(Keep::Soon, |w| w.put_workspace(new::Workspace::new(space, "Work".into(), None, 1))).unwrap();
    let all: Vec<_> = (0..n).map(|_| new::ThingId::new()).collect();
    for (n, id) in all.iter().enumerate() {
        let pick = new::Pick { agent: "pretend".into(), model: None, effort: None };
        let mut it = new::Thing::new(*id, space, new::Kind::Thread { pick: Some(pick) }, format!("Session {n}"), 1 + n as i64 as _);
        it.line = "What it said last. ".repeat(12);
        store.write(Keep::Soon, |w| w.put_thing(it)).unwrap();
    }
    (space, all)
}
fn engine(dir: &Path) -> tokio::task::JoinHandle<Result<(), String>> {
    tokio::spawn(nova_host::run(nova_host::Options { folder: dir.into(), name: "new".into(), limits: Default::default(),
        agents: vec![Arc::new(nova_host::Pretend { log: dir.join("log") })], tools: None, outside: vec![], keys: None }))
}
async fn storm(seed: u64) -> (usize, usize) {
    let mut dice = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    let mut roll = move |below: u64| { dice ^= dice << 13; dice ^= dice >> 7; dice ^= dice << 17; (dice >> 20) % below };
    let dir = tempfile::tempdir().unwrap();
    let (space, mut all) = fill(dir.path(), 900);
    let mut host = engine(dir.path());
    let cut = Arc::<AtomicU64>::default();
    let road = || Slow { road: Local::of(dir.path()).unwrap(), cut: cut.clone() };
    let (up, mut down) = nova_link::connect(nova_link::Local::of(dir.path()).unwrap(), "other");
    let left = Arc::<AtomicU64>::default(); let open = left.clone();
    tokio::spawn(async move { while let Some(it) = down.recv().await { if matches!(it, new::Down::Done { .. }) { open.fetch_sub(1, SeqCst); } } });
    let act = |act| { left.fetch_add(1, SeqCst); up.send(new::Up::Do(new::Do { id: new::ActId::new(), act })).unwrap() };
    let done = || async { timeout(Duration::from_secs(30), async { while left.load(SeqCst) > 0 { sleep(Duration::from_millis(5)).await } }).await.unwrap() };
    let mut far = Window::new(road(), Saved::new(), 7);
    let mut parts = 0;
    far.runs(50 + roll(600)).await;
    for n in 0..12u64 {
        parts += usize::from(!far.listed && far.desk.things().next().is_some());
        for _ in 0..1 + roll(4) {
            let at = roll(all.len() as u64) as usize; let id = all[at];
            match roll(5) {
                0 => { act(new::Act::Delete { id }); all.swap_remove(at); }
                1 => act(new::Act::Pin { id, pinned: roll(2) == 0 }),
                2 => { let id = new::ThingId::new(); let pick = new::Pick { agent: "pretend".into(), model: None, effort: None };
                    act(new::Act::Make { id, workspace: space, kind: new::Kind::Thread { pick: Some(pick) }, name: Some(format!("New {n}")) }); all.push(id); }
                _ => act(new::Act::Rename { id, name: format!("Named {n}") }),
            }
        }
        match roll(6) {
            0 | 1 | 2 => { cut.fetch_add(1, SeqCst); }
            3 => { done().await; host.abort(); let _ = (&mut host).await; host = engine(dir.path()); }
            4 => { far.desk.leave(); far.flush(); let saved = std::mem::take(&mut far.saved); drop(far); far = Window::new(road(), saved, 8 + n as u128); }
            _ => far.desk.go(View::Thing(old_model::ThingId(all[roll(all.len() as u64) as usize].0))),
        }
        far.runs(roll(500)).await;
    }
    done().await;
    let mut fresh = Window::new(Local::of(dir.path()).unwrap(), Saved::new(), 99);
    while !fresh.here() { fresh.runs(50).await }
    let whole = fresh.names();
    let begun = Instant::now();
    while !(far.here() && far.names() == whole) && begun.elapsed() < Duration::from_secs(20) { far.runs(50).await }
    let mine = far.names();
    assert!(mine == whole, "seed {seed}: {} here, {} there", mine.len(), whole.len());
    assert!(all.iter().all(|it| whole.contains_key(&it.0)));
    host.abort(); (mine.len(), parts)
}
fn main() {
    let of = |at: usize, usual| std::env::args().nth(at).and_then(|it| it.parse().ok()).unwrap_or(usual);
    let (from, many): (u64, u64) = (of(1, 1), of(2, 5));
    tokio::runtime::Runtime::new().unwrap().block_on(async {
        for seed in from..from + many { let (n, parts) = storm(seed).await; println!("seed {seed}: {n} sessions, half a list {parts} times of 12") }
    });
}
