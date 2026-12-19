//! Reviewer tests for PR 1100 (1057: a streamed reply is stored as one row). Written from the brief before reading the
//! builder's tests. Temp stores only.
use rusqlite::Connection;
use sequence_core::event::AgentEvent;
use sequence_core::Store;
use std::time::Instant;

fn store() -> (Store, Connection, tempfile::TempDir) {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("sequence.db");
    let s = Store::open(&p).unwrap();
    let raw = Connection::open(&p).unwrap();
    raw.busy_timeout(std::time::Duration::from_secs(5)).unwrap();
    (s, raw, d)
}

fn text(d: &str) -> AgentEvent {
    AgentEvent::Text {
        delta: d.into(),
        phase: None,
    }
}
fn done() -> AgentEvent {
    AgentEvent::Done {
        summary: String::new(),
    }
}
fn step() -> AgentEvent {
    serde_json::from_str(r#"{"type":"step","kind":"term","label":"ls"}"#).unwrap()
}

/// (count of agent text rows, their concatenated deltas) in id order.
fn said(raw: &Connection, t: i64) -> (usize, String) {
    let mut st = raw
        .prepare("SELECT body FROM messages WHERE thread_id=?1 AND role='agent' AND kind='text' ORDER BY id")
        .unwrap();
    let rows: Vec<String> = st
        .query_map([t], |r| r.get(0))
        .unwrap()
        .map(|r| r.unwrap())
        .collect();
    let mut out = String::new();
    for b in &rows {
        let v: serde_json::Value = serde_json::from_str(b).unwrap();
        out.push_str(v["delta"].as_str().unwrap());
    }
    (rows.len(), out)
}

fn ids(raw: &Connection, t: i64) -> Vec<i64> {
    let mut st = raw
        .prepare("SELECT id FROM messages WHERE thread_id=?1 AND role='agent' AND kind='text' ORDER BY id")
        .unwrap();
    let v = st
        .query_map([t], |r| r.get(0))
        .unwrap()
        .map(|r| r.unwrap())
        .collect();
    v
}

/// (a) run links: no dangling run_messages rows after a fold; the run still owns the whole reply.
#[test]
fn a_fold_leaves_no_dangling_run_links() {
    let (s, raw, _d) = store();
    let t = s.create_thread("a", "claude", None).unwrap();
    let mut whole = String::new();
    for i in 0..10 {
        let d = format!("x{i} ");
        whole.push_str(&d);
        s.record_run_event_id("r", t, "claude", "d0", &text(&d))
            .unwrap();
    }
    let batch: Vec<String> = (10..30).map(|i| format!("x{i} ")).collect();
    whole.push_str(&batch.concat());
    s.add_run_text_events("r", t, &batch).unwrap();
    let last = *ids(&raw, t).last().unwrap();
    s.record_run_event_id("r", t, "claude", "d0", &done())
        .unwrap();
    assert_eq!(said(&raw, t), (1, whole.clone()));
    assert_eq!(ids(&raw, t), vec![last], "the newest row keeps its id");
    let dangling: i64 = raw
        .query_row(
            "SELECT COUNT(*) FROM run_messages WHERE msg_id NOT IN (SELECT id FROM messages)",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(dangling, 0);
    let run_text: String = raw
        .query_row(
            "SELECT group_concat(json_extract(m.body,'$.delta'),'') FROM run_messages rm JOIN messages m ON m.id=rm.msg_id
             WHERE rm.run_id='r' AND m.kind='text'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(run_text, whole);
}

/// (a) search: a search mid-stream indexes part of the reply. The fold still runs (it rewrites the search segment that
/// holds the reply), so either way the reply is one row, its text is found once and the hit points at a row that
/// exists.
#[test]
fn a_search_before_or_after_the_fold_finds_the_reply_once_at_a_live_row() {
    use sequence_core::search::Query;
    for mid_search in [false, true] {
        let (s, raw, _d) = store();
        let t = s.create_thread("s", "claude", None).unwrap();
        s.add_message(t, "user", "text", "go").unwrap();
        let parts = ["alpha ", "zebra", "word ", "omega ", "tail"];
        for (i, p) in parts.iter().enumerate() {
            s.record_event(t, "claude", "d0", &text(p)).unwrap();
            if mid_search && i == 2 {
                let q = Query {
                    query: "alpha".into(),
                    scope: None,
                    kinds: None,
                    limit: None,
                    cursor: None,
                    ..Default::default()
                };
                let _ = s.search(&q).unwrap();
            }
        }
        s.record_event(t, "claude", "d0", &done()).unwrap();
        let (n, all) = said(&raw, t);
        assert_eq!(all, parts.concat());
        assert_eq!(n, 1, "mid_search={mid_search}");
        let q = Query {
            query: "omega".into(),
            scope: None,
            kinds: Some(vec!["message".into()]),
            limit: None,
            cursor: None,
            ..Default::default()
        };
        let found = s.search(&q).unwrap();
        let hits: Vec<_> = found
            .items
            .iter()
            .filter(|h| h.thread_id == Some(t))
            .collect();
        assert_eq!(hits.len(), 1, "mid_search={mid_search}: {hits:?}");
        let live: i64 = raw
            .query_row(
                "SELECT COUNT(*) FROM messages WHERE id=?1",
                [hits[0].id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(live, 1, "the hit's row exists");
    }
}

/// (b) a reader with a cursor (keyset after id) mid-stream: what it read plus what it reads after the fold.
/// Informational: prints whether the reader sees the start of the reply twice.
#[test]
fn b_a_cursor_reader_mid_stream() {
    let (s, raw, _d) = store();
    let t = s.create_thread("b", "claude", None).unwrap();
    s.add_message(t, "user", "text", "go").unwrap();
    for d in ["one ", "two ", "three "] {
        s.record_event(t, "claude", "d0", &text(d)).unwrap();
    }
    let first = s.messages(t, 0, 100).unwrap();
    let cursor = first.last().unwrap().id;
    for d in ["four ", "five"] {
        s.record_event(t, "claude", "d0", &text(d)).unwrap();
    }
    s.record_event(t, "claude", "d0", &done()).unwrap();
    let next = s.messages(t, cursor, 100).unwrap();
    let mut seen = String::new();
    for m in first
        .iter()
        .chain(next.iter())
        .filter(|m| m.kind == "text" && m.role == "agent")
    {
        let v: serde_json::Value = serde_json::from_str(&m.body).unwrap();
        seen.push_str(v["delta"].as_str().unwrap());
    }
    eprintln!("REV1100 cursor reader saw: {seen:?}");
    assert_eq!(said(&raw, t).1, "one two three four five");
}

/// (c) the event insert fails after the fold: the reply's text is still there, once.
#[test]
fn c_a_failed_event_insert_after_the_fold_keeps_the_text() {
    let (s, raw, _d) = store();
    let t = s.create_thread("c", "claude", None).unwrap();
    for d in ["a", "b", "c"] {
        s.record_event(t, "claude", "d0", &text(d)).unwrap();
    }
    raw.execute_batch("CREATE TRIGGER rev_no_done BEFORE INSERT ON messages WHEN NEW.kind='done' BEGIN SELECT RAISE(ABORT,'crash'); END;")
        .unwrap();
    assert!(s.record_event(t, "claude", "d0", &done()).is_err());
    assert_eq!(said(&raw, t).1, "abc");
}

/// (c) the fold's delete fails: its update is rolled back (no row holds the whole reply while the deltas remain).
#[test]
fn c_a_failed_fold_delete_rolls_back_the_update() {
    let (s, raw, _d) = store();
    let t = s.create_thread("c2", "claude", None).unwrap();
    for d in ["a", "b", "c"] {
        s.record_event(t, "claude", "d0", &text(d)).unwrap();
    }
    raw.execute_batch("CREATE TRIGGER rev_no_delete BEFORE DELETE ON messages BEGIN SELECT RAISE(ABORT,'crash'); END;")
        .unwrap();
    s.record_event(t, "claude", "d0", &done()).unwrap();
    assert_eq!(said(&raw, t), (3, "abc".into()));
}

/// (d) the folded text is the exact concatenation in insert order: unicode, JSON specials, empty deltas, batches.
#[test]
fn d_the_fold_is_the_exact_concatenation() {
    let pieces: Vec<String> = [
        "é",
        "🙂",
        "e\u{301}",
        "\"q\"",
        "\n",
        "\\",
        "",
        "👩\u{200d}💻",
        "\u{1F1EB}",
        "\u{1F1F7}",
        "\t{}",
        "日本語",
        "\u{0}",
        "</x>",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    for run in [false, true] {
        let (s, raw, _d) = store();
        let t = s.create_thread("d", "claude", None).unwrap();
        let mut whole = String::new();
        let mut i = 0;
        let mut size = 1;
        while i < pieces.len() * 4 {
            let chunk: Vec<String> = (i..i + size)
                .map(|k| format!("{}{k}", pieces[k % pieces.len()]))
                .collect();
            whole.push_str(&chunk.concat());
            if size == 1 {
                if run {
                    s.record_run_event_id("r", t, "claude", "d0", &text(&chunk[0]))
                        .unwrap();
                } else {
                    s.record_event(t, "claude", "d0", &text(&chunk[0])).unwrap();
                }
            } else if run {
                s.add_run_text_events("r", t, &chunk).unwrap();
            } else {
                s.add_text_events(t, &chunk).unwrap();
            }
            i += size;
            size = size % 5 + 1;
        }
        if run {
            s.record_run_event_id("r", t, "claude", "d0", &done())
                .unwrap();
        } else {
            s.record_event(t, "claude", "d0", &done()).unwrap();
        }
        assert_eq!(said(&raw, t), (1, whole), "run={run}");
    }
}

/// (e) two threads interleaving, and two runs interleaving in one thread.
#[test]
fn e_interleaved_threads_and_runs() {
    let (s, raw, _d) = store();
    let a = s.create_thread("a", "claude", None).unwrap();
    let b = s.create_thread("b", "claude", None).unwrap();
    for i in 0..10 {
        s.record_run_event_id("ra", a, "claude", "d0", &text(&format!("a{i}")))
            .unwrap();
        s.record_run_event_id("rb", b, "claude", "d0", &text(&format!("b{i}")))
            .unwrap();
    }
    s.record_run_event_id("ra", a, "claude", "d0", &done())
        .unwrap();
    assert_eq!(
        said(&raw, a),
        (1, (0..10).map(|i| format!("a{i}")).collect())
    );
    assert_eq!(said(&raw, b).0, 10, "b is still streaming");
    s.record_run_event_id("rb", b, "claude", "d0", &done())
        .unwrap();
    assert_eq!(
        said(&raw, b),
        (1, (0..10).map(|i| format!("b{i}")).collect())
    );

    let t = s.create_thread("two runs", "claude", None).unwrap();
    let mut whole = String::new();
    for i in 0..6 {
        let (run, d) = if i % 2 == 0 {
            ("r1", format!("1:{i} "))
        } else {
            ("r2", format!("2:{i} "))
        };
        whole.push_str(&d);
        s.record_run_event_id(run, t, "claude", "d0", &text(&d))
            .unwrap();
    }
    s.record_run_event_id("r1", t, "claude", "d0", &done())
        .unwrap();
    assert_eq!(
        said(&raw, t),
        (6, whole.clone()),
        "mixed runs are not folded"
    );
    // A bare event on a thread whose trailing rows belong to a run ends that run's reply from outside the run. The
    // reply is folded by the sweep before the log takes it, as a watcher of the run saw it: one row. (Before the sweep
    // folded a reply another row ended, it stayed two rows and travelled as two messages its watcher could not match.)
    let u = s.create_thread("bare on run", "claude", None).unwrap();
    for d in ["x", "y"] {
        s.record_run_event_id("r", u, "claude", "d0", &text(d))
            .unwrap();
    }
    s.record_event(u, "claude", "d0", &done()).unwrap();
    assert_eq!(said(&raw, u), (1, "xy".into()));
}

/// (f) cost: an ending event in a 10,000-row thread must not cost much more than in a short one.
#[test]
fn f_the_fold_does_not_scan_a_long_thread() {
    let (s, raw, _d) = store();
    let long = s.create_thread("long", "claude", None).unwrap();
    let short = s.create_thread("short", "claude", None).unwrap();
    {
        raw.execute_batch("BEGIN").unwrap();
        let body = serde_json::to_string(&text("old ")).unwrap();
        let st = serde_json::to_string(&step()).unwrap();
        for i in 0..10_000 {
            let (k, b) = if i % 2 == 0 {
                ("text", &body)
            } else {
                ("step", &st)
            };
            raw.execute(
                "INSERT INTO messages(thread_id,role,kind,body,created_at) VALUES(?1,'agent',?2,?3,1)",
                rusqlite::params![long, k, b],
            )
            .unwrap();
        }
        raw.execute_batch("COMMIT").unwrap();
    }
    let time = |t: i64| {
        let at = Instant::now();
        for i in 0..200 {
            s.record_event(t, "claude", "d0", &text(&format!("p{i}")))
                .unwrap();
            s.record_event(t, "claude", "d0", &text(&format!("q{i}")))
                .unwrap();
            s.record_event(t, "claude", "d0", &step()).unwrap();
        }
        at.elapsed()
    };
    let short_t = time(short);
    let long_t = time(long);
    let plan: Vec<String> = raw
        .prepare(
            "EXPLAIN QUERY PLAN SELECT id, body FROM messages WHERE thread_id=?1 AND id>COALESCE((SELECT MAX(id) FROM messages
             WHERE thread_id=?1 AND NOT (role='agent' AND kind='text')),0) ORDER BY id",
        )
        .unwrap()
        .query_map([long], |r| r.get::<_, String>(3))
        .unwrap()
        .map(|r| r.unwrap())
        .collect();
    eprintln!("REV1100 cost: short={short_t:?} long={long_t:?} plan={plan:?}");
    assert_eq!(
        said(&raw, long).0,
        5_000 + 200,
        "every reply folded to one row"
    );
    assert!(
        long_t < short_t * 5 + std::time::Duration::from_millis(500),
        "short={short_t:?} long={long_t:?}"
    );
}
