//! The one open code. It pairs one device, works for ten minutes, and survives unrelated attempts.
use crate::ticket::{unhex, SECRET};

pub const LIFE_MS: i64 = 10 * 60 * 1000;

#[derive(Default)]
pub struct Pairing(Option<Open>);

struct Open {
    secret: [u8; SECRET],
    until_ms: i64,
    opened: n0_future::time::Instant,
}

impl Pairing {
    /// Open a code, replacing any earlier one. Returns when it closes.
    pub fn open(&mut self, secret: [u8; SECRET], now_ms: i64) -> i64 {
        let until_ms = now_ms + LIFE_MS;
        self.0 = Some(Open {
            secret,
            until_ms,
            opened: n0_future::time::Instant::now(),
        });
        until_ms
    }

    pub fn close(&mut self) {
        self.0 = None;
    }

    pub fn is_open(&self, now_ms: i64) -> bool {
        self.0.as_ref().is_some_and(|o| {
            now_ms < o.until_ms && o.opened.elapsed().as_millis() < LIFE_MS as u128
        })
    }

    /// Whether `said` is the open code's secret. The right one is spent by this call.
    pub fn redeem(&mut self, said: &str, now_ms: i64) -> bool {
        if !self.is_open(now_ms) {
            self.0 = None;
            return false;
        }
        let Some(open) = &mut self.0 else {
            return false;
        };
        let ok = unhex::<SECRET>(said).is_some_and(|s| same(&s, &open.secret));
        if ok {
            self.0 = None;
        }
        ok
    }
}

/// Compared without an early exit.
fn same(a: &[u8; SECRET], b: &[u8; SECRET]) -> bool {
    a.iter().zip(b).fold(0, |d, (x, y)| d | (x ^ y)) == 0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ticket::hex;

    #[test]
    fn a_code_pairs_once() {
        let mut p = Pairing::default();
        let until = p.open([3; SECRET], 1000);
        assert_eq!(until, 1000 + LIFE_MS);
        assert!(p.redeem(&hex(&[3; SECRET]), 2000));
        assert!(!p.redeem(&hex(&[3; SECRET]), 2001));
    }

    #[test]
    fn a_code_expires_on_the_millisecond() {
        let mut p = Pairing::default();
        let until = p.open([3; SECRET], 0);
        assert!(p.is_open(until - 1) && !p.is_open(until));
        assert!(!p.redeem(&hex(&[3; SECRET]), until));
    }

    #[test]
    fn wrong_secrets_never_spend_the_code() {
        let mut p = Pairing::default();
        p.open([3; SECRET], 0);
        for _ in 0..50 {
            assert!(!p.redeem(&hex(&[4; SECRET]), 1));
        }
        assert!(p.is_open(1));
        assert!(!p.redeem("nonsense", 1));
        assert!(
            p.redeem(&hex(&[3; SECRET]), 1),
            "the correct code still works"
        );
    }

    #[test]
    fn a_new_code_replaces_the_old_one() {
        let mut p = Pairing::default();
        p.open([3; SECRET], 0);
        p.open([4; SECRET], 0);
        assert!(!p.redeem(&hex(&[3; SECRET]), 1));
        assert!(p.redeem(&hex(&[4; SECRET]), 1));
    }
}
