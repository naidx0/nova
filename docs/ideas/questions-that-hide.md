# Questions in the Inbox that can still hide

Found by the reading of the Inbox for 0.0.12 (#747). All three were so before that version.

1. **A line that comes in before its question.** When a mailbox gives the older letter later, the talk says what its newest
   line says, and nobody sees that the one before it asked something. To do: when an older letter of theirs comes in that
   asks, and nothing of the person is after it, the talk waits.
2. **Questions that 0.0.11 let go.** There a question was over as soon as its sender added a line. Such a talk stays so, also
   when its mailbox is read anew. To do: look once at the open talks whose newest line is not the person's.
3. **The ten seconds of a new card.** A card waits up to ten seconds for its letter. When none comes, it stands there only
   with the next picture, because nothing wakes the window. To do: say it in what wakes the window next.

The tests for the first two, red today (`crates/nova-brain/tests/brain.rs`, with `asked_by_bo` and `lunch_waits` from there):

```rust
/// A line whose mailbox was quicker than that of the question.
#[test]
fn a_question_waits_also_when_the_line_after_it_came_in_first() {
    let (_folder, mut it) = brain();
    let bo = Came { to: vec!["bo@example.com".into()], ..mine("0", "stand", 9 * HOUR, "It is ready.") };
    it.put("mail", &[bo], None, NOW).unwrap();
    it.put("mail", &[came("2", "lunch", "bo@example.com", HOUR, "Or half past twelve.")], None, NOW).unwrap();
    it.put("mail", &[came("1", "lunch", "bo@example.com", 8 * HOUR, "Lunch on Friday, at noon?")], None, NOW).unwrap();
    assert!(lunch_waits(&it), "nobody answered it");
}

/// 0.0.11 let a question go as soon as its sender added a line.
#[test]
fn a_question_that_an_older_nova_let_go_waits_again_when_its_mailbox_is_read_anew() {
    let (folder, mut it) = asked_by_bo();
    let line = came("2", "lunch", "bo@example.com", HOUR, "Or half past twelve.");
    it.put("mail", std::slice::from_ref(&line), None, NOW).unwrap();
    drop(it);
    let file = folder.path().join("brain.db");
    rusqlite::Connection::open(&file).unwrap().execute("UPDATE talks SET waits = 0", []).unwrap();
    let mut it = Brain::open(&file).unwrap();
    it.put("mail", &[came("1", "lunch", "bo@example.com", 8 * HOUR, "Lunch on Friday, at noon?"), line], None, NOW)
        .unwrap();
    assert!(lunch_waits(&it));
}
```
