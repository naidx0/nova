//! Polish 1.10: a usage event's cache-write tokens (Claude `cache_creation_input_tokens`) are kept with the agent's daily
//! usage, as its cache-read tokens are, and come back from the store query. They were dropped.
use sequence_core::{AgentEvent, Store};

fn usage(read: u64, write: u64) -> AgentEvent {
    AgentEvent::Usage {
        input_tokens: 100,
        output_tokens: 20,
        cache_read_tokens: read,
        cache_creation_tokens: write,
        reasoning_tokens: 0,
        context_tokens: 0,
        context_window: 0,
        calls: Default::default(),
        cost_micro_usd: None,
    }
}

#[test]
fn a_usage_event_s_cache_write_tokens_come_back_from_the_store_query() {
    let s = Store::memory_db().unwrap();
    let t = s.create_thread("t", "claude", None).unwrap();
    s.record_event(t, "claude", "2026-10-29", &usage(50, 777))
        .unwrap();
    // The run-scoped writer a live turn uses keeps them too, on another day.
    s.record_run_event_id("run1", t, "claude", "2026-10-30", &usage(5, 23))
        .unwrap();
    let u = s.usage("claude").unwrap();
    assert_eq!(
        (
            u.input_tokens,
            u.output_tokens,
            u.cache_read_tokens,
            u.cache_creation_tokens
        ),
        (200, 40, 55, 800)
    );
    assert_eq!(
        serde_json::to_value(&u).unwrap()["cache_creation_tokens"],
        800
    );
    // Another agent's are its own; an agent with none reads 0.
    assert_eq!(s.usage("codex").unwrap().cache_creation_tokens, 0);
}

#[test]
fn a_store_from_before_the_column_keeps_its_usage_and_counts_cache_writes_from_then_on() {
    let dir =
        std::env::temp_dir().join(format!("seq-cachewrite-{}-{}", std::process::id(), uniq()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("s.db");
    {
        let s = Store::open(&path).unwrap();
        s.add_usage("claude", "2026-10-28", 1, 1000, 100, 300)
            .unwrap();
    }
    {
        let c = rusqlite::Connection::open(&path).unwrap();
        c.execute_batch("PRAGMA user_version=21;").unwrap();
        crate::common::drop_columns(&c, "usage", &["cache_creation_tokens"]);
    }
    let s = Store::open(&path).unwrap();
    let u = s.usage("claude").unwrap();
    assert_eq!(
        (
            u.runs,
            u.input_tokens,
            u.cache_read_tokens,
            u.cache_creation_tokens
        ),
        (1, 1000, 300, 0)
    );
    let t = s.create_thread("t", "claude", None).unwrap();
    s.record_event(t, "claude", "2026-10-29", &usage(0, 64))
        .unwrap();
    assert_eq!(s.usage("claude").unwrap().cache_creation_tokens, 64);
    drop(s);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The time, then a count that makes the name this test's own: the clock ticks in microseconds on macOS, so two tests
/// starting in one tick were given the same folder and the first to finish removed it under the other (ticket 985).
fn uniq() -> u128 {
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    (now << 32) | u128::from(n)
}
