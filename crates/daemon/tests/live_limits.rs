//! Claude driver wires both live limit feeds: `--settings` statusline -> `seqd statusline`, and
//! stream-json `rate_limit_event` -> seq-usage. Fake agent only.
use seq_providers::{
    claude::ClaudeSession, AccountEnv, AgentEvent, LimitSink, Session, SessionSpec,
};
use seq_usage::{LimitVia, Source, Usage, WindowKind};
use sequence_core::sync::Mutex;
use std::path::PathBuf;
use std::sync::Arc;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[tokio::test(flavor = "multi_thread")]
async fn claude_five_hour_window_comes_from_statusline_then_rate_limit_event() {
    let d = std::env::temp_dir().join(format!("seqd-live-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("cfg")).unwrap();
    let data = d.join("data");
    std::fs::create_dir_all(&data).unwrap();
    let usage = Arc::new(Mutex::new(
        Usage::open(data.join("usage.db"), jiff::tz::TimeZone::UTC).unwrap(),
    ));
    let acct = AccountEnv {
        account_id: "acc_claude_work".into(),
        provider: "claude".into(),
        config_dir: d.join("cfg"),
        env: vec![(
            "CLAUDE_CONFIG_DIR".into(),
            d.join("cfg").to_string_lossy().into(),
        )]
        .into(),
    };
    let mut spec = SessionSpec::new(
        root().join(format!(
            "tests/fixtures/fake-bins/fake-claude{}",
            if cfg!(windows) { ".cmd" } else { "" }
        )),
        acct,
    );
    spec.settings = Some(seq_usage::statusline_settings(
        std::path::Path::new(env!("CARGO_BIN_EXE_seqd")),
        "acc_claude_work",
        Some(&data),
    ));
    let shared = usage.clone();
    spec.limit_sink = Some(LimitSink(seq_usage::live_sink(
        move |f| f(&shared.lock().unwrap()),
        "acc_claude_work",
    )));
    assert!(
        seq_providers::claude::transport_args_for(&spec, None, false, None)
            .contains(&"--settings".to_string())
    );
    let mut s = ClaudeSession::start(spec).await.unwrap();

    // Statusline ran at startup (before the first turn).
    let now = seq_accounts::now_ms();
    let wait_for = |pred: &dyn Fn(&[seq_usage::LimitSnapshot]) -> bool| {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            let l = usage
                .lock()
                .unwrap()
                .limits(Some("acc_claude_work"), seq_accounts::now_ms())
                .unwrap();
            if pred(&l) {
                return l;
            }
            assert!(std::time::Instant::now() < deadline, "timed out: {l:?}");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    };
    let five = |l: &[seq_usage::LimitSnapshot]| {
        l.iter().find(|x| x.window == WindowKind::FiveHour).cloned()
    };
    let l = wait_for(&|l| five(l).is_some());
    let f = five(&l).unwrap();
    assert_eq!(
        (f.via, f.source, f.used_pct),
        (Some(LimitVia::Statusline), Source::Server, 30.0)
    );
    assert!(f.observed_at >= now - 5_000);

    s.prompt("hello").await.unwrap();
    let mut evs = vec![];
    while let Some(e) = s.events().recv().await {
        let done = matches!(e, AgentEvent::Done { .. });
        evs.push(e);
        if done {
            break;
        }
    }
    let l = wait_for(&|l| five(l).is_some_and(|f| f.via == Some(LimitVia::RateLimitEvent)));
    let f = five(&l).unwrap();
    assert_eq!(
        f.used_pct.round(),
        85.0,
        "0.85 utilization from the turn's rate_limit_event"
    );
    assert_eq!(f.resets_at, Some(1_893_456_000_000));
    let week = l.iter().find(|x| x.window == WindowKind::Weekly).unwrap();
    assert_eq!(
        week.via,
        Some(LimitVia::Statusline),
        "the event only reported the 5 h window"
    );
    let dbg = format!("{evs:?}");
    assert!(
        !dbg.contains("rate_limit"),
        "rate_limit_event is not surfaced as chat output"
    );
    s.close().await;
}
