//! Only the host that issued an invitation can grant access. One writer commits the whole list.
use crate::{
    Identity, KeyStore, Peer,
    exchange::{Binding, Handle, Reply, Unpaired, Verifier, refused},
    keys::Record,
    log::Log,
    removal,
    stands::Stand,
};
use iroh::{
    EndpointId, TransportAddr,
    endpoint::{Connection, WeakConnectionHandle},
};
use nova_model::ThingId;
use qrcodegen::{QrCode, QrCodeEcc};
use std::{
    collections::HashMap,
    io,
    sync::{
        Arc, Mutex, MutexGuard, Weak,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, SystemTime},
};
use tokio::{sync::broadcast, time::Instant};
use url::{Host, Url};
use zeroize::Zeroizing;

use crate::dial::PREFIX;
pub const DEVICE_CODE: Duration = Duration::from_secs(600);
pub const ROOM_CODE: Duration = Duration::from_secs(180);
const TRIES: u8 = 3;
pub(crate) const ACTIVE: usize = 64;
/// A system that said it would sleep did so by then, or it stays awake.
const STAYS: Duration = Duration::from_secs(20);
/// So long after a line was closed for a call that got no answer, no other one is for a call to the same computer.
const HELPED: Duration = Duration::from_secs(300);

const LEAVES: &str = "this computer is going to sleep or Nova is quitting here";
const SILENT: &str = "it stopped answering";

/// Show the link and the digits separately. Neither is a bearer grant.
pub struct Invitation {
    pub(crate) link: String,
    pub(crate) digits: Zeroizing<[u8; 6]>,
}

impl Invitation {
    pub fn link(&self) -> &str {
        &self.link
    }
    pub fn digits(&self) -> &str {
        std::str::from_utf8(&self.digits[..]).expect("decimal digits")
    }

    /// The phone link alone. Rows from the top, true for dark, including four light squares on every side.
    pub fn squares(&self, site: &str) -> io::Result<Vec<Vec<bool>>> {
        let bad = io::ErrorKind::InvalidInput;
        let mut page = Url::parse(site).map_err(|_| bad)?;
        let local = match page.host() {
            Some(Host::Domain("localhost")) => true,
            Some(Host::Ipv4(ip)) => ip.is_loopback(),
            Some(Host::Ipv6(ip)) => ip.is_loopback(),
            _ => false,
        };
        if !(page.scheme() == "https" || page.scheme() == "http" && local)
            || !page.username().is_empty()
            || page.password().is_some()
            || page.query().is_some()
            || page.fragment().is_some()
        {
            return Err(bad.into());
        }
        page.set_fragment(Some(self.link.strip_prefix(PREFIX).ok_or(bad)?));
        let code = QrCode::encode_text(page.as_str(), QrCodeEcc::Medium).map_err(|_| bad)?;
        let span = -4..code.size() + 4;
        Ok(span.clone().map(|y| span.clone().map(|x| code.get_module(x, y)).collect()).collect())
    }
}

/// What became of the last code that was made here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Invited {
    /// Somebody can still use it, or is just being let in.
    Open,
    Used(EndpointId),
    /// Its tries are used up. The last one may just be right.
    Spent,
    /// Its time is over, it was taken back, or this engine never made one.
    Gone,
}

fn link(host: EndpointId, id: Handle) -> String {
    format!("{PREFIX}{host}.{:032x}", u128::from_be_bytes(id))
}

struct Offer {
    thread: Option<ThingId>,
    verifier: Verifier,
    left: u8,
    start: Instant,
    wall: SystemTime,
}

impl Offer {
    fn valid(&self, id: Handle) -> bool {
        let life = if self.thread.is_some() { ROOM_CODE } else { DEVICE_CODE };
        self.verifier.id == id && self.start.elapsed() < life && self.wall.elapsed().is_ok_and(|d| d < life)
    }
}

/// QUIC counters for a live stream. No address or device secret is part of the report.
#[derive(Clone, Copy, Debug)]
pub struct Path {
    pub relay: bool,
    pub sent: u64,
    pub received: u64,
    pub rtt: Duration,
}

pub(crate) struct Live {
    pub peer: Connection,
    pub thread: Option<ThingId>,
    pub revoked: AtomicBool,
    pub answered: AtomicBool,
    pub watch: Option<crate::dial::Watch>,
    pub reused: tokio::sync::Notify,
}

impl Live {
    pub fn check(&self) -> io::Result<()> {
        if self.revoked.load(Ordering::Acquire) {
            // With its reason: a window that opens just then would take it for silence.
            return Err(crate::wire::no_entry());
        }
        Ok(())
    }
    /// Why something failed on it. It can have been stopped here since the last check.
    pub fn why(&self, error: io::Error) -> io::Error {
        self.check().err().unwrap_or_else(|| crate::wire::why(&self.peer, error))
    }
    fn stop(&self) {
        self.revoked.store(true, Ordering::Release);
        // This arrives before the notice that it was removed does, which goes over another line.
        self.peer.close(crate::wire::NO_ENTRY.into(), b"");
    }
}

struct Book {
    record: Record,
    // A removal must also affect the snapshot waiting to be published by the current writer.
    saving: Option<Record>,
    offer: Option<Offer>,
    /// Who used the last one.
    used: Option<EndpointId>,
    requested: u64,
    live: Vec<Weak<Live>>,
    /// Also those on which no stream is open now. The kit keeps to the way of any that is left.
    lines: Vec<WeakConnectionHandle>,
}

impl Book {
    fn cancel(&mut self) -> u64 {
        // Registration may still be running in a worker.
        self.requested = self.requested.wrapping_add(1);
        (self.offer, self.used) = (None, None);
        self.requested
    }

    fn meets(&mut self, peer: &Connection, stand: &Arc<Stand>, log: &Arc<Log>) {
        let mut known = false;
        self.lines.retain(|line| {
            let line = line.upgrade().filter(|line| line.close_reason().is_none());
            known |= line.as_ref().is_some_and(|line| line.stable_id() == peer.stable_id());
            line.is_some()
        });
        if !known {
            self.lines.push(peer.weak_handle());
            stand.listens(peer);
            log.follows(peer);
        }
    }

    /// Any of the lines to it, when none of them goes the way that the kit has chosen. It chooses only once for all of them, and
    /// after the line with that way was closed it stays with it, as long as there is another one.
    fn astray(&self, id: EndpointId) -> Option<Connection> {
        let all = self.lines.iter().filter_map(WeakConnectionHandle::upgrade);
        let mut all = all.filter(|line| line.remote_id() == id && line.close_reason().is_none()).peekable();
        let first = all.peek().cloned();
        first.filter(|_| !all.any(|line| line.paths().iter().any(|path| path.is_selected())))
    }

    /// The connections to this device that are good, the newest first.
    fn good(&self, id: EndpointId) -> impl Iterator<Item = Arc<Live>> {
        self.live.iter().rev().filter_map(Weak::upgrade).filter(move |live| {
            live.peer.remote_id() == id && live.check().is_ok() && live.peer.close_reason().is_none()
        })
    }
}

pub(crate) enum Change {
    Allow(EndpointId, Handle),
    Prepare(EndpointId),
    Remember(EndpointId),
    Remove(EndpointId),
}

/// So long the kit may still go to the address of a line that was just closed.
pub(crate) const FORGETS: Duration = Duration::from_millis(50);

pub(crate) struct Access {
    store: Arc<dyn KeyStore>,
    removed: Mutex<Option<std::path::PathBuf>>,
    writer: Mutex<()>,
    book: Mutex<Book>,
    pub broke: crate::dial::Broke,
    /// Who is there anew, or lost its old lines a moment ago. A call to it that is on its way begins once more.
    pub anew: broadcast::Sender<EndpointId>,
    stands: Mutex<HashMap<EndpointId, Arc<Stand>>>,
    freed: Mutex<HashMap<EndpointId, Instant>>,
    /// This computer goes, since then by both clocks: one of them stands still while a Mac sleeps.
    left: Mutex<Option<(Instant, SystemTime)>>,
    pub log: Arc<Log>,
}

fn locked<T>(lock: &Mutex<T>) -> io::Result<MutexGuard<'_, T>> {
    lock.lock().map_err(|_| io::Error::other("Couldn't open the device list."))
}

fn peer(peers: &mut Vec<Peer>, id: EndpointId) -> &mut Peer {
    let at = peers.iter().position(|p| p.id == id).unwrap_or_else(|| {
        peers.push(Peer { id, incoming: false, outgoing: false });
        peers.len() - 1
    });
    &mut peers[at]
}

impl Record {
    fn guest(&self, id: EndpointId) -> Option<ThingId> {
        self.guests.iter().find(|(key, _)| *key == id).map(|(_, thread)| *thread)
    }

    fn incoming(&self, id: EndpointId) -> bool {
        self.guest(id).is_some() || self.peers.iter().any(|p| p.id == id && p.incoming)
    }
}

impl Access {
    pub fn new(identity: Identity) -> Arc<Self> {
        let book = Book {
            record: identity.record,
            saving: None,
            offer: None,
            used: None,
            requested: 0,
            live: vec![],
            lines: vec![],
        };
        Arc::new(Self {
            store: identity.store,
            removed: Mutex::new(identity.removed),
            writer: Mutex::new(()),
            book: Mutex::new(book),
            broke: Default::default(),
            anew: broadcast::channel(64).0,
            stands: Default::default(),
            freed: Default::default(),
            left: Default::default(),
            log: Default::default(),
        })
    }

    // At most one new stream per working reply. A failed retry needs a fresh connection.
    pub fn reuse(&self, id: EndpointId) -> io::Result<Option<Connection>> {
        let book = locked(&self.book)?;
        Ok(book.good(id).find(|live| live.answered.swap(false, Ordering::AcqRel)).map(|live| {
            live.reused.notify_one();
            live.peer.clone()
        }))
    }

    // Iroh keeps the selected address until the last connection to this device closes.
    // Even a new incoming connection on a different address can pin the old one.
    pub fn retire_path(&self, peer: &Connection, why: &'static str) {
        let Ok(book) = locked(&self.book) else { return };
        // Also one that may not stay any more: it would keep the old address too.
        let all = book.lines.iter().filter_map(WeakConnectionHandle::upgrade);
        all.filter(|line| line.remote_id() == peer.remote_id()).for_each(|line| self.log.ends(&line, why));
        // Whoever called while the last one was being closed went to its address, too.
        let (anew, id) = (self.anew.clone(), peer.remote_id());
        tokio::spawn(async move {
            tokio::time::sleep(FORGETS).await;
            let _ = anew.send(id);
        });
    }

    /// Whether a call to it would go to an address where it is no more. Then what keeps that address is closed, and the other
    /// one opens its own line again.
    pub fn astray(&self, id: EndpointId) -> bool {
        let line = locked(&self.book).ok().and_then(|book| book.astray(id));
        line.inspect(|line| self.retire_path(line, "its way there was gone")).is_some()
    }

    /// As long as a line to it stands, also one that it opened itself, a call goes only where that one goes. When nothing comes
    /// back there, large packets may be lost on that way, and the small ones of the line go on. Without that line the relay can
    /// bring the call, also where the line itself had lost its way over the relay, which it never gets back. Or that computer is
    /// busy. Then the line is good, and somebody waits for something on it, so this is tried only now and then.
    pub fn frees(&self, id: EndpointId) {
        let line = locked(&self.book).ok().and_then(|book| {
            let mut all = book.lines.iter().filter_map(WeakConnectionHandle::upgrade);
            let direct = |line: &Connection| line.paths().iter().any(|it| it.is_selected() && !it.is_relay());
            all.find(|line| line.remote_id() == id && direct(line))
        });
        let Some(line) = line else { return };
        {
            let mut freed = self.freed.lock().unwrap_or_else(|e| e.into_inner());
            if freed.get(&id).is_some_and(|at| at.elapsed() < HELPED) {
                return;
            }
            freed.insert(id, Instant::now());
        }
        self.retire_path(&line, "a new call on its way there got no answer");
    }

    /// The relay was gone: what went through it is over, and would pin everything new to the way that is gone.
    pub fn retire_relayed(&self) {
        let Ok(book) = locked(&self.book) else { return };
        let direct = |line: &Connection| line.paths().iter().any(|p| p.is_selected() && !p.is_relay());
        let all = book.lines.iter().filter_map(WeakConnectionHandle::upgrade);
        all.filter(|line| !direct(line)).for_each(|line| self.log.ends(&line, "the relay was unreachable"));
    }

    /// What is known of whether that computer is away.
    pub fn stand(&self, id: EndpointId) -> Arc<Stand> {
        self.stands.lock().unwrap_or_else(|e| e.into_inner()).entry(id).or_default().clone()
    }

    /// How much came from there over all lines, also over one on which no word gets through any more.
    pub fn heard(&self, id: EndpointId) -> u64 {
        let Ok(book) = locked(&self.book) else { return 0 };
        let all = book.lines.iter().filter_map(WeakConnectionHandle::upgrade).filter(|line| line.remote_id() == id);
        all.map(|line| line.stats().udp_rx.bytes).sum()
    }

    /// Whether a line stands on that way.
    pub fn goes_on(&self, way: &TransportAddr) -> bool {
        let Ok(book) = locked(&self.book) else { return false };
        let mut all = book.lines.iter().filter_map(WeakConnectionHandle::upgrade);
        all.any(|line| line.close_reason().is_none() && line.paths().iter().any(|it| it.remote_addr() == way))
    }

    /// Says goodbye on every line of the person's own. Until this computer is `back`, or for a while when it stays after all,
    /// none of them gets a new one: whoever dials at once would take it for awake again. A guest hears nothing of it, their
    /// line is lost as any other.
    pub fn leave(&self) {
        *self.left.lock().unwrap_or_else(|e| e.into_inner()) = Some((Instant::now(), SystemTime::now()));
        let Ok(book) = locked(&self.book) else { return };
        for line in book.lines.iter().filter_map(WeakConnectionHandle::upgrade) {
            if book.record.guest(line.remote_id()).is_none() {
                self.log.because(&line, LEAVES);
                line.close(crate::wire::BYE.into(), b"");
            }
        }
    }

    pub fn back(&self) {
        *self.left.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }

    pub fn leaves(&self) -> bool {
        let left = *self.left.lock().unwrap_or_else(|e| e.into_inner());
        left.is_some_and(|(at, wall)| at.elapsed() < STAYS && wall.elapsed().is_ok_and(|gone| gone < STAYS))
    }

    /// It may be there anew, or this computer is. Each line to it from before has to answer now, or it goes. Also one that it
    /// had opened itself: nobody reads on that and waits. A call to it that is on its way begins once more at once, and again
    /// when one was dead: until then it went to the old address.
    pub async fn wake_readers(&self, id: EndpointId) -> io::Result<()> {
        let _ = self.anew.send(id);
        let mut unread = vec![];
        {
            let book = locked(&self.book)?;
            let mut read = vec![];
            for live in book.good(id) {
                if let Some(watch) = &live.watch {
                    watch.wake();
                    read.push(live.peer.stable_id());
                }
            }
            let all = book.lines.iter().filter_map(WeakConnectionHandle::upgrade);
            unread.extend(all.filter(|line| line.remote_id() == id && !read.contains(&line.stable_id())));
        }
        let mut asked = tokio::task::JoinSet::new();
        for line in unread {
            let log = self.log.clone();
            asked.spawn(async move {
                let dead = !crate::dial::answers_on(&line).await;
                if dead {
                    log.ends(&line, SILENT);
                }
                dead
            });
        }
        if asked.join_all().await.contains(&true) {
            let _ = self.anew.send(id);
        }
        Ok(())
    }

    pub fn last_read(&self, id: EndpointId) -> Option<Instant> {
        locked(&self.book).ok()?.good(id).filter_map(|live| live.watch.as_ref()?.last_read()).max()
    }

    /// Of all connections to it: each of two computers that use each other opened one. It is a relay only if all are.
    pub fn path(&self, id: EndpointId) -> io::Result<Option<Path>> {
        let book = locked(&self.book)?;
        let (mut seen, mut all) = (vec![], None::<Path>);
        for live in book.good(id) {
            let (paths, stats) = (live.peer.paths(), live.peer.stats());
            let Some(active) = paths.iter().find(|p| p.is_selected()) else { continue };
            // Several windows can share one.
            if seen.contains(&live.peer.stable_id()) {
                continue;
            }
            seen.push(live.peer.stable_id());
            let all = all.get_or_insert(Path { relay: true, sent: 0, received: 0, rtt: active.rtt() });
            all.relay &= active.is_relay();
            all.sent += stats.udp_tx.bytes;
            all.received += stats.udp_rx.bytes;
        }
        Ok(all)
    }

    pub fn pending(&self) -> io::Result<Vec<EndpointId>> {
        Ok(locked(&self.book)?.record.pending.clone())
    }

    pub fn own_windows(&self) -> io::Result<Vec<EndpointId>> {
        Ok(locked(&self.book)?.record.peers.iter().filter(|p| p.incoming).map(|p| p.id).collect())
    }

    pub fn peers(&self) -> io::Result<Vec<Peer>> {
        let book = locked(&self.book)?;
        let mut list = book.record.peers.clone();
        for (id, _) in &book.record.guests {
            peer(&mut list, *id).incoming = true;
        }
        Ok(list)
    }

    pub fn guests(&self) -> io::Result<Vec<(EndpointId, ThingId)>> {
        Ok(locked(&self.book)?.record.guests.clone())
    }

    pub fn offer(
        &self,
        request: u64,
        host: EndpointId,
        verifier: Verifier,
        digits: Zeroizing<[u8; 6]>,
        thread: Option<ThingId>,
    ) -> io::Result<Invitation> {
        let link = link(host, verifier.id);
        let mut book = locked(&self.book)?;
        if book.requested != request {
            return Err(refused(()));
        }
        book.offer = Some(Offer { thread, verifier, left: TRIES, start: Instant::now(), wall: SystemTime::now() });
        Ok(Invitation { link, digits })
    }

    /// The link of the code that is open now, and which one that is. Only of one for a computer of the person: a guest is
    /// given no words.
    pub fn open(&self, host: EndpointId) -> io::Result<Option<(u64, String)>> {
        let book = locked(&self.book)?;
        let open = book.offer.as_ref().filter(|it| it.thread.is_none() && it.left > 0 && it.valid(it.verifier.id));
        Ok(open.map(|it| (book.requested, link(host, it.verifier.id))))
    }

    /// What became of the last code, and which one that was: a newer one takes the place of the one before.
    pub fn invited(&self) -> io::Result<(u64, Invited)> {
        let book = locked(&self.book)?;
        let became = match (&book.offer, book.used) {
            (_, Some(id)) => Invited::Used(id),
            _ if book.saving.is_some() => Invited::Open,
            (Some(it), _) if it.valid(it.verifier.id) && it.left > 0 => Invited::Open,
            (Some(it), _) if it.valid(it.verifier.id) => Invited::Spent,
            _ => Invited::Gone,
        };
        Ok((book.requested, became))
    }

    pub fn cancel(&self) -> io::Result<u64> {
        Ok(locked(&self.book)?.cancel())
    }

    /// Only a still live invitation may ask for another proof. An existing grant needs none.
    pub fn needs_proof(&self, peer: EndpointId, id: Handle) -> io::Result<bool> {
        let book = locked(&self.book)?;
        if book.record.incoming(peer) {
            return Ok(false);
        }
        if !book.offer.as_ref().is_some_and(|o| o.valid(id) && o.left > 0) {
            return Err(Unpaired::Spent.into());
        }
        Ok(true)
    }

    pub fn challenge(&self, id: Handle, request: &[u8], context: &Binding) -> io::Result<(Reply, Vec<u8>)> {
        let mut book = locked(&self.book)?;
        let offer = book.offer.as_mut().filter(|o| o.valid(id) && o.left > 0).ok_or(Unpaired::Spent)?;
        offer.left -= 1;
        offer.verifier.respond(request, context)
    }

    /// A line with a computer of the person counts from its first moment, before anything is said on it. The other one can end
    /// in between, and then that line keeps its old address as any other.
    pub fn meets(&self, peer: &Connection) {
        let id = peer.remote_id();
        let Ok(mut book) = locked(&self.book) else { return };
        if book.record.peers.iter().any(|p| p.id == id) {
            book.meets(peer, &self.stand(id), &self.log);
        }
    }

    pub fn attach(self: &Arc<Self>, peer: Connection, incoming: bool) -> io::Result<Arc<Live>> {
        let mut book = locked(&self.book)?;
        let id = peer.remote_id();
        let thread = if incoming && book.record.incoming(id) {
            book.record.guest(id)
        } else if !incoming && book.record.peers.iter().any(|p| p.id == id && p.outgoing) {
            None
        } else {
            return Err(io::ErrorKind::PermissionDenied.into());
        };
        if thread.is_none() && self.leaves() {
            self.log.because(&peer, LEAVES);
            peer.close(crate::wire::BYE.into(), b"");
            return Err(io::ErrorKind::NotConnected.into());
        }
        let stand = self.stand(id);
        stand.here();
        book.live.retain(|weak| weak.strong_count() > 0);
        if book.live.len() >= ACTIVE {
            return Err(io::ErrorKind::WouldBlock.into());
        }
        let watch = (!incoming).then(|| {
            let other = book.live.iter().filter_map(Weak::upgrade).find(|it| it.peer.stable_id() == peer.stable_id());
            if let Some(watch) = other.and_then(|it| it.watch.clone()) {
                return watch;
            }
            let access = Arc::downgrade(self);
            crate::dial::watch(&peer, move |peer| {
                if let Some(access) = access.upgrade() {
                    access.broke.now();
                    access.retire_path(peer, SILENT);
                }
            })
        });
        book.meets(&peer, &stand, &self.log);
        if incoming && book.astray(id).is_some() {
            let _ = self.anew.send(id);
        }
        let live = Arc::new(Live {
            peer,
            thread,
            watch,
            revoked: AtomicBool::new(false),
            answered: AtomicBool::new(false),
            reused: tokio::sync::Notify::new(),
        });
        book.live.push(Arc::downgrade(&live));
        Ok(live)
    }

    /// The whole transaction runs off the network task, also if its caller goes away during a key store write.
    pub async fn change(self: &Arc<Self>, what: Change) -> io::Result<()> {
        if let Change::Remove(id) = what {
            let mut book = locked(&self.book)?;
            book.cancel();
            for live in book.live.iter().filter_map(Weak::upgrade).filter(|v| v.peer.remote_id() == id) {
                self.log.because(&live.peer, "that computer was removed here");
                live.stop();
            }
            book.record.forget(|it| it == id);
            if let Some(next) = &mut book.saving {
                next.forget(|it| it == id);
            }
        }
        let access = self.clone();
        tokio::task::spawn_blocking(move || access.write(what)).await.map_err(io::Error::other)?
    }

    fn write(&self, what: Change) -> io::Result<()> {
        // Make the denial durable before waiting on any earlier credential write.
        let hold = match (&what, &*locked(&self.removed)?) {
            (Change::Remove(id), Some(dir)) => Some(removal::hold(dir, *id)),
            _ => None,
        };
        let _writer = locked(&self.writer)?;
        let mut book = locked(&self.book)?;
        let mut next = book.record.clone();
        match what {
            Change::Prepare(id) => {
                if id == next.key.public() {
                    return Err(refused(()));
                }
                if !next.pending.contains(&id) {
                    next.pending.push(id);
                }
            }
            Change::Remove(_) => {} // Already forgotten, even if the write fails.
            Change::Allow(id, token) => {
                if id == next.key.public() {
                    return Err(refused(()));
                }
                if !book.offer.as_ref().is_some_and(|o| o.valid(token)) {
                    return Err(Unpaired::Spent.into());
                }
                let thread = book.offer.take().ok_or_else(|| refused(()))?.thread;
                if next.incoming(id) {
                    // Remove the old grant before changing what a device may see.
                    if next.guest(id) != thread {
                        return Err(refused(()));
                    }
                } else if let Some(thing) = thread {
                    next.guests.push((id, thing));
                } else {
                    peer(&mut next.peers, id).incoming = true;
                }
            }
            Change::Remember(id) => {
                let at = next.pending.iter().position(|p| *p == id).ok_or_else(|| refused(()))?;
                next.pending.remove(at);
                peer(&mut next.peers, id).outgoing = true;
            }
        }
        let used = if let Change::Allow(id, _) = what { Some((id, book.requested)) } else { None };
        book.saving = Some(next.clone());
        drop(book);
        let mut result = next.save(self.store.as_ref());
        // Serialize file changes, never stream checks. A new removal already cut the
        // stream and changed the pending snapshot before it can leave another hold.
        let dir = locked(&self.removed)?;
        if result.is_ok() {
            if let Some(Ok(file)) = hold {
                result = removal::finish(file);
            } else if let Change::Allow(id, _) | Change::Remember(id) = what
                && let Some(dir) = dir.as_ref()
                && locked(&self.book)?
                    .saving
                    .as_ref()
                    .is_some_and(|r| r.guest(id).is_some() || r.peers.iter().any(|p| p.id == id))
            {
                // A new, confirmed invitation supersedes a previous failed removal.
                result = removal::finish(dir.join(removal::name(id)));
            }
        } else if matches!(hold, Some(Err(_))) {
            result = Err(io::Error::other("The device was only removed until Nova restarts. Try again."));
        }
        let mut book = locked(&self.book)?;
        let current = book.saving.take().ok_or_else(|| refused(()))?;
        result?;
        book.record = current;
        if let Some((id, requested)) = used
            && requested == book.requested
        {
            book.used = Some(id);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn a_phone_gets_ten_minutes_and_a_guest_gets_three() -> io::Result<()> {
        let identity = || Identity::open(Arc::new(crate::control::Temporary::default()));
        let host = identity()?;
        let id = host.id();
        let access = Access::new(host);
        let peer = identity()?.id();
        for (thread, seconds) in [(Some(ThingId::new()), 180), (None, 600)] {
            let (verifier, digits) = Verifier::register()?;
            let token = verifier.id;
            access.offer(access.cancel()?, id, verifier, digits, thread)?;
            tokio::time::advance(Duration::from_secs(seconds - 1)).await;
            assert!(matches!(access.needs_proof(peer, token), Ok(true)), "expired before {seconds}s");
            tokio::time::advance(Duration::from_secs(1)).await;
            assert!(access.needs_proof(peer, token).is_err());
            assert!(access.write(Change::Allow(peer, token)).is_err());
        }
        let (verifier, digits) = Verifier::register()?;
        let token = verifier.id;
        access.offer(access.cancel()?, id, verifier, digits, None)?;
        tokio::time::advance(Duration::from_secs(599)).await;
        access.write(Change::Allow(peer, token))?;
        assert!(!access.needs_proof(peer, token)?);
        assert!(access.write(Change::Allow(identity()?.id(), token)).is_err());
        Ok(())
    }

    /// `stop` also closes what it refuses, so today nobody meets one that is refused and open. Here it is made by hand: the
    /// old address may not hang on that.
    #[tokio::test]
    async fn a_new_way_to_a_device_closes_every_old_one_also_one_that_is_refused() -> io::Result<()> {
        use iroh::{Endpoint, EndpointAddr, address_lookup::memory::MemoryLookup, endpoint::presets};
        let book = MemoryLookup::new();
        let end = async || {
            let end =
                Endpoint::builder(presets::Minimal).clear_ip_transports().bind_addr("127.0.0.1:0").expect("a place");
            end.address_lookup(book.clone()).alpns(vec![b"test".to_vec()]).bind().await.expect("an end")
        };
        let (host, window) = (end().await, end().await);
        book.set_endpoint_info(EndpointAddr::new(host.id()).with_ip_addr(host.bound_sockets()[0]));
        let access = Access::new(Identity::open(Arc::new(crate::control::Temporary::default()))?);
        access.write(Change::Prepare(host.id()))?;
        access.write(Change::Remember(host.id()))?;
        let come = async { host.accept().await.expect("a call").await.expect("an answer") };
        let (_there, here) = tokio::join!(come, window.connect(host.id(), b"test"));
        let live = access.attach(here.expect("a way"), false)?;
        live.revoked.store(true, Ordering::Release);
        access.retire_path(&live.peer, SILENT);
        assert!(live.peer.close_reason().is_some(), "it is still open and keeps the old address");
        tokio::join!(host.close(), window.close());
        Ok(())
    }

    #[tokio::test(start_paused = true)]
    async fn neither_sleep_nor_a_wall_clock_jump_extends_an_invitation() {
        for (thread, life) in [(Some(ThingId::new()), ROOM_CODE), (None, DEVICE_CODE)] {
            let (verifier, _) = Verifier::register().expect("offer");
            let id = verifier.id;
            let mut offer = Offer { thread, verifier, left: TRIES, start: Instant::now(), wall: SystemTime::now() };
            assert!(offer.valid(id));
            offer.wall = SystemTime::now() + Duration::from_secs(10);
            assert!(!offer.valid(id));
            offer.wall = SystemTime::now() - life;
            assert!(!offer.valid(id));
            offer.wall = SystemTime::now();
            tokio::time::advance(life).await;
            assert!(!offer.valid(id));
        }
    }
}
