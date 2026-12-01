//! Warm CLI sessions between a thread's turns (owner decision D1, docs/POLISH-PLAN.md 3.2). A chat turn that finished
//! leaves its CLI process running here instead of closing it, and the thread's next turn takes it and sends only the new
//! request: no packed history, no MCP restart, and the vendor's prompt cache stays warm.
//!
//! The key is everything that shaped the session: thread, agent, account, canonical folder and the resume configuration
//! fingerprint (model, effort, mode, connectors, persona; `resume_config_id` in live.rs). A turn whose key differs closes
//! the thread's warm session instead of reusing it. A session idle for [`IDLE`] closes; at most [`CAP`] stay open on this
//! machine ([`cap`]: sized from RAM, within the agent cap), the least recently used going first. After that the next turn resumes natively, and packed history is the
//! last resort. This module only decides: every session it hands back is the caller's to close.
use seq_providers::{AgentEvent, Session};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// How long a warm session may sit unused before its process is closed.
pub const IDLE: Duration = Duration::from_secs(10 * 60);

/// Warm sessions kept at least, whatever the machine (the pool's fixed size before ticket 1058).
pub const CAP: usize = sequence_core::agent_slots::MIN_WARM;

/// Warm sessions kept on this machine at most: one per 4 GiB of RAM, never more than the machine-wide agent cap (a warm
/// CLI holds its slot; a turn waiting for one closes the least recently used, [`Sessions::pop_lru`]).
pub fn cap() -> usize {
    use sequence_core::agent_slots::{global, ram_bytes, warm_cap_for};
    warm_cap_for(ram_bytes(), global().cap())
}

/// What shaped a session: a turn reuses a warm session only when all of it is the same.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Key {
    pub thread_id: i64,
    pub agent: String,
    pub account_id: String,
    pub cwd: String,
    pub config_id: String,
}

/// A CLI process kept between turns.
pub struct Warm {
    pub key: Key,
    pub session: Box<dyn Session>,
    /// The run id its `seqd mcp` and connector wrappers were started with: its harness identity on every turn.
    pub identity: String,
    /// The vendor session id and model, repeated at the start of each later turn (the CLI announces them once).
    pub session_event: Option<AgentEvent>,
    pub last_used: Instant,
}

/// What [`Sessions::take`] found: the thread's warm session when its key matches and it is not idle too long, and the
/// sessions to close (the thread's own with another key or past its idle time).
pub struct Taken {
    pub hit: Option<Warm>,
    pub close: Vec<Warm>,
}

struct Inner {
    warm: Vec<Warm>,
    idle: Duration,
    cap: usize,
    /// A task is closing idle sessions as they expire.
    reaper: bool,
}

/// The warm sessions of this app, one per thread at most.
pub struct Sessions(Mutex<Inner>);

impl Default for Sessions {
    fn default() -> Self {
        Self::new(IDLE, cap())
    }
}

impl Sessions {
    pub fn new(idle: Duration, cap: usize) -> Self {
        Sessions(Mutex::new(Inner {
            warm: Vec::new(),
            idle,
            cap,
            reaper: false,
        }))
    }

    /// Change the idle time and the cap (tests, measurements). Sessions already over them close at the next call.
    pub fn set_limits(&self, idle: Duration, cap: usize) {
        let mut g = self.0.lock().unwrap();
        g.idle = idle;
        g.cap = cap;
    }

    /// How many sessions are warm (the app crate's tests read it).
    #[allow(clippy::len_without_is_empty)]
    pub fn len(&self) -> usize {
        self.0.lock().unwrap().warm.len()
    }

    /// Take the warm session of `key`'s thread for a turn. A session of that thread with another key is handed back to
    /// close, never reused; so is any session past its idle time.
    pub fn take(&self, key: &Key, now: Instant) -> Taken {
        let mut g = self.0.lock().unwrap();
        let idle = g.idle;
        let (mine, rest): (Vec<Warm>, Vec<Warm>) = std::mem::take(&mut g.warm)
            .into_iter()
            .partition(|w| w.key.thread_id == key.thread_id);
        let mut close = Vec::new();
        for w in rest {
            if expired(&w, now, idle) {
                close.push(w);
            } else {
                g.warm.push(w);
            }
        }
        let mut hit = None;
        for w in mine {
            if hit.is_none() && w.key == *key && !expired(&w, now, idle) {
                hit = Some(w);
            } else {
                close.push(w);
            }
        }
        Taken { hit, close }
    }

    /// Keep `warm` for its thread's next turn. Hands back what must close: an older session of the same thread, and the
    /// least recently used ones while more than the cap are kept (with a cap of 0, `warm` itself).
    pub fn put(&self, mut warm: Warm, now: Instant) -> Vec<Warm> {
        warm.last_used = now;
        let mut g = self.0.lock().unwrap();
        let (mut close, keep): (Vec<Warm>, Vec<Warm>) = std::mem::take(&mut g.warm)
            .into_iter()
            .partition(|w| w.key.thread_id == warm.key.thread_id);
        g.warm = keep;
        g.warm.push(warm);
        while g.warm.len() > g.cap {
            close.extend(lru(&mut g.warm));
        }
        // A turn that began waiting before this insert found no session to close: close one for it now.
        if sequence_core::agent_slots::global().has_waiters() {
            close.extend(lru(&mut g.warm));
        }
        close
    }

    /// The least recently used warm session, removed (a turn waits for an agent slot it holds).
    pub fn pop_lru(&self) -> Option<Warm> {
        lru(&mut self.0.lock().unwrap().warm)
    }

    /// The sessions idle for the idle time or longer, removed.
    pub fn expire(&self, now: Instant) -> Vec<Warm> {
        let mut g = self.0.lock().unwrap();
        let idle = g.idle;
        let (close, keep): (Vec<Warm>, Vec<Warm>) = std::mem::take(&mut g.warm)
            .into_iter()
            .partition(|w| expired(w, now, idle));
        g.warm = keep;
        close
    }

    /// The thread's warm session, removed (Stop).
    pub fn remove_thread(&self, thread_id: i64) -> Option<Warm> {
        let mut g = self.0.lock().unwrap();
        let i = g.warm.iter().position(|w| w.key.thread_id == thread_id)?;
        Some(g.warm.remove(i))
    }

    /// The warm sessions of `agent`, removed (its CLI's files are about to be replaced).
    pub fn remove_agent(&self, agent: &str) -> Vec<Warm> {
        let mut g = self.0.lock().unwrap();
        let (gone, keep): (Vec<Warm>, Vec<Warm>) = std::mem::take(&mut g.warm)
            .into_iter()
            .partition(|w| w.key.agent == agent);
        g.warm = keep;
        gone
    }

    /// Every warm session, removed (the app is closing).
    pub fn drain(&self) -> Vec<Warm> {
        std::mem::take(&mut self.0.lock().unwrap().warm)
    }

    /// Whether the caller should start the task that closes idle sessions (none is running yet). It then runs until
    /// [`Sessions::next_expiry`] says nothing is left.
    pub fn claim_reaper(&self) -> bool {
        let mut g = self.0.lock().unwrap();
        !std::mem::replace(&mut g.reaper, true)
    }

    /// When the next warm session reaches its idle time; `None` (and the reaper's claim given up) when none is kept.
    pub fn next_expiry(&self) -> Option<Instant> {
        let mut g = self.0.lock().unwrap();
        let idle = g.idle;
        let next = g.warm.iter().map(|w| w.last_used + idle).min();
        if next.is_none() {
            g.reaper = false;
        }
        next
    }
}

fn lru(warm: &mut Vec<Warm>) -> Option<Warm> {
    let oldest = (0..warm.len()).min_by_key(|&i| warm[i].last_used)?;
    Some(warm.remove(oldest))
}

fn expired(w: &Warm, now: Instant, idle: Duration) -> bool {
    now.saturating_duration_since(w.last_used) >= idle
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_trait::async_trait;
    use seq_providers::Decision;
    use tokio::sync::mpsc;

    struct Idle(mpsc::Receiver<AgentEvent>);

    #[async_trait]
    impl Session for Idle {
        fn id(&self) -> Option<String> {
            None
        }
        fn events(&mut self) -> &mut mpsc::Receiver<AgentEvent> {
            &mut self.0
        }
        async fn prompt(&mut self, _text: &str) -> seq_providers::Result<()> {
            Ok(())
        }
        async fn steer(&mut self, _text: &str) -> seq_providers::Result<()> {
            Ok(())
        }
        async fn interrupt(&mut self) -> seq_providers::Result<()> {
            Ok(())
        }
        async fn respond(&mut self, _id: &str, _d: Decision) -> seq_providers::Result<()> {
            Ok(())
        }
        async fn fork(&mut self) -> seq_providers::Result<String> {
            Ok(String::new())
        }
        async fn close(&mut self) {}
    }

    fn key(thread_id: i64, config_id: &str) -> Key {
        Key {
            thread_id,
            agent: "codex".into(),
            account_id: "acc".into(),
            cwd: "C:/p".into(),
            config_id: config_id.into(),
        }
    }

    fn warm(key: Key, identity: &str) -> Warm {
        Warm {
            key,
            session: Box::new(Idle(mpsc::channel(1).1)),
            identity: identity.into(),
            session_event: None,
            last_used: Instant::now(),
        }
    }

    fn ids(w: &[Warm]) -> Vec<&str> {
        w.iter().map(|w| w.identity.as_str()).collect()
    }

    #[test]
    fn the_same_key_takes_the_warm_session_and_a_changed_one_closes_it() {
        let s = Sessions::default();
        let t0 = Instant::now();
        assert!(s.put(warm(key(1, "model-a"), "w1"), t0).is_empty());
        let taken = s.take(&key(1, "model-a"), t0 + Duration::from_secs(1));
        assert_eq!(taken.hit.map(|w| w.identity), Some("w1".into()));
        assert!(taken.close.is_empty());
        assert_eq!(
            s.len(),
            0,
            "a taken session is the turn's until it is put back"
        );
        // A model, effort, mode, connector or persona change is another config id: the old process closes.
        s.put(warm(key(1, "model-a"), "w1"), t0);
        let taken = s.take(&key(1, "model-b"), t0 + Duration::from_secs(1));
        assert!(taken.hit.is_none());
        assert_eq!(ids(&taken.close), ["w1"]);
        assert_eq!(s.len(), 0);
        // Another agent, account or folder on the thread: the same.
        for other in [
            Key {
                agent: "claude".into(),
                ..key(1, "model-a")
            },
            Key {
                account_id: "acc-2".into(),
                ..key(1, "model-a")
            },
            Key {
                cwd: "C:/q".into(),
                ..key(1, "model-a")
            },
        ] {
            s.put(warm(key(1, "model-a"), "w1"), t0);
            let taken = s.take(&other, t0);
            assert!(taken.hit.is_none(), "{other:?}");
            assert_eq!(ids(&taken.close), ["w1"], "{other:?}");
        }
        // Another thread's session is neither taken nor closed.
        s.put(warm(key(2, "model-a"), "w2"), t0);
        let taken = s.take(&key(1, "model-a"), t0);
        assert!(taken.hit.is_none() && taken.close.is_empty());
        assert_eq!(s.len(), 1);
    }

    #[test]
    fn a_session_idle_for_the_timeout_is_not_reused_and_expires() {
        let s = Sessions::default();
        let t0 = Instant::now();
        s.put(warm(key(1, "c"), "w1"), t0);
        let just_before = t0 + IDLE - Duration::from_millis(1);
        assert!(s.expire(just_before).is_empty());
        assert_eq!(s.next_expiry(), Some(t0 + IDLE));
        let taken = s.take(&key(1, "c"), just_before);
        assert!(
            taken.hit.is_some(),
            "still warm a moment before the timeout"
        );
        s.put(taken.hit.unwrap(), t0);
        let taken = s.take(&key(1, "c"), t0 + IDLE);
        assert!(taken.hit.is_none());
        assert_eq!(ids(&taken.close), ["w1"]);
        // The reaper's view: the expired session comes out, and with none left it stops.
        s.put(warm(key(1, "c"), "w1"), t0);
        s.put(warm(key(2, "c"), "w2"), t0 + Duration::from_secs(60));
        assert!(s.claim_reaper());
        assert!(!s.claim_reaper(), "one reaper at a time");
        assert_eq!(ids(&s.expire(t0 + IDLE)), ["w1"]);
        assert_eq!(s.next_expiry(), Some(t0 + Duration::from_secs(60) + IDLE));
        assert_eq!(ids(&s.expire(t0 + Duration::from_secs(60) + IDLE)), ["w2"]);
        assert_eq!(s.next_expiry(), None);
        assert!(s.claim_reaper(), "an empty cache gives the claim up");
        assert_eq!(IDLE, Duration::from_secs(600), "D1: ten minutes");
    }

    #[test]
    fn past_the_cap_the_least_recently_used_session_closes() {
        let s = Sessions::new(IDLE, CAP);
        let t0 = Instant::now();
        let at = |n: u64| t0 + Duration::from_secs(n);
        for n in 1..=4 {
            assert!(s
                .put(warm(key(n as i64, "c"), &format!("w{n}")), at(n))
                .is_empty());
        }
        // Thread 1 is used again: thread 2 is now the least recently used.
        let one = s.take(&key(1, "c"), at(5)).hit.unwrap();
        assert!(s.put(one, at(5)).is_empty());
        assert_eq!(ids(&s.put(warm(key(5, "c"), "w5"), at(6))), ["w2"]);
        assert_eq!(s.len(), CAP);
        // A second session of a thread replaces its first.
        assert_eq!(ids(&s.put(warm(key(5, "c"), "w5b"), at(7))), ["w5"]);
        assert_eq!(s.len(), CAP);
        // Cap 0 keeps nothing.
        s.set_limits(IDLE, 0);
        assert_eq!(s.put(warm(key(9, "c"), "w9"), at(8)).len(), CAP + 1);
        assert_eq!(s.len(), 0);
    }

    #[test]
    fn the_pool_is_sized_from_ram_within_the_agent_cap() {
        let agents = sequence_core::agent_slots::global().cap();
        assert!((CAP..=agents).contains(&cap()), "{} of {agents}", cap());
        assert_eq!(
            cap(),
            sequence_core::agent_slots::warm_cap_for(
                sequence_core::agent_slots::ram_bytes(),
                agents
            )
        );
        let s = Sessions::default();
        let t0 = Instant::now();
        for n in 0..cap() + 1 {
            s.put(
                warm(key(n as i64, "c"), "w"),
                t0 + Duration::from_secs(n as u64),
            );
        }
        assert_eq!(s.len(), cap());
    }

    #[test]
    fn a_waiting_turn_takes_the_least_recently_used_session_first() {
        let s = Sessions::new(IDLE, CAP);
        let t0 = Instant::now();
        let at = |n: u64| t0 + Duration::from_secs(n);
        s.put(warm(key(1, "c"), "w1"), at(1));
        s.put(warm(key(2, "c"), "w2"), at(2));
        s.put(warm(key(3, "c"), "w3"), at(3));
        let one = s.take(&key(1, "c"), at(4)).hit.unwrap();
        s.put(one, at(4));
        assert_eq!(s.pop_lru().map(|w| w.identity), Some("w2".into()));
        assert_eq!(s.pop_lru().map(|w| w.identity), Some("w3".into()));
        assert_eq!(s.pop_lru().map(|w| w.identity), Some("w1".into()));
        assert!(s.pop_lru().is_none());
    }

    #[test]
    fn stop_removes_the_threads_session_and_exit_drains_all() {
        let s = Sessions::default();
        let t0 = Instant::now();
        s.put(warm(key(1, "c"), "w1"), t0);
        s.put(warm(key(2, "c"), "w2"), t0);
        assert_eq!(s.remove_thread(1).map(|w| w.identity), Some("w1".into()));
        assert!(s.remove_thread(1).is_none());
        assert_eq!(ids(&s.drain()), ["w2"]);
        assert_eq!(s.len(), 0);
    }

    #[test]
    fn a_cli_update_takes_that_agents_sessions_only() {
        let s = Sessions::default();
        let t0 = Instant::now();
        let claude = |thread_id| Key {
            agent: "claude".into(),
            ..key(thread_id, "c")
        };
        s.put(warm(key(1, "c"), "codex-1"), t0);
        s.put(warm(claude(2), "claude-2"), t0);
        s.put(warm(key(3, "c"), "codex-3"), t0);
        let mut gone = ids(&s.remove_agent("codex"))
            .into_iter()
            .map(String::from)
            .collect::<Vec<_>>();
        gone.sort();
        assert_eq!(gone, ["codex-1", "codex-3"]);
        assert_eq!(s.len(), 1);
        assert!(s.remove_agent("codex").is_empty());
        assert_eq!(ids(&s.drain()), ["claude-2"]);
    }
}
