//! Wave 16 (owner Oct 26, decision A): a rail row shows the start of what the agent last said under its title.
//! `Thread.preview` is the newest agent text message, cut to a short head; a thread with none has no preview.
use sequence_core::Store;
use std::path::PathBuf;

fn store(tag: &str) -> (Store, PathBuf) {
    let d = std::env::temp_dir().join(format!("seq-preview-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    (Store::open(d.join("sequence.db")).unwrap(), d)
}

#[test]
fn a_thread_lists_the_head_of_the_newest_agent_text() {
    let (s, d) = store("newest");
    let t = s.create_thread("Plan", "claude", None).unwrap();
    let find = |s: &Store| {
        s.threads()
            .unwrap()
            .into_iter()
            .find(|x| x.id == t)
            .unwrap()
            .preview
    };
    assert_eq!(find(&s), None, "no message yet, no preview");
    s.add_message(t, "user", "text", "Plan the launch").unwrap();
    assert_eq!(find(&s), None, "the person's own message is not a preview");
    s.add_message(t, "agent", "text", "First answer").unwrap();
    s.add_message(t, "agent", "event", "{\"type\":\"step\"}")
        .unwrap();
    assert_eq!(
        find(&s).as_deref(),
        Some("First answer"),
        "tool events are not text"
    );
    s.add_message(t, "agent", "text", "Second answer that is newer")
        .unwrap();
    assert_eq!(find(&s).as_deref(), Some("Second answer that is newer"));
    let long = "x".repeat(500);
    s.add_message(t, "agent", "text", &long).unwrap();
    assert!(
        find(&s).unwrap().chars().count() <= 200,
        "cut to a short head"
    );
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn the_page_before_a_known_message_is_listed_oldest_first() {
    let (s, d) = store("paging");
    let t = s.create_thread("Long", "claude", None).unwrap();
    for i in 0..25 {
        s.record_event(
            t,
            "claude",
            "d0",
            &sequence_core::AgentEvent::Error {
                message: format!("m{i}"),
            },
        )
        .unwrap();
    }
    let newest = s.messages(t, 0, 10).unwrap();
    assert_eq!(newest.len(), 10);
    let before = s.messages_before(t, newest[0].id, 10).unwrap();
    assert_eq!(before.len(), 10);
    assert!(before.last().unwrap().id < newest[0].id);
    assert!(before.windows(2).all(|w| w[0].id < w[1].id), "oldest first");
    let first = s.messages_before(t, before[0].id, 10).unwrap();
    assert_eq!(first.len(), 5, "the last page is what is left");
    assert!(s.messages_before(t, first[0].id, 10).unwrap().is_empty());
    let _ = std::fs::remove_dir_all(d);
}
