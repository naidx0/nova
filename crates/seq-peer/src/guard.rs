//! Rate limits and the agent-to-agent loop guard. Pure: the caller passes the clock.
use std::collections::{HashMap, VecDeque};

/// Chat frames a key may send: a burst of 20, then one a second (60 a minute).
pub const MSG_BURST: u64 = 20;
pub const MSG_PER_SEC: u64 = 1;
/// Stream and blob bytes a key may send: a 4 MiB burst, then 1 MiB a second.
pub const BYTES_BURST: u64 = 4 * 1024 * 1024;
pub const BYTES_PER_SEC: u64 = 1024 * 1024;
/// Agent-to-agent prompts per ordered pair of agents in [`LOOP_WINDOW_MS`].
pub const LOOP_PER_PAIR: usize = 12;
pub const LOOP_WINDOW_MS: i64 = 10 * 60 * 1000;
/// Most hand-offs in one chain (person, then agent, then agent): the same limit the app's local groups use.
pub const MAX_HOPS: u8 = 2;

/// Token bucket per key. Exact integer arithmetic (tokens are kept in thousandths).
#[derive(Debug, Clone)]
pub struct Bucket {
    capacity: u64,
    per_sec: u64,
    state: HashMap<String, (u64, i64)>,
}

impl Bucket {
    pub fn new(capacity: u64, per_sec: u64) -> Bucket {
        Bucket {
            capacity: capacity.max(1),
            per_sec: per_sec.max(1),
            state: HashMap::new(),
        }
    }

    pub fn messages() -> Bucket {
        Bucket::new(MSG_BURST, MSG_PER_SEC)
    }

    pub fn bytes() -> Bucket {
        Bucket::new(BYTES_BURST, BYTES_PER_SEC)
    }

    /// Take `cost` tokens for `who`, or say how many milliseconds until they are there. A cost above the capacity
    /// is charged as the whole capacity, so it passes once the bucket is full instead of never.
    pub fn take(&mut self, who: &str, cost: u64, now: i64) -> Result<(), u64> {
        let cap = self.capacity * 1000;
        let need = cost.clamp(1, self.capacity) * 1000;
        let e = self.state.entry(who.to_string()).or_insert((cap, now));
        if now > e.1 {
            let gained = (now - e.1) as u64 * self.per_sec;
            e.0 = (e.0 + gained).min(cap);
            e.1 = now;
        }
        if e.0 >= need {
            e.0 -= need;
            Ok(())
        } else {
            Err((need - e.0).div_ceil(self.per_sec))
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoopStop {
    TooManyHops,
    PairLimit { retry_after_ms: u64 },
}

/// Stops agents from prompting each other forever: a hop limit per chain and a count per ordered pair.
#[derive(Debug, Clone)]
pub struct LoopGuard {
    window_ms: i64,
    per_pair: usize,
    seen: HashMap<(String, String), VecDeque<i64>>,
}

impl Default for LoopGuard {
    fn default() -> LoopGuard {
        LoopGuard::new(LOOP_WINDOW_MS, LOOP_PER_PAIR)
    }
}

impl LoopGuard {
    pub fn new(window_ms: i64, per_pair: usize) -> LoopGuard {
        LoopGuard {
            window_ms,
            per_pair,
            seen: HashMap::new(),
        }
    }

    /// `hops` is the hop count of the prompt being made (1 for an agent answering a person). Records on `Ok`.
    pub fn check(
        &mut self,
        from_agent: &str,
        to_agent: &str,
        hops: u8,
        now: i64,
    ) -> Result<(), LoopStop> {
        if hops > MAX_HOPS {
            return Err(LoopStop::TooManyHops);
        }
        let q = self
            .seen
            .entry((from_agent.to_string(), to_agent.to_string()))
            .or_default();
        while q.front().is_some_and(|t| now - t >= self.window_ms) {
            q.pop_front();
        }
        if q.len() >= self.per_pair {
            let oldest = *q.front().unwrap_or(&now);
            return Err(LoopStop::PairLimit {
                retry_after_ms: (oldest + self.window_ms - now).max(1) as u64,
            });
        }
        q.push_back(now);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bucket_allows_its_burst_then_refills_at_its_rate() {
        let mut b = Bucket::new(3, 1);
        for _ in 0..3 {
            assert_eq!(b.take("a", 1, 0), Ok(()));
        }
        assert_eq!(b.take("a", 1, 0), Err(1000));
        assert_eq!(b.take("a", 1, 999), Err(1));
        assert_eq!(b.take("a", 1, 1000), Ok(()));
        // Another key has its own bucket.
        assert_eq!(b.take("b", 1, 0), Ok(()));
    }

    #[test]
    fn sixty_a_minute_is_the_sustained_message_rate() {
        let mut b = Bucket::messages();
        let mut ok = 0;
        for i in 0..120 {
            // Two attempts a second for a minute.
            if b.take("k", 1, i * 500).is_ok() {
                ok += 1;
            }
        }
        // 20 burst plus one a second for the 59.5 s that passed.
        assert_eq!(ok, 20 + 59);
    }

    #[test]
    fn a_clock_going_back_does_not_mint_tokens() {
        let mut b = Bucket::new(1, 1);
        assert!(b.take("a", 1, 10_000).is_ok());
        assert!(b.take("a", 1, 0).is_err());
        assert!(b.take("a", 1, 10_500).is_err());
        assert!(b.take("a", 1, 11_000).is_ok());
    }

    #[test]
    fn byte_costs_and_oversized_costs() {
        let mut b = Bucket::new(100, 10);
        assert!(b.take("a", 60, 0).is_ok());
        assert_eq!(b.take("a", 60, 0), Err(2000));
        // Bigger than the bucket: charged as the whole bucket, passes when full.
        let mut c = Bucket::new(100, 10);
        assert!(c.take("a", 1000, 0).is_ok());
        assert!(c.take("a", 1, 0).is_err());
    }

    #[test]
    fn the_loop_guard_stops_deep_chains_and_chatty_pairs() {
        let mut g = LoopGuard::new(1000, 2);
        assert_eq!(g.check("a", "b", 3, 0), Err(LoopStop::TooManyHops));
        assert_eq!(g.check("a", "b", 1, 0), Ok(()));
        assert_eq!(g.check("a", "b", 2, 10), Ok(()));
        assert_eq!(
            g.check("a", "b", 1, 20),
            Err(LoopStop::PairLimit {
                retry_after_ms: 980
            })
        );
        // The reverse pair is counted on its own.
        assert_eq!(g.check("b", "a", 1, 20), Ok(()));
        // The window slides.
        assert_eq!(g.check("a", "b", 1, 1000), Ok(()));
    }
}
