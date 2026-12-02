//! The person's computers as one place, in the app: this computer tells its person's other computers about its
//! threads, projects and folders (`sequence_core::envapi`) over the sealed `env` channel (`seq_peer::env`), and asks
//! them the same ([`EnvHandle::call`]).
//!
//! It runs on its own thread once the peer node runs ([`spawn`]), on events only: the network, or a question from this
//! computer. Only the device circle is answered: the node keeps the channel to it (`Machine::sync_links`), and the
//! engine refuses any other key before a method runs.
use super::commands::Peers;
use super::sync::bridge;
use seq_peer::env::{Answer, Endpoint, Refusal, Serve};
use seq_peer::id::KeyId;
use seq_peer::transport::{Transport, Wake};
use sequence_core::envapi::{self, Here, Roots};
use sequence_core::Store;
use serde_json::Value;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// While a question of this computer is out, the thread looks again after this long.
const BUSY: Duration = Duration::from_millis(100);

/// What the answering side shares: the folders under which another computer may browse, read from the store each
/// time (its projects change). The app's are `Roots::here`; a test gives its own.
pub type RootsOf = Box<dyn Fn(&Store) -> Roots + Send>;

struct Ask {
    host: KeyId,
    method: String,
    args: Value,
    reply: Sender<Answer>,
}

/// How this computer asks its person's other computers, and what its thread did.
#[derive(Clone)]
pub struct EnvHandle {
    asks: Arc<Mutex<VecDeque<Ask>>>,
    wake: Wake,
    /// Passes the thread made.
    pub passes: Arc<AtomicU64>,
    /// Calls of other computers a method answered.
    pub served: Arc<AtomicU64>,
}

impl EnvHandle {
    /// Ask the computer `host` (its key) to run `method` with `args`, waiting at most `wait` for its answer. No answer
    /// in time is `offline`.
    pub fn call(
        &self,
        host: KeyId,
        method: &str,
        args: Value,
        wait: Duration,
    ) -> Result<Value, Refusal> {
        let (tx, rx) = channel();
        self.asks
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push_back(Ask {
                host,
                method: method.into(),
                args,
                reply: tx,
            });
        self.wake.notify();
        match rx.recv_timeout(wait) {
            Ok(Answer::Value(v)) => Ok(v),
            Ok(Answer::Refused(r)) => Err(r),
            Ok(Answer::TimedOut) | Err(_) => Err(Refusal::new(
                "offline",
                "That computer did not answer. It may be off or offline.",
            )),
        }
    }
}

/// This computer answering a call: the methods of `sequence_core::envapi` over its store, under the roots it shares.
struct Answering<'a> {
    store: &'a Mutex<Store>,
    name: String,
    roots: &'a RootsOf,
}

impl Serve for Answering<'_> {
    fn call(&self, method: &str, args: &Value) -> Result<Value, Refusal> {
        let roots = (self.roots)(&self.store.lock().unwrap_or_else(|e| e.into_inner()));
        let here = Here {
            name: &self.name,
            roots: &roots,
        };
        envapi::call(self.store, &here, method, args).map_err(|e| Refusal::new(e.code, e.message))
    }
}

/// Run the channel for a running peer node: its own thread, on events only. `None` when peer chats are off.
pub fn spawn(store: Arc<Mutex<Store>>, peers: Peers, roots: RootsOf) -> Option<EnvHandle> {
    if !peers.running() {
        return None;
    }
    let handle = EnvHandle {
        asks: Arc::default(),
        wake: peers.wake(),
        passes: Arc::default(),
        served: Arc::default(),
    };
    peers.set_env(handle.clone());
    let h = handle.clone();
    std::thread::Builder::new()
        .name("peer-env".into())
        .spawn(move || serve(h, store, peers, roots))
        .ok()?;
    Some(handle)
}

fn serve(h: EnvHandle, store: Arc<Mutex<Store>>, peers: Peers, roots: RootsOf) {
    let gen = Arc::new(AtomicU64::new(u64::MAX));
    let mut chan: Option<(u64, Box<dyn Transport>)> = None;
    let mut ep = Endpoint::new();
    let mut waiting: Vec<(u64, Sender<Answer>)> = vec![];
    loop {
        let seen = h.wake.generation();
        let have = chan.as_ref().map(|c| c.0);
        // The channel, the circle's keys and this computer's name, read together under the machine's lock.
        let state = peers.with_quiet(|m| {
            let fresh = match Some(m.net_gen()) == have {
                true => None,
                false => Some(m.env_channel()?),
            };
            Ok((fresh, m.circle_keys(), m.device_name()))
        });
        let Ok((fresh, circle, name)) = state else {
            // The node is not up (yet): look again on the next event.
            h.wake.wait(seen, Some(Duration::from_secs(5)));
            continue;
        };
        if let Some((g, t, w)) = fresh {
            // A network (re)started: questions on the old one are lost.
            ep = Endpoint::new();
            for (_, reply) in waiting.drain(..) {
                let _ = reply.send(Answer::TimedOut);
            }
            gen.store(g, SeqCst);
            if let Some(w) = w {
                bridge(w, h.wake.clone(), g, gen.clone());
            }
            chan = Some((g, t));
        }
        if let Some((_, t)) = chan.as_mut() {
            let answering = Answering {
                store: &store,
                name,
                roots: &roots,
            };
            let before = ep.stats().served;
            ep.pump(&mut **t, &answering, &circle);
            h.served.fetch_add(ep.stats().served - before, SeqCst);
            let asks: Vec<Ask> = (h.asks.lock().unwrap_or_else(|e| e.into_inner()))
                .drain(..)
                .collect();
            for a in asks {
                match ep.ask(&mut **t, a.host, &a.method, a.args) {
                    Ok(id) => waiting.push((id, a.reply)),
                    Err(_) => {
                        let _ = a.reply.send(Answer::TimedOut);
                    }
                }
            }
            waiting.retain(|(id, reply)| match ep.take(*id) {
                Some(a) => {
                    let _ = reply.send(a);
                    false
                }
                None => true,
            });
        }
        h.passes.fetch_add(1, SeqCst);
        h.wake.wait(seen, (!waiting.is_empty()).then_some(BUSY));
    }
}

impl crate::Api {
    /// One of the person's computers answers `command` with `args` (docs/CORE-API.md "Your computers as one place"):
    /// `key` names a linked computer; empty, or this computer's own key, answers here without the network.
    pub fn env_call(&self, key: &str, command: &str, args: Value) -> crate::R<Value> {
        let peers = self.live.get().and_then(|l| l.peers.get()).cloned();
        let me = (peers.as_ref()).and_then(|p| {
            p.with_quiet(|m| Ok((m.key().to_hex(), m.device_name())))
                .ok()
        });
        if key.is_empty() || me.as_ref().is_some_and(|(k, _)| k == key) {
            let name = me.map_or_else(super::devices::default_device_name, |(_, n)| n);
            let roots = Roots::here(&self.store.lock().unwrap_or_else(|e| e.into_inner()));
            let here = Here {
                name: &name,
                roots: &roots,
            };
            return envapi::call(&self.store, &here, command, &args).map_err(|e| e.message);
        }
        let host = KeyId::from_hex(key).ok_or("That is not one of your computers.")?;
        let env = (peers.as_ref())
            .and_then(|p| p.env())
            .ok_or("Your other computers are not connected on this one yet.")?;
        env.call(host, command, args, seq_peer::env::TIMEOUT)
            .map_err(|r| r.message)
    }
}

#[cfg(test)]
mod tests;
