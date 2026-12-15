//! Command Center's Usage and cost station: one period's tokens and API dollars by provider. A model with no price is
//! unpriced, beside the sums, never counted as $0.
use seq_usage::*;

const T0: i64 = 1_800_000_000_000;

fn ev(provider: &str, model: &str, ts: i64, tokens: u64, usd: Option<f64>) -> UsageEvent {
    let mut e = RunUsage {
        provider: provider.into(),
        account_id: "acc".into(),
        session_id: format!("s-{ts}"),
        project: "p".into(),
        model: model.into(),
        ts,
        input: tokens,
        output: 0,
        cache_write: 0,
        cache_read: 0,
        reasoning: 0,
        request_id: None,
        task_class: RunClass::ChatTurn,
    }
    .into_event();
    e.cost_usd = usd;
    e
}

#[test]
fn a_period_sums_priced_dollars_and_keeps_the_unknown_model_unpriced() {
    let evs = [
        ev("claude", "claude-sonnet-4-5", T0, 1_000, Some(1.25)),
        ev("claude", "claude-sonnet-4-5", T0 + 1, 3_000, Some(2.5)),
        ev("codex", "gpt-mystery", T0 + 2, 500, None),
        ev("codex", "gpt-5", T0 + 3, 200, Some(0.25)),
        ev("claude", "claude-sonnet-4-5", T0 - 10, 9_999, Some(99.0)),
    ];
    let r = cost_rollup(&evs, T0);
    assert_eq!(r.tokens, 4_700, "the row before the period is out");
    assert_eq!(r.usd, Some(4.0));
    assert_eq!((r.unpriced_rows, r.unpriced_tokens), (1, 500));
    assert_eq!(r.unpriced_models, ["gpt-mystery"]);
    let names: Vec<&str> = r.providers.iter().map(|p| p.provider.as_str()).collect();
    assert_eq!(names, ["claude", "codex"], "largest first");
    assert_eq!(r.providers[0].usd, Some(3.75));
    assert_eq!(r.providers[1].usd, Some(0.25));
    assert_eq!(r.providers[1].unpriced_tokens, 500);
}

#[test]
fn only_unpriced_rows_cost_nothing_known_never_zero_dollars() {
    let r = cost_rollup(&[ev("grok", "grok-unknown", T0, 700, None)], T0);
    assert_eq!(r.usd, None, "no priced row: no dollar figure, never $0");
    assert_eq!(r.providers[0].usd, None);
    assert_eq!((r.tokens, r.unpriced_tokens), (700, 700));
    let empty = cost_rollup(&[], T0);
    assert_eq!((empty.tokens, empty.usd, empty.unpriced_rows), (0, None, 0));
    assert!(empty.providers.is_empty());
}

/// The Usage view reads its rows borrowed (`Usage::each_event`): the same rows, order and prices as `Usage::events`
/// (an unpriced row of a known model priced on read, another account's row kept for the caller to judge), and a
/// `CostTally` of them is `cost_rollup` of the copied rows.
#[test]
fn borrowed_rows_are_the_copied_rows_and_tally_the_same() {
    let u = Usage::memory(jiff::tz::TimeZone::UTC).unwrap();
    let mut rows = vec![
        ev("claude", "claude-sonnet-4-5", T0 + 5, 1_000, Some(1.25)),
        ev("codex", "gpt-mystery", T0 + 1, 500, None),
        ev("claude", "claude-sonnet-4-5", T0 + 3, 2_000, None),
        ev("claude", "claude-sonnet-4-5", T0 - 50, 9_999, Some(99.0)),
    ];
    rows[1].account_id = "other".into();
    for e in &rows {
        assert!(u.insert(e).unwrap());
    }
    let copied = u.events(T0, None).unwrap();
    let mut borrowed = vec![];
    u.each_event(T0, |e| {
        borrowed.push((
            e.ts,
            e.provider.to_owned(),
            e.account_id.to_owned(),
            e.model.to_owned(),
            e.tokens,
            e.cost_usd,
        ))
    })
    .unwrap();
    let want: Vec<_> = copied
        .iter()
        .map(|e| {
            let (p, a, m) = (e.provider.clone(), e.account_id.clone(), e.model.clone());
            (e.ts, p, a, m, e.tokens(), e.cost_usd)
        })
        .collect();
    assert_eq!(borrowed, want);
    let times: Vec<i64> = borrowed.iter().map(|r| r.0).collect();
    assert_eq!(
        times,
        [T0 + 1, T0 + 3, T0 + 5],
        "oldest first, none before T0"
    );
    assert!(
        borrowed[1].5.is_some(),
        "a known model's unpriced row is priced on read"
    );
    let mut tally = CostTally::new(T0);
    for e in &copied {
        tally.add(&e.provider, &e.model, e.tokens(), e.cost_usd);
    }
    assert_eq!(tally.finish(), cost_rollup(&copied, T0));
}

/// The Usage view's 90-day scan (`Usage::each_event`) is answered from one index, never the table's rows: 200k rows read
/// through `usage_events(ts)` and a rowid lookup each took 119 ms. A file an older build wrote (the plain `ts` index,
/// `user_version` 2) gains the covering index on open, drops the index it replaces, and reads the same rows.
#[test]
fn the_usage_scan_reads_only_a_covering_index_on_new_and_old_files() {
    let dir = std::env::temp_dir().join(format!("sequ-cover-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("usage.db");
    let rows = [
        ev("claude", "claude-sonnet-4-5", T0 + 5, 1_000, Some(1.25)),
        ev("codex", "gpt-mystery", T0 + 1, 500, None),
        ev("claude", "claude-sonnet-4-5", T0 + 3, 2_000, None),
    ];
    let scan = |u: &Usage| {
        let mut v = vec![];
        u.each_event(T0, |e| {
            v.push((e.ts, e.model.to_owned(), e.tokens, e.cost_usd))
        })
        .unwrap();
        v
    };
    let before = {
        let u = Usage::open(&path, jiff::tz::TimeZone::UTC).unwrap();
        for e in &rows {
            assert!(u.insert(e).unwrap());
        }
        scan(&u)
    };
    // `each_event`'s own query.
    let plan = |db: &rusqlite::Connection| {
        db.prepare(
            "EXPLAIN QUERY PLAN SELECT ts,provider,account_id,model,input,output,cache_write,cache_read,cost_usd
             FROM usage_events WHERE ts>=?1 ORDER BY ts",
        )
        .unwrap()
        .query_map([T0], |r| r.get::<_, String>(3))
        .unwrap()
        .collect::<rusqlite::Result<Vec<_>>>()
        .unwrap()
        .join(" | ")
    };
    let indexes = |db: &rusqlite::Connection| {
        db.prepare("SELECT name FROM sqlite_master WHERE type='index' AND tbl_name='usage_events' AND sql IS NOT NULL")
            .unwrap()
            .query_map([], |r| r.get::<_, String>(0))
            .unwrap()
            .collect::<rusqlite::Result<Vec<_>>>()
            .unwrap()
    };
    let db = rusqlite::Connection::open(&path).unwrap();
    assert!(
        plan(&db).contains("COVERING INDEX"),
        "a new file: {}",
        plan(&db)
    );
    // Turn the file back into what an older build left: its plain `ts` index, version 2.
    for name in indexes(&db) {
        if name != "usage_events_request" && name != "usage_events_session" {
            db.execute_batch(&format!("DROP INDEX {name}")).unwrap();
        }
    }
    db.execute_batch("CREATE INDEX usage_events_ts ON usage_events(ts); PRAGMA user_version = 2;")
        .unwrap();
    assert!(
        !plan(&db).contains("COVERING INDEX"),
        "control: {}",
        plan(&db)
    );
    drop(db);
    for _ in 0..2 {
        let u = Usage::open(&path, jiff::tz::TimeZone::UTC).unwrap();
        assert_eq!(scan(&u), before, "the same rows, order and prices");
        drop(u);
        let db = rusqlite::Connection::open(&path).unwrap();
        assert!(
            plan(&db).contains("COVERING INDEX"),
            "an old file: {}",
            plan(&db)
        );
        assert!(
            !indexes(&db).iter().any(|n| n == "usage_events_ts"),
            "the plain ts index is dropped: {:?}",
            indexes(&db)
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}
