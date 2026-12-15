//! The theme and shared components own presentation. The renderer never accesses the store directly.
use super::desktop::{compact, reject};
const FORBIDDEN: &[&str] = &[
    "transitionDuration:",
    "animationDuration:",
    "duration-[",
    "setInterval(",
];
#[test]
fn the_scanner_flags_only_call_site_literals() {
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
fn inline_test_mods_are_stripped() {
    for token in FORBIDDEN {
        let planted = token
            .chars()
            .map(|ch| ch.to_string())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(compact(&planted).contains(token));
        assert!(!compact("className={style}").contains(token));
    }
}
#[test]
fn kit_sources_have_no_raw_duration_literals() {
    reject(FORBIDDEN);
}
