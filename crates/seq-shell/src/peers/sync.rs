//! The device sync in the app (MEMORY-SYNC S7): a note remembered on one of the person's computers appears on the
//! others. The memory op log goes over the `sync` channel of the peer node, sealed for one computer at a time and kept
//! to the device circle (`Machine::sync_links` restricts it), by `seq_sync::Engine`.
//!
//! It runs on its own thread once the peer node runs (the native app starts both on first need, `nova_data::peers`),
//! and only on events: a commit that grew the memory op log here (`Store::on_mem_ops`), the network (a computer came
//! or went, a frame arrived), or a peer command. With nothing in flight it waits with no timer, so an idle app costs
//! nothing here. After it takes notes from another computer it says `memory://changed` with their uids, and the Memory
//! page reads them again. What it keeps between runs (the heads it passes chains on with) is in the peer store under
//! `sync`. It names this computer's device id in the circle (`Machine::sync_bind`), and keeps the machine told how far
//! it holds each chain, for a removal to name.
use super::commands::Peers;
use crate::{Events, R};
use seq_peer::id::{Identity, KeyId};
use seq_peer::transport::{Transport, Wake};
use seq_sync::{own_trust, Config, Engine, PeerSync, SyncStats};
use sequence_core::sync::Mutex;
use sequence_core::Store;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::sync::Arc;
use std::time::Duration;

/// Read the latest committed name under the peer lock so concurrent saves cannot apply in reverse order.
pub fn name_peers(store: &Mutex<Store>, peers: &Peers) -> R<()> {
    let changed = peers.with_quiet(|m| {
        let db = store.lock().map_err(crate::e)?;
        let (name, copied) = db.desktop_peer_name(&m.me().name).map_err(crate::e)?;
        let changed = m.desktop_name(name.as_deref(), copied, super::commands::now_ms())?;
        db.finish_desktop_name_upgrade().map_err(crate::e)?;
        Ok(changed)
    })?;
    if changed {
        peers.wake().notify();
    }
    Ok(())
}

/// While something is in flight, the sync looks again after this long (a sealed handshake's retry), twice as long
/// each time nothing came, up to [`BUSY_MAX`] (a computer of the circle whose app has no sync yet).
const BUSY: Duration = Duration::from_millis(500);
const BUSY_MAX: Duration = Duration::from_secs(60);

/// What the sync thread did, for tests and the status.
#[derive(Clone, Default)]
pub struct SyncHandle {
    /// Passes the thread made: one per event, or per [`BUSY`] while something is in flight.
    pub passes: Arc<AtomicU64>,
    pub stats: Arc<Mutex<SyncStats>>,
}

impl SyncHandle {
    pub fn passes(&self) -> u64 {
        self.passes.load(SeqCst)
    }

    pub fn stats(&self) -> SyncStats {
        *self.stats.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// One computer's sync: the engine on the node's sync channel, the store's op log and the circle the machine knows.
pub struct Syncer {
    peers: Peers,
    store: Arc<Mutex<Store>>,
    events: Arc<dyn Events>,
    cfg: Config,
    eng: Option<(Identity, Engine)>,
    chan: Option<(u64, Box<dyn Transport>)>,
    /// The network the channel is on now: a bridge from an older network's wake stops.
    gen: Arc<AtomicU64>,
    /// The op log grew since the last pass.
    grown: Arc<AtomicBool>,
    /// This computer's device id in the log.
    device: Option<String>,
    /// The log changed since the machine was last told how far it holds each chain.
    heads_old: bool,
    /// The sync with each computer as the machine was last told it.
    status: Vec<PeerSync>,
    /// The circle's members as the last pass that dropped or brought back copies read them.
    circle: Option<Vec<KeyId>>,
}

impl Syncer {
    /// Hooks the store: each commit that grows the op log marks it and wakes the peer thread.
    pub fn new(
        store: Arc<Mutex<Store>>,
        events: Arc<dyn Events>,
        peers: Peers,
        cfg: Config,
    ) -> Syncer {
        let grown = Arc::new(AtomicBool::new(true));
        let (g, wake) = (grown.clone(), peers.wake());
        let device = {
            let mut s = store.lock().unwrap_or_else(|e| e.into_inner());
            // Without the hook a local change still travels, only later: on the next network event or peer command.
            if let Err(e) = s.on_mem_ops(move || {
                g.store(true, SeqCst);
                wake.notify();
            }) {
                eprintln!("device sync: no commit hook on the store, local changes wait for the next event: {e}");
            }
            s.mem_device().ok()
        };
        Syncer {
            peers,
            store,
            events,
            cfg,
            eng: None,
            chan: None,
            gen: Arc::new(AtomicU64::new(u64::MAX)),
            grown,
            device,
            heads_old: true,
            status: vec![],
            circle: None,
        }
    }

    pub fn stats(&self) -> SyncStats {
        self.eng
            .as_ref()
            .map(|(_, e)| e.stats())
            .unwrap_or_default()
    }

    /// One pass: take what arrived, offer what grew, send within the window. True while something is in flight or a
    /// round with a connected computer of the circle is not open both ways yet.
    pub fn step(&mut self) -> R<bool> {
        let have = self.chan.as_ref().map(|c| c.0);
        let start = self.eng.is_none();
        let device = self.device.clone();
        let (fresh, members, first, named, circle) = self.peers.with_quiet(|m| {
            let fresh = match Some(m.net_gen()) == have {
                true => None,
                false => Some(m.sync_channel()?),
            };
            let first = match start {
                true => Some((m.identity().clone(), m.sync_state()?)),
                false => None,
            };
            let named = device.as_deref().is_some_and(|d| m.sync_bind(d));
            let mut circle: Vec<KeyId> = (m.social.circle().into_iter())
                .flat_map(|c| c.members().map(|x| x.key))
                .collect();
            circle.sort();
            Ok((fresh, m.sync_members(), first, named, circle))
        })?;
        if named {
            // The pump shares the circle with this computer's device id in it.
            self.peers.wake().notify();
        }
        let grew = self.grown.swap(false, SeqCst) || fresh.is_some();
        // Preserve local marks before replaying old messages can clear their dirty flags.
        if circle.len() > 1 && (grew || self.circle.as_ref() != Some(&circle)) {
            let s = self.store.lock().unwrap_or_else(|e| e.into_inner());
            if s.log_linked_conversations().is_err() {
                self.grown.store(true, SeqCst);
                return Ok(true);
            }
        }
        if let Some((id, state)) = first {
            // Boot: the memory tables from this computer's snapshot plus the tail, before any operation is taken.
            load_memory(&self.store, &id);
            self.eng = Some((id.clone(), Engine::new(id, state, self.cfg)));
        }
        let (id, eng) = self.eng.as_mut().ok_or("the sync has no engine")?;
        if let Some((gen, t, wake)) = fresh {
            // A network (re)started: new rounds on its channel; what is kept stays.
            *eng = Engine::new(id.clone(), eng.state().clone(), self.cfg);
            self.gen.store(gen, SeqCst);
            if let Some(w) = wake {
                bridge(w, self.peers.wake(), gen, self.gen.clone());
            }
            self.chan = Some((gen, t));
        }
        let Some((_, t)) = self.chan.as_mut() else {
            return Ok(false);
        };
        if grew {
            eng.nudge();
            self.heads_old = true;
            snapshot_memory(&self.store, id);
        }
        let (pumped, heads, host, keyed) = {
            let s = self.store.lock().unwrap_or_else(|e| e.into_inner());
            let pumped = eng.pump(&mut **t, &*s, &*members);
            // A copy of another computer's thread keeps that computer's key as the circle names its device.
            let keyed = s.key_thread_owners(|d| members.device_key(d).map(|k| k.to_hex()))?;
            // A computer out of the circle takes its threads off this one's list, and a computer that left it (no
            // circle here) shows none of the others'; linking again brings them back. Looked at when the circle
            // moved or copies came, not on every pass.
            if pumped.applied > 0 || self.circle.as_ref() != Some(&circle) {
                s.drop_thread_owners(|k| {
                    KeyId::from_hex(k).is_some_and(|k| members.is_member(&k))
                })?;
                self.circle = Some(circle);
            }
            let old = std::mem::take(&mut self.heads_old) || pumped.applied > 0;
            // The host is a setting the sync carries: chosen here (the log grew) or on another computer (ops came),
            // it counts at once.
            let host = (grew || pumped.applied > 0).then(|| {
                sequence_core::settings::device_host(&s).and_then(|k| KeyId::from_hex(&k))
            });
            (pumped, old.then(|| s.mem_heads()).transpose()?, host, keyed)
        };
        if start || pumped.applied > 0 {
            // A bad local profile must not swallow a confirmed owner key or any other sync notification.
            if let Err(why) = name_peers(&self.store, &self.peers) {
                eprintln!("Peer chats kept their name: {why}");
            }
        }
        if let Some(host) = host {
            let moved = self.peers.with_quiet(|m| {
                let moved = m.host != host;
                m.set_device_host(host);
                Ok(moved)
            })?;
            if moved {
                self.peers.notify_alwayson();
                self.peers.wake().notify();
                self.events.emit("devices://changed", serde_json::json!({}));
            }
        }
        if let Some(h) = heads {
            self.peers.with_quiet(|m| {
                m.set_sync_heads(h);
                Ok(())
            })?;
        }
        // A circle binding can resolve an open copy even when the log has no new rows.
        if pumped.applied > 0 || keyed > 0 {
            if let Some(env) = self.peers.env() {
                env.synced();
            }
        }
        // The Devices page's line for each computer: the machine keeps it, the page reads it again on this event.
        let status = eng.peers();
        if status != self.status {
            let shape = |v: &[PeerSync]| {
                v.iter()
                    .map(|s| (s.key, s.status, s.synced_at.is_some()))
                    .collect::<Vec<_>>()
            };
            let moved = shape(&status) != shape(&self.status);
            let pushed = status.clone();
            self.peers.with_quiet(|m| {
                m.set_sync_peers(pushed);
                Ok(())
            })?;
            if moved {
                self.peers.notify_alwayson();
                self.events.emit("devices://changed", serde_json::json!({}));
            }
            self.status = status;
        }
        if pumped.applied > 0 {
            self.events.emit(
                sequence_core::memapi::EVENT,
                serde_json::json!({ "uids": pumped.uids, "synced": pumped.applied }),
            );
        }
        let busy = !eng.settled() || eng.waiting();
        if let Some(st) = eng.take_state() {
            self.peers.with_quiet(|m| m.save_sync_state(&st))?;
        }
        Ok(busy)
    }
}

/// The memory tables at boot from this computer's signed snapshot plus the operations after it, when they are not the
/// folded log yet (`Store::mem_boot`, #1060). How many operations were folded, `None` when the tables were kept or the
/// load failed (the next apply then replays the log, as before).
fn load_memory(store: &Mutex<Store>, id: &Identity) -> Option<usize> {
    let s = store.lock().unwrap_or_else(|e| e.into_inner());
    own_trust(id, |t| s.mem_boot(t)).unwrap_or_else(|e| {
        eprintln!(
            "memory snapshot: the boot load failed, the log is replayed on the next apply: {e}"
        );
        None
    })
}

/// A new memory snapshot signed with this machine's key when `SNAPSHOT_EVERY` operations came since the last (the
/// store keeps the cadence). Whether one was written. Local only, never sent to a peer: it holds this computer's
/// local-only notes and places.
fn snapshot_memory(store: &Mutex<Store>, id: &Identity) -> bool {
    let s = store.lock().unwrap_or_else(|e| e.into_inner());
    own_trust(id, |t| s.mem_snapshot(t, |m| id.sign(m))).unwrap_or_else(|e| {
        eprintln!("memory snapshot: not written: {e}");
        false
    })
}

/// Forward a network's wake to the peer thread's until that network is replaced.
pub(crate) fn bridge(from: Wake, to: Wake, gen: u64, now: Arc<AtomicU64>) {
    let _ = std::thread::Builder::new()
        .name("peer-sync-wake".into())
        .spawn(move || {
            let mut seen = from.generation();
            to.notify();
            while now.load(SeqCst) == gen {
                from.wait(seen, None);
                seen = from.generation();
                to.notify();
            }
        });
}

/// Start the device sync for a running peer node: its own thread, on events only. `None` when peer chats are off.
pub fn spawn(
    store: Arc<Mutex<Store>>,
    events: Arc<dyn Events>,
    peers: Peers,
) -> Option<SyncHandle> {
    if !peers.running() {
        return None;
    }
    let handle = SyncHandle::default();
    let h = handle.clone();
    std::thread::Builder::new()
        .name("peer-sync".into())
        .spawn(move || {
            let wake = peers.wake();
            let mut s = Syncer::new(store, events, peers, Config::default());
            let mut after = BUSY;
            loop {
                let seen = wake.generation();
                let heard = s.stats().frames_in;
                let busy = s.step().unwrap_or(false);
                h.passes.fetch_add(1, SeqCst);
                *h.stats.lock().unwrap_or_else(|e| e.into_inner()) = s.stats();
                after = match s.stats().frames_in > heard {
                    true => BUSY,
                    false => after,
                };
                if !wake.wait(seen, busy.then_some(after)) {
                    after = (after * 2).min(BUSY_MAX);
                }
            }
        })
        .ok()?;
    Some(handle)
}

#[cfg(test)]
mod tests;
