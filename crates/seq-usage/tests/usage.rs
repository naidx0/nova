use rusqlite::Connection;
use seq_usage::*;
use std::io::Write;
use std::path::{Path, PathBuf};

const UTC: fn() -> jiff::tz::TimeZone = || jiff::tz::TimeZone::UTC;
fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/usage")
}
fn ms(s: &str) -> i64 {
    s.parse::<jiff::Timestamp>().unwrap().as_millisecond()
}
fn tmp(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("sequ-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}
fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

#[test]
fn poc_fixtures_dedupe_cost_blocks_and_limits() {
    let u = Usage::memory(UTC()).unwrap();
    let c = LogRoot::claude("acc_claude", &fixtures().join("claude"));
    let x = LogRoot::codex("acc_codex", &fixtures().join("codex"));
    assert_eq!(
        u.scan(&c).unwrap(),
        2,
        "streamed duplicate of msg_1/req_1 is dropped"
    );
    assert_eq!(
        u.scan(&x).unwrap(),
        2,
        "two Codex turns from last_token_usage"
    );
    assert_eq!(
        u.scan(&c).unwrap() + u.scan(&x).unwrap(),
        0,
        "rescan is a no-op"
    );

    let now = ms("2026-10-21T17:00:00Z");
    let evs = u.events(0, Some("acc_claude")).unwrap();
    assert!(close(evs[0].cost_usd.unwrap(), 0.05475));
    assert!(close(evs[1].cost_usd.unwrap(), 0.0279));
    let codex = u.events(0, Some("acc_codex")).unwrap();
    assert_eq!(
        (codex[0].input, codex[0].cache_read, codex[0].output),
        (3000, 6000, 700),
        "input excludes cached"
    );
    assert_eq!(
        (codex[1].input, codex[1].cache_read),
        (2000, 9000),
        "delta, not cumulative"
    );

    let b = u.blocks(Some("acc_claude"), now).unwrap();
    assert_eq!(b.len(), 2);
    assert_eq!(b[0].start, ms("2026-10-21T10:00:00Z"));
    assert_eq!(b[1].start, ms("2026-10-21T16:00:00Z"));
    assert!(b[1].active && !b[0].active);
    assert_eq!(b[1].tokens.value, 41700);
    assert_eq!(b[1].burn_tokens_per_min.source, Source::Estimate);

    // Read before the 5 h window resets (one hour after it was observed, so still stale).
    let before_reset = ms("2026-10-21T12:00:00Z");
    let l = u.limits(Some("acc_codex"), before_reset).unwrap();
    assert_eq!(l.len(), 2);
    let five = l.iter().find(|l| l.window == WindowKind::FiveHour).unwrap();
    let week = l.iter().find(|l| l.window == WindowKind::Weekly).unwrap();
    assert_eq!(
        (five.used_pct, week.used_pct),
        (15.0, 41.0),
        "newest snapshot wins"
    );
    assert_eq!(
        five.resets_at,
        Some(ms("2026-10-21T10:05:00Z") + 14_700_000)
    );
    assert_eq!(five.source, Source::Server);
    assert_eq!(five.freshness, Freshness::Stale);
    let after = u.limits(Some("acc_codex"), now).unwrap();
    let five = after
        .iter()
        .find(|l| l.window == WindowKind::FiveHour)
        .unwrap();
    assert_eq!(
        (five.used_pct, five.source),
        (0.0, Source::Estimate),
        "the 5 h reset has passed at `now`"
    );
}

/// A range is local calendar days even across a daylight-saving jump: just after midnight the morning after the jump,
/// subtracting whole 24-hour spans lands in the previous local day and would count one day too many.
#[test]
fn a_dst_transition_does_not_add_a_day_to_a_local_range() {
    let u = Usage::memory(jiff::tz::TimeZone::get("America/New_York").unwrap()).unwrap();
    let row = |key: &str, ts: i64, input: u64| {
        let mut e = stored_unpriced("claude-opus-5-5", key, ts);
        e.input = input;
        e.output = 0;
        e.cache_read = 0;
        u.insert(&e).unwrap();
    };
    // 2026-03-09 00:30 in New York (EDT), the morning after the spring-forward jump. A two-day range starts
    // 2026-03-08 00:00 EST; the row at noon on Mar 7 is outside.
    let now = ms("2026-03-09T04:30:00Z");
    row("before-range", ms("2026-03-07T17:00:00Z"), 100);
    row("exact-start", ms("2026-03-08T05:00:00Z"), 200);
    row("at-now", now, 400);
    let s = u.summary(2, now, None).unwrap();
    assert_eq!(s.total_tokens.value, 600);
    assert_eq!(s.series.iter().map(|p| p.tokens).sum::<u64>(), 600);
}

#[test]
fn summary_series_cache_ratio_and_tags() {
    let u = Usage::memory(UTC()).unwrap();
    u.scan(&LogRoot::claude("a", &fixtures().join("claude")))
        .unwrap();
    let now = ms("2026-10-21T16:32:00Z");
    let s = u.summary(7, now, Some("a")).unwrap();
    assert_eq!(
        s.total_tokens.value,
        1200 + 300 + 5000 + 20000 + 800 + 900 + 40000
    );
    assert!(close(s.cache_hit_ratio.value, 60000.0 / 67000.0));
    assert!(close(s.api_equivalent_usd.value, 0.05475 + 0.0279));
    assert_eq!(s.api_equivalent_usd.source, Source::Estimate);
    assert_eq!(s.total_tokens.freshness, Freshness::Live);
    assert_eq!(s.series.len(), 1);
    assert_eq!(s.series[0].day, "2026-10-21");
    assert!(s.burn_rate_tokens_per_min.is_some());
    for days in [30, 90] {
        assert_eq!(u.summary(days, now, None).unwrap().series.len(), 1);
    }
    assert!(u
        .summary(7, now + 8 * 24 * HOUR, None)
        .unwrap()
        .series
        .is_empty());
}

#[test]
fn the_7_30_and_90_day_ranges_include_their_exact_local_day_boundaries() {
    let u = Usage::memory(UTC()).unwrap();
    let row = |key: &str, ts: i64, input: u64| {
        let mut e = stored_unpriced("claude-opus-5-5", key, ts);
        e.input = input;
        e.output = 0;
        e.cache_read = 0;
        u.insert(&e).unwrap();
    };
    let now = ms("2026-10-08T12:00:00Z");
    // Exact starts: 7 days is Oct 2, 30 Sep 9, 90 Jul 11 (all UTC here). One ms before each start is outside;
    // the event exactly at `now` is inside.
    row("before-90", ms("2026-07-10T23:59:59.999Z"), 1);
    row("start-90", ms("2026-07-11T00:00:00Z"), 2);
    row("before-30", ms("2026-09-08T23:59:59.999Z"), 4);
    row("start-30", ms("2026-09-09T00:00:00Z"), 8);
    row("before-7", ms("2026-10-01T23:59:59.999Z"), 16);
    row("start-7", ms("2026-10-02T00:00:00Z"), 32);
    row("at-now", now, 64);
    for (days, expected) in [(7, 96), (30, 120), (90, 126)] {
        let s = u.summary(days, now, None).unwrap();
        assert_eq!(s.total_tokens.value, expected, "{days} days");
        assert_eq!(
            s.series.iter().map(|p| p.tokens).sum::<u64>(),
            expected,
            "the chart and the total count the same {days} days"
        );
    }
}

#[test]
fn unknown_models_are_unpriced_not_zero() {
    let u = Usage::memory(UTC()).unwrap();
    u.scan(&LogRoot::claude("a", &fixtures().join("unpriced")))
        .unwrap();
    let s = u.summary(7, ms("2026-10-21T11:00:00Z"), None).unwrap();
    // The specimen is a model no vendor has published (it was claude-sonnet-5-5 until that model's
    // price was added from the vendor page); the contract is unchanged: no price, no dollars.
    assert_eq!(s.unpriced_models, ["claude-unreleased-1"]);
    assert_eq!(s.unpriced_tokens, 1_000_000);
    assert_eq!(
        u.events(0, None).unwrap()[0].cost_source,
        CostSource::Unpriced
    );
    assert_eq!(s.api_equivalent_usd.value, 0.0, "known fixture price is absent; UI must use unpriced_tokens to avoid showing this as a complete $0");
    assert_eq!(
        pricing::price("claude-sonnet-4-5-20250929").unwrap().input,
        3.0,
        "date suffix alias"
    );
    assert_eq!(
        pricing::price("anthropic/claude-sonnet-4-5-latest[1m]")
            .unwrap()
            .input,
        3.0
    );
    assert_eq!(
        pricing::price("anthropic/claude-sonnet-4-5-latest-20250929[1m]")
            .unwrap()
            .input,
        3.0,
        "date, latest and context suffix can appear together"
    );
    assert_eq!(
        pricing::price("claude-unreleased-1-latest[1m]"),
        None,
        "normalization does not invent a missing price"
    );
}

/// Rows an older seqd stored before their model had a price: `cost_usd` null, `unpriced`.
fn stored_unpriced(model: &str, key: &str, ts: i64) -> UsageEvent {
    UsageEvent {
        provider: "claude".into(),
        account_id: "acc_claude".into(),
        session_id: "s-old".into(),
        project: "p".into(),
        model: model.into(),
        ts,
        input: 1_000_000,
        output: 100_000,
        cache_write: 0,
        cache_read: 2_000_000,
        reasoning: 0,
        cost_usd: None,
        cost_source: CostSource::Unpriced,
        dedupe_key: key.into(),
        sidechain: false,
        agent_id: String::new(),
        source: Source::Log,
        request_id: String::new(),
        task_class: RunClass::Unknown,
    }
}

#[test]
fn rows_stored_before_a_price_existed_are_priced_on_read() {
    let u = Usage::memory(UTC()).unwrap();
    let ts = ms("2026-10-21T10:00:00Z");
    u.insert(&stored_unpriced("claude-opus-5-5", "old-1", ts))
        .unwrap();
    u.insert(&stored_unpriced("claude-unreleased-1", "old-2", ts + 1))
        .unwrap();
    let s = u.summary(7, ms("2026-10-21T11:00:00Z"), None).unwrap();
    // 1M input at $4, 100K output at $20, 2M cache reads at $0.20 = 4 + 2 + 0.4.
    assert!(
        close(s.api_equivalent_usd.value, 6.4),
        "{}",
        s.api_equivalent_usd.value
    );
    assert_eq!(
        s.unpriced_models,
        ["claude-unreleased-1"],
        "negative control: a model with no price stays unpriced"
    );
    assert_eq!(s.unpriced_tokens, 3_100_000);
    let opus = s
        .by_agent
        .iter()
        .find(|a| a.model == "claude-opus-5-5")
        .unwrap();
    assert!(close(opus.cost_usd, 6.4), "the per-agent cost follows");
}

#[test]
fn a_newer_version_never_borrows_an_older_price() {
    // Another version is a different model and stays unpriced. So is a named sibling: this test asserted that
    // gpt-5-codex-mini takes gpt-5-codex's price, but a "-<word>" sibling is its own model with its own price
    // (gpt-5-mini is $0.25 in, gpt-5 $1.25, review wave 5), and the vendor page (developers.openai.com/api/docs/pricing,
    // read 2026-10-22) lists no gpt-5-codex-mini, so it must stay unpriced (AGENTS.md "Fail closed"), not borrow a price.
    assert_eq!(
        pricing::price("gpt-5-codex-mini"),
        None,
        "a sibling with no published price is unpriced"
    );
    assert!(pricing::price("gpt-5-codex").is_some(), "positive control");
    for newer in [
        "gpt-5.7-sol",
        "gpt-6.2-sol",
        "claude-sonnet-4-7",
        "claude-opus-5-6",
        "claude-haiku-5-6",
    ] {
        assert_eq!(
            pricing::price(newer),
            None,
            "{newer} must stay unpriced, not borrow an older price"
        );
    }
    // Positive control: the same ids with a known price resolve.
    assert_eq!(pricing::price("gpt-5.6-sol").unwrap().input, 4.0);
    assert_eq!(pricing::price("claude-sonnet-4-6").unwrap().input, 3.0);
}

#[test]
fn gpt_5_siblings_have_their_own_prices_and_speeds() {
    // developers.openai.com/api/docs/pricing, read 2026-10-22: gpt-5-mini Fast $0.45 in, Flex $0.125 in; gpt-5-nano
    // Flex $0.025 in and no Fast rate; gpt-5-pro $120 out and neither rate.
    use pricing::{cost_at, Speed};
    let m = 1_000_000;
    assert!(close(
        cost_at("gpt-5-mini", m, 0, 0, 0, Speed::Fast).unwrap(),
        0.45
    ));
    assert!(close(
        cost_at("gpt-5-mini", m, 0, 0, 0, Speed::Flex).unwrap(),
        0.125
    ));
    assert!(close(
        cost_at("gpt-5-nano", m, 0, 0, 0, Speed::Flex).unwrap(),
        0.025
    ));
    assert_eq!(cost_at("gpt-5-nano", m, 0, 0, 0, Speed::Fast), None);
    assert!(close(
        cost_at("gpt-5-pro", 0, m, 0, 0, Speed::Standard).unwrap(),
        120.0
    ));
    assert_eq!(cost_at("gpt-5-pro", m, 0, 0, 0, Speed::Flex), None);
    // Cached tokens of gpt-5-pro have no published rate: priced as input (never $0).
    assert!(close(
        cost_at("gpt-5-pro", 0, 0, 0, m, Speed::Standard).unwrap(),
        15.0
    ));
}

#[test]
fn current_models_use_their_tiers_and_speeds() {
    use pricing::{cost, cost_at, Speed};
    // Haiku 5.5: the whole request moves to the higher prices once its prompt is over 100,000 tokens.
    assert!(close(
        cost("claude-haiku-5-5", 100_000, 1_000_000, 0, 0).unwrap(),
        0.01 + 0.5
    ));
    assert!(close(
        cost("claude-haiku-5-5", 100_001, 1_000_000, 0, 0).unwrap(),
        0.0500005 + 2.5
    ));
    assert!(
        close(
            cost("claude-haiku-5-5", 50_000, 0, 0, 60_000).unwrap(),
            0.025 + 0.003
        ),
        "cache reads count toward the prompt length"
    );
    // Opus 5.5: cache reads at 0.05x, fast mode at 2x.
    assert!(close(
        cost("claude-opus-5-5", 0, 0, 0, 1_000_000).unwrap(),
        0.2
    ));
    assert!(close(
        cost_at("claude-opus-5-5", 1_000_000, 1_000_000, 0, 0, Speed::Fast).unwrap(),
        8.0 + 40.0
    ));
    assert_eq!(
        cost_at("claude-opus-4-7", 1_000_000, 0, 0, 0, Speed::Fast),
        None,
        "Opus 4.7 has no fast mode"
    );
    // GPT-6 Sol: long context above 272K input tokens, Fast 2x, Flex 0.5x.
    assert!(close(
        cost("gpt-6-sol", 272_000, 1_000_000, 0, 0).unwrap(),
        0.544 + 10.0
    ));
    assert!(close(
        cost("gpt-6-sol", 272_001, 1_000_000, 0, 0).unwrap(),
        1.088004 + 15.0
    ));
    // Speeds on a short prompt (100K, under the long-context line): Flex 0.5x, Fast 2x, GPT-5.5 Fast 2.5x.
    assert!(close(
        cost_at("gpt-6-sol", 100_000, 0, 0, 0, Speed::Flex).unwrap(),
        0.1
    ));
    assert!(close(
        cost_at("gpt-6.1-sol", 100_000, 0, 0, 0, Speed::Fast).unwrap(),
        0.4
    ));
    assert!(close(
        cost_at("gpt-5.5", 100_000, 0, 0, 0, Speed::Fast).unwrap(),
        1.25
    ));
    assert!(
        close(
            cost_at("gpt-6-sol", 1_000_000, 0, 0, 0, Speed::Flex).unwrap(),
            2.0
        ),
        "a long prompt at Flex is the long-context rate at half"
    );
    // Fable 5.1: cache reads at 0.025x of input.
    assert!(close(
        cost("claude-fable-5-1", 0, 0, 0, 4_000_000).unwrap(),
        1.0
    ));
}

fn line(id: &str, ts: &str) -> String {
    format!(
        r#"{{"type":"assistant","timestamp":"{ts}","requestId":"r{id}","message":{{"id":"m{id}","model":"claude-sonnet-4-5","usage":{{"input_tokens":10,"output_tokens":10}}}}}}"#
    )
}

#[test]
fn partial_lines_wait_and_offsets_advance() {
    let root = tmp("partial");
    let f = root.join("projects/p/s.jsonl");
    std::fs::create_dir_all(f.parent().unwrap()).unwrap();
    let u = Usage::memory(UTC()).unwrap();
    let r = LogRoot::claude("a", &root);
    let l1 = line("1", "2026-10-21T10:00:00Z");
    let l2 = line("2", "2026-10-21T10:01:00Z");
    std::fs::write(&f, format!("{l1}\n{}", &l2[..20])).unwrap();
    assert_eq!(u.scan(&r).unwrap(), 1);
    assert_eq!(
        u.cursor(&f).unwrap(),
        Some(l1.len() as u64 + 1),
        "cursor stops at the last newline"
    );
    let mut h = std::fs::OpenOptions::new().append(true).open(&f).unwrap();
    writeln!(h, "{}", &l2[20..]).unwrap();
    assert_eq!(
        u.scan(&r).unwrap(),
        1,
        "completed line is picked up from the offset"
    );
    assert_eq!(u.events(0, None).unwrap().len(), 2);
}

#[test]
fn rotated_file_restarts_but_dedupes() {
    let root = tmp("rotate");
    let f = root.join("projects/p/s.jsonl");
    std::fs::create_dir_all(f.parent().unwrap()).unwrap();
    let u = Usage::memory(UTC()).unwrap();
    let r = LogRoot::claude("a", &root);
    std::fs::write(
        &f,
        format!(
            "{}\n{}\n",
            line("1", "2026-10-21T10:00:00Z"),
            line("2", "2026-10-21T10:00:01Z")
        ),
    )
    .unwrap();
    assert_eq!(u.scan(&r).unwrap(), 2);
    std::fs::remove_file(&f).unwrap();
    std::fs::write(&f, format!("{}\n", line("1", "2026-10-21T10:00:00Z"))).unwrap();
    assert_eq!(
        u.scan(&r).unwrap(),
        0,
        "new inode or shorter file rescans from 0; dedupe keeps counts right"
    );
    assert_eq!(u.events(0, None).unwrap().len(), 2);
}

#[test]
fn notify_tailing_ingests_appends() {
    let root = tmp("tail");
    let f = root.join("projects/p/s.jsonl");
    std::fs::create_dir_all(f.parent().unwrap()).unwrap();
    std::fs::write(&f, format!("{}\n", line("1", "2026-10-21T10:00:00Z"))).unwrap();
    let db = root.join("u.db");
    let (stop_tx, stop_rx) = std::sync::mpsc::channel();
    let (got_tx, got_rx) = std::sync::mpsc::channel();
    let r = LogRoot::claude("a", &root);
    let dbp = db.clone();
    let h = std::thread::spawn(move || {
        let u = Usage::open(&dbp, jiff::tz::TimeZone::UTC).unwrap();
        watch::tail(&u, &[r], stop_rx, |n| got_tx.send(n).unwrap()).unwrap();
    });
    assert_eq!(
        got_rx
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap(),
        1,
        "backfill"
    );
    std::thread::sleep(std::time::Duration::from_millis(200));
    let mut a = std::fs::OpenOptions::new().append(true).open(&f).unwrap();
    writeln!(a, "{}", line("2", "2026-10-21T10:02:00Z")).unwrap();
    drop(a);
    assert_eq!(
        got_rx
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap(),
        1,
        "appended line via notify"
    );
    stop_tx.send(()).unwrap();
    h.join().unwrap();
    let u = Usage::open(&db, jiff::tz::TimeZone::UTC).unwrap();
    assert_eq!(u.events(0, None).unwrap().len(), 2);
    let _ = Path::new("");
}

#[test]
fn rolling_week_is_an_estimate() {
    let u = Usage::memory(UTC()).unwrap();
    u.scan(&LogRoot::claude("a", &fixtures().join("claude")))
        .unwrap();
    let w = rolling_week(&u.events(0, None).unwrap(), ms("2026-10-28T10:00:06Z"));
    assert_eq!(w.value, 41700, "msg_1 fell out of the 7x24h window");
    assert_eq!(w.source, Source::Estimate);
}

#[test]
fn sessions_projects_agents_and_prior_period() {
    let u = Usage::memory(UTC()).unwrap();
    u.scan(&LogRoot::claude("acc_claude", &fixtures().join("claude")))
        .unwrap();
    u.scan(&LogRoot::claude(
        "acc_claude",
        &fixtures().join("claude-subagents"),
    ))
    .unwrap();
    u.scan(&LogRoot::codex("acc_codex", &fixtures().join("codex")))
        .unwrap();
    let s = u.summary(7, ms("2026-10-21T16:45:00Z"), None).unwrap();
    // claude s1, claude s2, codex abc; sub-agents a1, a2 of s2.
    assert_eq!(
        s.sessions.value,
        SessionCounts {
            total: 5,
            main: 3,
            subagent: 2
        }
    );
    assert_eq!(s.sessions.source, Source::Log);
    let p: Vec<&str> = s.by_project.iter().map(|r| r.project.as_str()).collect();
    assert!(p.contains(&"app") && p.contains(&"web"), "{p:?}");
    let app = s.by_project.iter().find(|r| r.project == "app").unwrap();
    assert!(
        app.project_path.contains("-home-u-app") && app.project_path.contains("/home/u/app"),
        "tooltip paths preserve source keys: {:?}",
        app.project_path
    );
    assert!(!p.contains(&"subagents"), "sub-agent usage is attributed to its parent project when the fixture session has one: {p:?}");
    assert_eq!(
        friendly_project_name("subagents"),
        "Sub-agents",
        "negative control: no parent path is available to decode"
    );
    let claude_projects = std::fs::read_dir(fixtures().join("claude/projects"))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect::<Vec<_>>();
    for source_key in &claude_projects {
        assert!(
            p.contains(&friendly_project_name(source_key).as_str()),
            "fixture project key should decode: {source_key} -> {}",
            friendly_project_name(source_key)
        );
    }
    let web = s.by_project.iter().find(|r| r.project == "web").unwrap();
    assert!(
        web.project_path.contains("subagents"),
        "tooltip preserves pseudo-project source: {:?}",
        web.project_path
    );
    let share: f64 = s.by_project.iter().map(|r| r.share).sum();
    assert!(close(share, 1.0));
    assert!(s.by_project.windows(2).all(|w| w[0].tokens >= w[1].tokens));
    let sub = s
        .by_agent
        .iter()
        .find(|r| r.agent == AgentKind::Subagent)
        .unwrap();
    assert_eq!(
        (sub.provider.as_str(), sub.model.as_str()),
        ("claude", "claude-sonnet-4-5")
    );
    assert_eq!(
        (sub.tokens, sub.calls, sub.sessions, sub.avg_call_tokens),
        (1250, 4, 2, 312)
    );
    // The 2026-10-12 call is in the prior 7 days, not in the range.
    assert_eq!(
        (s.prior.days, s.prior.tokens, s.prior.sessions),
        (7, 500, 1)
    );
    let j = serde_json::to_value(&s).unwrap();
    assert_eq!(j["by_agent"][0]["agent"], "main");
    assert_eq!(j["sessions"]["value"]["subagent"], 2);
}

#[test]
fn limit_hit_counts_waiting_chats_and_never_names_another_account() {
    let u = Usage::memory(UTC()).unwrap();
    let now = ms("2026-10-21T16:00:00Z");
    let snap = |acc: &str, pct: f64, resets: i64| LimitSnapshot {
        provider: "codex".into(),
        account_id: acc.into(),
        window: WindowKind::FiveHour,
        used_pct: pct,
        resets_at: Some(resets),
        source: Source::Server,
        observed_at: now - 1000,
        freshness: Freshness::Unknown,
        via: Some(LimitVia::Rollout),
        note: None,
        scope: None,
    };
    u.insert_limit(&snap("acc_a", 100.0, now + HOUR)).unwrap();
    u.insert_limit(&snap("acc_b", 40.0, now + HOUR)).unwrap();
    u.insert_limit(&snap("acc_c", 100.0, now - 1)).unwrap();
    u.hold_chat("acc_a", 1, now).unwrap();
    u.hold_chat("acc_a", 2, now).unwrap();
    u.hold_chat("acc_a", 2, now).unwrap();
    let hits = u.limit_hits(None, now).unwrap();
    assert_eq!(hits.len(), 1, "acc_b is under, acc_c already reset");
    assert_eq!(
        (hits[0].account_id.as_str(), hits[0].waiting_chats),
        ("acc_a", 2)
    );
    let j = serde_json::to_value(&hits[0]).unwrap();
    assert!(
        j.get("alternative_account_id").is_none(),
        "no automatic account choice"
    );
    assert!(u.release_chat(1).unwrap());
    assert!(!u.release_chat(1).unwrap());
    assert_eq!(
        u.summary(7, now, None).unwrap().limit_hits[0].waiting_chats,
        1
    );
}

#[test]
fn thresholds_fire_once_per_crossing() {
    assert_eq!(crossed_threshold(None, 50.0), None);
    assert_eq!(crossed_threshold(Some(70.0), 81.0), Some(80));
    assert_eq!(crossed_threshold(Some(81.0), 90.0), None);
    assert_eq!(crossed_threshold(Some(90.0), 100.0), Some(100));
    assert_eq!(crossed_threshold(None, 96.0), Some(95));
}

#[test]
fn v1_usage_db_gains_subagent_columns() {
    let d = tmp("migrate");
    let db = d.join("usage.db");
    let old = Connection::open(&db).unwrap();
    old.execute_batch(
        "CREATE TABLE usage_events(id INTEGER PRIMARY KEY, provider TEXT NOT NULL, account_id TEXT NOT NULL, session_id TEXT, project TEXT, model TEXT NOT NULL, ts INTEGER NOT NULL, day TEXT NOT NULL, input INTEGER NOT NULL, output INTEGER NOT NULL, cache_write INTEGER NOT NULL, cache_read INTEGER NOT NULL, reasoning INTEGER NOT NULL, cost_usd REAL, cost_source TEXT NOT NULL, dedupe_key TEXT NOT NULL UNIQUE);
         INSERT INTO usage_events VALUES(1,'claude','a','s','p','m',5,'1970-01-01',1,1,0,0,0,NULL,'unpriced','k');",
    )
    .unwrap();
    drop(old);
    let u = Usage::open(&db, UTC()).unwrap();
    let e = u.events(0, None).unwrap();
    assert_eq!(
        (e.len(), e[0].sidechain, e[0].agent_id.as_str()),
        (1, false, "")
    );
}

#[test]
fn claude_five_hour_window_says_statusline_or_log() {
    let u = Usage::memory(UTC()).unwrap();
    // Log-derived: the "usage limit reached|<reset>" API error line.
    u.scan(&LogRoot::claude(
        "acc_claude",
        &fixtures().join("claude-limit"),
    ))
    .unwrap();
    let now = ms("2026-10-21T15:20:00Z");
    let l = u.limits(Some("acc_claude"), now).unwrap();
    assert_eq!(l.len(), 1);
    assert_eq!(
        (l[0].window, l[0].used_pct, l[0].source, l[0].via),
        (
            WindowKind::FiveHour,
            100.0,
            Source::Log,
            Some(LimitVia::Log)
        )
    );
    assert_eq!(l[0].resets_at, Some(1792612800000));
    assert_eq!(u.limit_hits(None, now).unwrap()[0].via, Some(LimitVia::Log));
    // Statusline input (claude 2.1.296 shape) is newer and wins.
    let later = ms("2026-10-21T16:00:00Z");
    let st = u
        .ingest_claude_live(
            r#"{"model":{"id":"x"},"rate_limits":{"five_hour":{"used_percentage":42.5,"resets_at":1792630000},"seven_day":{"used_percentage":12,"resets_at":1793000000}}}"#,
            "acc_claude",
            later,
        )
        .unwrap();
    assert_eq!(st.len(), 2);
    let l = u.limits(Some("acc_claude"), later).unwrap();
    let five = l.iter().find(|x| x.window == WindowKind::FiveHour).unwrap();
    assert_eq!(
        (five.used_pct, five.source, five.via, five.freshness),
        (
            42.5,
            Source::Server,
            Some(LimitVia::Statusline),
            Freshness::Live
        )
    );
    assert_eq!(serde_json::to_value(five).unwrap()["via"], "statusline");
    // stream-json rate_limit_event (fraction utilization, unifiedWindows).
    let ev = u
        .ingest_claude_live(
            r#"{"type":"rate_limit_event","rate_limit_info":{"status":"allowed_warning","unifiedWindows":{"five_hour":{"utilization":0.91,"resetsAt":1792630000}}},"uuid":"u","session_id":"s"}"#,
            "acc_claude",
            later + 1000,
        )
        .unwrap();
    assert_eq!(
        (ev[0].via, ev[0].used_pct.round()),
        (Some(LimitVia::RateLimitEvent), 91.0)
    );
    let rej = u
        .ingest_claude_live(r#"{"type":"rate_limit_event","rate_limit_info":{"status":"rejected","rateLimitType":"five_hour","resetsAt":1792630000}}"#, "acc_claude", later + 2000)
        .unwrap();
    assert_eq!(rej[0].used_pct, 100.0);
    assert!(u
        .ingest_claude_live("not json", "acc_claude", later)
        .unwrap()
        .is_empty());
    // Codex snapshots say they came from the rollout.
    u.scan(&LogRoot::codex("acc_codex", &fixtures().join("codex")))
        .unwrap();
    assert!(u
        .limits(Some("acc_codex"), later)
        .unwrap()
        .iter()
        .all(|x| x.via == Some(LimitVia::Rollout)));
    let s = statusline_settings(Path::new("/opt/seqd"), "acc_claude", None);
    let v: serde_json::Value = serde_json::from_str(&s).unwrap();
    let q = if cfg!(windows) { '"' } else { '\'' };
    assert_eq!(
        v["statusLine"]["command"],
        format!("{q}/opt/seqd{q} statusline --account {q}acc_claude{q}").as_str()
    );
}

#[test]
fn claude_weekly_windows_carry_a_model_note() {
    let u = Usage::memory(UTC()).unwrap();
    let now = ms("2026-10-21T16:00:00Z");
    // Statusline keys from claude 2.1.296: seven_day (all models) and seven_day_opus side by side.
    u.ingest_claude_live(
        r#"{"rate_limits":{"five_hour":{"used_percentage":10,"resets_at":1792630000},"seven_day":{"used_percentage":40,"resets_at":1793000000},"seven_day_opus":{"used_percentage":75,"resets_at":1793000000}}}"#,
        "acc_claude",
        now,
    )
    .unwrap();
    let l = u.limits(Some("acc_claude"), now).unwrap();
    let get = |n: Option<LimitNote>| l.iter().find(|x| x.note == n).unwrap();
    assert_eq!(
        l.len(),
        3,
        "opus-only weekly does not replace the all-models one"
    );
    assert_eq!(
        (get(None).window, get(None).used_pct),
        (WindowKind::FiveHour, 10.0)
    );
    assert_eq!(
        (
            get(Some(LimitNote::AllModels)).window,
            get(Some(LimitNote::AllModels)).used_pct
        ),
        (WindowKind::Weekly, 40.0)
    );
    assert_eq!(get(Some(LimitNote::OpusOnly)).used_pct, 75.0);
    assert_eq!(
        serde_json::to_value(get(Some(LimitNote::OpusOnly))).unwrap()["note"],
        "opus_only"
    );
    assert!(serde_json::to_value(get(None)).unwrap()["note"].is_null());
    // rate_limit_event rateLimitType names map the same way.
    let ev = u
        .ingest_claude_live(
            r#"{"type":"rate_limit_event","rate_limit_info":{"status":"rejected","rateLimitType":"seven_day_sonnet","resetsAt":1793000000}}"#,
            "acc_claude",
            now + 1,
        )
        .unwrap();
    assert_eq!(
        (ev[0].window, ev[0].note, ev[0].used_pct),
        (WindowKind::Weekly, Some(LimitNote::SonnetOnly), 100.0)
    );
    assert_eq!(
        u.limit_hits(None, now + 2).unwrap()[0].note,
        Some(LimitNote::SonnetOnly)
    );
    // Unknown window types (overage) are not mislabeled.
    assert!(u
        .ingest_claude_live(r#"{"type":"rate_limit_event","rate_limit_info":{"status":"rejected","rateLimitType":"overage"}}"#, "acc_claude", now)
        .unwrap()
        .is_empty());
    // Codex windows have no note.
    u.scan(&LogRoot::codex("acc_codex", &fixtures().join("codex")))
        .unwrap();
    assert!(u
        .limits(Some("acc_codex"), now)
        .unwrap()
        .iter()
        .all(|x| x.note.is_none()));
}

#[test]
fn v3_limit_table_gains_note_in_its_key() {
    let d = tmp("note-migrate");
    let db = d.join("usage.db");
    let old = Connection::open(&db).unwrap();
    old.execute_batch(
        "CREATE TABLE limit_snapshots(provider TEXT NOT NULL, account_id TEXT NOT NULL, window_kind TEXT NOT NULL, used_pct REAL NOT NULL, resets_at INTEGER, source TEXT NOT NULL, observed_at INTEGER NOT NULL, via TEXT, PRIMARY KEY(provider, account_id, window_kind, observed_at));
         INSERT INTO limit_snapshots VALUES('codex','a','weekly',5.0,NULL,'server',7,'rollout');",
    )
    .unwrap();
    drop(old);
    let u = Usage::open(&db, UTC()).unwrap();
    let l = u.limits(None, 10).unwrap();
    assert_eq!(
        (l.len(), l[0].note, l[0].via),
        (1, None, Some(LimitVia::Rollout))
    );
}

fn jsonl_under(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            jsonl_under(&p, out);
        } else if p.extension().is_some_and(|x| x == "jsonl") {
            out.push(p);
        }
    }
}

/// Every model named by a Claude message or a Codex turn context in the usage fixtures.
fn fixture_models() -> std::collections::BTreeSet<String> {
    let mut files = vec![];
    jsonl_under(&fixtures(), &mut files);
    let mut set = std::collections::BTreeSet::new();
    for f in files {
        for l in std::fs::read_to_string(f).unwrap().lines() {
            let Ok(v) = serde_json::from_str::<serde_json::Value>(l) else {
                continue;
            };
            for ptr in ["/message/model", "/payload/model"] {
                if let Some(m) = v.pointer(ptr).and_then(|m| m.as_str()) {
                    set.insert(m.to_string());
                }
            }
        }
    }
    set
}

fn expected_prices() -> serde_json::Map<String, serde_json::Value> {
    let t = std::fs::read_to_string(fixtures().join("pricing-expected.json")).unwrap();
    let mut m: serde_json::Map<_, _> = serde_json::from_str(&t).unwrap();
    m.remove("_comment");
    m
}

#[test]
fn every_fixture_model_prices_to_the_documented_value() {
    let models = fixture_models();
    let expected = expected_prices();
    assert!(
        models.len() >= 4,
        "positive control: the scan found the fixture models, got {models:?}"
    );
    for m in &models {
        let want = expected
            .get(m)
            .unwrap_or_else(|| panic!("fixture model {m} has no documented price"));
        let got = pricing::price(m);
        if want.is_null() {
            assert!(got.is_none(), "{m} must stay unpriced");
            continue;
        }
        let got = got.unwrap_or_else(|| panic!("{m} is unpriced"));
        let f = |k: &str| want[k].as_f64().unwrap();
        assert_eq!(
            (got.input, got.output, got.cache_write, got.cache_read),
            (f("input"), f("output"), f("cache_write"), f("cache_read")),
            "{m}"
        );
        match want.get("tier") {
            None => assert!(got.tier.is_none(), "{m} has no tier"),
            Some(t) => {
                let tier = got.tier.unwrap_or_else(|| panic!("{m} lost its tier"));
                let g = |k: &str| t[k].as_f64().unwrap();
                assert_eq!(tier.above_tokens, t["above_tokens"].as_u64().unwrap());
                assert_eq!(
                    (tier.rates.input, tier.rates.output),
                    (g("input"), g("output")),
                    "{m}"
                );
                assert_eq!(
                    (tier.rates.cache_write, tier.rates.cache_read),
                    (g("cache_write"), g("cache_read")),
                    "{m}"
                );
            }
        }
    }
    for k in expected.keys() {
        assert!(models.contains(k), "documented model {k} is in no fixture");
    }
    assert_eq!(
        pricing::cost("claude-opus-4-6", 1_000_000, 0, 0, 0),
        Some(5.0),
        "negative control: a wrong table would not equal this"
    );
}

#[test]
fn long_prompts_use_the_tier_and_speed_uses_multipliers() {
    use pricing::{cost, cost_at, Speed};
    let m = "claude-sonnet-4-5";
    assert!(close(
        cost(m, 200_000, 1_000_000, 0, 0).unwrap(),
        0.6 + 15.0
    ));
    assert!(
        close(cost(m, 200_001, 1_000_000, 0, 0).unwrap(), 1.200006 + 22.5),
        "whole request moves to the tier above 200k"
    );
    assert!(
        close(
            cost(m, 100_000, 0, 50_000, 60_000).unwrap(),
            6.0 * 0.1 + 7.5 * 0.05 + 0.6 * 0.06
        ),
        "cache tokens count toward the prompt: 210k is over the line"
    );
    assert_eq!(
        cost_at("gpt-5", 1_000_000, 0, 0, 0, Speed::Flex),
        Some(0.625)
    );
    assert_eq!(cost_at("gpt-5", 1_000_000, 0, 0, 0, Speed::Fast), Some(2.5));
    assert_eq!(
        cost_at("gpt-5", 1_000_000, 0, 0, 0, Speed::Standard),
        Some(1.25)
    );
    assert_eq!(
        cost_at("gpt-5-codex", 1_000_000, 0, 0, 0, Speed::Fast),
        None,
        "no known fast multiplier means unpriced, not standard"
    );
}

#[test]
fn pricing_json_is_the_generated_snapshot() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let input = std::fs::read_to_string(dir.join("data/litellm-snapshot.json")).unwrap();
    let v: serde_json::Value = serde_json::from_str(&input).unwrap();
    let generated = pricing::refresh::generate(&v, &pricing::snapshot().snapshot).unwrap();
    let checked_in = std::fs::read_to_string(dir.join("src/pricing.json")).unwrap();
    assert_eq!(
        generated.replace("\r\n", "\n"),
        checked_in.replace("\r\n", "\n"),
        "regenerate with: cargo run -p seq-usage --bin pricing-refresh -- crates/seq-usage/data/litellm-snapshot.json <date>"
    );
    let names: Vec<_> = pricing::snapshot().models.keys().collect();
    for skipped in ["gpt-4o", "text-embedding-3-small", "sample_spec"] {
        assert!(!names.iter().any(|k| *k == skipped), "{skipped} is skipped");
    }
    assert!(
        !names.iter().any(|k| k.contains('/')),
        "provider-prefixed duplicates are skipped"
    );
    assert!(pricing::refresh::generate(&serde_json::json!({}), "x").is_err());
}

fn claude_log_line(msg: &str, session: &str, ts: &str) -> String {
    format!(
        r#"{{"type":"assistant","timestamp":"{ts}","sessionId":"{session}","requestId":"req_{msg}","message":{{"id":"{msg}","model":"claude-sonnet-4-5","usage":{{"input_tokens":100,"output_tokens":50}}}}}}"#
    )
}

fn run_usage(session: &str, ts: i64, request_id: Option<&str>) -> RunUsage {
    RunUsage {
        provider: "claude".into(),
        account_id: "acc_claude".into(),
        session_id: session.into(),
        project: "p".into(),
        model: "claude-sonnet-4-5".into(),
        ts,
        input: 100,
        output: 50,
        cache_write: 0,
        cache_read: 0,
        reasoning: 0,
        request_id: request_id.map(String::from),
        task_class: RunClass::Unknown,
    }
}

/// Writes one Claude log file with the given lines and scans it into `u`.
fn scan_claude_log(u: &Usage, tag: &str, lines: &[String]) -> usize {
    let dir = tmp(tag);
    let proj = dir.join("projects").join("-p");
    std::fs::create_dir_all(&proj).unwrap();
    std::fs::write(proj.join("s.jsonl"), lines.join("\n") + "\n").unwrap();
    u.scan(&LogRoot::claude("acc_claude", &dir)).unwrap()
}

fn tokens_by_source(u: &Usage) -> Vec<(Source, u64)> {
    u.events(0, None)
        .unwrap()
        .iter()
        .map(|e| (e.source, e.tokens()))
        .collect()
}

#[test]
fn a_run_rows_cache_writes_are_counted_and_priced() {
    // A run's cache writes were stored as 0 and left out of its cost.
    let u = Usage::memory(UTC()).unwrap();
    let ts = ms("2026-10-21T12:00:00Z");
    let mut r = run_usage("s-cw", ts, Some("msg_cw"));
    r.cache_write = 40_000;
    let e = r.clone().into_event();
    assert_eq!(e.cache_write, 40_000);
    assert_eq!(e.tokens(), 150 + 40_000);
    // Sonnet 4.5: 100 input at $3, 50 output at $15, 40,000 cache writes at $3.75 per million.
    assert!(close(
        e.cost_usd.unwrap(),
        (100.0 * 3.0 + 50.0 * 15.0 + 40_000.0 * 3.75) / 1e6
    ));
    assert_eq!(e.cost_source, CostSource::Estimate);
    assert!(u.insert_run(r).unwrap());
    assert_eq!(tokens_by_source(&u), vec![(Source::Run, 40_150)]);
}

#[test]
fn run_row_first_then_log_row_counts_the_request_once() {
    let u = Usage::memory(UTC()).unwrap();
    let ts = ms("2026-10-21T12:00:00Z");
    assert!(u.insert_run(run_usage("s1", ts, Some("msg_1"))).unwrap());
    let added = scan_claude_log(
        &u,
        "run-then-log",
        &[claude_log_line("msg_1", "s1", "2026-10-21T12:00:03Z")],
    );
    assert_eq!(added, 0, "log row for the same request is not added");
    assert_eq!(tokens_by_source(&u), vec![(Source::Run, 150)]);
    let day: u64 = u
        .series(1, ts, None)
        .unwrap()
        .iter()
        .map(|p| p.tokens)
        .sum();
    assert_eq!(day, 150, "daily rollup counts it once");
}

#[test]
fn log_row_first_then_run_row_counts_the_request_once() {
    let u = Usage::memory(UTC()).unwrap();
    let ts = ms("2026-10-21T12:00:00Z");
    let added = scan_claude_log(
        &u,
        "log-then-run",
        &[claude_log_line("msg_1", "s1", "2026-10-21T12:00:00Z")],
    );
    assert_eq!(added, 1);
    assert!(
        !u.insert_run(run_usage("s1", ts + 20 * 60_000, Some("msg_1")))
            .unwrap(),
        "same message id wins over any timestamp gap"
    );
    assert_eq!(tokens_by_source(&u), vec![(Source::Log, 150)]);
    let day: u64 = u
        .series(1, ts, None)
        .unwrap()
        .iter()
        .map(|p| p.tokens)
        .sum();
    assert_eq!(day, 150);
}

#[test]
fn partial_call_evidence_keeps_the_whole_turn() {
    let run = run_usage("s", ms("2026-10-21T12:00:00Z"), None);
    for counts in [[100, 49, 0, 0, 0], [100, 50, 0, 0, 1], [99, 51, 0, 0, 0]] {
        let u = Usage::memory(UTC()).unwrap();
        u.insert_turn(run.clone(), &[("one".into(), counts)].into())
            .unwrap();
        assert_eq!(u.events(0, None).unwrap(), [run.clone().into_event()]);
    }
}

#[test]
fn nearby_distinct_messages_keep_their_usage_and_class() {
    let ts = ms("2026-10-21T12:00:00Z");
    for log_first in [false, true] {
        for id in [Some("other"), None] {
            let u = Usage::memory(UTC()).unwrap();
            let mut run = run_usage("s", ts, id);
            run.task_class = RunClass::Bot;
            if id.is_none() {
                run.cache_read = 20;
            }
            let log = sources::claude_line(
                &claude_log_line("one", "s", "2026-10-21T12:00:01Z"),
                "acc_claude",
                "p",
            )
            .unwrap();
            if log_first {
                assert!(u.insert(&log).unwrap());
            }
            assert!(u.insert_run(run).unwrap());
            if !log_first {
                assert!(u.insert(&log).unwrap());
            }
            let rows = u.events(0, None).unwrap();
            assert_eq!(rows.len(), 2);
            assert_eq!(rows[0].task_class, RunClass::Bot);
            assert_eq!(rows[1].task_class, RunClass::Unknown);
        }
    }
}

#[test]
fn without_a_request_id_session_and_timestamp_window_decide_in_both_orders() {
    let ts = ms("2026-10-21T12:00:00Z");
    // run first, log inside the window
    let u = Usage::memory(UTC()).unwrap();
    assert!(u.insert_run(run_usage("s1", ts, None)).unwrap());
    let log = |msg: &str, session: &str, t: &str| claude_log_line(msg, session, t);
    assert_eq!(
        scan_claude_log(&u, "win-a", &[log("m_a", "s1", "2026-10-21T12:00:05Z")]),
        0
    );
    assert_eq!(u.events(0, None).unwrap().len(), 1);
    // log first, run inside the window
    let u = Usage::memory(UTC()).unwrap();
    scan_claude_log(&u, "win-b", &[log("m_b", "s1", "2026-10-21T12:00:00Z")]);
    assert!(!u.insert_run(run_usage("s1", ts + 9_000, None)).unwrap());
    assert_eq!(u.events(0, None).unwrap().len(), 1);
    // negative controls: other session, and outside the window, both count
    let u = Usage::memory(UTC()).unwrap();
    scan_claude_log(&u, "win-c", &[log("m_c", "s1", "2026-10-21T12:00:00Z")]);
    assert!(u.insert_run(run_usage("s2", ts, None)).unwrap());
    assert!(u
        .insert_run(run_usage("s1", ts + RUN_LOG_WINDOW_MS + 1, None))
        .unwrap());
    let srcs: Vec<Source> = u
        .events(0, None)
        .unwrap()
        .iter()
        .map(|e| e.source)
        .collect();
    assert_eq!(srcs.iter().filter(|s| **s == Source::Run).count(), 2);
    assert_eq!(srcs.iter().filter(|s| **s == Source::Log).count(), 1);
}

#[test]
fn the_same_run_event_twice_is_one_row_and_other_accounts_do_not_collide() {
    let u = Usage::memory(UTC()).unwrap();
    let ts = ms("2026-10-21T12:00:00Z");
    assert!(u.insert_run(run_usage("s1", ts, Some("msg_1"))).unwrap());
    assert!(!u.insert_run(run_usage("s1", ts, Some("msg_1"))).unwrap());
    let mut other = run_usage("s1", ts, Some("msg_1"));
    other.account_id = "acc_other".into();
    other.provider = "codex".into();
    assert!(u.insert_run(other).unwrap());
    assert_eq!(u.events(0, None).unwrap().len(), 2);
}

#[test]
fn a_snapshot_past_its_reset_reads_as_zero_percent_estimate() {
    let u = Usage::memory(UTC()).unwrap();
    let observed = ms("2026-10-21T10:00:00Z");
    let resets = ms("2026-10-21T15:00:00Z");
    u.insert_limit(&LimitSnapshot {
        provider: "codex".into(),
        account_id: "acc_codex".into(),
        window: WindowKind::FiveHour,
        used_pct: 83.0,
        resets_at: Some(resets),
        source: Source::Server,
        observed_at: observed,
        freshness: Freshness::Unknown,
        via: Some(LimitVia::Rollout),
        note: None,
        scope: None,
    })
    .unwrap();
    let before = u.limits(None, resets - 1).unwrap();
    assert_eq!(
        (before[0].used_pct, before[0].source),
        (83.0, Source::Server),
        "negative control: not reset yet"
    );
    for now in [resets, resets + 1, resets + 6 * HOUR] {
        let l = u.limits(None, now).unwrap();
        assert_eq!((l[0].used_pct, l[0].source), (0.0, Source::Estimate));
        let periods = (now - resets).div_euclid(5 * HOUR) + 1;
        assert_eq!(l[0].resets_at, Some(resets + periods * 5 * HOUR));
        assert_eq!(l[0].observed_at, observed);
        assert_eq!(l[0].freshness, Freshness::Stale);
        assert!(u.limit_hits(None, now).unwrap().is_empty());
    }
    assert_eq!(
        u.summary(7, resets + 1, None).unwrap().limits[0].used_pct,
        0.0
    );
    // A snapshot with no reset time is never expired.
    u.insert_limit(&LimitSnapshot {
        provider: "codex".into(),
        account_id: "acc_noreset".into(),
        window: WindowKind::Weekly,
        used_pct: 12.0,
        resets_at: None,
        source: Source::Log,
        observed_at: observed,
        freshness: Freshness::Unknown,
        via: Some(LimitVia::Log),
        note: None,
        scope: None,
    })
    .unwrap();
    let l = u.limits(Some("acc_noreset"), resets + HOUR).unwrap();
    assert_eq!((l[0].used_pct, l[0].source), (12.0, Source::Log));
    assert_eq!(l[0].resets_at, None);

    let weekly = LimitSnapshot {
        provider: "claude".into(),
        account_id: "acc_weekly".into(),
        window: WindowKind::Weekly,
        used_pct: 91.0,
        resets_at: Some(resets),
        source: Source::Server,
        observed_at: observed,
        freshness: Freshness::Unknown,
        via: None,
        note: None,
        scope: None,
    };
    u.insert_limit(&weekly).unwrap();
    let now = resets + 8 * 24 * HOUR;
    let l = u.limits(Some("acc_weekly"), now).unwrap();
    assert_eq!((l[0].used_pct, l[0].source), (0.0, Source::Estimate));
    assert_eq!(l[0].resets_at, Some(resets + 2 * 7 * 24 * HOUR));

    let mut invalid = weekly;
    invalid.account_id = "acc_invalid_reset".into();
    invalid.window = WindowKind::FiveHour;
    invalid.resets_at = Some(0);
    u.insert_limit(&invalid).unwrap();
    let now = resets + 2 * HOUR;
    let l = u.limits(Some("acc_invalid_reset"), now).unwrap();
    assert_eq!(l[0].resets_at, Some(now + 5 * HOUR));
}

/// A free Codex plan reports one 30-day window (`window_minutes` 43200, real rollout of Nov 22 2026). It is a
/// month, not five hours: six hours later it is still used, and it lapses only at its own reset.
#[test]
fn a_codex_monthly_window_is_a_month_not_five_hours() {
    let u = Usage::memory(UTC()).unwrap();
    let now = ms("2026-11-22T08:00:00Z");
    let reset = now / 1000 + 20 * 86400;
    let body = format!(
        r#"{{"rateLimits":{{"primary":{{"usedPercent":32,"windowDurationMins":43200,"resetsAt":{reset}}}}}}}"#
    );
    assert_eq!(
        u.ingest_codex_live(&body, "acc_free", now).unwrap().len(),
        1
    );
    let later = u.limits(Some("acc_free"), now + 6 * HOUR).unwrap();
    assert_eq!(later.len(), 1, "{later:?}");
    assert_eq!(later[0].window, WindowKind::Monthly);
    assert_eq!(
        later[0].used_pct, 32.0,
        "six hours on, the month is still used"
    );
    // The rollout's own line names the same window.
    let line = format!(
        r#"{{"timestamp":"2026-11-22T08:00:00Z","type":"event_msg","payload":{{"type":"token_count","info":null,"rate_limits":{{"primary":{{"used_percent":32.0,"window_minutes":43200,"resets_at":{reset}}},"secondary":null}}}}}}"#
    );
    let mut st = seq_usage::sources::CodexState::default();
    let kinds: Vec<WindowKind> = seq_usage::sources::codex_line(&line, &mut st, "acc_free")
        .into_iter()
        .filter_map(|o| match o {
            seq_usage::sources::CodexOut::Limit(l) => Some(l.window),
            _ => None,
        })
        .collect();
    assert_eq!(kinds, [WindowKind::Monthly]);
    // With no reset given, a month-long window is trusted for a month, not five hours.
    let bare = r#"{"rateLimits":{"primary":{"usedPercent":40,"windowDurationMins":43200}}}"#;
    u.ingest_codex_live(bare, "acc_bare", now).unwrap();
    assert_eq!(
        u.limits(Some("acc_bare"), now + 6 * HOUR).unwrap()[0].used_pct,
        40.0
    );
}

#[test]
fn codex_app_server_rate_limits_store_as_server_snapshots() {
    let u = Usage::memory(UTC()).unwrap();
    let now = ms("2026-10-21T12:00:00Z");
    let reset5 = now / 1000 + 3 * 3600;
    let reset7 = now / 1000 + 5 * 86400;
    let body = format!(
        r#"{{"rateLimits":{{"primary":{{"usedPercent":15,"windowDurationMins":300,"resetsAt":{reset5}}},"secondary":{{"usedPercent":41.5,"windowDurationMins":10080,"resetsAt":{reset7}}}}}}}"#
    );
    let stored = u.ingest_codex_live(&body, "acc_codex", now).unwrap();
    assert_eq!(stored.len(), 2);
    let l = u.limits(Some("acc_codex"), now + 1000).unwrap();
    let five = l.iter().find(|l| l.window == WindowKind::FiveHour).unwrap();
    let week = l.iter().find(|l| l.window == WindowKind::Weekly).unwrap();
    assert_eq!((five.used_pct, week.used_pct), (15.0, 41.5));
    assert_eq!(five.resets_at, Some(reset5 * 1000));
    assert_eq!(
        (five.source, five.via, five.freshness),
        (Source::Server, Some(LimitVia::AppServer), Freshness::Live)
    );
    // Newer notification replaces the older value of the same window.
    let upd = r#"{"rateLimits":{"primary":{"usedPercent":60,"windowDurationMins":300}}}"#;
    u.ingest_codex_live(upd, "acc_codex", now + 5000).unwrap();
    let l = u.limits(Some("acc_codex"), now + 6000).unwrap();
    let five = l.iter().find(|l| l.window == WindowKind::FiveHour).unwrap();
    assert_eq!((five.used_pct, five.resets_at), (60.0, None));
    // Negative controls: other JSON and a Claude event are not Codex limits.
    for junk in [
        "not json",
        "{}",
        r#"{"rateLimits":null}"#,
        r#"{"type":"rate_limit_event","rate_limit_info":{"status":"allowed"}}"#,
    ] {
        assert!(u
            .ingest_codex_live(junk, "acc_codex", now)
            .unwrap()
            .is_empty());
    }
    // The shared live sink routes the payload to the right ingester.
    let shared = std::sync::Arc::new(std::sync::Mutex::new(Usage::memory(UTC()).unwrap()));
    let lent = shared.clone();
    (live_sink(move |f| f(&lent.lock().unwrap()), "acc_codex"))(&body);
    assert_eq!(
        shared.lock().unwrap().limits(None, i64::MAX).unwrap().len(),
        2
    );
}

/// Owner state, Oct 22 2026: the Claude Pro card showed "Weekly" three times and "Session" once at 100 %
/// while real use was 0 %. Cause: any log line whose text contained "limit reached" (user messages,
/// assistant prose, sub-agent hand-back reports) became a 100 % window with no reset. Only the CLI's
/// own error line (`isApiErrorMessage`, synthetic assistant message) may produce a log-derived limit.
#[test]
fn chat_text_that_mentions_a_limit_is_not_a_limit() {
    let u = Usage::memory(UTC()).unwrap();
    u.scan(&LogRoot::claude(
        "acc_claude",
        &fixtures().join("claude-chatter"),
    ))
    .unwrap();
    let now = ms("2026-10-21T15:20:00Z");
    assert!(u.limits(Some("acc_claude"), now).unwrap().is_empty());
    assert!(u.limit_hits(None, now).unwrap().is_empty());
    // The same texts from a real error line still count.
    let line = r#"{"type":"assistant","timestamp":"2026-10-21T15:10:00.000Z","isApiErrorMessage":true,"message":{"model":"<synthetic>","role":"assistant","content":[{"type":"text","text":"Claude AI usage limit reached|1792612800"}]}}"#;
    assert_eq!(
        seq_usage::sources::claude_limit_line(line, "acc_claude").len(),
        1
    );
    let prose = line.replace(r#""isApiErrorMessage":true,"#, "");
    assert!(seq_usage::sources::claude_limit_line(&prose, "acc_claude").is_empty());
    let user = line
        .replace(r#""type":"assistant""#, r#""type":"user""#)
        .replace(r#""role":"assistant""#, r#""role":"user""#);
    assert!(seq_usage::sources::claude_limit_line(&user, "acc_claude").is_empty());
}

/// An error line without a parsable reset is not a reading at all (nothing says when it ends). A row that
/// an older build stored without one still expires one window length after it was observed.
#[test]
fn limit_error_without_a_reset_is_dropped_and_old_rows_expire() {
    let u = Usage::memory(UTC()).unwrap();
    let line = r#"{"type":"assistant","timestamp":"2026-10-21T10:00:00.000Z","isApiErrorMessage":true,"message":{"model":"<synthetic>","role":"assistant","content":[{"type":"text","text":"5-hour limit reached"}]}}"#;
    assert!(seq_usage::sources::claude_limit_line(line, "acc_claude").is_empty());
    let with = line.replace("5-hour limit reached", "5-hour limit reached|1792612800");
    assert_eq!(
        seq_usage::sources::claude_limit_line(&with, "acc_claude").len(),
        1
    );
    // Defense for stored rows without a reset.
    let mut l = seq_usage::sources::claude_limit_line(&with, "acc_claude").remove(0);
    l.resets_at = None;
    l.observed_at = ms("2026-10-21T10:00:00Z");
    u.insert_limit(&l).unwrap();
    let soon = ms("2026-10-21T11:00:00Z");
    assert_eq!(u.limits(None, soon).unwrap()[0].used_pct, 100.0);
    let later = ms("2026-10-21T16:00:00Z");
    let r = u.limits(None, later).unwrap();
    assert_eq!((r[0].used_pct, r[0].source), (0.0, Source::Estimate));
    assert!(u.limit_hits(None, later).unwrap().is_empty());
}

#[test]
fn old_database_loses_the_reset_less_log_windows_once() {
    let dir = tmp("purge-log-limits");
    let db = dir.join("usage.db");
    {
        let c = Connection::open(&db).unwrap();
        c.execute_batch(
            "CREATE TABLE limit_snapshots(provider TEXT NOT NULL, account_id TEXT NOT NULL, window_kind TEXT NOT NULL,
               used_pct REAL NOT NULL, resets_at INTEGER, source TEXT NOT NULL, observed_at INTEGER NOT NULL,
               via TEXT, note TEXT NOT NULL DEFAULT '', PRIMARY KEY(provider, account_id, window_kind, note, observed_at));
             INSERT INTO limit_snapshots VALUES('claude','a','weekly',100,NULL,'log',1792600000000,'log','all_models');
             INSERT INTO limit_snapshots VALUES('claude','a','five_hour',100,1792612800000,'log',1792600000000,'log','');",
        )
        .unwrap();
    }
    let now = ms("2026-10-21T15:20:00Z");
    let u = Usage::open(&db, UTC()).unwrap();
    let l = u.limits(None, now).unwrap();
    assert_eq!(l.len(), 1);
    assert_eq!(l[0].window, WindowKind::FiveHour);
    // Once only: a reset-less error line recorded afterwards survives the next open.
    u.insert_limit(&LimitSnapshot {
        provider: "claude".into(),
        account_id: "a".into(),
        window: WindowKind::Weekly,
        used_pct: 100.0,
        resets_at: None,
        source: Source::Log,
        observed_at: now,
        freshness: Freshness::Unknown,
        via: Some(LimitVia::Log),
        note: None,
        scope: None,
    })
    .unwrap();
    drop(u);
    let u = Usage::open(&db, UTC()).unwrap();
    assert_eq!(u.limits(None, now).unwrap().len(), 2);
}

/// Owner state, Oct 22 2026: 1.7 GB of Claude logs, first scan still running after ten minutes. Every
/// inserted row ran the cross-feed duplicate check, which scanned the whole table (quadratic).
#[test]
fn cross_feed_duplicate_check_uses_an_index() {
    let u = Usage::memory(UTC()).unwrap();
    let plan = u.explain_other_feed().unwrap().join(" | ");
    assert!(
        !plan.contains("SCAN usage_events") && plan.contains("USING INDEX"),
        "the duplicate check must not scan usage_events: {plan}"
    );
    // Using the session index is not enough: the time filter must be part of the seek (a range on ts), or every
    // insert walks all earlier rows of its session.
    assert!(
        plan.contains("usage_events_session (session_id=? AND ts>? AND ts<?)"),
        "the session branch must seek by time: {plan}"
    );
    // The same holds for a database created by an older build (no indexes yet).
    let d = tmp("old-index");
    let db = d.join("usage.db");
    {
        let c = Connection::open(&db).unwrap();
        c.execute_batch(
            "CREATE TABLE usage_events(id INTEGER PRIMARY KEY, provider TEXT NOT NULL, account_id TEXT NOT NULL, session_id TEXT, project TEXT, model TEXT NOT NULL, ts INTEGER NOT NULL, day TEXT NOT NULL, input INTEGER NOT NULL, output INTEGER NOT NULL, cache_write INTEGER NOT NULL, cache_read INTEGER NOT NULL, reasoning INTEGER NOT NULL, cost_usd REAL, cost_source TEXT NOT NULL, dedupe_key TEXT NOT NULL UNIQUE);",
        )
        .unwrap();
    }
    let plan = Usage::open(&db, UTC())
        .unwrap()
        .explain_other_feed()
        .unwrap()
        .join(" | ");
    assert!(!plan.contains("SCAN usage_events"), "{plan}");
    assert!(
        plan.contains("usage_events_session (session_id=? AND ts>? AND ts<?)"),
        "{plan}"
    );
}

#[cfg(unix)]
#[test]
fn tail_ingests_appends_through_a_symlinked_root() {
    let root = tmp("symlink-tail");
    let real = root.join("real");
    let link = root.join("link");
    let f = real.join("projects/p/s.jsonl");
    std::fs::create_dir_all(f.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(&real, &link).unwrap();
    std::fs::write(&f, format!("{}\n", line("1", "2026-10-21T10:00:00Z"))).unwrap();
    let db = root.join("usage.db");
    let dbp = db.clone();
    let (stop_tx, stop_rx) = std::sync::mpsc::channel();
    let (got_tx, got_rx) = std::sync::mpsc::channel();
    let r = LogRoot::claude("a", &link);
    let h = std::thread::spawn(move || {
        let u = Usage::open(&dbp, jiff::tz::TimeZone::UTC).unwrap();
        watch::tail(&u, &[r], stop_rx, |n| got_tx.send(n).unwrap()).unwrap();
    });
    assert_eq!(
        got_rx
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap(),
        1
    );
    let mut a = std::fs::OpenOptions::new().append(true).open(&f).unwrap();
    writeln!(a, "{}", line("2", "2026-10-21T10:02:00Z")).unwrap();
    drop(a);
    assert_eq!(
        got_rx
            .recv_timeout(std::time::Duration::from_secs(3))
            .unwrap(),
        1
    );
    assert!(got_rx
        .recv_timeout(std::time::Duration::from_millis(500))
        .is_err());
    stop_tx.send(()).unwrap();
    h.join().unwrap();
    let u = Usage::open(&db, jiff::tz::TimeZone::UTC).unwrap();
    assert_eq!(u.events(0, None).unwrap().len(), 2);
}

/// Home and the spend cap read today and the month to date in local days; a model with no price is kept out of both sums
/// and counted as unpriced tokens, never $0.
#[test]
fn spend_sums_today_and_the_month_in_local_days_and_keeps_unpriced_tokens_apart() {
    let u = Usage::memory(jiff::tz::TimeZone::get("America/New_York").unwrap()).unwrap();
    let ev = |key: &str, ts: &str, model: &str, cost: Option<f64>| UsageEvent {
        provider: "claude".into(),
        account_id: "acc".into(),
        session_id: "s".into(),
        project: "p".into(),
        model: model.into(),
        ts: ms(ts),
        input: 100,
        output: 50,
        cache_write: 0,
        cache_read: 0,
        reasoning: 0,
        cost_usd: cost,
        cost_source: if cost.is_some() {
            CostSource::Log
        } else {
            CostSource::Unpriced
        },
        dedupe_key: key.into(),
        sidechain: false,
        agent_id: String::new(),
        source: Source::Log,
        request_id: String::new(),
        task_class: RunClass::Unknown,
    };
    for e in [
        ev(
            "today",
            "2026-11-05T15:00:00Z",
            "claude-sonnet-4-5",
            Some(2.0),
        ),
        // 03:00 UTC on Nov 5 is still Nov 4 in New York: this month, not today.
        ev(
            "yesterday",
            "2026-11-05T03:00:00Z",
            "claude-sonnet-4-5",
            Some(1.5),
        ),
        ev(
            "last-month",
            "2026-10-31T12:00:00Z",
            "claude-sonnet-4-5",
            Some(9.0),
        ),
        ev("unpriced", "2026-11-05T14:00:00Z", "no-such-model-x", None),
    ] {
        assert!(u.insert(&e).unwrap());
    }
    let s = u.spend(ms("2026-11-05T16:00:00Z")).unwrap();
    assert!(close(s.today_usd, 2.0), "{s:?}");
    assert!(close(s.month_usd, 3.5), "{s:?}");
    assert_eq!(s.unpriced_tokens, 150);
}

/// #1042: a session stamped with its Pilot sums into that Pilot's month; rows of no Pilot and of another month
/// count only in the totals (an older database without the stamp table: the next test).
#[test]
fn spend_sums_each_pilots_month_from_its_stamped_sessions() {
    let u = Usage::memory(jiff::tz::TimeZone::UTC).unwrap();
    let now = ms("2026-11-05T16:00:00Z");
    let run = |s: &str, ts: &str| RunUsage {
        ts: ms(ts),
        ..run_usage(s, 0, None)
    };
    for r in [
        run("a1", "2026-11-05T10:00:00Z"),
        run("a1", "2026-11-04T10:00:00Z"),
        run("a2", "2026-10-30T10:00:00Z"),
        run("x", "2026-11-05T11:00:00Z"),
    ] {
        assert!(u.insert_run(r).unwrap());
    }
    assert!(
        u.spend(now).unwrap().pilots.is_empty(),
        "nothing stamped yet: old rows load as no Pilot's"
    );
    u.set_session_pilot("a1", "atlas").unwrap();
    u.set_session_pilot("a2", "atlas").unwrap();
    u.set_session_pilot("a1", "atlas").unwrap();
    let s = u.spend(now).unwrap();
    let one = s.month_usd / 3.0;
    assert_eq!(s.pilots.len(), 1, "{s:?}");
    assert!(
        close(s.pilots["atlas"], 2.0 * one),
        "this month's two rows of atlas, not October's: {s:?}"
    );
}

/// An old usage.db (no session_captains table) keeps every row: read-only still sums them as no Pilot's and writes
/// nothing; a normal open adds the table and keeps the rows; a later read-only open sees the stamp.
#[test]
fn review1200_an_old_usage_db_opens_read_only_and_migrates_keeping_its_rows() {
    let dir = tmp("rev1200-old");
    let db = dir.join("usage.db");
    let now = ms("2026-11-05T16:00:00Z");
    {
        let u = Usage::open(&db, UTC()).unwrap();
        for (s, ts) in [
            ("a1", "2026-11-05T10:00:00Z"),
            ("x", "2026-11-04T10:00:00Z"),
        ] {
            assert!(u
                .insert_run(RunUsage {
                    ts: ms(ts),
                    ..run_usage(s, 0, None)
                })
                .unwrap());
        }
    }
    {
        // Make it an old (pre-#1042) database: no stamp table, WAL checkpointed so no -wal is left.
        let c = Connection::open(&db).unwrap();
        c.execute_batch("DROP TABLE session_captains; PRAGMA wal_checkpoint(TRUNCATE);")
            .unwrap();
    }
    let rows_before: i64 = Connection::open(&db)
        .unwrap()
        .query_row("SELECT count(*) FROM usage_events", [], |r| r.get(0))
        .unwrap();
    assert_eq!(rows_before, 2);
    let ro = Usage::open_read_only(&db, UTC()).unwrap();
    let s = ro.spend(now).unwrap();
    assert!(s.month_usd > 0.0 && s.pilots.is_empty(), "{s:?}");
    drop(ro);
    let has = |c: &Connection| {
        c.prepare("SELECT 1 FROM sqlite_master WHERE type='table' AND name='session_captains'")
            .unwrap()
            .exists([])
            .unwrap()
    };
    assert!(
        !has(&Connection::open(&db).unwrap()),
        "a read-only open writes nothing"
    );
    let u = Usage::open(&db, UTC()).unwrap();
    assert!(
        has(&Connection::open(&db).unwrap()),
        "a normal open adds the table"
    );
    let rows_after: i64 = Connection::open(&db)
        .unwrap()
        .query_row("SELECT count(*) FROM usage_events", [], |r| r.get(0))
        .unwrap();
    assert_eq!(rows_after, rows_before, "every old row is kept");
    u.set_session_pilot("a1", "atlas").unwrap();
    let total = u.spend(now).unwrap().month_usd;
    drop(u);
    let s = Usage::open_read_only(&db, UTC())
        .unwrap()
        .spend(now)
        .unwrap();
    assert!(close(s.month_usd, total), "{s:?}");
    assert!(close(s.pilots["atlas"], total / 2.0), "{s:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A session belongs to one Pilot: re-stamping moves its whole spend, never counts it twice; a pilot's month uses the
/// same local-month boundary as the app-wide month (a row before local midnight on the 1st is in neither).
#[test]
fn review1200_one_session_is_one_pilots_and_the_month_is_the_app_months() {
    let tz = jiff::tz::TimeZone::get("America/New_York").unwrap();
    let u = Usage::memory(tz).unwrap();
    // 2026-11-01 00:00 New York is 04:00Z. 03:30Z is still October locally; 04:30Z is November.
    for (s, ts) in [("s", "2026-11-01T03:30:00Z"), ("s", "2026-11-01T04:30:00Z")] {
        assert!(u
            .insert_run(RunUsage {
                ts: ms(ts),
                ..run_usage(s, 0, None)
            })
            .unwrap());
    }
    u.set_session_pilot("s", "atlas").unwrap();
    u.set_session_pilot("s", "bea").unwrap();
    let s = u.spend(ms("2026-11-05T16:00:00Z")).unwrap();
    assert_eq!(s.pilots.len(), 1, "{s:?}");
    assert!(
        close(s.pilots["bea"], s.month_usd),
        "only November's row, on the last stamp: {s:?}"
    );
    let one = pricing::cost("claude-sonnet-4-5", 100, 50, 0, 0).unwrap();
    assert!(close(s.month_usd, one), "{s:?}");
}

/// The Captain -> Pilot rename keeps usage.db's storage names (`session_captains.captain`): a database an older build
/// stamped still reports each Pilot's spend, and a stamp the new build writes is read by an older one.
#[test]
fn stamps_an_older_build_wrote_still_count_for_their_pilot() {
    let dir = tmp("legacy-stamp");
    let db = dir.join("usage.db");
    let now = ms("2026-11-05T16:00:00Z");
    {
        let u = Usage::open(&db, UTC()).unwrap();
        assert!(u
            .insert_run(RunUsage {
                ts: ms("2026-11-05T10:00:00Z"),
                ..run_usage("a1", 0, None)
            })
            .unwrap());
    }
    // What an older build left: a row in the old-named table.
    Connection::open(&db)
        .unwrap()
        .execute(
            "INSERT INTO session_captains(session_id,captain) VALUES('a1','atlas')",
            [],
        )
        .unwrap();
    let u = Usage::open(&db, UTC()).unwrap();
    let s = u.spend(now).unwrap();
    assert!(close(s.pilots["atlas"], s.month_usd), "{s:?}");
    // A stamp written now lands in the same table under the same column.
    u.set_session_pilot("a1", "iris").unwrap();
    let who: String = Connection::open(&db)
        .unwrap()
        .query_row(
            "SELECT captain FROM session_captains WHERE session_id='a1'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(who, "iris");
}

/// A fresh machine has spent nothing: an empty usage.db's summary is +0 dollars, never -0 (an empty f64 sum is -0.0,
/// which the Usage page printed as "$-0").
#[test]
fn an_empty_usage_db_spent_plus_zero() {
    let u = Usage::memory(UTC()).unwrap();
    let s = u.summary(30, ms("2026-11-23T12:00:00Z"), None).unwrap();
    let spend = s.api_equivalent_usd.value;
    assert!(spend == 0.0 && spend.is_sign_positive(), "spend {spend:?}");
    assert_eq!(format!("${spend:.0}"), "$0");
}

/// Re-adding a default-home account after removing an earlier one leaves historical rows under the removed id while
/// `ingest_cursors` and `dedupe_key` prevent re-ingest. `claim_unowned` moves orphaned rows onto the active default-home
/// account without touching any other active account's rows.
#[test]
fn claim_unowned_moves_orphaned_and_default_rows_without_touching_active_accounts() {
    let u = Usage::memory(UTC()).unwrap();
    let ts = ms("2026-11-20T10:00:00Z");
    for (i, acct) in ["default", "acc_removed", "acc_work", "acc_new"]
        .into_iter()
        .enumerate()
    {
        assert!(u
            .insert_run(RunUsage {
                provider: "claude".into(),
                account_id: acct.into(),
                session_id: format!("s{i}"),
                project: "p".into(),
                model: "claude-opus-5-5".into(),
                ts: ts + i as i64 * 1000,
                input: 1000,
                output: 100,
                cache_write: 0,
                cache_read: 0,
                reasoning: 0,
                request_id: Some(format!("req-{i}")),
                task_class: RunClass::Unknown,
            })
            .unwrap());
    }
    let moved = u
        .claim_unowned("claude", &["acc_new", "acc_work"], "acc_new")
        .unwrap();
    assert_eq!(moved, 2, "default and acc_removed moved");
    assert_eq!(u.events(0, Some("acc_new")).unwrap().len(), 3);
    assert_eq!(
        u.events(0, Some("acc_work")).unwrap().len(),
        1,
        "other active account untouched"
    );
    assert!(u.events(0, Some("acc_removed")).unwrap().is_empty());
    let now = ms("2026-11-21T00:00:00Z");
    assert_eq!(
        u.summary(7, now, Some("acc_new")).unwrap().series[0].tokens,
        3300
    );
    assert_eq!(
        u.summary(7, now, Some("acc_work")).unwrap().series[0].tokens,
        1100
    );
}

/// Real Claude transcripts emit multiple lines per `(message.id, requestId)` while streaming: an early line carries
/// tiny `output_tokens` (e.g. 9) and the final line carries the real count (e.g. 569). Keeping the maximum counts
/// updates both `usage_events` and `daily_rollup` without double-counting the message or shrinking on a smaller replay.
#[test]
fn streaming_duplicate_with_higher_output_tokens_updates_event_and_rollup() {
    let dir = tmp("stream-grow");
    let proj = dir.join("projects/-work-app");
    std::fs::create_dir_all(&proj).unwrap();
    let line = |out: u64, ts: &str| {
        format!(
            r#"{{"type":"assistant","timestamp":"{ts}","sessionId":"s1","requestId":"req_1","message":{{"id":"msg_1","model":"claude-opus-5-5","usage":{{"input_tokens":1000,"output_tokens":{out},"cache_creation_input_tokens":2000,"cache_read_input_tokens":10000}}}}}}"#
        )
    };
    std::fs::write(
        proj.join("s1.jsonl"),
        format!(
            "{}\n{}\n{}\n",
            line(9, "2026-11-20T10:00:00Z"),
            line(569, "2026-11-20T10:00:04Z"),
            line(16, "2026-11-20T10:00:05Z"),
        ),
    )
    .unwrap();
    let u = Usage::memory(UTC()).unwrap();
    let r = LogRoot::claude("acc_1", &dir);
    assert_eq!(u.scan(&r).unwrap(), 1, "still one deduplicated message");
    let evs = u.events(0, Some("acc_1")).unwrap();
    assert_eq!(evs.len(), 1);
    assert_eq!(
        evs[0].output, 569,
        "final streaming output_tokens wins and never shrinks"
    );
    let expected_cost = pricing::cost("claude-opus-5-5", 1000, 569, 2000, 10000).unwrap();
    assert!(close(evs[0].cost_usd.unwrap(), expected_cost));
    let s = u
        .summary(7, ms("2026-11-21T00:00:00Z"), Some("acc_1"))
        .unwrap();
    assert_eq!(s.series.len(), 1);
    assert_eq!(
        s.series[0].tokens,
        1000 + 569 + 2000 + 10000,
        "daily_rollup tokens updated"
    );
    assert!(
        close(s.series[0].cost_usd, expected_cost),
        "daily_rollup cost updated"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Codex Desktop 0.167+ rollouts carry the model on `session_meta.base_instructions.provenance.model` without a
/// `turn_context` line; a later `turn_context` still overrides it.
#[test]
fn codex_session_meta_provenance_model_is_used_when_turn_context_is_absent() {
    let dir = tmp("codex-prov-model");
    let sess = dir.join("sessions/2026/11");
    std::fs::create_dir_all(&sess).unwrap();
    let lines = [
        r#"{"type":"session_meta","timestamp":"2026-11-20T10:00:00Z","payload":{"id":"cs1","cwd":"/work","base_instructions":{"provenance":{"model":"gpt-6.1-sol"}}}}"#,
        r#"{"type":"event_msg","timestamp":"2026-11-20T10:01:00Z","payload":{"type":"token_count","info":{"last_token_usage":{"input_tokens":5000,"cached_input_tokens":3000,"output_tokens":500},"total_token_usage":{"total_tokens":5500}}}}"#,
        r#"{"type":"turn_context","timestamp":"2026-11-20T10:02:00Z","payload":{"model":"gpt-6-sol"}}"#,
        r#"{"type":"event_msg","timestamp":"2026-11-20T10:03:00Z","payload":{"type":"token_count","info":{"last_token_usage":{"input_tokens":1000,"cached_input_tokens":0,"output_tokens":200},"total_token_usage":{"total_tokens":6700}}}}"#,
    ];
    std::fs::write(sess.join("rollout-1.jsonl"), lines.join("\n") + "\n").unwrap();
    let u = Usage::memory(UTC()).unwrap();
    assert_eq!(u.scan(&LogRoot::codex("acc_x", &dir)).unwrap(), 2);
    let evs = u.events(0, Some("acc_x")).unwrap();
    assert_eq!(evs[0].model, "gpt-6.1-sol");
    assert!(evs[0].cost_usd.is_some(), "priced instead of unknown");
    assert_eq!(evs[1].model, "gpt-6-sol", "turn_context still overrides");
    let _ = std::fs::remove_dir_all(&dir);
}

/// On Windows, 90 days with no Codex usage must not be reported when Codex was used. The Codex app moves a thread it archives
/// from `sessions/YYYY/MM/DD` into the flat `archived_sessions`, so a home read only under `sessions` lost every
/// archived thread. A fake Windows profile (`Users\owner\.codex`, CRLF lines as Windows tools write them): both folders
/// count, and a thread moved between two scans counts once.
#[test]
fn codex_counts_archived_threads_in_a_windows_profile() {
    let root = tmp("codex-archived-win");
    let home = root.join("Users").join("owner").join(".codex");
    let live = home.join("sessions").join("2026").join("11").join("20");
    let archived = home.join("archived_sessions");
    std::fs::create_dir_all(&live).unwrap();
    std::fs::create_dir_all(&archived).unwrap();
    let rollout = |id: &str, day: &str| {
        [
            format!(r#"{{"type":"session_meta","timestamp":"{day}T10:00:00Z","payload":{{"id":"{id}","cwd":"C:\\Users\\owner\\app"}}}}"#),
            format!(r#"{{"type":"turn_context","timestamp":"{day}T10:00:01Z","payload":{{"model":"gpt-5-codex"}}}}"#),
            format!(r#"{{"type":"event_msg","timestamp":"{day}T10:01:00Z","payload":{{"type":"token_count","info":{{"last_token_usage":{{"input_tokens":4000,"cached_input_tokens":1000,"output_tokens":300}},"total_token_usage":{{"total_tokens":4300}}}}}}}}"#),
        ]
        .join("\r\n")
            + "\r\n"
    };
    let name = "rollout-2026-11-20T10-00-00-live.jsonl";
    std::fs::write(live.join(name), rollout("live", "2026-11-20")).unwrap();
    std::fs::write(
        archived.join("rollout-2026-09-02T10-00-00-old.jsonl"),
        rollout("old", "2026-09-02"),
    )
    .unwrap();
    let u = Usage::memory(UTC()).unwrap();
    let codex = LogRoot::codex("acc_codex", &home);
    assert_eq!(
        u.scan(&codex).unwrap(),
        2,
        "the live thread and the archived one"
    );
    let mut sessions: Vec<String> = u
        .events(0, Some("acc_codex"))
        .unwrap()
        .into_iter()
        .map(|e| e.session_id)
        .collect();
    sessions.sort();
    assert_eq!(sessions, ["live", "old"]);
    std::fs::rename(live.join(name), archived.join(name)).unwrap();
    assert_eq!(u.scan(&codex).unwrap(), 0, "a moved thread counts once");
    assert_eq!(u.events(0, Some("acc_codex")).unwrap().len(), 2);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn reconciliation_waits_before_matching_identified_calls() {
    concurrent_turn(
        "turn-identified",
        [("one".into(), [100, 50, 0, 0, 0])].into(),
    );
}

#[test]
fn reconciliation_waits_before_matching_fallback() {
    concurrent_turn("turn-fallback", Default::default());
}

fn concurrent_turn(tag: &str, calls: std::collections::BTreeMap<String, [u64; 5]>) {
    let path = tmp(tag).join("usage.db");
    let u = Usage::open(&path, UTC()).unwrap();
    let time = "2026-10-21T12:00:00Z";
    let mut run = run_usage("s", ms(time), None);
    run.task_class = RunClass::Bot;
    let log = sources::claude_line(&claude_log_line("one", "s", time), "acc_claude", "p").unwrap();
    // The scanner's matching row only becomes visible at commit.
    let scanner = Connection::open(&path).unwrap();
    scanner.execute_batch("BEGIN IMMEDIATE").unwrap();
    scanner.execute("INSERT INTO usage_events(provider,account_id,session_id,project,model,ts,day,input,output,cache_write,cache_read,reasoning,cost_usd,cost_source,dedupe_key,source,request_id)
        VALUES('claude','acc_claude','s','p',?1,?2,'2026-10-21',100,50,0,0,0,?3,'estimate',?4,'log','one')",
        rusqlite::params![log.model,log.ts,log.cost_usd,log.dedupe_key]).unwrap();
    let release = std::thread::spawn(move || {
        // SQLite's busy timeout uses real time while the other connection owns the writer.
        std::thread::sleep(std::time::Duration::from_millis(100));
        scanner.execute_batch("COMMIT").unwrap();
    });
    let result = u.insert_turn(run, &calls);
    release.join().unwrap();
    result.unwrap();
    assert_eq!(tokens_by_source(&u), [(Source::Log, 150)]);
    assert_eq!(u.events(0, None).unwrap()[0].task_class, RunClass::Bot);
}

#[test]
fn reconciliation_codex_missing_total_and_legacy_identity() {
    use sources::{codex_line, CodexOut, CodexState};
    for (total, expected) in [(None, 1), (Some(150), 1), (Some(300), 2)] {
        for log_first in [true, false] {
            let u = Usage::memory(UTC()).unwrap();
            let mut state = CodexState {
                session: "s".into(),
                model: "gpt-5".into(),
                ..Default::default()
            };
            let mut line = serde_json::json!({"type":"event_msg","timestamp":"2026-10-21T12:00:00Z","payload":{"type":"token_count","info":{"last_token_usage":{"input_tokens":100,"output_tokens":50}}}});
            if let Some(n) = total {
                line["payload"]["info"]["total_token_usage"] =
                    serde_json::json!({"total_tokens":n});
            }
            let CodexOut::Usage(mut log) = codex_line(&line.to_string(), &mut state, "a").remove(0)
            else {
                panic!()
            };
            if log_first {
                log.request_id.clear();
                u.insert(&log).unwrap();
            } // Legacy logs kept the total only in the key.
            let mut run = run_usage("s", log.ts, Some("codex:s:150"));
            run.provider = "codex".into();
            run.account_id = "a".into();
            run.model = state.model;
            u.insert_run(run).unwrap();
            if !log_first {
                u.insert(&log).unwrap();
            }
            let rows = u.events(0, None).unwrap();
            assert_eq!(rows.len(), expected, "{total:?}, log first {log_first}");
            assert!(rows.iter().any(|e| e.request_id == "codex:s:150"));
        }
    }
}

#[test]
fn reconciliation_grows_matched_row_and_original_rollup() {
    let time = "2026-10-21T12:00:00Z";
    for log_first in [true, false] {
        let u = Usage::memory(UTC()).unwrap();
        let mut log =
            sources::claude_line(&claude_log_line("one", "s", time), "acc_claude", "logs").unwrap();
        let mut run = run_usage("s", log.ts + 86_400_000, Some("one"));
        run.output = 80;
        run.reasoning = 35;
        run.task_class = RunClass::Bot;
        if log_first {
            u.insert(&log).unwrap();
        }
        u.insert_run(run.clone()).unwrap();
        if !log_first {
            u.insert(&log).unwrap();
        }
        let check = |output| {
            let rows = u.events(0, None).unwrap();
            assert_eq!(rows.len(), 1);
            let row = &rows[0];
            assert_eq!(
                (row.output, row.reasoning, row.task_class),
                (output, 35, RunClass::Bot)
            );
            let day = u.series(2, run.ts, None).unwrap();
            assert_eq!(day.len(), 1);
            assert_eq!(day[0].tokens, 100 + output);
            assert!(close(
                day[0].cost_usd,
                pricing::cost(&run.model, 100, output, 0, 0).unwrap()
            ));
        };
        check(80);
        for output in [110, 10] {
            log.output = output;
            assert!(!u.insert(&log).unwrap());
            check(110);
        }
    }
}

#[test]
fn reconciliation_partial_turn_does_not_claim_distinct_messages() {
    let time = "2026-10-21T12:00:00Z";
    for log_first in [true, false] {
        let u = Usage::memory(UTC()).unwrap();
        let log =
            |id| sources::claude_line(&claude_log_line(id, "s", time), "acc_claude", "p").unwrap();
        let mut run = run_usage("s", ms(time), None);
        run.task_class = RunClass::Bot;
        if log_first {
            u.insert(&log("other")).unwrap();
        }
        u.insert_turn(run, &[("one".into(), [100, 5, 0, 0, 0])].into())
            .unwrap();
        if !log_first {
            assert!(u.insert(&log("other")).unwrap());
        }
        assert!(!u.insert(&log("one")).unwrap());
        let rows = u.events(0, None).unwrap();
        assert_eq!(rows.len(), 2);
        assert!(rows
            .iter()
            .any(|e| e.request_id == "other" && e.task_class == RunClass::Unknown));
    }
}

#[test]
fn reconciliation_distinct_partial_turns_survive_same_millisecond_and_reopen() {
    let db = tmp("partial-reopen").join("usage.db");
    let time = "2026-10-21T12:00:00Z";
    let run = run_usage("s", ms(time), None);
    {
        let u = Usage::open(&db, UTC()).unwrap();
        for id in ["one", "two"] {
            u.insert_turn(run.clone(), &[(id.into(), [100, 5, 0, 0, 0])].into())
                .unwrap();
        }
    }
    let u = Usage::open(&db, UTC()).unwrap();
    assert_eq!(
        tokens_by_source(&u),
        [(Source::Run, 150), (Source::Run, 150)]
    );
    for id in ["one", "two"] {
        let log = sources::claude_line(&claude_log_line(id, "s", time), "acc_claude", "p").unwrap();
        assert!(!u.insert(&log).unwrap());
    }
    assert_eq!(u.series(1, run.ts, None).unwrap()[0].tokens, 300);
}

#[test]
fn reconciliation_fully_logged_partial_turn_keeps_reasoning_inside_output() {
    let u = Usage::memory(UTC()).unwrap();
    let time = "2026-10-21T12:00:00Z";
    let mut run = run_usage("s", ms(time), None);
    run.reasoning = 32;
    run.task_class = RunClass::Bot;
    let log = sources::claude_line(&claude_log_line("one", "s", time), "acc_claude", "p").unwrap();
    assert!(u.insert(&log).unwrap());
    for _ in 0..2 {
        u.insert_turn(run.clone(), &[("one".into(), [100, 5, 0, 0, 0])].into())
            .unwrap();
    }
    assert_eq!(tokens_by_source(&u), [(Source::Log, 150)]);
    let rows = u.events(0, None).unwrap();
    assert_eq!((rows[0].reasoning, rows[0].task_class), (32, RunClass::Bot));
    assert_eq!(u.series(1, run.ts, None).unwrap()[0].tokens, 150);
}

#[test]
fn reconciliation_codex_no_total_calls_survive_reopen() {
    use sources::{codex_line, CodexOut, CodexState};
    let mut state = CodexState {
        session: "s".into(),
        model: "gpt-5".into(),
        ..Default::default()
    };
    let mut logs = |account| {
        [(100, 50), (60, 90)].map(|(input, output)| {
            let line = serde_json::json!({"type":"event_msg","timestamp":"2026-10-21T12:00:00Z",
            "payload":{"type":"token_count","info":{"last_token_usage":{
                "input_tokens":input,"output_tokens":output}}}});
            let CodexOut::Usage(log) = codex_line(&line.to_string(), &mut state, account).remove(0)
            else {
                panic!()
            };
            log
        })
    };
    let pair = logs("a");
    let other = logs("b");
    let calls = [
        ("codex:s:150".into(), [100, 50, 0, 0, 0]),
        ("codex:s:300".into(), [60, 90, 0, 0, 0]),
    ]
    .into();
    let run = RunUsage {
        provider: "codex".into(),
        account_id: "a".into(),
        model: "gpt-5".into(),
        input: 160,
        output: 140,
        ..run_usage("s", pair[0].ts, None)
    };
    for legacy in [false, true] {
        for log_first in [true, false] {
            let path = tmp("codex-no-total").join("usage.db");
            if legacy {
                let mut old = pair[0].clone();
                old.dedupe_key = "codex:s:0".into();
                Usage::open(&path, UTC()).unwrap().insert(&old).unwrap();
            }
            for _ in 0..2 {
                let u = Usage::open(&path, UTC()).unwrap();
                for log_pass in [log_first, !log_first] {
                    if log_pass {
                        for log in &pair {
                            u.insert(log).unwrap();
                        }
                    } else {
                        u.insert_turn(run.clone(), &calls).unwrap();
                    }
                }
                let rows = u.events(0, Some("a")).unwrap();
                assert_eq!(
                    rows.iter().map(|e| e.tokens()).sum::<u64>(),
                    300,
                    "legacy {legacy}, log first {log_first}"
                );
                assert_eq!(rows.len(), 2);
                for row in rows {
                    assert_eq!(calls[&row.request_id], [row.input, row.output, 0, 0, 0]);
                }
                for log in &other {
                    u.insert(log).unwrap();
                }
                assert_eq!(u.events(0, Some("b")).unwrap().len(), 2);
                assert_eq!(u.series(1, run.ts, None).unwrap()[0].tokens, 600);
            }
        }
    }
}

fn codex_delta(second: u8, account: &str) -> UsageEvent {
    use sources::{codex_line, CodexOut, CodexState};
    let mut state = CodexState {
        session: "s".into(),
        model: "gpt-5".into(),
        ..Default::default()
    };
    let line = serde_json::json!({"type":"event_msg","timestamp":format!("2026-10-21T12:00:{second:02}Z"),
        "payload":{"type":"token_count","info":{"last_token_usage":{"input_tokens":100,"output_tokens":50}}}});
    let CodexOut::Usage(log) = codex_line(&line.to_string(), &mut state, account).remove(0) else {
        panic!()
    };
    log
}

fn codex_run(ts: i64, id: Option<&str>) -> UsageEvent {
    RunUsage {
        provider: "codex".into(),
        account_id: "a".into(),
        model: "gpt-5".into(),
        task_class: RunClass::Bot,
        ..run_usage("s", ts, id)
    }
    .into_event()
}

#[test]
fn reconciliation_pairs_equal_deltas_once_in_each_order() {
    let logs = [codex_delta(0, "a"), codex_delta(1, "a")];
    assert_ne!(logs[0].dedupe_key, logs[1].dedupe_key);
    for identified in [true, false] {
        let runs = [
            codex_run(logs[0].ts, identified.then_some("codex:s:150")),
            codex_run(logs[1].ts, identified.then_some("codex:s:300")),
        ];
        // Each prefix also exercises the uneven cases (one run and two logs, or vice versa).
        for order in ["RLLR", "LRRL", "RRLL", "LLRR", "RLRL", "LRLR"] {
            let path = tmp("equal-deltas").join("usage.db");
            let mut seen = Vec::new();
            let (mut r, mut l) = (0, 0);
            for feed in order.chars() {
                let event = if feed == 'R' {
                    r += 1;
                    &runs[r - 1]
                } else {
                    l += 1;
                    &logs[l - 1]
                };
                let u = Usage::open(&path, UTC()).unwrap();
                u.insert(event).unwrap();
                seen.push(event);
                drop(u);
                let u = Usage::open(&path, UTC()).unwrap();
                for replay in seen.iter().rev() {
                    assert!(!u.insert(replay).unwrap(), "{order} {replay:?}");
                }
                let rows = u.events(0, None).unwrap();
                assert_eq!(
                    u.series(1, logs[1].ts, None).unwrap()[0].tokens,
                    r.max(l) as u64 * 150,
                    "{order} after {r} runs and {l} logs, identified {identified}"
                );
                assert_eq!(rows.len(), r.max(l));
                assert_eq!(
                    rows.iter()
                        .filter(|e| e.task_class == RunClass::Bot)
                        .count(),
                    r
                );
                if identified {
                    for run in &runs[..r] {
                        assert!(rows.iter().any(|e| e.request_id == run.request_id));
                    }
                }
            }
        }
    }
}

#[test]
fn reconciliation_exact_pair_cannot_absorb_another_delta_or_run() {
    let delta = codex_delta(0, "a");
    let mut log = delta.clone();
    log.request_id = "codex:s:150".into();
    log.dedupe_key.clone_from(&log.request_id);
    let run = codex_run(log.ts, Some(&log.request_id));
    for pair in [[&run, &log], [&log, &run]] {
        let path = tmp("exact-pair").join("usage.db");
        let u = Usage::open(&path, UTC()).unwrap();
        assert!(u.insert(pair[0]).unwrap());
        assert!(!u.insert(pair[1]).unwrap());
        drop(u);
        let u = Usage::open(&path, UTC()).unwrap();
        let other = if pair[0].source == Source::Run {
            delta.clone()
        } else {
            codex_run(log.ts + 1000, None)
        };
        assert!(u.insert(&other).unwrap());
        for replay in [pair[1], pair[0], &other] {
            assert!(!u.insert(replay).unwrap());
        }
        assert!(u.insert(&codex_delta(0, "b")).unwrap());
        let mut different = codex_run(log.ts, Some(&log.request_id));
        different.provider = "claude".into();
        different.dedupe_key = "run:claude:a:codex:s:150".into();
        assert!(u.insert(&different).unwrap());
        // The daily series groups by provider, so the first point covers only Claude.
        let points = u.series(1, log.ts, None).unwrap();
        assert_eq!(points.len(), 2);
        assert_eq!(
            (points[0].provider.as_str(), points[0].tokens),
            ("claude", 150)
        );
        assert_eq!(
            (points[1].provider.as_str(), points[1].tokens),
            ("codex", 450)
        );
        assert_eq!(points.iter().map(|p| p.tokens).sum::<u64>(), 600);
    }
}

#[test]
fn reconciliation_claim_keeps_the_original_delta_replay() {
    let path = tmp("claimed-delta").join("usage.db");
    let u = Usage::open(&path, UTC()).unwrap();
    let old = codex_delta(0, "default");
    assert!(u.insert(&old).unwrap());
    assert_eq!(u.claim("codex", &["default"], "a").unwrap(), 1);
    drop(u);
    let u = Usage::open(&path, UTC()).unwrap();
    let replay = codex_delta(0, "a");
    assert_ne!(old.dedupe_key, replay.dedupe_key);
    assert!(!u.insert(&replay).unwrap());
    assert!(!u.insert(&codex_run(old.ts, Some("codex:s:150"))).unwrap());
    assert!(!u.insert(&replay).unwrap());
    assert!(u.insert(&codex_delta(1, "a")).unwrap());
    assert_eq!(u.series(1, old.ts, Some("a")).unwrap()[0].tokens, 300);
}

#[test]
fn reconciliation_claim_keeps_a_delta_paired_to_a_run() {
    let path = tmp("claimed-pair").join("usage.db");
    let log = codex_delta(0, "a");
    // The log and run can report different times. Only the original log is a replay.
    let run = codex_run(log.ts + 1000, Some("codex:s:150"));
    let u = Usage::open(&path, UTC()).unwrap();
    assert!(u.insert(&run).unwrap());
    assert!(!u.insert(&log).unwrap());
    assert_eq!(u.claim("codex", &["a"], "team").unwrap(), 1);
    drop(u);

    let u = Usage::open(&path, UTC()).unwrap();
    let replay = codex_delta(0, "team");
    let neighbor = codex_delta(1, "team");
    assert!(!u.insert(&replay).unwrap());
    assert_eq!(u.series(1, run.ts, Some("team")).unwrap()[0].tokens, 150);
    assert!(u.insert(&neighbor).unwrap());
    assert!(!u.insert(&replay).unwrap());
    assert!(!u.insert(&neighbor).unwrap());
    assert_eq!(u.series(1, run.ts, Some("team")).unwrap()[0].tokens, 300);
}
