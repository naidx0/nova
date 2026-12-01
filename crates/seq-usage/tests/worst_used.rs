use seq_usage::{worst_used, Freshness, LimitSnapshot, Source, WindowKind, HOUR};

const NOW: i64 = 1_000_000_000_000;

fn snap(
    provider: &str,
    window: WindowKind,
    used: f64,
    resets_at: Option<i64>,
    age: i64,
) -> LimitSnapshot {
    LimitSnapshot {
        provider: provider.into(),
        account_id: "a".into(),
        window,
        used_pct: used,
        resets_at,
        source: Source::Log,
        observed_at: NOW - age,
        freshness: Freshness::of(NOW - age, NOW),
        via: None,
        note: None,
        scope: None,
    }
}

#[test]
fn the_worst_fresh_window_of_the_provider_counts() {
    let s = [
        snap(
            "claude",
            WindowKind::FiveHour,
            40.0,
            Some(NOW + HOUR),
            60_000,
        ),
        snap(
            "claude",
            WindowKind::Weekly,
            91.5,
            Some(NOW + 20 * HOUR),
            60_000,
        ),
        snap(
            "codex",
            WindowKind::FiveHour,
            99.0,
            Some(NOW + HOUR),
            60_000,
        ),
    ];
    assert_eq!(worst_used(&s, "claude", NOW), Some(91.5));
    assert_eq!(worst_used(&s, "codex", NOW), Some(99.0));
    // A seat-based Codex plan spends credits only past its plan windows: a spent credit cap blocks only a plan
    // without them.
    let mut credit = snap(
        "codex",
        WindowKind::Monthly,
        100.0,
        Some(NOW + HOUR),
        60_000,
    );
    credit.scope = Some(seq_usage::CREDIT_SCOPE.into());
    let with_plan = [s[2].clone(), credit.clone()];
    assert_eq!(worst_used(&with_plan, "codex", NOW), Some(99.0));
    assert_eq!(worst_used(&[credit], "codex", NOW), Some(100.0));
}

#[test]
fn stale_unknown_or_missing_readings_are_no_reading() {
    let s = [snap("claude", WindowKind::Weekly, 99.0, None, 3 * HOUR)];
    assert_eq!(worst_used(&s, "claude", NOW), None, "stale");
    let future = [snap("claude", WindowKind::Weekly, 99.0, None, -HOUR)];
    assert_eq!(
        worst_used(&future, "claude", NOW),
        None,
        "observed in the future is unknown"
    );
    assert_eq!(worst_used(&[], "claude", NOW), None);
    assert_eq!(worst_used(&s, "gemini", NOW), None, "another provider");
}

#[test]
fn a_window_whose_reset_has_passed_reads_zero() {
    let s = [
        snap(
            "claude",
            WindowKind::FiveHour,
            100.0,
            Some(NOW - 1_000),
            60_000,
        ),
        snap("claude", WindowKind::Weekly, 30.0, Some(NOW + HOUR), 60_000),
    ];
    assert_eq!(worst_used(&s, "claude", NOW), Some(30.0));
}
