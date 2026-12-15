//! The theme and shared components own presentation. The renderer never accesses the store directly.
use super::desktop::{compact, reject};
const FORBIDDEN: &[&str] = &["<hr", "borderBottom:", "<Separator", "borderTop:"];
#[test]
fn the_row_parts_scan_finds_each_planted_part() {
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
fn scenes_add_no_hand_made_row_parts() {
    reject(FORBIDDEN);
}
