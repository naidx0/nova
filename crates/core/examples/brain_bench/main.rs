//! Same specimens on both revisions. The wrapper supplies the older API adapter.
mod adapter;
use sequence_core::{
    memreader::{LayeredRecall, MemoryReader, Seat},
    Store,
};
use std::{fs, time::Instant};

fn main() {
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("a");
    let b = dir.path().join("b");
    fs::create_dir(&a).unwrap();
    fs::create_dir(&b).unwrap();
    let file = a.join("build.rs");
    fs::write(&file, "fn old() {}").unwrap();
    let s = Store::memory_db().unwrap();
    let chat = |p: &std::path::Path| {
        s.create_thread_as("bench", "claude", None, "chat", p.to_str())
            .unwrap()
    };
    let ta = chat(&a);
    let tb = chat(&b);
    for fact in [
        "feedback | Build | Keep replies brief | 1",
        "project | Build | Use alpha-ci | 1",
        "project | Script | build.rs uses old | 1",
    ] {
        s.add_message(ta, "user", "text", fact).unwrap();
        s.mem_facts_apply(&s.mem_facts_ask(ta).unwrap().unwrap(), fact)
            .unwrap();
    }
    let read = |t| {
        let (who, place) = s.mem_brain_seat(t);
        LayeredRecall(&s)
            .read(&Seat { who, place }, "", 8192)
            .unwrap()
    };
    let has = |t, needle: &str| read(t).picks.iter().any(|p| p.text.contains(needle));
    assert!(has(ta, "alpha-ci") && has(ta, "build.rs"));
    let leaks = usize::from(has(tb, "alpha-ci"));
    fs::write(file, "fn new() {}").unwrap();
    let stale = usize::from(has(ta, "build.rs"));
    let flags = read(ta)
        .skips
        .iter()
        .filter(|p| p.reason.contains("needs_recheck"))
        .count();
    let t = chat(&a);
    s.add_message(t, "user", "text", "fix the parser").unwrap();
    s.add_message(t, "agent", "text", "investigating").unwrap();
    let history = s.text_messages(t, 4000).unwrap();
    s.add_message(t, "user", "text", "library only").unwrap();
    s.add_message(
        t,
        "agent",
        "step",
        r#"{"type":"step","kind":"edit","label":"Edited","target":"src/lib.rs","status":"done"}"#,
    )
    .unwrap();
    s.add_message(t,"agent","step",r#"{"type":"step","kind":"term","label":"Ran","target":"cargo test","exit_code":1,"status":"done"}"#).unwrap();
    let packet = adapter::packet(&s, t, &history);
    let fields = [
        "fix the parser",
        "library only",
        "partial reply",
        "cargo test",
        "exit 1",
        "src/lib.rs",
        "check failed",
        "needs_recheck",
    ];
    let kept = fields.iter().filter(|k| packet.contains(**k)).count();
    let t = chat(&b);
    for i in 0..200 {
        s.add_message(t, "user", "text", &format!("review change {i}"))
            .unwrap();
        s.add_message(t, "agent", "text", &"sample reply ".repeat(100))
            .unwrap();
    }
    s.summarize_turns(t).unwrap();
    s.set_status(t, "done").unwrap();
    s.set_kv(&format!("thread.context.{t}"), "75000/100000")
        .unwrap();
    let expected = s.compact_history(t, "next", 24000).unwrap();
    assert!(expected.contains("review change 199"));
    let hit = adapter::prepare(&s, t);
    let mut samples = Vec::new();
    for _ in 0..501 {
        let start = Instant::now();
        let brief = s.compact_history(t, "next", 24000).unwrap();
        samples.push(start.elapsed().as_nanos());
        assert_eq!(brief, expected);
    }
    samples.sort_unstable();
    println!(
        "{}",
        serde_json::json!({"leaks":leaks,"stale":stale,"flags":flags,"fields":kept,"cache":hit,"median_ns":samples[250]})
    );
}
