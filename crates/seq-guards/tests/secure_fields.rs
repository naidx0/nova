//! The theme and shared components own presentation. The renderer never accesses the store directly.
use super::desktop::{compact, reject};
const FORBIDDEN: &[&str] = &[
    "name=\"token\"",
    "name=\"password\"",
    "name=\"secret\"",
    "name=\"apiKey\"",
    "localStorage.setItem(\"account",
    "localStorage.setItem(\"token",
];
#[test]
fn flags_a_plain_key_field_and_passes_the_rest() {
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
fn every_key_and_token_field_is_secure() {
    reject(FORBIDDEN);
}
