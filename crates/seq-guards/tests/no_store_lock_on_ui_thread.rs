//! The theme and shared components own presentation. The renderer never accesses the store directly.
use super::desktop::{compact, reject};
const FORBIDDEN: &[&str] = &[
    ".store.lock(",
    "rusqlite",
    "DatabaseSync",
    "readFileSync(",
    "spawnSync(",
    "sendSync(",
    "better-sqlite3",
    "node:sqlite",
];
#[test]
fn the_scan_finds_a_planted_store_lock_and_passes_a_read() {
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
fn no_store_lock_on_the_ui_thread_beyond_the_allowlist() {
    reject(FORBIDDEN);
}
