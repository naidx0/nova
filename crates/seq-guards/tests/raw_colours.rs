//! The theme and shared components own presentation. The renderer never accesses the store directly.
use super::desktop::{compact, reject};
const FORBIDDEN: &[&str] = &[
    "\"#",
    "\"rgb(",
    "\"rgba(",
    "\"hsl(",
    "\"hsla(",
    "color:\"",
    "backgroundColor:\"",
];
#[test]
fn the_colour_lint_finds_a_planted_colour_and_passes_the_theme() {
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
fn no_file_outside_the_palettes_writes_a_colour_of_its_own() {
    reject(FORBIDDEN);
}
