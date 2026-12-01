//! `run_tokens`: one run's tokens from the CLI's own logs, and nothing from another folder or an earlier session.
use seq_usage::{pricing, run_tokens, same_folder, LogRoot, RunFilter};
use std::path::PathBuf;

fn tmp(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("sequ-run-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

fn claude_line(id: &str, ts: &str, model: &str, usage: [u64; 4]) -> String {
    format!(
        concat!(
            "{{\"type\":\"assistant\",\"sessionId\":\"s-{id}\",\"timestamp\":\"{ts}\",\"requestId\":\"req-{id}\",",
            "\"message\":{{\"id\":\"msg-{id}\",\"model\":\"{model}\",\"usage\":{{\"input_tokens\":{},\"output_tokens\":{},",
            "\"cache_creation_input_tokens\":{},\"cache_read_input_tokens\":{}}}}}}}\n"
        ),
        usage[0],
        usage[1],
        usage[2],
        usage[3],
        id = id,
        ts = ts,
        model = model
    )
}

const START: &str = "2026-10-29T10:00:00.000Z";
const AFTER: &str = "2026-10-29T10:00:05.000Z";
const BEFORE: &str = "2026-10-29T09:59:00.000Z";

fn since() -> i64 {
    START.parse::<jiff::Timestamp>().unwrap().as_millisecond()
}

#[test]
fn claude_totals_are_the_run_folders_lines_after_the_start_and_priced_when_the_model_is_known() {
    let cfg = tmp("claude");
    let mine = cfg.join("projects").join("C--work-run1");
    let other = cfg.join("projects").join("C--work-run2");
    std::fs::create_dir_all(&mine).unwrap();
    std::fs::create_dir_all(&other).unwrap();
    let model = "claude-sonnet-4-6";
    assert!(
        pricing::price(model).is_some(),
        "the fixture model must be priced"
    );
    // Two sessions of this run (a lead and a helper in the same folder), one of them logged twice (same message id).
    let a = claude_line("a1", START, model, [10, 5, 3, 100]);
    let b = claude_line("b1", AFTER, model, [20, 7, 0, 400]);
    std::fs::write(mine.join("lead.jsonl"), format!("{a}{a}")).unwrap();
    std::fs::write(mine.join("helper.jsonl"), &b).unwrap();
    // An earlier session in the same folder, and a session in another project folder: neither is this run.
    std::fs::write(
        mine.join("earlier.jsonl"),
        claude_line("old", BEFORE, model, [777_777, 1, 1, 1]),
    )
    .unwrap();
    std::fs::write(
        other.join("x.jsonl"),
        claude_line("x1", AFTER, model, [555_555, 1, 1, 1]),
    )
    .unwrap();

    let root = LogRoot::claude("acc", &cfg);
    let t = run_tokens(
        &root,
        &RunFilter {
            project: "C--work-run1",
            since: since(),
        },
    )
    .unwrap();
    assert_eq!(
        (t.input, t.output, t.cache_write, t.cache_read, t.requests),
        (30, 12, 3, 500, 2),
        "{t:?}"
    );
    assert_eq!(t.unpriced, 0);
    let want =
        pricing::cost(model, 10, 5, 3, 100).unwrap() + pricing::cost(model, 20, 7, 0, 400).unwrap();
    assert!((t.usd.unwrap() - want).abs() < 1e-12, "{t:?} vs {want}");
    assert_eq!(t.tokens(), 30 + 12 + 3 + 500);

    // Nothing of this run in the logs: no tokens and no price, not $0.
    let none = run_tokens(
        &root,
        &RunFilter {
            project: "C--work-nothing",
            since: since(),
        },
    )
    .unwrap();
    assert_eq!(none.requests, 0);
    assert_eq!(none.usd, None);
}

#[test]
fn a_model_without_a_price_leaves_the_run_unpriced_but_still_counts_its_tokens() {
    let cfg = tmp("unpriced");
    let mine = cfg.join("projects").join("slug");
    std::fs::create_dir_all(&mine).unwrap();
    assert!(pricing::price("fake-sonnet").is_none());
    std::fs::write(
        mine.join("s.jsonl"),
        [
            claude_line("p1", AFTER, "claude-sonnet-4-6", [10, 5, 0, 0]),
            claude_line("u1", AFTER, "fake-sonnet", [10, 5, 3, 100]),
        ]
        .concat(),
    )
    .unwrap();
    let t = run_tokens(
        &LogRoot::claude("acc", &cfg),
        &RunFilter {
            project: "slug",
            since: since(),
        },
    )
    .unwrap();
    assert_eq!(
        (t.input, t.output, t.cache_write, t.cache_read),
        (20, 10, 3, 100)
    );
    assert_eq!((t.requests, t.unpriced), (2, 1));
    assert_eq!(
        t.usd, None,
        "one unpriced call makes the run unpriced: {t:?}"
    );
}

fn codex_rollout(
    session: &str,
    cwd: &str,
    model: &str,
    ts: &str,
    usage: (u64, u64, u64),
    total: u64,
) -> String {
    let cwd = cwd.replace('\\', "\\\\");
    format!(
        concat!(
            "{{\"timestamp\":\"{ts}\",\"type\":\"session_meta\",\"payload\":{{\"id\":\"{session}\",\"cwd\":\"{cwd}\",\"timestamp\":\"{ts}\"}}}}\n",
            "{{\"timestamp\":\"{ts}\",\"type\":\"turn_context\",\"payload\":{{\"model\":\"{model}\"}}}}\n",
            "{{\"timestamp\":\"{ts}\",\"type\":\"event_msg\",\"payload\":{{\"type\":\"token_count\",\"info\":{{",
            "\"last_token_usage\":{{\"input_tokens\":{},\"cached_input_tokens\":{},\"output_tokens\":{},\"reasoning_output_tokens\":0}},",
            "\"total_token_usage\":{{\"total_tokens\":{total}}}}}}}}}\n"
        ),
        usage.0,
        usage.1,
        usage.2,
        ts = ts,
        session = session,
        cwd = cwd,
        model = model,
        total = total
    )
}

#[test]
fn codex_totals_are_the_rollouts_of_the_runs_folder_whichever_way_the_folder_is_spelled() {
    let home = tmp("codex");
    let day = home.join("sessions").join("2026").join("10").join("29");
    std::fs::create_dir_all(&day).unwrap();
    let model = "gpt-5";
    assert!(pricing::price(model).is_some());
    let cwd = if cfg!(windows) {
        "C:\\work\\run1"
    } else {
        "/work/run1"
    };
    std::fs::write(
        day.join("rollout-a.jsonl"),
        codex_rollout("sa", cwd, model, AFTER, (40, 20, 8), 48),
    )
    .unwrap();
    std::fs::write(
        day.join("rollout-other.jsonl"),
        codex_rollout(
            "sb",
            "/work/elsewhere",
            model,
            AFTER,
            (999_999, 0, 1),
            1_000_000,
        ),
    )
    .unwrap();
    std::fs::write(
        day.join("rollout-earlier.jsonl"),
        codex_rollout("sc", cwd, model, BEFORE, (888_888, 0, 1), 888_889),
    )
    .unwrap();
    // The run names its folder with forward slashes and a trailing one; the rollout spelled it the OS way.
    let spelled = if cfg!(windows) {
        "c:/work/run1/"
    } else {
        "/work/run1/"
    };
    assert!(same_folder(cwd, spelled));
    assert!(!same_folder(cwd, "/work/run10"));
    let t = run_tokens(
        &LogRoot::codex("acc", &home),
        &RunFilter {
            project: spelled,
            since: since(),
        },
    )
    .unwrap();
    assert_eq!(
        (
            t.input,
            t.output,
            t.cache_read,
            t.cache_write,
            t.requests,
            t.unpriced
        ),
        (20, 8, 20, 0, 1, 0),
        "{t:?}"
    );
    assert_eq!(t.usd, pricing::cost(model, 20, 8, 0, 20));
}
