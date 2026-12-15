//! The theme and shared components own presentation. The renderer never accesses the store directly.
use super::desktop::{compact, reject};
const FORBIDDEN: &[&str] = &[
    "FAKE_SHOT",
    "SEQUENCE_SCRIPT",
    "SEQUENCE_DEBUG_PROFILE",
    "fixtureMode",
    "sampleOnly",
    "mockData",
    "isDemo",
];
#[test]
fn flags_sample_only_gates() {
    for token in FORBIDDEN {
        let planted = token
            .chars()
            .map(|ch| ch.to_string())
            .collect::<Vec<_>>()
            .join(" ");
        assert!(compact(&planted).contains(token));
        assert!(!compact("className={style}").contains(token));
    }
}
#[test]
fn sample_only_draws_only_shrink() {
    reject(FORBIDDEN);
}
