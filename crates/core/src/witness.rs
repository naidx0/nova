//! Finite-domain intent disambiguation and replay.
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, time::Instant};

pub type State = BTreeMap<String, String>;

#[derive(Debug, Serialize, Deserialize)]
pub struct Given<I>(pub I);
#[derive(Debug, Serialize, Deserialize)]
pub struct When(pub String);
#[derive(Debug, Serialize, Deserialize)]
pub struct Expect<O>(pub O);
#[derive(Debug, Serialize, Deserialize)]
pub struct Preserve(pub Vec<String>);
#[derive(Debug, Serialize, Deserialize)]
pub struct WithinMs(pub u64);

#[derive(Debug, Serialize, Deserialize)]
pub struct Probe<I, O> {
    pub given: Given<I>,
    pub when: When,
    pub expect: Expect<O>,
    pub preserve: Preserve,
    pub within_ms: WithinMs,
}

impl<I, O: PartialEq> Probe<I, O> {
    pub fn accepts(&self, out: &O, before: &State, after: &State, elapsed_ms: u128) -> bool {
        out == &self.expect.0
            && elapsed_ms <= u128::from(self.within_ms.0)
            && self
                .preserve
                .0
                .iter()
                .all(|k| before.get(k) == after.get(k))
    }

    pub fn verify(&self, before: &State, run: impl FnOnce(&When, &I, &mut State) -> O) -> bool {
        let mut after = before.clone();
        let start = Instant::now();
        let out = run(&self.when, &self.given.0, &mut after);
        self.accepts(
            &out,
            before,
            &after,
            start.elapsed().as_nanos().div_ceil(1_000_000),
        )
    }
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Choice {
    Left,
    Right,
}
#[derive(Debug, Serialize, Deserialize)]
pub struct Witness<I, O> {
    pub given: Given<I>,
    pub left: O,
    pub right: O,
}

impl<I, O> Witness<I, O> {
    pub fn choose(
        self,
        choice: Choice,
        when: When,
        preserve: Preserve,
        within_ms: WithinMs,
    ) -> Probe<I, O> {
        let expect = Expect(match choice {
            Choice::Left => self.left,
            Choice::Right => self.right,
        });
        Probe {
            given: self.given,
            when,
            expect,
            preserve,
            within_ms,
        }
    }
}

/// The caller defines size. Equal ranks retain domain order.
pub fn distinguish<I, O: PartialEq, K: Ord>(
    domain: impl IntoIterator<Item = I>,
    rank: impl Fn(&I) -> K,
    left: impl Fn(&I) -> O,
    right: impl Fn(&I) -> O,
) -> Option<Witness<I, O>> {
    distinguish_ranked(domain.into_iter().map(|input| {
        let (left, right) = (left(&input), right(&input));
        (rank(&input), input, left, right)
    }))
}

/// The same selection for callers that supply observations instead of callbacks.
pub fn distinguish_ranked<I, O: PartialEq, K: Ord>(
    cases: impl IntoIterator<Item = (K, I, O, O)>,
) -> Option<Witness<I, O>> {
    cases
        .into_iter()
        .filter(|(_, _, left, right)| left != right)
        .min_by(|a, b| a.0.cmp(&b.0))
        .map(|(_, input, left, right)| Witness {
            given: Given(input),
            left,
            right,
        })
}

#[cfg(test)]
mod tests {
    use crate::witness::*;
    #[test]
    fn smallest_witness_locks_output_state_and_deadline() {
        let w = distinguish([30, 2, 1, 0], |n| *n, |n| *n > 1, |n| *n >= 1).unwrap();
        assert_eq!(w.given.0, 1);
        let probe = w.choose(
            Choice::Right,
            When("allowed".into()),
            Preserve(vec!["role".into()]),
            WithinMs(10),
        );
        let json = serde_json::to_string(&probe).unwrap();
        let p: Probe<i32, bool> = serde_json::from_str(&json).unwrap();
        let state = [("role".into(), "reader".into())].into();
        assert!(p.verify(&state, |action, n, _| action.0 == "allowed" && *n == 1));
        assert!(!p.verify(&state, |_, _, _| false));
        assert!(!p.verify(&state, |_, _, s| {
            s.clear();
            true
        }));
        assert!(!p.accepts(&true, &state, &state, 11));
        assert!(distinguish([1], |n| *n, |n| *n, |n| *n).is_none());
    }
}
