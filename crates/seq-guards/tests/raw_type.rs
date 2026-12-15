//! The theme and shared components own presentation. The renderer never accesses the store directly.
use super::desktop::{compact, reject};
const FORBIDDEN: &[&str] = &["fontFamily:", "fontWeight:", "fontStyle:"];
#[test]
fn the_type_lint_finds_text_set_by_hand_and_passes_a_role() {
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
fn no_file_outside_the_typeface_sets_text_by_hand() {
    reject(FORBIDDEN);
}
