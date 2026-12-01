//! Adversarial review of the ux-int wave (13c0a57..ux-int), seq-usage. This test FAILS on ux-int at c1218bf.
use seq_usage::Usage;

/// lib.rs OTHER_FEED_SQL: the session branch filters time with `ABS(ts-?6)<=?7`, which no index can seek, so the new
/// (session_id, ts) index is used for `session_id=?` only and every insert walks all earlier rows of its session
/// (quadratic per session on a long Claude session). The existing test only asserts "no full SCAN", which this passes.
/// `ts BETWEEN ?6-?7 AND ?6+?7` makes it a range seek.
#[test]
fn the_session_branch_of_the_duplicate_check_seeks_by_time() {
    let u = Usage::memory(jiff::tz::TimeZone::UTC).unwrap();
    let plan = u.explain_other_feed().unwrap().join(" | ");
    assert!(
        plan.contains("usage_events_session (session_id=? AND ts>? AND ts<?)"),
        "the session lookup must use ts in the index: {plan}"
    );
}
