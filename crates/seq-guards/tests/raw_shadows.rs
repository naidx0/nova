//! The theme and shared components own presentation. The renderer never accesses the store directly.
use super::desktop::{compact, reject};
const FORBIDDEN: &[&str] = &["boxShadow:", "filter:\"drop-shadow", "shadow-["];
#[test]
fn the_shadow_lint_finds_a_shadow_of_its_own_and_passes_the_themes() {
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
fn no_file_outside_the_theme_makes_a_shadow_of_its_own() {
    reject(FORBIDDEN);
}
