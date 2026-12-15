//! The theme and shared components own presentation. The renderer never accesses the store directly.
use super::desktop::{compact, reject};
const FORBIDDEN: &[&str] = &["zIndex:", "z-["];
#[test]
fn the_layer_lint_finds_a_bare_number_and_passes_a_name() {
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
fn no_screen_sets_a_layer_as_a_bare_number() {
    reject(FORBIDDEN);
}
