//! A turn's `<memory>` block says when to search for the rest (`recall::SEARCH_HINT`) only when notes were left out.

use sequence_core::memlayers::{Layer, MemOpts, Place, Who};
use sequence_core::recall::{memory_bytes, SEARCH_HINT};
use sequence_core::store::Store;

fn note(s: &Store, text: &str, pinned: bool) {
    let o = MemOpts {
        pinned,
        ..MemOpts::default()
    };
    s.mem_remember(
        &Who::Person("me".into()),
        &Place::default(),
        Layer::Person,
        text,
        &o,
    )
    .unwrap();
}

const PROMPT: &str = "how does the staging deploy work";

#[test]
fn a_turn_whose_notes_did_not_all_fit_is_told_once_to_search_for_the_rest() {
    let s = Store::memory_db().unwrap();
    let t = s.create_thread("deploys", "claude", None).unwrap();
    for i in 0..60 {
        note(
            &s,
            &format!(
                "deploy rule {i}: {}",
                "the staging deploy waits for the canary ".repeat(6)
            ),
            false,
        );
    }
    let (block, cursor) = s
        .mem_recall_turn(PROMPT, 24_000, t, None)
        .unwrap()
        .block(None);
    assert!(block.contains("also in memory:"), "{block}");
    assert!(block.contains(SEARCH_HINT), "{block}");
    assert!(block.len() <= memory_bytes(24_000), "{}", block.len());
    // The session goes on: a new note comes with no second copy of the hint.
    note(&s, "the canary runs ten minutes on staging", true);
    let (more, _) = s
        .mem_recall_turn(PROMPT, 24_000, t, None)
        .unwrap()
        .block(Some(&cursor));
    assert!(more.contains("the canary runs ten minutes"), "{more}");
    assert!(!more.contains(SEARCH_HINT), "{more}");
    assert!(more.len() <= memory_bytes(24_000));
}

#[test]
fn a_turn_whose_notes_all_fit_gets_no_search_hint() {
    let s = Store::memory_db().unwrap();
    let t = s.create_thread("deploys", "claude", None).unwrap();
    note(&s, "the staging deploy waits for the canary", false);
    note(&s, "production deploys need two approvals", false);
    let (block, _) = s
        .mem_recall_turn(PROMPT, 24_000, t, None)
        .unwrap()
        .block(None);
    assert!(block.contains("waits for the canary"), "{block}");
    assert!(
        !block.contains("also in memory:") && !block.contains(SEARCH_HINT),
        "{block}"
    );
}
