//! What one automation scheduler pass costs on a real on-disk store, as one JSON object per size on stdout.
//! `scripts/bench/nova.mjs` runs it for its `routines` section. Each size seeds N daily automations across 10 projects,
//! all due, then times the store side of `tick_automations_at` (seq-shell routines.rs): list the enabled automations,
//! compute each one's latest occurrence, claim it. The first pass claims (at most MAX_RUNNING start, the rest queue or
//! skip); the second pass finds every occurrence already claimed, which is what every later 30 s tick pays.
use sequence_core::control::ControlItem;
use sequence_core::scheduler::{latest_occurrence, ClaimOutcome};
use sequence_core::store::Store;
use serde_json::json;
use std::time::Instant;

fn pass(store: &Store, now: i64) -> (f64, [usize; 4]) {
    let t = Instant::now();
    let mut n = [0usize; 4];
    for (project, item) in store.scheduled_automations().expect("list") {
        let trigger = &item.data["trigger"];
        let last = item.data.get("last_run_at").and_then(|v| v.as_i64());
        let tz = jiff::tz::TimeZone::UTC;
        let Some(occ) = latest_occurrence(trigger, item.created_at, last, now, &tz) else {
            continue;
        };
        match store
            .claim_automation(&project, &item, &occ, now)
            .expect("claim")
        {
            ClaimOutcome::Started(_) => n[0] += 1,
            ClaimOutcome::Queued(_) => n[1] += 1,
            ClaimOutcome::Skipped(_) => n[2] += 1,
            ClaimOutcome::AlreadyClaimed | ClaimOutcome::Stale => n[3] += 1,
        }
    }
    (t.elapsed().as_secs_f64() * 1000.0, n)
}

fn main() {
    let sizes: Vec<usize> = std::env::args()
        .skip(1)
        .filter_map(|a| a.parse().ok())
        .collect();
    let sizes = if sizes.is_empty() {
        vec![10, 100, 1000]
    } else {
        sizes
    };
    let now = 1_800_000_000_000_i64; // a fixed instant, so occurrence ids repeat across runs
    for n in sizes {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = Store::open(dir.path().join("bench.db")).expect("store");
        for i in 0..n {
            let item = ControlItem {
                id: format!("a{i}"),
                kind: "automation".into(),
                name: format!("Automation {i}"),
                detail: String::new(),
                agent: "fake-agent".into(),
                enabled: true,
                data: json!({"trigger": {"kind": "schedule", "freq": "daily", "time": "00:00"}}),
                created_at: 0,
                updated_at: 0,
            };
            store
                .control_put(&format!("/p{}", i % 10), &item)
                .expect("put");
        }
        let (claim_ms, c) = pass(&store, now);
        let (steady_ms, s) = pass(&store, now);
        println!(
            "{}",
            json!({"automations": n, "claim_pass_ms": claim_ms, "steady_pass_ms": steady_ms,
                   "started": c[0], "queued": c[1], "skipped": c[2], "steady_already_claimed": s[3]})
        );
    }
}
