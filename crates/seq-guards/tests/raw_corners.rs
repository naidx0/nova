//! The theme and shared components own presentation. The renderer never accesses the store directly.
use super::desktop::{compact, reject};
const FORBIDDEN: &[&str] = &["borderRadius:", "rounded-["];
#[test]
fn the_corner_lint_finds_a_number_and_passes_a_name() {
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
fn no_box_outside_the_allow_list_sets_a_corner_as_a_number() {
    reject(FORBIDDEN);
}
