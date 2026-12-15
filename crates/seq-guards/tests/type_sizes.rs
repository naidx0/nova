//! The theme and shared components own presentation. The renderer never accesses the store directly.
use super::desktop::{compact, reject};
const FORBIDDEN: &[&str] = &["fontSize:", "text-[", "<font"];
#[test]
fn flags_inline_size_literals() {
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
fn inline_type_sizes_stay_in_typeface() {
    reject(FORBIDDEN);
}
