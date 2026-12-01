//! A Pilot's memory search asked again in the same run with the same words gets the answer it already had, with no
//! second search and no second row in the request log. Any memory write forgets every kept answer, so a search after a
//! write always reads the store.
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// How long an answer stands for a repeat.
pub const FRESH: Duration = Duration::from_secs(120);
/// The most answers kept; the oldest go first.
const MAX: usize = 256;

/// The key of one search: the run, its scope, its words (case and spacing aside) and its limit.
pub fn key(run: &str, scope: Option<&str>, query: &str, limit: u32) -> String {
    let words = query
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
    format!("{run}\n{}\n{words}\n{limit}", scope.unwrap_or(""))
}

/// The kept answers, by [`key`].
pub struct Repeats<T> {
    kept: HashMap<String, (Instant, T)>,
}

impl<T> Default for Repeats<T> {
    fn default() -> Self {
        Repeats {
            kept: HashMap::new(),
        }
    }
}

impl<T: Clone> Repeats<T> {
    /// The answer `key` already had, when it is younger than [`FRESH`] at `now`.
    pub fn get(&mut self, key: &str, now: Instant) -> Option<T> {
        self.kept
            .retain(|_, (at, _)| now.saturating_duration_since(*at) < FRESH);
        self.kept.get(key).map(|(_, v)| v.clone())
    }

    pub fn put(&mut self, key: String, now: Instant, v: T) {
        if self.kept.len() >= MAX {
            if let Some(old) = self
                .kept
                .iter()
                .min_by_key(|(_, (at, _))| *at)
                .map(|(k, _)| k.clone())
            {
                self.kept.remove(&old);
            }
        }
        self.kept.insert(key, (now, v));
    }

    /// A write happened: no kept answer stands.
    pub fn clear(&mut self) {
        self.kept.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_words_in_the_same_run_are_answered_once() {
        let mut r = Repeats::default();
        let t = Instant::now();
        let k = key("run-1", None, "deploy  Window", 10);
        assert_eq!(r.get(&k, t), None);
        r.put(k.clone(), t, 3);
        assert_eq!(
            r.get(&key("run-1", None, "deploy window", 10), t),
            Some(3),
            "case and spacing aside"
        );
        assert_eq!(
            r.get(&key("run-2", None, "deploy window", 10), t),
            None,
            "another run asks again"
        );
        assert_eq!(
            r.get(&key("run-1", Some("team"), "deploy window", 10), t),
            None,
            "another scope"
        );
        assert_eq!(
            r.get(&key("run-1", None, "deploy window", 20), t),
            None,
            "another limit"
        );
        assert_eq!(r.get(&k, t + FRESH), None, "stale");
    }

    #[test]
    fn a_write_forgets_every_answer_and_the_list_stays_bounded() {
        let mut r = Repeats::default();
        let t = Instant::now();
        r.put(key("run-1", None, "a", 1), t, 1);
        r.clear();
        assert_eq!(r.get(&key("run-1", None, "a", 1), t), None);
        for i in 0..(MAX + 10) {
            r.put(format!("k{i}"), t + Duration::from_millis(i as u64), i);
        }
        assert!(r.kept.len() <= MAX);
        assert_eq!(r.get("k0", t), None, "the oldest went first");
    }
}
